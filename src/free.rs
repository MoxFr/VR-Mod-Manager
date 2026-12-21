// SPDX-License-Identifier: GPL-3.0-or-later
// Free games (21/12): the games free to keep now (and Epic's next ones), from the stores' public lists: Epic's weekly
// free games, Steam's 100 %-off games, GOG's free giveaways. Claiming them is left to the stores' pages or to Free Game
// Claimer (a browser extension, GPL-3.0, by spin311), which the page opens in the browser chosen in the settings.
use crate::net;
use serde_json::{json, Value};

const MAX_AGE_H: u64 = 3;

fn epic(force: bool) -> Vec<Value> {
    let url = "https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions?locale=fr&country=FR&allowCountries=FR";
    let Ok(t) = net::cached_text("free-epic.json", url, MAX_AGE_H, force) else { return Vec::new() };
    let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
    let mut out = Vec::new();
    for e in v["data"]["Catalog"]["searchStore"]["elements"].as_array().into_iter().flatten() {
        let offers = |k: &str| -> Option<Value> {
            e["promotions"][k].as_array()?.iter().flat_map(|p| p["promotionalOffers"].as_array().cloned().unwrap_or_default())
                .find(|o| o["discountSetting"]["discountPercentage"] == 0)
        };
        let (now, next) = (offers("promotionalOffers"), offers("upcomingPromotionalOffers"));
        let (Some(o), upcoming) = (now.clone().or(next), now.is_none()) else { continue };
        let title = e["title"].as_str().unwrap_or("");
        if title.to_lowercase().contains("mystery game") {
            continue;
        }
        let slug = e["catalogNs"]["mappings"][0]["pageSlug"].as_str().or(e["productSlug"].as_str()).or(e["urlSlug"].as_str()).unwrap_or("");
        let img = e["keyImages"].as_array().into_iter().flatten()
            .find(|i| i["type"] == "OfferImageWide").or_else(|| e["keyImages"].as_array().and_then(|a| a.first()))
            .and_then(|i| i["url"].as_str()).unwrap_or("");
        out.push(json!({ "shop": "epic", "title": title, "upcoming": upcoming, "from": o["startDate"], "until": o["endDate"],
            "url": if slug.is_empty() { "https://store.epicgames.com/fr/free-games".to_string() } else { format!("https://store.epicgames.com/fr/p/{slug}") },
            "image": img, "price": e["price"]["totalPrice"]["fmtPrice"]["originalPrice"] }));
    }
    out
}

fn steam(force: bool) -> Vec<Value> {
    let url = "https://store.steampowered.com/search/results/?maxprice=free&specials=1&category1=998&json=1&cc=fr&l=french";
    let Ok(t) = net::cached_text("free-steam.json", url, MAX_AGE_H, force) else { return Vec::new() };
    let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
    v["items"].as_array().into_iter().flatten().filter_map(|i| {
        let logo = i["logo"].as_str()?;
        let id: u64 = logo.split("/apps/").nth(1)?.split('/').next()?.parse().ok()?;
        Some(json!({ "shop": "steam", "title": i["name"], "appId": id, "upcoming": false,
            "url": format!("https://store.steampowered.com/app/{id}/"),
            "image": format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{id}/header.jpg") }))
    }).collect()
}

fn gog(force: bool) -> Vec<Value> {
    let url = "https://catalog.gog.com/v1/catalog?limit=48&price=between:0,0&discounted=eq:true&productType=in:game,pack&countryCode=FR&currencyCode=EUR&locale=fr-FR";
    let Ok(t) = net::cached_text("free-gog.json", url, MAX_AGE_H, force) else { return Vec::new() };
    let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
    v["products"].as_array().into_iter().flatten().map(|p| json!({ "shop": "gog", "title": p["title"], "upcoming": false,
        "url": p["storeLink"], "image": p["coverHorizontal"], "price": p["price"]["base"] })).collect()
}

pub fn list(force: bool) -> Value {
    let (e, s, g) = std::thread::scope(|sc| {
        let a = sc.spawn(|| epic(force));
        let b = sc.spawn(|| steam(force));
        let c = sc.spawn(|| gog(force));
        (a.join().unwrap_or_default(), b.join().unwrap_or_default(), c.join().unwrap_or_default())
    });
    let mut games: Vec<Value> = e.into_iter().chain(s).chain(g).collect();
    games.sort_by_key(|g| g["upcoming"] == true);
    json!({ "games": games })
}

// ---- Free Game Claimer, the browser extension that claims them.

pub const CHROME_ID: &str = "mndghaafpgiinfecbbbcppppiblmjepk";
pub const CHROME_PAGE: &str = "https://chromewebstore.google.com/detail/free-game-claimer-epic-st/mndghaafpgiinfecbbbcppppiblmjepk?hl=fr";
pub const FIREFOX_PAGE: &str = "https://addons.mozilla.org/firefox/addon/free-game-claime-steam-epic/";

// Whether the extension is installed in a profile of a Chromium browser (Chrome, Edge, Brave) or of Firefox (by name).
pub fn installed() -> Vec<String> {
    let mut out = Vec::new();
    let la = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_default();
    for (name, dir) in [("Chrome", r"Google\Chrome\User Data"), ("Edge", r"Microsoft\Edge\User Data"), ("Brave", r"BraveSoftware\Brave-Browser\User Data")] {
        let Ok(rd) = std::fs::read_dir(la.join(dir)) else { continue };
        if rd.flatten().any(|p| p.path().join("Extensions").join(CHROME_ID).is_dir()) {
            out.push(name.to_string());
        }
    }
    out
}

// A Chromium browser's program, found where its installer puts it.
pub fn find_browser() -> Option<String> {
    let mut c: Vec<std::path::PathBuf> = Vec::new();
    for v in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(b) = std::env::var_os(v).map(std::path::PathBuf::from) {
            c.push(b.join(r"Google\Chrome\Application\chrome.exe"));
            c.push(b.join(r"Microsoft\Edge\Application\msedge.exe"));
            c.push(b.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"));
        }
    }
    c.into_iter().find(|p| p.is_file()).map(|p| p.display().to_string())
}

// Opens Free Game Claimer: its page in the browser chosen (a Chromium browser opens the extension's own page; Firefox
// opens its add-on page), or the store page to install it.
pub fn open_claimer(browser: &str) -> Result<String, String> {
    let b = std::path::Path::new(browser);
    if !b.is_file() {
        return Err("navigateur introuvable : indiquez-le dans les réglages (engrenage)".into());
    }
    let name = b.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let url = if name.contains("firefox") {
        FIREFOX_PAGE.to_string()
    } else if installed().is_empty() {
        CHROME_PAGE.to_string()
    } else {
        format!("chrome-extension://{CHROME_ID}/popup.html")
    };
    std::process::Command::new(b).arg(&url).spawn().map_err(|e| e.to_string())?;
    Ok(url)
}
