// SPDX-License-Identifier: GPL-3.0-or-later
// UEVR: the build a profile asks for (read in its description), the matching release, and the import of a MyUEVR
// profile into UEVR's own folder (%APPDATA%\UnrealVRMod\<game exe name>), the folder already there kept aside.
use crate::net;
use crate::platform::{Os, Platform};
use crate::sources::{Release, MYUEVR_FILE};
use regex::Regex;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub enum Req {
    Nightly { build: u32, min: bool },
    NightlyLatest,
    Release(String),
    Fork,
    Unknown,
}

impl Req {
    pub fn kind(&self) -> &'static str {
        match self {
            Req::Nightly { .. } => "nightly",
            Req::NightlyLatest => "nightly-latest",
            Req::Release(_) => "release",
            Req::Fork => "fork",
            Req::Unknown => "unknown",
        }
    }
}

// What a profile's description says of the UEVR build. "UEVR 5.5.3" names the Unreal Engine version, not UEVR's:
// only 1.0x is a UEVR release.
pub fn requirement(desc: &str) -> Req {
    if Regex::new(r"(?i)joeyhodge").unwrap().is_match(desc) {
        return Req::Fork;
    }
    let n = Regex::new(r"(?i)nightly[\s#:_(\-]*(?:build\s*|version\s*|v)?0*(\d{3,5})\b(\s*\+|\s*(?:or|and)\s*(?:later|newer|above|up))?")
        .unwrap();
    if let Some(c) = n.captures(desc) {
        if let Ok(build) = c[1].parse() {
            return Req::Nightly { build, min: c.get(2).is_some() };
        }
    }
    let r = Regex::new(r"(?i)(?:uevr|release|version)\s*v?(1\.0\d)\b").unwrap();
    if let Some(c) = r.captures(desc) {
        return Req::Release(c[1].to_string());
    }
    if desc.to_lowercase().contains("nightly") {
        return Req::NightlyLatest;
    }
    Req::Unknown
}

#[derive(Debug, Clone)]
pub struct Pick {
    pub repo: String,
    pub tag: String,
    pub url: String,
    pub download: Option<String>,
    pub note: String,
}

fn zip_of(r: &Release) -> Option<String> {
    r.assets
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("uevr.zip"))
        .or_else(|| r.assets.iter().find(|(n, _)| n.to_lowercase().ends_with(".zip")))
        .map(|(_, u)| u.clone())
}

fn pick_of(r: &Release, note: &str) -> Pick {
    Pick { repo: r.repo.clone(), tag: r.tag.clone(), url: r.url.clone(), download: zip_of(r), note: note.to_string() }
}

// The release to use for what a profile asks; releases are newest first within each repository.
pub fn pick(req: &Req, rels: &[Release]) -> Option<Pick> {
    let in_repo = |repo: &'static str| rels.iter().filter(move |r| r.repo == repo);
    let latest_nightly = || in_repo("praydog/UEVR-nightly").next();
    match req {
        Req::Nightly { build, min: false } => match in_repo("praydog/UEVR-nightly").find(|r| r.nightly() == Some(*build)) {
            Some(r) => Some(pick_of(r, &format!("nightly {build}, as the profile asks"))),
            None => Some(Pick {
                repo: "praydog/UEVR-nightly".into(),
                tag: String::new(),
                url: "https://github.com/praydog/UEVR-nightly/releases".into(),
                download: None,
                note: format!("the profile asks for nightly {build}, not among the latest 100 nightlies: look it up on the releases page"),
            }),
        },
        Req::Nightly { build, min: true } => latest_nightly().map(|r| pick_of(r, &format!("latest nightly (the profile asks for {build} or later)"))),
        Req::NightlyLatest => latest_nightly().map(|r| pick_of(r, "latest nightly, as the profile asks")),
        Req::Release(v) => in_repo("praydog/UEVR")
            .find(|r| r.tag.contains(v.as_str()) || r.name.contains(v.as_str()))
            .map(|r| pick_of(r, &format!("release {v}, as the profile asks"))),
        Req::Fork => in_repo("joeyhodge/UEVR").next().map(|r| pick_of(r, "joeyhodge's fork, which the profile names (no licence declared: link only)")),
        Req::Unknown => latest_nightly().map(|r| pick_of(r, "the profile names no build: latest nightly")),
    }
}

