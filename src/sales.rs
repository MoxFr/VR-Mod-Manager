// SPDX-License-Identifier: GPL-3.0-or-later
// Sales (21/12): every game a VR mod is known for in the catalogues (MyUEVR's UEVR profiles and verdicts, PCVR
// Central's mods: R.E.A.L. VR, UEVR, the others) and on sale now on Steam, GOG, the Microsoft Store (PC Game Pass games) or the Epic Games Store. Prices from Steam's public store API, by
// batches of app ids (only the ids go out), in the store's currency for the country given (fr by default), cached for
// six hours in <home>\cache\steam-prices-<cc>.json.
use crate::{net, sources};
use crate::report::Sources;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

const BATCH: usize = 100;
const MAX_AGE_S: u64 = 6 * 3600;

#[derive(Default, Clone)]
struct Known {
    title: String,
    uevr_profiles: usize,
    uevr_verdict: Option<String>,
    uevr_mod: bool,
    realvr: bool,
    others: Vec<String>,
    // Those of the others that are vorpX profiles.
    vorpx: Vec<String>,
}

// The games with a VR mod, by Steam app id.
fn known(src: &Sources) -> BTreeMap<u64, Known> {
    let mut out: BTreeMap<u64, Known> = BTreeMap::new();
    for g in &src.uevr {
        let Some(id) = g.app_id else { continue };
        let verdict = g.tags.iter().find(|t| t.starts_with("Works") || t.starts_with("Not")).cloned();
        // A game MyUEVR says does not work, without a profile: no mod to buy it for.
        if g.profiles.is_empty() && !verdict.as_deref().is_some_and(|v| v.starts_with("Works")) {
            continue;
        }
        let k = out.entry(id).or_default();
        if k.title.is_empty() {
            k.title = g.name.clone();
        }
        k.uevr_profiles = g.profiles.len();
        k.uevr_verdict = verdict;
    }
    for g in &src.pcvr {
        let Some(id) = g.app_id else { continue };
        if g.mods.is_empty() {
            continue;
        }
        let k = out.entry(id).or_default();
        k.title = g.title.clone();
        for m in &g.mods {
            if m.framework == "luke-ross" {
                k.realvr = true;
            } else if m.framework.starts_with("uevr") {
                k.uevr_mod = true;
            } else if !k.others.contains(&m.name) {
                k.others.push(m.name.clone());
                if m.framework == "vorpx" {
                    k.vorpx.push(m.name.clone());
                }
            }
        }
    }
    out
}

fn cache_file(cc: &str) -> std::path::PathBuf {
    net::cache_dir().join(format!("steam-prices-{cc}.json"))
}

