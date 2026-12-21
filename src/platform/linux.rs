// SPDX-License-Identifier: GPL-3.0-or-later
// Linux: no WebView2. The page opens as an app window (no tabs, no address bar) of a Chromium browser found on this PC,
// in the player's own browser profile so that the stores' pages open signed in; without one, in the default browser.
// Such a window belongs to the browser, whose process outlives it: the page tells this program that it is shown
// (api/alive), and the program ends a few seconds after the last one is closed. Starting the program again meanwhile
// shows the page of the one already running. Downloads go through curl, archives through bsdtar (or unzip), links
// through xdg-open; Steam is the native client's, the Flatpak's or the snap's. Game Pass, Epic and GOG are not read.
use super::{linux_install, Platform};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct Linux;

// The player's home folder.
pub fn user_home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

// A program found in PATH.
fn which(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

fn quiet(c: &mut Command) -> &mut Command {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

// The page as an app window of a Chromium browser, else in the default browser.
fn show(url: &str) -> Result<(), String> {
    match Linux::find_browser() {
        Some(b) => {
            quiet(Command::new(b).arg(format!("--app={url}")).arg("--class=vr-mod-manager")).spawn().map_err(|e| e.to_string())?;
        }
        None => Linux::open_url(url),
    }
    Ok(())
}

// The address of a manager already running on this PC (ui-url.txt, and its port answers).
fn running() -> Option<String> {
    let url = std::fs::read_to_string(crate::net::home().join("ui-url.txt")).ok()?;
    let host = url.strip_prefix("http://")?.split('/').next()?;
    let addr: std::net::SocketAddr = host.parse().ok()?;
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(300)).ok()?;
    Some(url.trim().to_string())
}

// The Proton prefix of the Steam game a path belongs to (<library>/steamapps/common/<installdir>/...): its appid is
// read from the library's appmanifest naming that installdir.
pub fn proton_prefix(game: &Path) -> Option<PathBuf> {
    let common = game.ancestors().find(|a| a.file_name().is_some_and(|n| n == "common") && a.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "steamapps"))?;
    let installdir = game.strip_prefix(common).ok()?.components().next()?.as_os_str().to_string_lossy().into_owned();
    let apps = common.parent()?;
    for e in std::fs::read_dir(apps).ok()?.flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        let Some(id) = n.strip_prefix("appmanifest_").and_then(|r| r.strip_suffix(".acf")) else { continue };
        let t = std::fs::read_to_string(e.path()).unwrap_or_default();
        if t.lines().any(|l| l.trim_start().starts_with("\"installdir\"") && l.split('"').nth(3) == Some(installdir.as_str())) {
            let p = apps.join("compatdata").join(id).join("pfx");
            return p.is_dir().then_some(p);
        }
    }
    None
}

impl Platform for Linux {
    // $XDG_DATA_HOME, else ~/.local/share.
    fn data_base() -> PathBuf {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| user_home().join(".local/share"))
    }

    fn curl() -> &'static str {
        "curl"
    }

    // GNU tar does not read zip archives: bsdtar (libarchive, the same program as Windows' tar.exe) when it is
    // installed, else unzip.
    fn unzip(zip: &Path, dir: &Path) -> Result<(), String> {
        let st = if which("bsdtar").is_some() {
            Command::new("bsdtar").arg("-xf").arg(zip).arg("-C").arg(dir).status()
        } else {
            Command::new("unzip").arg("-q").arg("-o").arg(zip).arg("-d").arg(dir).status()
        }
        .map_err(|e| format!("bsdtar or unzip is needed: {e}"))?;
        if st.success() {
            Ok(())
        } else {
            Err(format!("could not extract {}", zip.display()))
        }
    }

    fn open_url(url: &str) {
        let _ = quiet(Command::new("xdg-open").arg(url)).spawn();
    }

    // Any program or script (a native port, a launcher script), not only Windows' kinds.
    fn is_program(_p: &Path, _kinds: &[&str]) -> bool {
        true
    }

    // The session's locale: LC_ALL, LC_MESSAGES, LANG, the first one set.
    fn system_language() -> &'static str {
        let l = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty())).unwrap_or_default();
        if l.to_lowercase().starts_with("fr") {
            "fr"
        } else {
            "en"
        }
    }

    // Steam's own folder, then the Flatpak's and the snap's.
    fn steam_root() -> Option<PathBuf> {
        let h = user_home();
        [".local/share/Steam", ".steam/steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam", "snap/steam/common/.local/share/Steam"]
            .iter()
            .map(|d| h.join(d))
            .find(|p| p.join("steamapps").is_dir())
    }

    fn registry(_args: &[&str]) -> Option<String> {
        None
    }

    fn drives() -> Vec<PathBuf> {
        Vec::new()
    }

    // UEVR runs inside the game's own Proton prefix, so its folder is the one in that prefix
    // (<library>/steamapps/compatdata/<appid>/pfx/drive_c/users/steamuser/AppData/Roaming/UnrealVRMod).
    fn uevr_root(game: &Path) -> PathBuf {
        proton_prefix(game)
            .map(|p| p.join("drive_c/users/steamuser/AppData/Roaming"))
            .unwrap_or_else(|| crate::net::home().join("no-proton-prefix"))
            .join("UnrealVRMod")
    }

    fn browser_profiles() -> Vec<(&'static str, PathBuf)> {
        let c = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| user_home().join(".config"));
        [("Chrome", "google-chrome"), ("Edge", "microsoft-edge"), ("Brave", "BraveSoftware/Brave-Browser"), ("Chromium", "chromium")]
            .into_iter()
            .map(|(n, d)| (n, c.join(d)))
            .collect()
    }

    // In PATH, by the names the distributions give them.
    fn find_browser() -> Option<String> {
        ["google-chrome", "google-chrome-stable", "brave-browser", "brave", "microsoft-edge", "chromium", "chromium-browser"]
            .iter()
            .find_map(|n| which(n))
            .map(|p| p.display().to_string())
    }

    // A double-click while the manager is already running: its page is shown again, no second server.
    fn show_running() -> bool {
        running().is_some_and(|url| show(&url).is_ok())
    }

    const QUIT_WITH_LAST_PAGE: bool = true;

    // The browser's window; the program lives until api/alive ends it.
    fn window(url: &str) -> Result<(), String> {
        show(url)?;
        loop {
            std::thread::park();
        }
    }

    fn install(quiet: bool) -> Result<(), String> {
        linux_install::install(quiet)
    }

    fn uninstall(quiet: bool) -> Result<(), String> {
        linux_install::uninstall(quiet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proton_prefix_of_a_steam_game() {
        let d = std::env::temp_dir().join(format!("vrmods-proton-{}", std::process::id()));
        let apps = d.join("steamapps");
        let bin = apps.join("common/My Game/Game/Binaries/Win64");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(apps.join("compatdata/4242/pfx")).unwrap();
        std::fs::write(apps.join("appmanifest_4242.acf"), "\"AppState\"\n{\n\t\"appid\"\t\t\"4242\"\n\t\"installdir\"\t\t\"My Game\"\n}").unwrap();
        std::fs::write(apps.join("appmanifest_7.acf"), "\"AppState\"\n{\n\t\"installdir\"\t\t\"Other\"\n}").unwrap();
        let exe = bin.join("Game-Win64-Shipping.exe");
        assert_eq!(proton_prefix(&exe), Some(apps.join("compatdata/4242/pfx")));
        assert_eq!(Linux::uevr_root(&exe), apps.join("compatdata/4242/pfx/drive_c/users/steamuser/AppData/Roaming/UnrealVRMod"));
        assert_eq!(proton_prefix(&d), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
