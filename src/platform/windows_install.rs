// SPDX-License-Identifier: GPL-3.0-or-later
// Installing and uninstalling (21/12), for the current user only, without administrator rights. The release's
// VR-Mod-Manager-Setup.exe is this same program: started under a name holding "setup", it installs itself.
// - the program: %LOCALAPPDATA%\Programs\VR-Mod Manager\vrmods.exe
// - shortcuts: Start menu and desktop
// - Windows' installed apps list: HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\VR-Mod-Manager
// The settings and cache (%LOCALAPPDATA%\VRModsAssistant) are kept when uninstalling, unless the player says otherwise.
use super::{windows::Windows, Platform};
use std::path::{Path, PathBuf};
use std::process::Command;

const NAME: &str = "VR-Mod Manager";
const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\VR-Mod-Manager";

fn env_dir(v: &str) -> PathBuf {
    std::env::var_os(v).map(PathBuf::from).unwrap_or_default()
}

// Tests set VRMODS_INSTALL_ROOT: everything goes under it, nothing in the registry.
fn test_root() -> Option<PathBuf> {
    std::env::var_os("VRMODS_INSTALL_ROOT").map(PathBuf::from)
}

pub fn install_dir() -> PathBuf {
    match test_root() {
        Some(r) => r.join("Programs").join(NAME),
        None => env_dir("LOCALAPPDATA").join("Programs").join(NAME),
    }
}

fn shortcuts() -> Vec<PathBuf> {
    let (menu, desk) = match test_root() {
        Some(r) => (r.join("Start Menu"), r.join("Desktop")),
        None => (env_dir("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs"), desktop()),
    };
    vec![menu.join(format!("{NAME}.lnk")), desk.join(format!("{NAME}.lnk"))]
}

// The desktop as Windows knows it (it may be redirected, to OneDrive for one).
fn desktop() -> PathBuf {
    Windows::tool("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", "[Environment]::GetFolderPath('Desktop')"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| env_dir("USERPROFILE").join("Desktop"))
}

fn message(text: &str, question: bool) -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(h: isize, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (t, c) = (w(text), w(NAME));
    // MB_YESNO | MB_ICONQUESTION, or MB_OK | MB_ICONINFORMATION; IDYES = 6, IDOK = 1.
    let r = unsafe { MessageBoxW(0, t.as_ptr(), c.as_ptr(), if question { 0x24 } else { 0x40 }) };
    r == 6 || r == 1
}

fn french() -> bool {
    crate::settings::language() == "fr"
}

fn shortcut(lnk: &Path, target: &Path) -> Result<(), String> {
    if let Some(d) = lnk.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let q = |p: &Path| p.display().to_string().replace('\'', "''");
    let script = format!(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath = '{}'; $s.WorkingDirectory = '{}'; $s.IconLocation = '{},0'; $s.Save()",
        q(lnk), q(target), q(target.parent().unwrap_or(target)), q(target)
    );
    let st = Windows::tool("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &script]).status().map_err(|e| e.to_string())?;
    if st.success() && lnk.is_file() { Ok(()) } else { Err(format!("shortcut not made: {}", lnk.display())) }
}

fn reg_add(name: &str, kind: &str, value: &str) {
    let _ = Windows::tool("reg.exe").args(["add", KEY, "/v", name, "/t", kind, "/d", value, "/f"]).output();
}

// Installs or updates with the running program; quiet: no questions (`vrmods install --quiet`).
pub fn install(quiet: bool) -> Result<(), String> {
    let r = install_files(quiet);
    if let (false, Err(e)) = (quiet, &r) {
        message(&if french() { format!("Installation impossible :\n{e}") } else { format!("Could not install:\n{e}") }, false);
    }
    r
}

fn install_files(quiet: bool) -> Result<(), String> {
    let fr = french();
    if !quiet
        && !message(
            if fr { "Installer VR-Mod Manager pour cet utilisateur ?\n\nDossier : %LOCALAPPDATA%\\Programs\\VR-Mod Manager\nRaccourcis : menu Démarrer et bureau." }
            else { "Install VR-Mod Manager for this user?\n\nFolder: %LOCALAPPDATA%\\Programs\\VR-Mod Manager\nShortcuts: Start menu and desktop." },
            true,
        )
    {
        return Ok(());
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let exe = dir.join("vrmods.exe");
    if !me.eq(&exe) {
        // An update while the manager is open: Windows lets a running program be renamed, not overwritten. The open one
        // goes on as vrmods.old.exe, removed by the next update or the uninstall.
        let old = dir.join("vrmods.old.exe");
        let _ = std::fs::remove_file(&old);
        if std::fs::copy(&me, &exe).is_err() {
            let _ = std::fs::rename(&exe, &old);
            std::fs::copy(&me, &exe).map_err(|e| {
                let _ = std::fs::rename(&old, &exe);
                format!("{}: {e} (VR-Mod Manager still open?)", exe.display())
            })?;
        }
    }
    for l in shortcuts() {
        shortcut(&l, &exe)?;
    }
    if test_root().is_none() {
        let e = exe.display().to_string();
        reg_add("DisplayName", "REG_SZ", NAME);
        reg_add("DisplayVersion", "REG_SZ", env!("CARGO_PKG_VERSION"));
        reg_add("DisplayIcon", "REG_SZ", &format!("{e},0"));
        reg_add("Publisher", "REG_SZ", "VR-Mod Manager contributors");
        reg_add("InstallLocation", "REG_SZ", &dir.display().to_string());
        reg_add("UninstallString", "REG_SZ", &format!("\"{e}\" uninstall"));
        reg_add("QuietUninstallString", "REG_SZ", &format!("\"{e}\" uninstall --quiet"));
        reg_add("URLInfoAbout", "REG_SZ", "https://github.com/MoxFr/VR-Mod-Manager");
        reg_add("NoModify", "REG_DWORD", "1");
        reg_add("NoRepair", "REG_DWORD", "1");
    }
    if !quiet {
        let _ = Command::new(&exe).spawn();
    }
    Ok(())
}

// Removes the program, its shortcuts and its entry; the settings and cache too when the player says so.
pub fn uninstall(quiet: bool) -> Result<(), String> {
    let fr = french();
    if !quiet && !message(if fr { "Désinstaller VR-Mod Manager ?" } else { "Uninstall VR-Mod Manager?" }, true) {
        return Ok(());
    }
    let data = !quiet
        && message(
            if fr { "Supprimer aussi ses réglages et son cache (%LOCALAPPDATA%\\VRModsAssistant) ?" }
            else { "Also delete its settings and cache (%LOCALAPPDATA%\\VRModsAssistant)?" },
            true,
        );
    for l in shortcuts() {
        let _ = std::fs::remove_file(l);
    }
    if test_root().is_none() {
        let _ = Windows::tool("reg.exe").args(["delete", KEY, "/f"]).output();
    }
    let mut dirs = vec![install_dir()];
    if data {
        dirs.push(crate::net::home());
    }
    // The running program cannot delete itself: a cmd.exe waits a little, then removes the folders.
    let list = dirs.iter().map(|d| format!("rmdir /s /q \"{}\"", d.display())).collect::<Vec<_>>().join(" & ");
    use std::os::windows::process::CommandExt;
    Command::new("cmd.exe")
        .raw_arg(format!("/c ping 127.0.0.1 -n 3 >nul & {list}"))
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

// Started as the release's installer (its file name holds "setup").
pub fn started_as_setup() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .is_some_and(|n| n.contains("setup"))
}
