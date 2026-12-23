// SPDX-License-Identifier: GPL-3.0-or-later
// Windows: the window is WebView2 (tao + wry); downloads, archives and links go through Windows' own curl.exe, tar.exe
// (bsdtar, which refuses absolute paths and "..") and rundll32; Steam, Epic and GOG are found in the registry.
use super::{windows_install, windows_process, Platform};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Windows;

fn env_dir(v: &str) -> Option<PathBuf> {
    std::env::var_os(v).map(PathBuf::from)
}

impl Platform for Windows {
    fn data_base() -> PathBuf {
        env_dir("LOCALAPPDATA").unwrap_or_else(std::env::temp_dir)
    }

    fn curl() -> &'static str {
        "curl.exe"
    }

    fn unzip(zip: &Path, dir: &Path) -> Result<(), String> {
        let st = Self::tool("tar.exe").arg("-xf").arg(zip).arg("-C").arg(dir).status().map_err(|e| format!("tar.exe: {e}"))?;
        if st.success() {
            Ok(())
        } else {
            Err(format!("could not extract {}", zip.display()))
        }
    }

    fn open_url(url: &str) {
        let _ = Command::new("rundll32.exe").args(["url.dll,FileProtocolHandler", url]).spawn();
    }

    fn no_window(c: &mut Command) -> &mut Command {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000)
    }

    fn is_program(p: &Path, kinds: &[&str]) -> bool {
        p.extension().is_some_and(|e| kinds.iter().any(|k| e.eq_ignore_ascii_case(k)))
    }

    fn system_language() -> &'static str {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // The primary language of the LANGID: 0x0C is French.
        if unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x0c {
            "fr"
        } else {
            "en"
        }
    }

    fn steam_root() -> Option<PathBuf> {
        let t = Self::registry(&[r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])?;
        let p = t.lines().find_map(|l| l.split_once("REG_SZ").map(|(_, v)| v.trim().replace('/', "\\")))?;
        Some(PathBuf::from(p)).filter(|p| p.is_dir())
    }

    fn registry(args: &[&str]) -> Option<String> {
        let out = Self::tool("reg.exe").arg("query").args(args).output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn drives() -> Vec<PathBuf> {
        (b'A'..=b'Z').map(|l| PathBuf::from(format!("{}:\\", l as char))).filter(|d| d.exists()).collect()
    }

    // %APPDATA%\UnrealVRMod, the same for every game.
    fn uevr_root(_game: &Path) -> PathBuf {
        env_dir("APPDATA").unwrap_or_else(std::env::temp_dir).join("UnrealVRMod")
    }

    const CAN_INJECT: bool = true;

    fn find_process(program: &str) -> Option<u32> {
        windows_process::find(program)
    }

    fn has_module(pid: u32, name: &str) -> bool {
        windows_process::has_module(pid, name)
    }

    fn load_dll(pid: u32, dll: &Path) -> Result<(), String> {
        windows_process::load_dll(pid, dll)
    }

    fn browser_profiles() -> Vec<(&'static str, PathBuf)> {
        let la = env_dir("LOCALAPPDATA").unwrap_or_default();
        [("Chrome", r"Google\Chrome\User Data"), ("Edge", r"Microsoft\Edge\User Data"), ("Brave", r"BraveSoftware\Brave-Browser\User Data"), ("Chromium", r"Chromium\User Data")]
            .into_iter()
            .map(|(n, d)| (n, la.join(d)))
            .collect()
    }

    // Where the browsers' installers put them.
    fn find_browser() -> Option<String> {
        let mut c: Vec<PathBuf> = Vec::new();
        for v in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(b) = env_dir(v) {
                c.push(b.join(r"Google\Chrome\Application\chrome.exe"));
                c.push(b.join(r"Microsoft\Edge\Application\msedge.exe"));
                c.push(b.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"));
            }
        }
        c.into_iter().find(|p| p.is_file()).map(|p| p.display().to_string())
    }

    // A windows program (no console at a double-click); from a terminal, its output goes to that terminal.
    fn attach_console() {
        extern "system" {
            fn AttachConsole(id: u32) -> i32;
        }
        unsafe { AttachConsole(u32::MAX) };
    }

    // The page in WebView2; the program ends when the window is closed.
    fn window(url: &str) -> Result<(), String> {
        use tao::dpi::LogicalSize;
        use tao::event::{Event, WindowEvent};
        use tao::event_loop::{ControlFlow, EventLoop};
        use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
        use tao::window::{Icon, WindowBuilder};
        let event_loop = EventLoop::new();
        // The program's own icon (app.rc), at two sizes: the title bar's, and the taskbar's, which Windows takes from the
        // window's big icon only (without it: its generic window picture).
        let icon = |px: u32| {
            Icon::from_resource(1, Some(tao::dpi::PhysicalSize::new(px, px)))
                .or_else(|_| Icon::from_rgba(include_bytes!("../../assets/icon-64.rgba").to_vec(), 64, 64))
                .ok()
        };
        let win = WindowBuilder::new()
            .with_title("VR-mod manager")
            .with_window_icon(icon(32))
            .with_taskbar_icon(icon(64))
            .with_inner_size(LogicalSize::new(1400.0, 900.0))
            .build(&event_loop)
            .map_err(|e| e.to_string())?;
        // 21/12: a link that opens a new window (target=_blank: a mod's page, a store's page) goes to the default browser.
        let view = wry::WebViewBuilder::new()
            .with_url(url)
            .with_new_window_req_handler(|u, _| {
                if u.starts_with("https://") || u.starts_with("http://") {
                    Self::open_url(&u);
                }
                wry::NewWindowResponse::Deny
            })
            .build(&win)
            .map_err(|e| format!("WebView2: {e}"))?;
        event_loop.run(move |event, _, flow| {
            let _ = &view;
            *flow = ControlFlow::Wait;
            if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
                *flow = ControlFlow::Exit;
            }
        })
    }

    fn install(quiet: bool) -> Result<(), String> {
        windows_install::install(quiet)
    }

    fn uninstall(quiet: bool) -> Result<(), String> {
        windows_install::uninstall(quiet)
    }

    fn started_as_setup() -> bool {
        windows_install::started_as_setup()
    }
}
