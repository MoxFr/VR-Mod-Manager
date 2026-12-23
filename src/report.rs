// SPDX-License-Identifier: GPL-3.0-or-later
// One game's report, in the open format vrmods/1 (docs/INTERFACE.md) that other programs (VR optimisers, launchers) read
// from `vrmods game <id> --json` or from a file written by `vrmods export`.
use crate::realvr;
use crate::sources::{self, norm, HubEntry, PcvrGame, Release, UevrGame};
use crate::uevr;
use crate::net;
use serde_json::{json, Value};
use std::path::Path;

pub const SCHEMA: &str = "vrmods/1";

pub struct Sources {
    pub uevr: Vec<UevrGame>,
    pub pcvr: Vec<PcvrGame>,
    pub hub: Vec<(String, String)>,
    pub releases: Vec<Release>,
    pub anticheat: Vec<crate::anticheat::Entry>,
}

impl Sources {
    pub fn load(force: bool) -> Sources {
        let warn = |what: &str, e: String| eprintln!("warning: {what}: {e}");
        Sources {
            uevr: sources::myuevr(force).unwrap_or_else(|e| {
                warn("MyUEVR", e);
                Vec::new()
            }),
            pcvr: sources::pcvr_catalog(force).unwrap_or_else(|e| {
                warn("PCVR Central", e);
                Vec::new()
            }),
            hub: sources::hub_index(force),
            releases: sources::uevr_releases(force),
            anticheat: crate::anticheat::load(force).unwrap_or_else(|e| {
                warn("AreWeAntiCheatYet", e);
                Vec::new()
            }),
        }
    }
}

fn is_uevr_framework(f: &str) -> bool {
    f.starts_with("uevr")
}

