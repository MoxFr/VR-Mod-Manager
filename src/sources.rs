// SPDX-License-Identifier: GPL-3.0-or-later
// The sources, each read through its public, documented or server-rendered output only:
//   MyUEVR (myuevr.pages.dev): its public API, games with their UEVR profiles. Profiles stay their authors': they are
//     downloaded from MyUEVR at the player's request, never redistributed.
//   PCVR Central: its /mods page carries the whole catalogue (games, Steam app ids, mods); a mod's page gives the
//     creator's page. PCVR Central never rehosts files, nor does this tool.
//   PCVR-Mods-Installer-Hub (MIT): one README per mod (what is needed, how to start, links).
//   UEVR builds: releases of praydog/UEVR, praydog/UEVR-nightly and the fork joeyhodge/UEVR (links only).
// Not used: UEVRDeluxe's backend (its terms forbid other apps), uevr-profiles.com (private database), Reddit's API
// (sign-in required): Reddit is offered as search links.
use crate::net;
use regex::Regex;
use serde_json::Value;

pub const MYUEVR_GAMES: &str = "https://myuevr-api.utopland.net/api/games";
pub const MYUEVR_FILE: &str = "https://myuevr-api.utopland.net/api/profile-file?archive=";
pub const PCVR_MODS: &str = "https://pcvrcentral.com/mods";
pub const HUB_REPO: &str = "Mr-Nlce/PCVR-Mods-Installer-Hub";
pub const UEVR_REPOS: [&str; 3] = ["praydog/UEVR", "praydog/UEVR-nightly", "joeyhodge/UEVR"];