// ---- profile import

// UEVR's profiles folder for a game (its folder or executable): %APPDATA%\UnrealVRMod on Windows, the game's own
// Proton prefix on Linux (see platform/).
pub fn uevr_root(game: &Path) -> PathBuf {
    Os::uevr_root(game)
}

// The Unreal game's real executable (Binaries\Win64\<Name>-Win64-Shipping.exe), under the game's folder.
pub fn find_shipping_exe(dir: &Path) -> Option<PathBuf> {
    fn walk(d: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 5 {
                    walk(&p, depth + 1, out);
                }
            } else {
                let n = e.file_name().to_string_lossy().to_lowercase();
                if n.ends_with("-shipping.exe") && (n.contains("-win64-") || n.contains("-wingdk-")) {
                    out.push(p);
                }
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, 0, &mut found);
    found.sort_by_key(|p| p.components().count());
    found.into_iter().next()
}

pub fn exe_stem(exe: &Path) -> String {
    exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

const PROFILE_PARTS: [&str; 5] = ["config.txt", "data", "scripts", "plugins", "uobjecthook"];

// The profile's own folder inside the archive: the shallowest folder holding config.txt or data/scripts/plugins/
// uobjecthook (archives often wrap it in a folder named after the game).
pub fn profile_root(dir: &Path) -> Option<PathBuf> {
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..4 {
        for d in &level {
            let has = std::fs::read_dir(d)
                .map(|rd| rd.flatten().any(|e| PROFILE_PARTS.iter().any(|p| e.file_name().to_string_lossy().eq_ignore_ascii_case(p))))
                .unwrap_or(false);
            if has {
                return Some(d.clone());
            }
        }
        level = level
            .iter()
            .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect::<Vec<_>>())
            .collect();
    }
    None
}

