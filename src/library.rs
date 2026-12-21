// SPDX-License-Identifier: GPL-3.0-or-later
// The player's installed games, read from the stores' own local files only (no account, no network):
//   Steam: libraryfolders.vdf and each library's appmanifest_*.acf; the art from Steam's library cache.
//   Game Pass / Xbox app: the XboxGames folders (and those a drive's .GamingRoot names), each game's
//   Content\MicrosoftGame.config (name, executable, logos).
use regex::Regex;
use std::path::{Path, PathBuf};
use std::process::Command;

// A VR mod's own launcher in the game's folder (GoTVRLauncher.exe and the like): an executable whose name holds both
// "vr" and "launcher", within 3 levels. Found to start the game through it, as the mod asks.
pub fn mod_launchers(dir: &Path) -> Vec<PathBuf> {
    fn walk(d: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() && depth < 3 {
                walk(&p, depth + 1, out);
            } else if t.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
                let s = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
                if s.contains("vr") && s.contains("launcher") && !s.contains("steamvr") {
                    out.push(p);
                }
            }
        }
    }
    let mut out = Vec::new();
    if !dir.as_os_str().is_empty() {
        walk(dir, 0, &mut out);
    }
    out.sort();
    out
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Owned {
    pub store: &'static str,
    pub title: String,
    pub dir: PathBuf,
    pub image: Option<PathBuf>,
    pub app_id: Option<u64>,
    // Game Pass: the package's identity name, the game's executable and its application id in the package.
    pub identity: String,
    pub exe: String,
    pub app_entry: String,
}

// ---- Steam

pub fn steam_root() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VRMODS_STEAM") {
        return Some(PathBuf::from(p));
    }
    let out = Command::new("reg.exe").args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"]).output().ok()?;
    let t = String::from_utf8_lossy(&out.stdout);
    let p = t.lines().find_map(|l| l.split_once("REG_SZ").map(|(_, v)| v.trim().replace('/', "\\")))?;
    Some(PathBuf::from(p)).filter(|p| p.is_dir())
}

pub fn vdf_paths(text: &str) -> Vec<PathBuf> {
    let re = Regex::new(r#""path"\s+"([^"]+)""#).unwrap();
    re.captures_iter(text).map(|c| PathBuf::from(c[1].replace("\\\\", "\\"))).collect()
}

fn vdf_value(text: &str, key: &str) -> Option<String> {
    let re = Regex::new(&format!(r#"(?m)^\s*"{key}"\s+"([^"]*)""#)).unwrap();
    re.captures(text).map(|c| c[1].replace("\\\\", "\\"))
}

// Steam's own tools, never a game.
fn steam_tool(app: u64, name: &str) -> bool {
    [228980u64, 250820, 1070560, 1391110, 1628350, 1493710, 2180100].contains(&app)
        || ["Steamworks", "Proton", "Steam Linux Runtime", "SteamVR", "Steam Controller Configs"].iter().any(|t| name.starts_with(t))
}

pub fn steam_art(root: &Path, app: u64) -> Option<PathBuf> {
    let d = root.join("appcache").join("librarycache").join(app.to_string());
    let wanted = ["library_capsule.jpg", "library_600x900.jpg", "library_header.jpg", "header.jpg"];
    let mut found: Vec<PathBuf> = Vec::new();
    let mut stack = vec![(d, 0)];
    while let Some((dir, depth)) = stack.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && depth < 2 {
                stack.push((p, depth + 1));
            } else if wanted.iter().any(|w| e.file_name().to_string_lossy().eq_ignore_ascii_case(w)) {
                found.push(p);
            }
        }
    }
    found.sort_by_key(|p| wanted.iter().position(|w| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(w))));
    found.into_iter().next().or_else(|| {
        // The older flat layout: <app>_library_600x900.jpg.
        ["_library_600x900.jpg", "_header.jpg"]
            .iter()
            .map(|s| root.join("appcache").join("librarycache").join(format!("{app}{s}")))
            .find(|p| p.is_file())
    })
}

pub fn steam_games() -> Vec<Owned> {
    let Some(root) = steam_root() else { return Vec::new() };
    let vdf = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")).unwrap_or_default();
    let mut libs = vdf_paths(&vdf);
    if libs.is_empty() {
        libs.push(root.clone());
    }
    let mut out = Vec::new();
    for lib in libs {
        let apps = lib.join("steamapps");
        for e in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                continue;
            }
            let t = std::fs::read_to_string(e.path()).unwrap_or_default();
            let (Some(app), Some(name), Some(dir)) = (vdf_value(&t, "appid").and_then(|a| a.parse().ok()), vdf_value(&t, "name"), vdf_value(&t, "installdir")) else {
                continue;
            };
            let dir = apps.join("common").join(dir);
            if steam_tool(app, &name) || !dir.is_dir() {
                continue;
            }
            out.push(Owned {
                store: "steam",
                title: name,
                image: steam_art(&root, app),
                app_id: Some(app),
                dir,
                identity: String::new(),
                exe: String::new(),
                app_entry: String::new(),
            });
        }
    }
    out
}

