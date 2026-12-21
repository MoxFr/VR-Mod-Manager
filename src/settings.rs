// SPDX-License-Identifier: GPL-3.0-or-later
// The manager's settings (<home>\config.json): the programs and folders the player points it to.
use crate::net;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn config_path() -> PathBuf {
    net::home().join("config.json")
}

pub fn config() -> Value {
    #[allow(unused_mut)]
    let mut c: Value = std::fs::read(config_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({}));
    c
}

// A program the settings name (the browser of Free Game Claimer): kept in config.json under key.
pub fn set_program(key: &str, path: &str) -> Result<(), String> {
    let p = Path::new(path.trim());
    if !p.is_absolute() || !p.is_file() || !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return Err("not a program on this PC".into());
    }
    let mut c = config();
    c[key] = json!(p.display().to_string());
    std::fs::create_dir_all(net::home()).map_err(|e| e.to_string())?;
    std::fs::write(config_path(), serde_json::to_string_pretty(&c).unwrap()).map_err(|e| e.to_string())
}

// The two UEVR builds the profiles ask for (8/12): praydog's nightlies and joeyhodge's fork, each in its own folder
// (the one holding UEVRBackend.dll), set by the player. Nothing of UEVR ships with the manager.
pub const UEVR_KINDS: [(&str, &str, &str); 2] = [
    ("nightly", "uevrNightlyDir", "https://github.com/praydog/UEVR-nightly/releases"),
    ("joeyhodge", "uevrJoeyhodgeDir", "https://github.com/joeyhodge/UEVR/releases"),
];

// A UEVR folder: its backend and its OpenXR loader.
pub fn uevr_dir_ok(dir: &Path) -> bool {
    dir.join("UEVRBackend.dll").is_file() && dir.join("openxr_loader.dll").is_file()
}

// Each build's folder and whether it holds UEVR.
pub fn uevr_dirs() -> Value {
    let c = config();
    let mut v = json!({});
    for (kind, key, releases) in UEVR_KINDS {
        let d = c[key].as_str().unwrap_or("").to_string();
        v[kind] = json!({ "dir": d, "ok": !d.is_empty() && uevr_dir_ok(Path::new(&d)), "releases": releases });
    }
    v
}

pub fn set_uevr_dir(kind: &str, dir: &str) -> Result<(), String> {
    let (_, key, _) = UEVR_KINDS.iter().find(|(k, _, _)| *k == kind).ok_or("unknown UEVR build")?;
    let d = dir.trim().trim_matches('"');
    let p = Path::new(d);
    let p = if p.is_file() { p.parent().unwrap_or(p) } else { p };
    if !d.is_empty() && !(p.is_absolute() && uevr_dir_ok(p)) {
        return Err("UEVRBackend.dll ou openxr_loader.dll introuvable dans ce dossier".into());
    }
    let mut c = config();
    c[*key] = json!(if d.is_empty() { String::new() } else { p.display().to_string() });
    std::fs::create_dir_all(net::home()).map_err(|e| e.to_string())?;
    std::fs::write(config_path(), serde_json::to_string_pretty(&c).unwrap()).map_err(|e| e.to_string())
}

// The page's language (21/12): "fr" or "en". The setting ("language": auto, fr or en); auto: French when Windows' display
// language is French, English for every other.
pub fn language_setting() -> String {
    match config()["language"].as_str() {
        Some(l @ ("fr" | "en")) => l.to_string(),
        _ => "auto".to_string(),
    }
}

pub fn language() -> &'static str {
    match language_setting().as_str() {
        "fr" => "fr",
        "en" => "en",
        _ => {
            #[link(name = "kernel32")]
            extern "system" {
                fn GetUserDefaultUILanguage() -> u16;
            }
            // The primary language of the LANGID: 0x0C is French.
            if unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x0c { "fr" } else { "en" }
        }
    }
}

pub fn set_language(l: &str) -> Result<(), String> {
    if !["auto", "fr", "en"].contains(&l) {
        return Err("unknown language".into());
    }
    let mut c = config();
    c["language"] = json!(l);
    std::fs::create_dir_all(net::home()).map_err(|e| e.to_string())?;
    std::fs::write(config_path(), serde_json::to_string_pretty(&c).unwrap()).map_err(|e| e.to_string())
}
