// SPDX-License-Identifier: GPL-3.0-or-later
// Installing and uninstalling on Linux, for the current user only, without root:
// - the program: ~/.local/bin/vr-mod-manager
// - its icon: ~/.local/share/icons/hicolor/512x512/apps/vr-mod-manager.png
// - the applications menu: ~/.local/share/applications/vr-mod-manager.desktop, and the same launcher on the desktop
// The settings and cache (~/.local/share/VRModsAssistant) are kept when uninstalling; `uninstall --purge` removes them.
use super::linux::user_home;
use crate::net;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

const NAME: &str = "VR-Mod Manager";
const ID: &str = "vr-mod-manager";
const ICON: &[u8] = include_bytes!("../../assets/icon.png");

// Tests set VRMODS_INSTALL_ROOT: everything goes under it.
fn root() -> PathBuf {
    std::env::var_os("VRMODS_INSTALL_ROOT").map(PathBuf::from).unwrap_or_else(|| user_home().join(".local"))
}

fn program() -> PathBuf {
    root().join("bin").join(ID)
}

fn icon() -> PathBuf {
    root().join("share/icons/hicolor/512x512/apps").join(format!("{ID}.png"))
}

fn menu_entry() -> PathBuf {
    root().join("share/applications").join(format!("{ID}.desktop"))
}

// The desktop as the session knows it (xdg-user-dir: it is translated, "Bureau" in French).
fn desktop_entry() -> Option<PathBuf> {
    if std::env::var_os("VRMODS_INSTALL_ROOT").is_some() {
        return Some(root().join("Desktop").join(format!("{ID}.desktop")));
    }
    let out = std::process::Command::new("xdg-user-dir").arg("DESKTOP").output().ok()?;
    let d = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    (d.is_dir() && d != user_home()).then(|| d.join(format!("{ID}.desktop")))
}

fn write(p: &PathBuf, bytes: &[u8], mode: u32) -> Result<(), String> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(p, bytes).map_err(|e| format!("{}: {e}", p.display()))?;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())
}

pub fn install(_quiet: bool) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = program();
    if me != exe {
        let bytes = std::fs::read(&me).map_err(|e| e.to_string())?;
        // Removed first: a running copy keeps its own file, the new one takes the name.
        let _ = std::fs::remove_file(&exe);
        write(&exe, &bytes, 0o755)?;
    }
    write(&icon(), ICON, 0o644)?;
    let fr = crate::settings::language() == "fr";
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={NAME}\nComment={}\nExec=\"{}\"\nIcon={}\nTerminal=false\nCategories=Game;Utility;\nStartupWMClass={ID}\n",
        if fr { "Les mods VR de vos jeux PC, les promos et les jeux gratuits" } else { "VR mods for your PC games, sales and free games" },
        exe.display(),
        icon().display()
    );
    write(&menu_entry(), entry.as_bytes(), 0o755)?;
    if let Some(d) = desktop_entry() {
        write(&d, entry.as_bytes(), 0o755)?;
    }
    println!("{NAME} installed: {} (applications menu and desktop)", exe.display());
    Ok(())
}

pub fn uninstall(_quiet: bool) -> Result<(), String> {
    for p in [Some(program()), Some(icon()), Some(menu_entry()), desktop_entry()].into_iter().flatten() {
        let _ = std::fs::remove_file(p);
    }
    if std::env::args().any(|a| a == "--purge") {
        let _ = std::fs::remove_dir_all(net::home());
    }
    println!("{NAME} removed");
    Ok(())
}