// ---- Epic Games Store (21/12): the launcher's install manifests, in its data folder (the registry says where; else
// %ProgramData%\Epic\EpicGamesLauncher\Data). Games only, not their add-ons; exe: the game's program, full path.

fn reg_value(key: &str, name: &str) -> Option<String> {
    let out = Command::new("reg.exe").args(["query", key, "/v", name]).output().ok()?;
    let t = String::from_utf8_lossy(&out.stdout);
    t.lines().find_map(|l| l.split_once("REG_SZ").map(|(_, v)| v.trim().to_string())).filter(|v| !v.is_empty())
}

pub fn epic_data() -> PathBuf {
    reg_value(r"HKLM\SOFTWARE\WOW6432Node\Epic Games\EpicGamesLauncher", "AppDataPath")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| "C:\\ProgramData".into()).join(r"Epic\EpicGamesLauncher\Data"))
}

pub fn epic_games() -> Vec<Owned> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(epic_data().join("Manifests")).into_iter().flatten().flatten() {
        if !e.file_name().to_string_lossy().to_lowercase().ends_with(".item") {
            continue;
        }
        let Some(v) = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { continue };
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let game = v["AppCategories"].as_array().is_some_and(|c| c.iter().any(|x| x == "games"));
        let dir = PathBuf::from(s("InstallLocation"));
        if !game || !s("MainGameAppName").is_empty() && s("MainGameAppName") != s("AppName") || !dir.is_dir() || s("DisplayName").is_empty() {
            continue;
        }
        let exe = s("LaunchExecutable");
        out.push(Owned {
            store: "epic",
            title: s("DisplayName"),
            image: None,
            app_id: None,
            identity: s("AppName"),
            exe: if exe.is_empty() { String::new() } else { dir.join(exe.replace('/', "\\")).display().to_string() },
            app_entry: String::new(),
            dir,
        });
    }
    out
}

// ---- GOG (21/12): what its installers write in the registry (GOG Galaxy's and the offline ones alike).

pub fn gog_games() -> Vec<Owned> {
    let Ok(o) = Command::new("reg.exe").args(["query", r"HKLM\SOFTWARE\WOW6432Node\GOG.com\Games", "/s"]).output() else { return Vec::new() };
    let t = String::from_utf8_lossy(&o.stdout).into_owned();
    let mut out = Vec::new();
    for block in t.split("HKEY_").skip(1) {
        let val = |n: &str| block.lines().find_map(|l| {
            let l = l.trim();
            l.strip_prefix(n).and_then(|r| r.trim_start().strip_prefix("REG_SZ")).map(|v| v.trim().to_string())
        });
        let (Some(title), Some(path)) = (val("gameName"), val("path")) else { continue };
        let dir = PathBuf::from(&path);
        if !dir.is_dir() || val("dependsOn").is_some_and(|d| !d.is_empty()) {
            continue;
        }
        out.push(Owned {
            store: "gog",
            title,
            image: None,
            app_id: None,
            identity: val("gameID").unwrap_or_default(),
            exe: val("exe").unwrap_or_default(),
            app_entry: String::new(),
            dir,
        });
    }
    out
}

// ---- Game Pass / Xbox app

// The folders a drive's .GamingRoot names ("RGBX", a count, then UTF-16 paths relative to the drive).
pub fn gaming_root(bytes: &[u8], drive: &Path) -> Vec<PathBuf> {
    if bytes.len() < 8 || &bytes[..4] != b"RGBX" {
        return Vec::new();
    }
    let words: Vec<u16> = bytes[8..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    words.split(|w| *w == 0).filter(|s| !s.is_empty()).map(|s| drive.join(String::from_utf16_lossy(s))).collect()
}

fn attr(element: &str, name: &str) -> Option<String> {
    let re = Regex::new(&format!(r#"\s{name}\s*=\s*"([^"]*)""#)).unwrap();
    re.captures(element).map(|c| c[1].to_string())
}

// Name, executable, application id and logo of a MicrosoftGame.config.
pub fn parse_game_config(xml: &str) -> Option<(String, String, String, String, Option<String>)> {
    let el = |tag: &str| Regex::new(&format!(r"<{tag}\s[^>]*>")).unwrap().find(xml).map(|m| m.as_str().to_string());
    let identity = attr(&el("Identity")?, "Name")?;
    let exe_el = el("Executable")?;
    let exe = attr(&exe_el, "Name")?;
    let app = attr(&exe_el, "Id").unwrap_or_else(|| "Game".into());
    let vis = el("ShellVisuals").unwrap_or_default();
    let title = attr(&vis, "DefaultDisplayName").filter(|t| !t.starts_with("ms-resource:")).unwrap_or_default();
    let logo = ["Square480x480Logo", "Square150x150Logo", "StoreLogo"].iter().find_map(|k| attr(&vis, k));
    Some((identity, title, exe, app, logo))
}

pub fn gamepass_games() -> Vec<Owned> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for l in b'A'..=b'Z' {
        let drive = PathBuf::from(format!("{}:\\", l as char));
        if !drive.exists() {
            continue;
        }
        roots.push(drive.join("XboxGames"));
        if let Ok(b) = std::fs::read(drive.join(".GamingRoot")) {
            roots.extend(gaming_root(&b, &drive));
        }
    }
    roots.sort();
    roots.dedup_by(|a, b| a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()));
    let mut out = Vec::new();
    for r in roots.iter().filter(|r| r.is_dir()) {
        for e in std::fs::read_dir(r).into_iter().flatten().flatten() {
            let content = e.path().join("Content");
            let Ok(xml) = std::fs::read_to_string(content.join("MicrosoftGame.config")) else { continue };
            let Some((identity, title, exe, app, logo)) = parse_game_config(&xml) else { continue };
            let title = if title.is_empty() { e.file_name().to_string_lossy().replace("- ", ": ") } else { title };
            out.push(Owned {
                store: "gamepass",
                title,
                image: logo.map(|l| content.join(l.replace('/', "\\"))).filter(|p| p.is_file()),
                app_id: None,
                dir: content,
                identity,
                exe: exe.rsplit(['\\', '/']).next().unwrap_or(&exe).to_string(),
                app_entry: app,
            });
        }
    }
    out
}

// The package family name of an installed package (for its shell:AppsFolder shortcut).
#[allow(dead_code)]
pub fn family_name(identity: &str) -> Option<String> {
    if !identity.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_') {
        return None;
    }
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &format!("(Get-AppxPackage -Name '{identity}' | Select-Object -First 1).PackageFamilyName")])
        .output()
        .ok()?;
    let f = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!f.is_empty()).then_some(f)
}

