// SPDX-License-Identifier: GPL-3.0-or-later
// Games with an anti-cheat, to warn the player: a VR mod changes the game as a cheat would, and may be blocked or get the
// account banned online. Known from two places:
//   AreWeAntiCheatYet (MIT): its public list of games and their anti-cheats, with their Steam app ids;
//   the anti-cheat's own files in the game's folder, for an installed game the list does not have.
use crate::net;
use crate::sources::norm;
use serde_json::Value;
use std::path::Path;

pub const LIST: &str = "https://raw.githubusercontent.com/AreWeAntiCheatYet/AreWeAntiCheatYet/HEAD/games.json";

#[derive(Debug, Clone)]
pub struct Entry {
    pub app_id: Option<u64>,
    pub name: String,
    pub systems: Vec<String>,
}

pub fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("AreWeAntiCheatYet: {e}"))?;
    Ok(v.as_array()
        .ok_or("AreWeAntiCheatYet: not a list")?
        .iter()
        .map(|g| Entry {
            app_id: g["storeIds"]["steam"].as_str().and_then(|s| s.parse().ok()),
            name: norm(g["name"].as_str().unwrap_or("")),
            systems: g["anticheats"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).filter(|a| a != "PlayStation Overlay").collect(), // the list's one entry that is no anti-cheat
        })
        .filter(|e| !e.systems.is_empty())
        .collect())
}

pub fn load(force: bool) -> Result<Vec<Entry>, String> {
    parse(&net::cached_text("anticheat-games.json", LIST, 24, force)?)
}

// The anti-cheats whose files are in the game's folder: its top, each folder in it, and their Binaries/Win64 (Unreal).
fn in_folder(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut look = |d: &Path| {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            let system = if n.starts_with("easyanticheat") || n == "start_protected_game.exe" {
                "Easy Anti-Cheat"
            } else if n == "battleye" || n.starts_with("beclient") || n.starts_with("beservice") {
                "BattlEye"
            } else if n.starts_with("eaanticheat") {
                "EA anticheat"
            } else if n == "gameguard" || n == "gameguard.des" {
                "nProtect GameGuard"
            } else if n == "xigncode" {
                "XIGNCODE3"
            } else if n.starts_with("anticheatexpert") {
                "Anti-Cheat Expert"
            } else {
                continue;
            };
            if !out.iter().any(|s| s == system) {
                out.push(system.to_string());
            }
        }
    };
    look(dir);
    look(&dir.join("Binaries").join("Win64"));
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            look(&e.path());
            look(&e.path().join("Binaries").join("Win64"));
        }
    }
    out
}

// A game's anti-cheats, by name; empty: none known. The title counts only when one of the two has no Steam app id.
pub fn find(list: &[Entry], app_id: Option<u64>, title: &str, dir: Option<&Path>) -> Vec<String> {
    let n = norm(title);
    let known = list
        .iter()
        .find(|e| app_id.is_some() && e.app_id == app_id)
        .or_else(|| list.iter().find(|e| !n.is_empty() && e.name == n && (app_id.is_none() || e.app_id.is_none())));
    let mut out = known.map(|e| e.systems.clone()).unwrap_or_default();
    for s in dir.filter(|d| !d.as_os_str().is_empty()).map(in_folder).unwrap_or_default() {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_and_folder() {
        let l = parse(r#"[{"name":"Halo Infinite","anticheats":["Easy Anti-Cheat"],"storeIds":{"steam":"1240440"}},
            {"name":"Some Game","anticheats":["BattlEye"],"storeIds":{}},{"name":"None","anticheats":[],"storeIds":{}}]"#).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(find(&l, Some(1240440), "x", None), ["Easy Anti-Cheat"]);
        assert_eq!(find(&l, None, "Halo: Infinite", None), ["Easy Anti-Cheat"]);
        assert!(find(&l, Some(5), "Halo Infinite", None).is_empty());
        assert_eq!(find(&l, Some(5), "Some Game", None), ["BattlEye"]);
        let d = std::env::temp_dir().join(format!("vrmods-ac-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Game/Binaries/Win64/BattlEye")).unwrap();
        std::fs::create_dir_all(d.join("EasyAntiCheat")).unwrap();
        assert_eq!(find(&l, None, "Unknown", Some(&d)), ["Easy Anti-Cheat", "BattlEye"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