// Lower-case letters and digits only, a leading "the" and a trailing "vr" dropped: "The Alan Wake VR" -> "alanwake".
pub fn norm(s: &str) -> String {
    let mut n: String = s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    if n.starts_with("the") && n.len() > 6 {
        n = n[3..].to_string();
    }
    if n.ends_with("vr") && n.len() > 4 {
        n.truncate(n.len() - 2);
    }
    n
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

// ---- MyUEVR

#[derive(Debug, Clone)]
pub struct Profile {
    pub id: String,
    pub author: String,
    pub date: String,
    pub description: String,
    pub archives: Vec<String>,
    // Downloads elsewhere (a mod loader's page...), given by the author instead of, or beside, an archive.
    pub external: Vec<String>,
    pub likes: i64,
}

#[derive(Debug, Clone)]
pub struct UevrGame {
    pub app_id: Option<u64>,
    pub name: String,
    pub tags: Vec<String>,
    pub profiles: Vec<Profile>,
}

pub fn parse_myuevr(text: &str) -> Result<Vec<UevrGame>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("MyUEVR: {e}"))?;
    let list = v.as_array().ok_or("MyUEVR: not a list")?;
    Ok(list
        .iter()
        .map(|g| UevrGame {
            app_id: s(g, "appID").parse().ok(),
            name: s(g, "gameName").trim_matches('"').to_string(),
            tags: g["tags"].as_array().map(|t| t.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            profiles: g["profiles"]
                .as_array()
                .map(|ps| {
                    ps.iter()
                        .map(|p| {
                            let (mut archives, mut external): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
                            for l in p["links"].as_array().into_iter().flatten() {
                                let a = s(l, "archive");
                                let list = if a.contains("://") { &mut external } else { &mut archives };
                                if !a.is_empty() && !list.contains(&a) {
                                    list.push(a);
                                }
                            }
                            Profile {
                                id: s(p, "id"),
                                author: s(p, "author"),
                                date: s(p, "creationDate"),
                                description: s(p, "description"),
                                archives,
                                external,
                                likes: p["likes"].as_i64().unwrap_or(0),
                            }
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect())
}

pub fn myuevr(force: bool) -> Result<Vec<UevrGame>, String> {
    parse_myuevr(&net::cached_text("myuevr-games.json", MYUEVR_GAMES, 24, force)?)
}

// ---- PCVR Central

#[derive(Debug, Clone)]
pub struct PcvrMod {
    pub slug: String,
    pub name: String,
    pub author: String,
    pub framework: String,
    pub conversion: String,
    pub price: String,
    pub motion_controls: String,
    pub quality: String,
    pub status: String,
    pub difficulty: String,
}

#[derive(Debug, Clone)]
pub struct PcvrGame {
    pub slug: String,
    pub title: String,
    pub app_id: Option<u64>,
    pub engine: String,
    pub native_vr: String,
    pub mods: Vec<PcvrMod>,
}

// The page's React Server Components payload: the strings of its self.__next_f.push([1, "..."]) calls, joined.
pub fn rsc_payload(html: &str) -> String {
    let re = Regex::new(r#"(?s)self\.__next_f\.push\(\[1,("(?:[^"\\]|\\.)*")\]\)"#).unwrap();
    re.captures_iter(html).filter_map(|c| serde_json::from_str::<String>(&c[1]).ok()).collect()
}

pub fn parse_pcvr_catalog(html: &str) -> Result<Vec<PcvrGame>, String> {
    let t = rsc_payload(html);
    let at = t.find("\"games\":[").ok_or("PCVR Central: no catalogue in the page")? + "\"games\":".len();
    let v: Value = serde_json::Deserializer::from_str(&t[at..])
        .into_iter::<Value>()
        .next()
        .ok_or("PCVR Central: empty catalogue")?
        .map_err(|e| format!("PCVR Central: {e}"))?;
    Ok(v.as_array()
        .ok_or("PCVR Central: catalogue not a list")?
        .iter()
        .map(|g| PcvrGame {
            slug: s(g, "slug"),
            title: s(g, "title"),
            app_id: g["steamAppId"].as_u64(),
            engine: s(g, "engine"),
            native_vr: s(g, "nativeVr"),
            mods: g["mods"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|m| PcvrMod {
                    slug: s(m, "slug"),
                    name: s(m, "name"),
                    author: s(m, "author"),
                    framework: s(m, "framework"),
                    conversion: s(m, "conversionType"),
                    price: s(m, "price"),
                    motion_controls: s(m, "motionControls"),
                    quality: s(m, "qualityLabel"),
                    status: s(m, "status"),
                    difficulty: s(m, "difficulty"),
                })
                .collect(),
        })
        .collect())
}

pub fn pcvr_catalog(force: bool) -> Result<Vec<PcvrGame>, String> {
    parse_pcvr_catalog(&net::cached_text("pcvrcentral-mods.html", PCVR_MODS, 24, force)?)
}

// The creator's own page of a mod (where it is downloaded), from the mod's PCVR Central page.
pub fn parse_source_url(html: &str) -> Option<String> {
    let t = rsc_payload(html);
    let re = Regex::new(r#""sourceUrl":"([^"]+)""#).unwrap();
    re.captures(&t).map(|c| c[1].to_string())
}

pub fn pcvr_source_url(mod_slug: &str) -> Option<String> {
    let url = format!("https://pcvrcentral.com/mods/{}", net::encode(mod_slug));
    let html = net::cached_text(&format!("pcvr-mod-{}.html", net::safe_name(mod_slug)), &url, 24 * 7, false).ok()?;
    parse_source_url(&html)
}

// ---- PCVR-Mods-Installer-Hub (MIT)

#[derive(Debug, Clone)]
pub struct HubEntry {
    pub folder: String,
    pub title: String,
    pub needs: Vec<String>,
    pub links: Vec<(String, String)>,
    pub readme: String,
}

// The README of each mod folder: Core/<Folder>/README_<...>.md.
pub fn parse_hub_tree(text: &str) -> Vec<(String, String)> {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let re = Regex::new(r"^Core/([^/]+)/README_[^/]*\.md$").unwrap();
    v["tree"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["path"].as_str())
        .filter_map(|p| re.captures(p).map(|c| (c[1].to_string(), p.to_string())))
        .collect()
}

pub fn hub_index(force: bool) -> Vec<(String, String)> {
    let url = format!("https://api.github.com/repos/{HUB_REPO}/git/trees/HEAD?recursive=1");
    net::cached_text("hub-tree.json", &url, 24, force).map(|t| parse_hub_tree(&t)).unwrap_or_default()
}

pub fn parse_hub_readme(folder: &str, path: &str, md: &str) -> HubEntry {
    let title = md.lines().find_map(|l| l.strip_prefix("# ")).unwrap_or(folder).trim().to_string();
    let section = |name: &str| -> Vec<String> {
        let mut out = Vec::new();
        let mut inside = false;
        for l in md.lines() {
            if let Some(h) = l.strip_prefix("## ") {
                inside = h.trim().eq_ignore_ascii_case(name);
                continue;
            }
            if inside {
                if let Some(b) = l.trim().strip_prefix("- ") {
                    out.push(b.trim().to_string());
                }
            }
        }
        out
    };
    let link = Regex::new(r"^\[([^\]]+)\]\(([^)]+)\)").unwrap();
    HubEntry {
        folder: folder.to_string(),
        title,
        needs: section("What you need").into_iter().map(|n| n.replace("**", "")).collect(),
        links: section("Links").iter().filter_map(|l| link.captures(l).map(|c| (c[1].to_string(), c[2].to_string()))).collect(),
        readme: format!("https://github.com/{HUB_REPO}/blob/HEAD/{path}"),
    }
}

pub fn hub_entry(folder: &str, path: &str) -> Option<HubEntry> {
    let url = format!("https://raw.githubusercontent.com/{HUB_REPO}/HEAD/{path}");
    let md = net::cached_text(&format!("hub-{}.md", net::safe_name(folder)), &url, 24 * 7, false).ok()?;
    Some(parse_hub_readme(folder, path, &md))
}

// ---- UEVR builds

#[derive(Debug, Clone)]
pub struct Release {
    pub repo: String,
    pub tag: String,
    pub name: String,
    pub date: String,
    pub url: String,
    pub assets: Vec<(String, String)>,
}

impl Release {
    // A nightly's build number: "nightly-01143-4ee5c6b..." -> 1143.
    pub fn nightly(&self) -> Option<u32> {
        self.tag.strip_prefix("nightly-")?.split('-').next()?.parse().ok()
    }
}

pub fn parse_releases(repo: &str, text: &str) -> Vec<Release> {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .map(|r| Release {
            repo: repo.to_string(),
            tag: s(r, "tag_name"),
            name: s(r, "name"),
            date: s(r, "published_at"),
            url: s(r, "html_url"),
            assets: r["assets"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| (s(a, "name"), s(a, "browser_download_url")))
                .collect(),
        })
        .collect()
}

// Newest first within each repository (GitHub's order).
pub fn uevr_releases(force: bool) -> Vec<Release> {
    let mut all = Vec::new();
    for repo in UEVR_REPOS {
        let url = format!("https://api.github.com/repos/{repo}/releases?per_page=100");
        match net::cached_text(&format!("releases-{}.json", net::safe_name(repo)), &url, 24, force) {
            Ok(t) => all.extend(parse_releases(repo, &t)),
            Err(e) => eprintln!("warning: {repo}: {e}"),
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(norm("The Alan Wake VR"), "alanwake");
        assert_eq!(norm("AlanWakeVR"), "alanwake");
        assert_eq!(norm("\"Hello Neighbor 2\""), "helloneighbor2");
    }

    #[test]
    fn myuevr_game() {
        let t = r#"[{"appID":"1059220","gameName":"'83","tags":["Works Well","Profile"],
          "profiles":[{"id":"1","author":"a","creationDate":"2026-06-04T23:58:11Z","description":"nightly 1127",
          "likes":3,"links":[{"archive":"X.zip","label":"X.zip"},{"archive":"X.zip","label":"X.zip"},{"archive":"https://github.com/a/b","label":"l"}]}]},
          {"appID":"","gameName":"\"Nacht\"","tags":[],"profiles":null}]"#;
        let g = parse_myuevr(t).unwrap();
        assert_eq!(g[0].app_id, Some(1059220));
        assert_eq!(g[0].profiles[0].archives, vec!["X.zip"]);
        assert_eq!(g[0].profiles[0].external, vec!["https://github.com/a/b"]);
        assert_eq!(g[1].name, "Nacht");
        assert!(g[1].profiles.is_empty());
    }

    #[test]
    fn pcvr_catalogue_from_page() {
        let inner = r#"x["$","$L2b",null,{"games":[{"slug":"007-first-light","title":"007 First Light","engine":"unknown","steamAppId":3768760,"nativeVr":"none","mods":[{"slug":"007-first-light-luke-ross-real-vr","name":"R.E.A.L. VR Framework","author":"Luke Ross","framework":"luke-ross","qualityLabel":"excellent"}]}]}]"#;
        let html = format!("<script>self.__next_f.push([1,{}])</script>", serde_json::to_string(inner).unwrap());
        let g = parse_pcvr_catalog(&html).unwrap();
        assert_eq!(g[0].app_id, Some(3768760));
        assert_eq!(g[0].mods[0].framework, "luke-ross");
        let src = r#"{"modSlug":"m","sourceUrl":"https://www.patreon.com/realvr/posts/bond"}"#;
        let page = format!("self.__next_f.push([1,{}])", serde_json::to_string(src).unwrap());
        assert_eq!(parse_source_url(&page).as_deref(), Some("https://www.patreon.com/realvr/posts/bond"));
    }

    #[test]
    fn hub_readme() {
        let tree = r#"{"tree":[{"path":"Core/AlanWakeVR/README_AlanWakeVR.md"},{"path":"Core/AlanWakeVR/x.ps1"},{"path":"README.md"}]}"#;
        assert_eq!(parse_hub_tree(tree), vec![("AlanWakeVR".to_string(), "Core/AlanWakeVR/README_AlanWakeVR.md".to_string())]);
        let md = "# Alan Wake VR\n\n## What you need\n\n- The **original Alan Wake**.\n- A headset.\n\n## Links\n\n- [Official source](https://github.com/fholger/alanwake_vr)\n";
        let e = parse_hub_readme("AlanWakeVR", "Core/AlanWakeVR/README_AlanWakeVR.md", md);
        assert_eq!(e.title, "Alan Wake VR");
        assert_eq!(e.needs[0], "The original Alan Wake.");
        assert_eq!(e.links[0].1, "https://github.com/fholger/alanwake_vr");
    }

    #[test]
    fn release_numbers() {
        let t = r#"[{"tag_name":"nightly-01143-4ee5c6b","name":"n","published_at":"d","html_url":"u","assets":[{"name":"uevr.zip","browser_download_url":"z"}]},{"tag_name":"x","draft":true}]"#;
        let r = parse_releases("praydog/UEVR-nightly", t);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].nightly(), Some(1143));
        assert_eq!(r[0].assets[0].0, "uevr.zip");
    }
}