// A shortcut that starts a Game Pass game as the Start menu does (explorer.exe shell:AppsFolder\<family>!<app>).
#[allow(dead_code)]
pub fn make_shortcut(lnk: &Path, family: &str, app: &str) -> Result<(), String> {
    if let Some(d) = lnk.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let q = |s: &str| s.replace('\'', "''");
    let script = format!(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath = \"$env:WINDIR\\explorer.exe\"; $s.Arguments = 'shell:AppsFolder\\{}!{}'; $s.Save()",
        q(&lnk.display().to_string()),
        q(family),
        q(app)
    );
    let st = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &script]).status().map_err(|e| e.to_string())?;
    if st.success() && lnk.is_file() {
        Ok(())
    } else {
        Err("could not create the game's shortcut".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_files() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"G:\\\\Games\\\\Steam\"\n\t}\n}";
        assert_eq!(vdf_paths(vdf), vec![PathBuf::from(r"G:\Games\Steam")]);
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"361420\"\n\t\"name\"\t\t\"ASTRONEER\"\n\t\"installdir\"\t\t\"ASTRONEER\"\n}";
        assert_eq!(vdf_value(acf, "appid").as_deref(), Some("361420"));
        assert_eq!(vdf_value(acf, "installdir").as_deref(), Some("ASTRONEER"));
        assert!(steam_tool(250820, "SteamVR") && !steam_tool(361420, "ASTRONEER"));
    }

    #[test]
    fn game_pass_files() {
        let mut b = b"RGBX\x02\x00\x00\x00".to_vec();
        for s in ["XboxGames", "Games\\Gamepass"] {
            for u in s.encode_utf16().chain(Some(0)) {
                b.extend(u.to_le_bytes());
            }
        }
        assert_eq!(gaming_root(&b, Path::new("G:\\")), vec![PathBuf::from(r"G:\XboxGames"), PathBuf::from(r"G:\Games\Gamepass")]);
        let xml = r#"<Game><Identity
    Name="GhostShip.DRGS" Publisher="CN=x" /><ExecutableList><Executable Name="bin\DRGS.exe" TargetDeviceFamily="PC" Id="Game" /></ExecutableList>
    <ShellVisuals DefaultDisplayName="Deep Rock Galactic: Survivor" StoreLogo="StoreLogo.png" Square480x480Logo="default480x480.png" /></Game>"#;
        let (id, t, exe, app, logo) = parse_game_config(xml).unwrap();
        assert_eq!((id.as_str(), t.as_str(), exe.as_str(), app.as_str()), ("GhostShip.DRGS", "Deep Rock Galactic: Survivor", r"bin\DRGS.exe", "Game"));
        assert_eq!(logo.as_deref(), Some("default480x480.png"));
    }

    #[test]
    fn mod_launcher_found() {
        let d = std::env::temp_dir().join(format!("vrmods-launcher-{}", std::process::id()));
        std::fs::create_dir_all(d.join("bin")).unwrap();
        for f in ["GhostOfTsushima.exe", "GoTVRLauncher.exe", "bin\\SteamVRLauncher.exe", "bin\\Launcher.exe"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        assert_eq!(mod_launchers(&d), vec![d.join("GoTVRLauncher.exe")]);
        assert!(mod_launchers(Path::new("")).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