fn files_under(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            files_under(&p, out)
        } else {
            out.push(p)
        }
    }
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let (s, t) = (e.path(), to.join(e.file_name()));
        if s.is_dir() {
            copy_dir(&s, &t)?
        } else {
            std::fs::copy(&s, &t).map_err(|e| format!("{}: {e}", t.display()))?;
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct Import {
    pub archive: String,
    pub target: PathBuf,
    pub backup: Option<PathBuf>,
    pub files: usize,
    pub paks: Vec<String>,
    pub dry: bool,
}

// Where the profile already in UEVR's folder is kept: bak-<name>, then bak-<name>-2, -3… so an earlier copy is never
// overwritten. UEVR finds a profile by its game's executable name, so the kept folder is not loaded.
pub fn backup_name(dest_root: &Path, stem: &str) -> PathBuf {
    let first = dest_root.join(format!("bak-{stem}"));
    if !first.exists() {
        return first;
    }
    (2u32..).map(|n| dest_root.join(format!("bak-{stem}-{n}"))).find(|p| !p.exists()).unwrap()
}

// Downloads a MyUEVR profile archive (at the player's request, kept in the cache only) and puts it in
// <dest_root>\<exe stem>. Unreal .pak files in it are only listed: where they go depends on the profile's own notes.
pub fn import(archive: &str, stem: &str, dest_root: &Path, dry: bool) -> Result<Import, String> {
    if stem.is_empty() {
        return Err("no game executable name".into());
    }
    let url = format!("{MYUEVR_FILE}{}", net::encode(archive));
    let zip = net::cached(&format!("profiles/{}", net::safe_name(archive)), &url, 24 * 7, false)?;
    let work = net::cache_dir().join("extract").join(format!("{}-{}", net::safe_name(stem), net::now_unix()));
    let result = (|| {
        net::unzip(&zip, &work)?;
        let root = profile_root(&work).ok_or("the archive holds no UEVR profile (no config.txt, data, scripts or plugins)")?;
        let mut files = Vec::new();
        files_under(&root, &mut files);
        let paks = files
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pak")))
            .filter_map(|p| p.strip_prefix(&root).ok().map(|r| r.display().to_string()))
            .collect();
        let target = dest_root.join(stem);
        let backup = target.exists().then(|| backup_name(dest_root, stem));
        if !dry {
            if let Some(b) = &backup {
                std::fs::rename(&target, b).map_err(|e| format!("could not keep the current profile aside: {e}"))?;
            }
            copy_dir(&root, &target)?;
        }
        Ok(Import { archive: archive.to_string(), target, backup, files: files.len(), paks, dry })
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requirements_from_descriptions() {
        assert_eq!(requirement("Use Nightly 01127 or 01128 and the D"), Req::Nightly { build: 1127, min: false });
        assert_eq!(requirement("nightly 1040+: https://github"), Req::Nightly { build: 1040, min: true });
        assert_eq!(requirement("nightly build 1100 or later"), Req::Nightly { build: 1100, min: true });
        assert_eq!(requirement("Nightly Recommended!"), Req::NightlyLatest);
        assert_eq!(requirement("nightly, RTX5080, 1440p"), Req::NightlyLatest);
        assert_eq!(requirement("Works with UEVR 1.05"), Req::Release("1.05".into()));
        assert_eq!(requirement("UEVR 5.5.3 game"), Req::Unknown);
        assert_eq!(requirement("needs joeyhodge build"), Req::Fork);
    }

    fn rel(repo: &str, tag: &str) -> Release {
        Release {
            repo: repo.into(),
            tag: tag.into(),
            name: tag.into(),
            date: String::new(),
            url: format!("u/{tag}"),
            assets: vec![("UEVR.zip".into(), format!("z/{tag}"))],
        }
    }

    #[test]
    fn builds_picked() {
        let r = vec![
            rel("praydog/UEVR", "1.05"),
            rel("praydog/UEVR-nightly", "nightly-01143-aa"),
            rel("praydog/UEVR-nightly", "nightly-01127-bb"),
            rel("joeyhodge/UEVR", "subnautica2"),
        ];
        assert_eq!(pick(&Req::Nightly { build: 1127, min: false }, &r).unwrap().tag, "nightly-01127-bb");
        assert_eq!(pick(&Req::Nightly { build: 1127, min: true }, &r).unwrap().tag, "nightly-01143-aa");
        assert!(pick(&Req::Nightly { build: 900, min: false }, &r).unwrap().tag.is_empty());
        assert_eq!(pick(&Req::Release("1.05".into()), &r).unwrap().download.as_deref(), Some("z/1.05"));
        assert_eq!(pick(&Req::Fork, &r).unwrap().repo, "joeyhodge/UEVR");
        assert_eq!(pick(&Req::Unknown, &r).unwrap().tag, "nightly-01143-aa");
    }

    #[test]
    fn profile_folder_found() {
        let d = std::env::temp_dir().join(format!("vrmods-test-{}", net::now_unix()));
        let inner = d.join("Game-Win64-Shipping");
        std::fs::create_dir_all(inner.join("scripts")).unwrap();
        std::fs::write(inner.join("config.txt"), "x").unwrap();
        assert_eq!(profile_root(&d), Some(inner.clone()));
        let bin = d.join("Game").join("Binaries").join("Win64");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("Game-Win64-Shipping.exe"), "").unwrap();
        assert_eq!(exe_stem(&find_shipping_exe(&d).unwrap()), "Game-Win64-Shipping");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn old_profile_kept_as_bak() {
        let d = std::env::temp_dir().join(format!("vrmods-bak-{}", net::now_unix()));
        std::fs::create_dir_all(d.join("Game-Win64-Shipping")).unwrap();
        assert_eq!(backup_name(&d, "Game-Win64-Shipping"), d.join("bak-Game-Win64-Shipping"));
        std::fs::create_dir_all(d.join("bak-Game-Win64-Shipping")).unwrap();
        assert_eq!(backup_name(&d, "Game-Win64-Shipping"), d.join("bak-Game-Win64-Shipping-2"));
        std::fs::create_dir_all(d.join("bak-Game-Win64-Shipping-2")).unwrap();
        assert_eq!(backup_name(&d, "Game-Win64-Shipping"), d.join("bak-Game-Win64-Shipping-3"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
