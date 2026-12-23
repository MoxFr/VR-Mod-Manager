// SPDX-License-Identifier: GPL-3.0-or-later
// Everything that differs between Windows and Linux, behind one trait. Each system has its own file (windows.rs,
// linux.rs) and `Os` is the one this program is built for: the rest of the program calls `Os::...` and never asks which
// system it runs on. A new system (macOS) is one more file implementing `Platform`.
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_install;
#[cfg(windows)]
mod windows_process;
#[cfg(windows)]
pub use windows::Windows as Os;

#[cfg(not(windows))]
mod linux;
#[cfg(not(windows))]
mod linux_install;
#[cfg(not(windows))]
pub use linux::Linux as Os;

pub trait Platform {
    // ---- files and programs

    /// The folder the settings and cache folder (VRModsAssistant) goes in.
    fn data_base() -> PathBuf;
    /// The system's curl (downloads).
    fn curl() -> &'static str;
    /// Extracts a zip archive into dir (created beforehand).
    fn unzip(zip: &Path, dir: &Path) -> Result<(), String>;
    /// Opens a web address in the player's default browser.
    fn open_url(url: &str);
    /// A program started without a console window of its own.
    fn no_window(c: &mut Command) -> &mut Command {
        c
    }
    /// A console program of the system (curl, tar, reg, PowerShell), run without showing its window: every one the
    /// manager starts goes through here.
    fn tool(program: &str) -> Command {
        let mut c = Command::new(program);
        Self::no_window(&mut c);
        c
    }
    /// Whether a file can be run as a program; kinds: the extensions Windows needs ("exe", "bat"...).
    fn is_program(p: &Path, kinds: &[&str]) -> bool;
    /// The system's display language, "fr" or "en" (anything but French is English).
    fn system_language() -> &'static str;

    // ---- stores and games

    /// The Steam client's folder.
    fn steam_root() -> Option<PathBuf>;
    /// Windows' registry, `reg query <args>` as text: Epic and GOG are found there. None elsewhere.
    fn registry(args: &[&str]) -> Option<String>;
    /// The drives that may hold Game Pass folders (XboxGames, .GamingRoot). None elsewhere.
    fn drives() -> Vec<PathBuf>;
    /// UEVR's profiles folder for a game (its folder or executable).
    fn uevr_root(game: &Path) -> PathBuf;

    // ---- a running game (UEVR's auto-injection)

    /// Whether a DLL can be loaded in a running game here (Windows; on Linux the game runs inside Proton).
    const CAN_INJECT: bool = false;
    /// The process running a program of that name.
    fn find_process(_program: &str) -> Option<u32> {
        None
    }
    fn has_module(_pid: u32, _name: &str) -> bool {
        false
    }
    fn load_dll(_pid: u32, _dll: &Path) -> Result<(), String> {
        Err("injection possible sous Windows seulement".into())
    }

    // ---- browsers

    /// The Chromium browsers' profile folders, by name (Free Game Claimer is looked for in them).
    fn browser_profiles() -> Vec<(&'static str, PathBuf)>;
    /// A Chromium browser's program.
    fn find_browser() -> Option<String>;

    // ---- the app

    /// Started from a terminal: its output goes there.
    fn attach_console() {}
    /// Another copy already shows the manager: it is brought back, and this one has nothing to do.
    fn show_running() -> bool {
        false
    }
    /// The program ends when the last page is closed (its window belongs to a browser, see api/alive).
    const QUIT_WITH_LAST_PAGE: bool = false;
    /// The app's own window on the page at url; returns when it is closed.
    fn window(url: &str) -> Result<(), String>;

    // ---- installing

    fn install(quiet: bool) -> Result<(), String>;
    fn uninstall(quiet: bool) -> Result<(), String>;
    /// Started as the release's installer (Windows: a name holding "setup").
    fn started_as_setup() -> bool {
        false
    }
}
