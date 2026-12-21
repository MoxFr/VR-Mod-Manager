// SPDX-License-Identifier: GPL-3.0-or-later
// Downloads through Windows' own curl.exe and archives through its tar.exe (bsdtar, which refuses absolute paths and
// "..") so that the assistant carries no network or archive code of its own. Everything fetched is kept in the cache
// folder, so a source is asked at most once a day.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

pub const AGENT: &str = "VRModsAssistant/0.1 (GPL-3.0; +local tool)";

// %LOCALAPPDATA%\VRModsAssistant, or VRMODS_HOME (tests, portable use).
pub fn home() -> PathBuf {
    if let Some(h) = std::env::var_os("VRMODS_HOME") {
        return PathBuf::from(h);
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("VRModsAssistant")
}

pub fn cache_dir() -> PathBuf {
    let d = home().join("cache");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn fetch(url: &str, out: &Path) -> Result<(), String> {
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let tmp = out.with_extension("part");
    let st = Command::new("curl.exe")
        .args(["-fsSL", "--max-time", "180", "-A", AGENT, "-o"])
        .arg(&tmp)
        .arg(url)
        .status()
        .map_err(|e| format!("curl.exe: {e}"))?;
    if !st.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("download failed ({url}, curl {})", st.code().unwrap_or(-1)));
    }
    std::fs::rename(&tmp, out).map_err(|e| e.to_string())
}

fn fresh(p: &Path, max_age: Duration) -> bool {
    p.metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < max_age)
}

// The cached copy of url under name, fetched again when older than max_age_h hours or when forced. An old copy is
// kept and used when the network fails.
pub fn cached(name: &str, url: &str, max_age_h: u64, force: bool) -> Result<PathBuf, String> {
    let p = cache_dir().join(name);
    if !force && fresh(&p, Duration::from_secs(max_age_h * 3600)) {
        return Ok(p);
    }
    match fetch(url, &p) {
        Ok(()) => Ok(p),
        Err(e) if p.is_file() => {
            eprintln!("warning: {e}; using the cached copy");
            Ok(p)
        }
        Err(e) => Err(e),
    }
}

pub fn cached_text(name: &str, url: &str, max_age_h: u64, force: bool) -> Result<String, String> {
    let p = cached(name, url, max_age_h, force)?;
    let b = std::fs::read(&p).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}

pub fn unzip(zip: &Path, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let st = Command::new("tar.exe")
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(dir)
        .status()
        .map_err(|e| format!("tar.exe: {e}"))?;
    if st.success() {
        Ok(())
    } else {
        Err(format!("could not extract {}", zip.display()))
    }
}

// A file name safe for the cache (archive names come from the sources).
pub fn safe_name(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect()
}

// Percent-encoding of a query value.
pub fn encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

pub fn now_unix() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