pub fn build(src: &Sources, query: &str, dir: Option<&Path>) -> Value {
    let q = query.trim();
    let app: Option<u64> = q.parse().ok();
    let nq = norm(q);
    let pc = src.pcvr.iter().find(|g| match app {
        Some(a) => g.app_id == Some(a),
        None => norm(&g.title) == nq,
    });
    let app = app.or(pc.and_then(|g| g.app_id));
    let ue = src
        .uevr
        .iter()
        .find(|g| app.is_some() && g.app_id == app)
        .or_else(|| {
            let n = pc.map(|g| norm(&g.title)).unwrap_or_else(|| nq.clone());
            src.uevr.iter().find(|g| norm(&g.name) == n)
        });
    let app = app.or(ue.and_then(|g| g.app_id));
    let name = pc.map(|g| g.title.clone()).or_else(|| ue.map(|g| g.name.clone())).unwrap_or_else(|| q.to_string());
    let nn = norm(&name);

    // Mods from PCVR Central, with the creator's page (where the mod is downloaded).
    let mods: Vec<Value> = pc
        .map(|g| {
            g.mods
                .iter()
                .map(|m| {
                    json!({
                        "source": "pcvrcentral", "name": m.name, "author": m.author, "framework": m.framework,
                        "conversion": m.conversion, "quality": m.quality, "motionControls": m.motion_controls,
                        "price": m.price, "status": m.status, "difficulty": m.difficulty,
                        "page": format!("https://pcvrcentral.com/mods/{}", m.slug),
                        "creatorPage": sources::pcvr_source_url(&m.slug),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    // UEVR: MyUEVR's verdict tags and profiles (newest first), and the build the newest profile asks for.
    let uevr_listed = ue.is_some() || pc.is_some_and(|g| g.mods.iter().any(|m| is_uevr_framework(&m.framework)));
    let uevr_value = uevr_listed.then(|| {
        let mut profiles: Vec<_> = ue.map(|g| g.profiles.clone()).unwrap_or_default();
        profiles.sort_by(|a, b| b.date.cmp(&a.date));
        // The newest profile that names a build (the newest says nothing: an older one's need stands).
        let first_req = profiles
            .iter()
            .map(|p| uevr::requirement(&p.description))
            .find(|r| *r != uevr::Req::Unknown)
            .unwrap_or(uevr::Req::Unknown);
        let build = uevr::pick(&first_req, &src.releases);
        let exe = dir.and_then(uevr::find_shipping_exe);
        json!({
            "tags": ue.map(|g| g.tags.clone()).unwrap_or_default(),
            "profiles": profiles.iter().map(|p| {
                let r = uevr::requirement(&p.description);
                let (b, min) = match &r { uevr::Req::Nightly { build, min } => (json!(build), *min), _ => (Value::Null, false) };
                json!({
                    "id": p.id, "author": p.author, "date": p.date, "description": p.description,
                    "archives": p.archives, "downloads": p.archives.iter().map(|a| format!("{}{}", sources::MYUEVR_FILE, net::encode(a))).collect::<Vec<_>>(), "externalLinks": p.external, "likes": p.likes,
                    "requires": { "kind": r.kind(), "build": b, "orLater": min,
                                  "release": match &r { uevr::Req::Release(v) => json!(v), _ => Value::Null } },
                })
            }).collect::<Vec<_>>(),
            "recommendedBuild": build.map(|p| json!({ "repo": p.repo, "tag": p.tag, "url": p.url, "download": p.download, "note": p.note })),
            "shippingExe": exe.as_ref().map(|e| e.display().to_string()),
            "profileInstalled": exe.as_ref().map(|e| uevr::uevr_root(e).join(uevr::exe_stem(e)).is_dir()),
        })
    });

    // R.E.A.L. VR: listed for the game, and its state in the game's folder when given.
    let rvr_mod = pc.and_then(|g| g.mods.iter().find(|m| m.framework == "luke-ross"));
    let local = dir.map(realvr::status);
    let realvr_value = (rvr_mod.is_some() || local.as_ref().is_some_and(|r| r.installed())).then(|| {
        json!({
            "listed": rvr_mod.is_some(),
            "creatorPage": rvr_mod.and_then(|m| sources::pcvr_source_url(&m.slug)),
            "installed": local.as_ref().map(|r| r.installed()),
            "ini": local.as_ref().and_then(|r| r.ini.as_ref().map(|p| p.display().to_string())),
            "preferredApi": local.as_ref().filter(|r| r.installed()).map(|r| r.api_name()),
            "openxr": local.as_ref().filter(|r| r.installed()).map(|r| r.openxr()),
        })
    });

    // The Hub's README, matched by name.
    let hub: Option<HubEntry> =
        src.hub.iter().find(|(f, _)| norm(f) == nn).and_then(|(f, p)| sources::hub_entry(f, p));
    let hub_value = hub.map(|h| {
        json!({
            "folder": h.folder, "title": h.title, "needs": h.needs, "readme": h.readme,
            "links": h.links.iter().map(|(l, u)| json!({ "label": l, "url": u })).collect::<Vec<_>>(),
        })
    });

    let search = net::encode(&format!("{name} VR"));
    let mut links = vec![
        json!({ "label": "r/PCVR", "url": format!("https://www.reddit.com/r/PCVR/search/?q={search}&restrict_sr=1") }),
        json!({ "label": "r/virtualreality", "url": format!("https://www.reddit.com/r/virtualreality/search/?q={search}&restrict_sr=1") }),
        json!({ "label": "MRSURVIV0R VR HUB", "url": "https://github.com/MrSurviv0r/MRSURVIV0R-S-VR-HUB" }),
    ];
    if let Some(g) = pc {
        links.insert(0, json!({ "label": "PCVR Central", "url": format!("https://pcvrcentral.com/games/{}", g.slug) }));
    }
    if ue.is_some() {
        links.insert(0, json!({ "label": "MyUEVR", "url": "https://myuevr.pages.dev/" }));
    }

    json!({
        "schema": SCHEMA,
        "generatedUnix": net::now_unix(),
        "query": q,
        "found": pc.is_some() || ue.is_some(),
        "game": { "name": name, "steamAppId": app, "engine": pc.map(|g| g.engine.clone()), "nativeVr": pc.map(|g| g.native_vr.clone()) },
        "uevr": uevr_value,
        "realvr": realvr_value,
        "mods": mods,
        "hub": hub_value,
        "antiCheat": crate::anticheat::find(&src.anticheat, app, &name, dir),
        "links": links,
    })
}

fn st(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        o => o.to_string(),
    }
}

pub fn print_human(r: &Value) {
    let g = &r["game"];
    println!("{} (Steam {})", st(&g["name"]), st(&g["steamAppId"]));
    if !r["found"].as_bool().unwrap_or(false) {
        println!("  not found in MyUEVR or PCVR Central");
    }
    for m in r["mods"].as_array().into_iter().flatten() {
        println!(
            "  mod: {} by {} [{}] quality {}, controls {}, {}",
            st(&m["name"]), st(&m["author"]), st(&m["framework"]), st(&m["quality"]), st(&m["motionControls"]), st(&m["price"])
        );
        println!("       {}", st(&m["creatorPage"]));
    }
    let u = &r["uevr"];
    if !u.is_null() {
        let tags: Vec<String> = u["tags"].as_array().into_iter().flatten().map(st).collect();
        println!("  UEVR: {}", if tags.is_empty() { "-".into() } else { tags.join(", ") });
        for p in u["profiles"].as_array().into_iter().flatten().take(5) {
            let d: String = st(&p["description"]).chars().take(90).collect();
            println!(
                "    profile {} by {} ({}): {} [needs {}]",
                st(&p["id"]), st(&p["author"]), st(&p["date"]).get(..10).unwrap_or(""), d.replace('\n', " "), st(&p["requires"]["kind"])
            );
        }
        let b = &u["recommendedBuild"];
        if !b.is_null() {
            println!("    build: {} {} - {}", st(&b["repo"]), st(&b["tag"]), st(&b["note"]));
            println!("           {}", st(&b["url"]));
        }
        if !u["shippingExe"].is_null() {
            println!("    exe: {} (profile installed: {})", st(&u["shippingExe"]), st(&u["profileInstalled"]));
        }
    }
    let ac: Vec<String> = r["antiCheat"].as_array().into_iter().flatten().map(st).collect();
    if !ac.is_empty() {
        println!("  WARNING, anti-cheat: {} (a VR mod may be blocked, or get the account banned online)", ac.join(", "));
    }
    let v = &r["realvr"];
    if !v.is_null() {
        println!(
            "  R.E.A.L. VR: listed {}, installed {}, runtime {}",
            st(&v["listed"]), st(&v["installed"]), st(&v["preferredApi"])
        );
        if !v["creatorPage"].is_null() {
            println!("    {}", st(&v["creatorPage"]));
        }
    }
    let h = &r["hub"];
    if !h.is_null() {
        println!("  Hub: {} ({})", st(&h["title"]), st(&h["readme"]));
        for n in h["needs"].as_array().into_iter().flatten() {
            println!("    - {}", st(n));
        }
    }
    for l in r["links"].as_array().into_iter().flatten() {
        println!("  {}: {}", st(&l["label"]), st(&l["url"]));
    }
}
