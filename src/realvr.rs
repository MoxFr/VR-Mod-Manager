// SPDX-License-Identifier: GPL-3.0-or-later
// R.E.A.L. VR (Luke Ross): RealVR64.dll beside the game's executable or in its RealRepo\ folder (newer versions),
// and RealVR.ini beside the executable, else beside the DLL. Its runtime choice is [RVR] PreferredAPI2; 2 is OpenXR,
// which the mod's own logs show opening the headset's OpenXR runtime. Without PreferredAPI2 (an older version, or a
// file the mod has not filled yet) the tool reports and changes nothing.
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct RealVr {
    pub dir: PathBuf,
    pub dll: bool,
    pub ini: Option<PathBuf>,
    pub api2: Option<String>,
    pub old_api: Option<String>,
}

impl RealVr {
    pub fn installed(&self) -> bool {
        self.dll || self.ini.is_some()
    }
    pub fn openxr(&self) -> bool {
        self.api2.as_deref() == Some("2")
    }
    pub fn api_name(&self) -> String {
        match (self.api2.as_deref(), self.old_api.as_deref()) {
            (Some("2"), _) => "OpenXR".into(),
            (Some(v), _) => format!("PreferredAPI2={v} (not OpenXR)"),
            (None, Some(v)) => format!("PreferredAPI={v} (older version)"),
            (None, None) => "no PreferredAPI2 (older version, or the mod not started yet)".into(),
        }
    }
}

fn find_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name)))
}

// The value of key in [section] of an ini text.
pub fn ini_get(text: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') && t.ends_with(']') {
            inside = t[1..t.len() - 1].trim().eq_ignore_ascii_case(section);
        } else if inside {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

// The ini text with key set in [section] (added after its header, or with a new section), line endings kept.
pub fn ini_set(text: &str, section: &str, key: &str, value: &str) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out: Vec<String> = Vec::new();
    let (mut inside, mut done, mut header_at) = (false, false, None);
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') && t.ends_with(']') {
            inside = t[1..t.len() - 1].trim().eq_ignore_ascii_case(section);
            out.push(l.to_string());
            if inside && header_at.is_none() {
                header_at = Some(out.len());
            }
            continue;
        }
        if inside && !done {
            if let Some((k, _)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    out.push(format!("{key}={value}"));
                    done = true;
                    continue;
                }
            }
        }
        out.push(l.to_string());
    }
    if !done {
        match header_at {
            Some(i) => out.insert(i, format!("{key}={value}")),
            None => {
                out.push(format!("[{section}]"));
                out.push(format!("{key}={value}"));
            }
        }
    }
    let mut s = out.join(nl);
    s.push_str(nl);
    s
}

// path: the game's folder or its executable.
pub fn status(path: &Path) -> RealVr {
    let dir = if path.is_file() { path.parent().unwrap_or(path).to_path_buf() } else { path.to_path_buf() };
    let dll = find_ci(&dir, "RealVR64.dll").or_else(|| find_ci(&dir.join("RealRepo"), "RealVR64.dll"));
    let ini = find_ci(&dir, "RealVR.ini").or_else(|| dll.as_ref().and_then(|d| d.parent()).and_then(|d| find_ci(d, "RealVR.ini")));
    let text = ini.as_ref().and_then(|p| std::fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    RealVr {
        dll: dll.is_some(),
        api2: ini_get(&text, "RVR", "PreferredAPI2"),
        old_api: ini_get(&text, "RVR", "PreferredAPI"),
        ini,
        dir,
    }
}

pub enum Change {
    Already,
    Set { backup: PathBuf },
    NoKey,
}

// PreferredAPI2=2. The first time, the ini is copied to RealVR.ini.avant-vrmods.
pub fn set_openxr(r: &RealVr) -> Result<Change, String> {
    let ini = r.ini.as_ref().ok_or("no RealVR.ini beside the game (start the game once with the mod)")?;
    if r.openxr() {
        return Ok(Change::Already);
    }
    if r.api2.is_none() {
        return Ok(Change::NoKey);
    }
    let text = String::from_utf8_lossy(&std::fs::read(ini).map_err(|e| e.to_string())?).into_owned();
    let backup = ini.with_file_name("RealVR.ini.avant-vrmods");
    if !backup.exists() {
        std::fs::copy(ini, &backup).map_err(|e| e.to_string())?;
    }
    std::fs::write(ini, ini_set(&text, "RVR", "PreferredAPI2", "2")).map_err(|e| e.to_string())?;
    Ok(Change::Set { backup })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_edits() {
        let t = "[RVR]\r\nTargetPPD=27\r\nPreferredAPI2=0\r\n[G]\r\nX=1\r\n";
        assert_eq!(ini_get(t, "rvr", "preferredapi2").as_deref(), Some("0"));
        let s = ini_set(t, "RVR", "PreferredAPI2", "2");
        assert_eq!(s, "[RVR]\r\nTargetPPD=27\r\nPreferredAPI2=2\r\n[G]\r\nX=1\r\n");
        assert_eq!(ini_set("[RVR]\nA=1\n[G]\n", "RVR", "PreferredAPI2", "2"), "[RVR]\nPreferredAPI2=2\nA=1\n[G]\n");
        assert_eq!(ini_set("[G]\nX=1\n", "RVR", "PreferredAPI2", "2"), "[G]\nX=1\n[RVR]\nPreferredAPI2=2\n");
        assert_eq!(ini_get("[G]\nPreferredAPI2=2\n", "RVR", "PreferredAPI2"), None);
    }

    #[test]
    fn status_and_change() {
        let d = std::env::temp_dir().join(format!("vrmods-rvr-{}", crate::net::now_unix()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("RealVR64.dll"), "").unwrap();
        std::fs::write(d.join("realvr.ini"), "[RVR]\nPreferredAPI2=1\n").unwrap();
        let r = status(&d);
        assert!(r.installed() && !r.openxr());
        assert!(matches!(set_openxr(&r).unwrap(), Change::Set { .. }));
        assert!(status(&d).openxr());
        assert!(d.join("RealVR.ini.avant-vrmods").is_file());
        std::fs::write(d.join("realvr.ini"), "[RVR]\nPreferredAPI=1\n").unwrap();
        assert!(matches!(set_openxr(&status(&d)).unwrap(), Change::NoKey));
        // Newer layout: the DLL and its settings in RealRepo\.
        let e = d.join("new");
        std::fs::create_dir_all(e.join("RealRepo")).unwrap();
        std::fs::write(e.join("RealRepo").join("RealVR64.dll"), "").unwrap();
        std::fs::write(e.join("RealRepo").join("RealVR.ini"), "[RVR]\nPreferredAPI2=0\n").unwrap();
        let r = status(&e);
        assert!(r.dll && r.ini.as_ref().unwrap().ends_with("RealRepo/RealVR.ini") || r.ini.as_ref().unwrap().ends_with(r"RealRepo\RealVR.ini"));
        assert_eq!(r.api2.as_deref(), Some("0"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