// Steam's price of each app id: {"<id>": price_overview or null}, from the cache when fresh.
fn prices(ids: &[u64], cc: &str, force: bool) -> Result<Map<String, Value>, String> {
    let f = cache_file(cc);
    let old: Value = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let fresh = old["at"].as_u64().is_some_and(|t| net::now_unix().saturating_sub(t) < MAX_AGE_S);
    let mut have: Map<String, Value> = old["prices"].as_object().cloned().unwrap_or_default();
    if fresh && !force && ids.iter().all(|i| have.contains_key(&i.to_string())) {
        return Ok(have);
    }
    let part = net::cache_dir().join(format!("steam-prices-{cc}.batch"));
    let mut fetched = 0;
    for chunk in ids.chunks(BATCH) {
        let list = chunk.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        let url = format!("https://store.steampowered.com/api/appdetails?appids={list}&filters=price_overview&cc={cc}");
        if let Err(e) = net::fetch(&url, &part) {
            if have.is_empty() {
                return Err(e);
            }
            eprintln!("warning: Steam prices: {e}; older prices kept");
            break;
        }
        let v: Value = std::fs::read(&part).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        for id in chunk {
            let k = id.to_string();
            let p = v[&k]["data"]["price_overview"].clone();
            have.insert(k, if p.is_object() { p } else { Value::Null });
        }
        fetched += 1;
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    let _ = std::fs::remove_file(&part);
    if fetched > 0 {
        let _ = std::fs::write(&f, json!({ "at": net::now_unix(), "cc": cc, "prices": have }).to_string());
    }
    Ok(have)
}

// ---- The other stores (21/12): GOG, Microsoft Store (PC Game Pass games), Epic Games Store.

// A title's key to match stores: norm() without the edition's name.
pub fn key(title: &str) -> String {
    let mut n = sources::norm(title);
    for suf in ["definitiveedition", "gameoftheyearedition", "goty", "gotyedition", "completeedition", "directorscut",
        "deluxeedition", "standardedition", "enhancededition", "remastered", "anniversaryedition", "ultimateedition",
        "editiondefinitive", "editionanniversaire", "pcedition", "windowsedition"] {
        if n.len() > suf.len() + 3 && n.ends_with(suf) {
            n.truncate(n.len() - suf.len());
            break;
        }
    }
    n
}

// A deal: {title, discount, final, initial, url, image, steamAppId?}.
type Deals = Vec<Value>;

fn read_json(p: &std::path::Path) -> Value {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

// A store's deals from the cache when fresh, else from fetch (an older list is kept when the network fails).
fn store_deals(name: &str, force: bool, fetch: impl Fn() -> Result<Deals, String>) -> (Deals, Option<u64>) {
    let f = net::cache_dir().join(format!("sales-{name}.json"));
    let old = read_json(&f);
    let at = old["at"].as_u64();
    let fresh = at.is_some_and(|t| net::now_unix().saturating_sub(t) < MAX_AGE_S);
    if fresh && !force {
        return (old["deals"].as_array().cloned().unwrap_or_default(), at);
    }
    match fetch() {
        Ok(d) => {
            let now = net::now_unix();
            let _ = std::fs::write(&f, json!({ "at": now, "deals": d }).to_string());
            (d, Some(now))
        }
        Err(e) => {
            eprintln!("warning: {name} sales: {e}");
            (old["deals"].as_array().cloned().unwrap_or_default(), at)
        }
    }
}

fn get_json(url: &str, tmp: &str) -> Result<Value, String> {
    let p = net::cache_dir().join(tmp);
    net::fetch(url, &p)?;
    let v = read_json(&p);
    let _ = std::fs::remove_file(&p);
    Ok(v)
}

fn euro(x: f64) -> String {
    format!("{:.2} €", x).replace('.', ",")
}

// GOG: its public catalogue of discounted games, in euros for France.
fn gog_deals() -> Result<Deals, String> {
    let mut out = Vec::new();
    let mut page = 1;
    loop {
        let url = format!("https://catalog.gog.com/v1/catalog?limit=100&order=desc:discount&discounted=eq:true&productType=in:game,pack&countryCode=FR&currencyCode=EUR&locale=fr-FR&page={page}");
        let v = get_json(&url, "sales-gog.part")?;
        for p in v["products"].as_array().into_iter().flatten() {
            let fin = p["price"]["finalMoney"]["amount"].as_str().and_then(|a| a.parse::<f64>().ok());
            let base = p["price"]["baseMoney"]["amount"].as_str().and_then(|a| a.parse::<f64>().ok());
            let (Some(f), Some(b)) = (fin, base) else { continue };
            if b <= 0.0 || f >= b {
                continue;
            }
            out.push(json!({ "title": p["title"], "discount": ((1.0 - f / b) * 100.0).round() as u64, "final": euro(f), "initial": euro(b),
                "url": p["storeLink"], "image": p["coverHorizontal"] }));
        }
        let pages = v["pages"].as_u64().unwrap_or(0);
        if page >= pages || page >= 120 {
            break;
        }
        page += 1;
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Ok(out)
}

// Microsoft Store: the price of every PC Game Pass game (the catalogue's public list), for France. A game bought there is
// a Game Pass game kept for good.
fn gamepass_deals() -> Result<Deals, String> {
    let list = get_json("https://catalog.gamepass.com/sigls/v2?id=fdd9e2a7-0fee-49f6-ad69-4354098401ff&language=fr-fr&market=FR", "sales-gp.part")?;
    let ids: Vec<String> = list.as_array().into_iter().flatten().filter_map(|x| x["id"].as_str().map(String::from)).collect();
    let mut out = Vec::new();
    for chunk in ids.chunks(20) {
        let url = format!("https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds={}&market=FR&languages=fr-FR", chunk.join(","));
        let v = get_json(&url, "sales-gp.part")?;
        for p in v["Products"].as_array().into_iter().flatten() {
            let lp = &p["LocalizedProperties"][0];
            let price = p["DisplaySkuAvailabilities"].as_array().into_iter().flatten()
                .flat_map(|s| s["Availabilities"].as_array().cloned().unwrap_or_default())
                .find(|a| a["Remediations"].is_null() && a["Actions"].as_array().is_some_and(|x| x.iter().any(|y| y == "Purchase"))
                    && a["OrderManagementData"]["Price"]["MSRP"].as_f64().is_some_and(|m| m > 0.0))
                .map(|a| a["OrderManagementData"]["Price"].clone());
            let Some(pr) = price else { continue };
            let (f, b) = (pr["ListPrice"].as_f64().unwrap_or(0.0), pr["MSRP"].as_f64().unwrap_or(0.0));
            if f >= b {
                continue;
            }
            let img = lp["Images"].as_array().into_iter().flatten()
                .find(|i| i["ImagePurpose"] == "SuperHeroArt").or_else(|| lp["Images"].as_array().and_then(|a| a.iter().find(|i| i["ImagePurpose"] == "BoxArt")))
                .and_then(|i| i["Uri"].as_str()).map(|u| if u.starts_with("//") { format!("https:{u}") } else { u.to_string() });
            let id = p["ProductId"].as_str().unwrap_or("");
            out.push(json!({ "title": lp["ProductTitle"], "discount": ((1.0 - f / b) * 100.0).round() as u64, "final": euro(f), "initial": euro(b),
                "url": format!("https://www.xbox.com/fr-FR/games/store/x/{id}"), "image": img, "gamePass": true }));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Ok(out)
}

// Epic Games Store: its own store refuses automated reading, so its deals come from CheapShark's public list (prices in
// US dollars; the discount is the store's).
fn epic_deals() -> Result<Deals, String> {
    let mut out = Vec::new();
    for page in 0..60 {
        let url = format!("https://www.cheapshark.com/api/1.0/deals?storeID=25&pageSize=60&onSale=1&sortBy=Savings&pageNumber={page}");
        // Past its last page CheapShark answers 400: the pages read are kept.
        let v = match get_json(&url, "sales-epic.part") {
            Ok(v) => v,
            Err(e) if out.is_empty() && page == 0 => return Err(e),
            Err(_) => break,
        };
        let Some(a) = v.as_array() else { break };
        if a.is_empty() {
            break;
        }
        for d in a {
            let (f, b) = (d["salePrice"].as_str().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0), d["normalPrice"].as_str().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0));
            if b <= 0.0 || f >= b {
                continue;
            }
            let title = d["title"].as_str().unwrap_or("");
            out.push(json!({ "title": title, "discount": ((1.0 - f / b) * 100.0).round() as u64, "final": format!("{f:.2} $"), "initial": format!("{b:.2} $"),
                "url": format!("https://store.epicgames.com/fr/browse?q={}", net::encode(title)), "image": d["thumb"],
                "steamAppId": d["steamAppID"].as_str().and_then(|x| x.parse::<u64>().ok()) }));
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    Ok(out)
}

// What is owned here: Steam app ids (installed, or in the Steam library's cache) and title keys (installed games,
// the Epic launcher's owned catalogue).
#[derive(Default)]
pub struct OwnedSet {
    pub steam: std::collections::HashSet<u64>,
    pub keys: std::collections::HashSet<String>,
    pub epic: Vec<String>,
}

pub fn owned_here(installed: &[crate::library::Owned]) -> OwnedSet {
    let mut o = library_owned();
    o.keys = o.epic.iter().map(|t| key(t)).collect();
    for g in installed {
        if let Some(a) = g.app_id {
            o.steam.insert(a);
        }
        o.keys.insert(key(&g.title));
    }
    o
}

// The stores' libraries on this PC, installed games or not (21/12): Steam's app ids (its library cache) and the titles
// of the Epic launcher's owned games (its catalogue cache).
pub fn library_owned() -> OwnedSet {
    let mut o = OwnedSet::default();
    if let Some(root) = crate::library::steam_root() {
        if let Ok(rd) = std::fs::read_dir(root.join("appcache").join("librarycache")) {
            for e in rd.flatten() {
                if let Some(id) = e.file_name().to_str().and_then(|n| n.parse::<u64>().ok()) {
                    o.steam.insert(id);
                }
            }
        }
    }
    if let Ok(b) = std::fs::read(crate::library::epic_data().join(r"Catalog\catcache.bin")) {
        if let Some(raw) = base64(b.trim_ascii()) {
            let v: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
            for it in v.as_array().into_iter().flatten() {
                if it["categories"].as_array().is_some_and(|c| c.iter().any(|x| x["path"] == "games")) {
                    if let Some(t) = it["title"].as_str() {
                        if !o.epic.iter().any(|e| e == t) {
                            o.epic.push(t.to_string());
                        }
                    }
                }
            }
        }
    }
    o
}

fn base64(s: &[u8]) -> Option<Vec<u8>> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let (mut out, mut acc, mut bits) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    for &c in s.iter().filter(|c| !c.is_ascii_whitespace() && **c != b'=') {
        acc = (acc << 6) | val(c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

fn mods_json(g: &Known) -> Value {
    json!({
        "uevr": g.uevr_profiles > 0 || g.uevr_mod || g.uevr_verdict.as_deref().is_some_and(|v| v.starts_with("Works")),
        "uevrProfiles": g.uevr_profiles, "uevrVerdict": g.uevr_verdict, "realvr": g.realvr, "others": g.others, "vorpx": g.vorpx,
    })
}

// The games with a VR mod on sale in every store, the biggest discount first.
pub fn on_sale(src: &Sources, owned: &OwnedSet, cc: &str, force: bool) -> Result<Value, String> {
    let k = known(src);
    let by_key: std::collections::HashMap<String, u64> = k.iter().map(|(id, g)| (key(&g.title), *id)).collect();
    let ids: Vec<u64> = k.keys().copied().collect();
    let (gog, gp, epic) = std::thread::scope(|s| {
        let a = s.spawn(|| store_deals("gog", force, gog_deals));
        let b = s.spawn(|| store_deals("gamepass", force, gamepass_deals));
        let c = s.spawn(|| store_deals("epic", force, epic_deals));
        (a.join().unwrap_or_default(), b.join().unwrap_or_default(), c.join().unwrap_or_default())
    });
    let p = prices(&ids, cc, force)?;
    let mut games: Vec<Value> = Vec::new();
    for (id, g) in &k {
        let Some(po) = p.get(&id.to_string()) else { continue };
        let Some(discount) = po["discount_percent"].as_u64().filter(|d| *d > 0) else { continue };
        let mut v = json!({
            "shop": "steam", "appId": id, "title": g.title, "discount": discount,
            "final": po["final_formatted"], "initial": po["initial_formatted"],
            "owned": owned.steam.contains(id) || owned.keys.contains(&key(&g.title)),
            "store": format!("https://store.steampowered.com/app/{id}/"),
            "header": format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{id}/header.jpg"),
        });
        merge(&mut v, mods_json(g));
        games.push(v);
    }
    for (shop, deals) in [("gog", &gog.0), ("gamepass", &gp.0), ("epic", &epic.0)] {
        for d in deals {
            let title = d["title"].as_str().unwrap_or("");
            let kk = key(title);
            let id = d["steamAppId"].as_u64().filter(|a| k.contains_key(a)).or_else(|| by_key.get(&kk).copied());
            let Some(id) = id else { continue };
            let g = &k[&id];
            let mut v = json!({
                "shop": shop, "appId": id, "title": title, "discount": d["discount"], "final": d["final"], "initial": d["initial"],
                "owned": owned.steam.contains(&id) || owned.keys.contains(&kk) || owned.keys.contains(&key(&g.title)),
                "gamePass": d["gamePass"] == true,
                "store": d["url"], "header": d["image"],
            });
            merge(&mut v, mods_json(g));
            games.push(v);
        }
    }
    for v in &mut games {
        v["antiCheat"] = json!(crate::anticheat::find(&src.anticheat, v["appId"].as_u64(), v["title"].as_str().unwrap_or(""), None));
    }
    games.sort_by(|a, b| b["discount"].as_u64().cmp(&a["discount"].as_u64()).then(a["title"].as_str().cmp(&b["title"].as_str())));
    let at = read_json(&cache_file(cc))["at"].as_u64();
    let shops = json!({ "steam": at, "gog": gog.1, "gamepass": gp.1, "epic": epic.1 });
    Ok(json!({ "cc": cc, "checked": ids.len(), "at": at, "shops": shops, "games": games }))
}

fn merge(v: &mut Value, more: Value) {
    if let (Some(a), Value::Object(b)) = (v.as_object_mut(), more) {
        a.extend(b);
    }
}
