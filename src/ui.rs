// SPDX-License-Identifier: GPL-3.0-or-later
// VR-mod manager: a page served on this PC only (127.0.0.1), opened in the default browser. It shows the player's
// installed Steam and Game Pass games with their art, the VR mods known for each, the sales and free games of the
// stores. Every request carries a random token; the Host header must be this server's; actions need a custom
// header, which a page of another site cannot send without the browser asking this server first (it never agrees).
use crate::library::{self, Owned};
use crate::report::{self, Sources};
use crate::sources::norm;
use crate::platform::{Os, Platform};
use crate::{free, manual, net, play, sales, settings, uevr};
use serde_json::{json, Value};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

const PAGE: &str = include_str!("ui.html");

struct Game {
    owned: Owned,
    mods: Value,
}

struct State {
    token: String,
    host: String,
    sources: Mutex<Option<Arc<Sources>>>,
    games: Mutex<Option<Vec<Game>>>,
    // Steam sales (sales.rs): the last answer, and whether one is being made.
    sales: Mutex<Option<Value>>,
    sales_busy: std::sync::atomic::AtomicBool,
    // Linux's app window (a browser's): the pages now open on this manager (each holds api/alive), and whether the
    // program ends when the last one is closed.
    pages: std::sync::atomic::AtomicUsize,
    quit_when_closed: std::sync::atomic::AtomicBool,
}

fn token() -> String {
    let mut s = String::new();
    for i in 0..2u64 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i ^ net::now_unix() ^ std::process::id() as u64);
        s.push_str(&format!("{:016x}", h.finish()));
    }
    s
}

// What is known of a game's VR mods, for its card.
fn mods_of(src: &Sources, g: &Owned) -> Value {
    let n = norm(&g.title);
    let pc = src.pcvr.iter().find(|p| (g.app_id.is_some() && p.app_id == g.app_id) || norm(&p.title) == n);
    let ue = src.uevr.iter().find(|u| (g.app_id.is_some() && u.app_id == g.app_id) || norm(&u.name) == n);
    let uevr_mod = pc.is_some_and(|p| p.mods.iter().any(|m| m.framework.starts_with("uevr")));
    let profiles = ue.map(|u| u.profiles.len()).unwrap_or(0);
    let verdict = ue.and_then(|u| u.tags.iter().find(|t| t.starts_with("Works") || t.starts_with("Not")).cloned());
    let realvr = pc.is_some_and(|p| p.mods.iter().any(|m| m.framework == "luke-ross"));
    let others: Vec<String> = pc
        .map(|p| p.mods.iter().filter(|m| !m.framework.starts_with("uevr") && m.framework != "luke-ross").map(|m| m.name.clone()).collect())
        .unwrap_or_default();
    // Those of the others that are vorpX profiles (a paid program): the page can hide them.
    let vorpx: Vec<String> = pc.map(|p| p.mods.iter().filter(|m| m.framework == "vorpx").map(|m| m.name.clone()).collect()).unwrap_or_default();
    // A game of another store: its Steam app id, by the catalogues, names it surely in the anti-cheat list.
    let app = g.app_id.or(pc.and_then(|p| p.app_id)).or(ue.and_then(|u| u.app_id));
    // The build its newest profile naming one asks for.
    let build = ue.and_then(|u| {
        let mut ps: Vec<_> = u.profiles.iter().collect();
        ps.sort_by(|a, b| b.date.cmp(&a.date));
        ps.iter().map(|p| uevr::requirement(&p.description).kind()).find(|k| *k != "unknown")
    });
    let uevr = profiles > 0 || uevr_mod || verdict.as_deref().is_some_and(|v| v.starts_with("Works"));
    json!({
        "uevr": uevr, "uevrProfiles": profiles, "uevrVerdict": verdict, "realvr": realvr, "others": others, "vorpx": vorpx,
        "uevrBuild": build.map(|k| if k == "fork" { "joeyhodge" } else { "nightly" }),
        "antiCheat": crate::anticheat::find(&src.anticheat, app, &g.title, Some(&g.dir)),
        "any": uevr || realvr || !others.is_empty(), "nativeVr": pc.map(|p| p.native_vr.clone()),
    })
}

// A game's name in the favourites, the same whether it is installed or not.
fn fav_key(g: &Owned) -> String {
    match (g.app_id, g.store) {
        (Some(a), s) => format!("{s}:{a}"),
        (None, "manual") => format!("manual:{}", g.identity),
        (None, s) => format!("{s}:{}", norm(&g.title)),
    }
}

// The UEVR build a favourite is injected with: the one chosen, else the one its profiles ask for, else the one there is.
fn uevr_folder(chosen: &str, wanted: &str) -> Option<String> {
    let d = settings::uevr_dirs();
    let ok = |k: &str| (d[k]["ok"] == true).then(|| d[k]["dir"].as_str().unwrap_or("").to_string());
    if !chosen.is_empty() {
        return ok(chosen);
    }
    ok(wanted).or_else(|| ok("nightly")).or_else(|| ok("joeyhodge"))
}

fn play_game(g: &Owned, mods: &Value) -> Result<(), String> {
    if g.dir.as_os_str().is_empty() {
        return Err("Installez d’abord le jeu".into());
    }
    let f = &settings::favorites()[fav_key(g)];
    let injection = if f["autoInject"] == true && mods["uevr"] == true && Os::CAN_INJECT {
        if mods["antiCheat"].as_array().is_some_and(|a| !a.is_empty()) {
            return Err("jeu avec anti-triche : pas d’injection automatique".into());
        }
        let dir = uevr_folder(f["build"].as_str().unwrap_or(""), mods["uevrBuild"].as_str().unwrap_or("")).ok_or("dossier de cette version d’UEVR non renseigné (bouton UEVR)")?;
        Some(play::Injection { dir: dir.into(), delay: f["delay"].as_u64().unwrap_or(play::DELAY).clamp(play::DELAY_MIN, play::DELAY_MAX) })
    } else {
        None
    };
    play::play(g, injection)
}

fn load(state: Arc<State>) {
    let src = Arc::new(Sources::load(false));
    *state.sources.lock().unwrap() = Some(src.clone());
    rebuild(&state, &src);
}

// The games list: the stores' and the ones given by hand (manual.rs), always shown as having a VR mod.
fn rebuild(state: &State, src: &Sources) {
    let mut owned = library::steam_games();
    owned.extend(library::gamepass_games());
    owned.extend(library::epic_games());
    owned.extend(library::gog_games());
    owned.extend(manual::owned());
    let missing = not_installed(src, &owned);
    owned.sort_by_key(|g| g.title.to_lowercase());
    let mut games: Vec<Game> = owned
        .into_iter()
        .map(|o| {
            let mut mods = mods_of(src, &o);
            if o.store == "manual" {
                mods["any"] = json!(true);
            }
            Game { mods, owned: o }
        })
        .collect();
    games.extend(missing.into_iter().map(|o| Game { mods: mods_of(src, &o), owned: o }).filter(|g| g.mods["any"] == true));
    games.sort_by_key(|g| g.owned.title.to_lowercase());
    *state.games.lock().unwrap() = Some(games);
}

// Games owned but not installed (21/12), those the mod catalogues know: Steam's by app id, the Epic launcher's by
// title. No folder (an empty dir): their page has no local state.
fn not_installed(src: &Sources, installed: &[Owned]) -> Vec<Owned> {
    let lib = sales::library_owned();
    let have: std::collections::HashSet<u64> = installed.iter().filter_map(|g| g.app_id).collect();
    // The same game in two stores: compared without accents nor edition names (ABZÛ on Steam, ABZU on Epic).
    let same = |t: &str| {
        let f: String = t.chars().map(|c| match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'À' | 'Á' | 'Â' | 'Ä' => 'a', 'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' => 'e',
            'î' | 'ï' | 'í' | 'Î' | 'Ï' => 'i', 'ô' | 'ö' | 'ó' | 'õ' | 'Ô' | 'Ö' => 'o', 'û' | 'ü' | 'ù' | 'ú' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c', 'ñ' => 'n', c => c,
        }).collect();
        sales::key(&f)
    };
    let mut have_t: std::collections::HashSet<String> = installed.iter().map(|g| same(&g.title)).collect();
    let mut out: Vec<Owned> = Vec::new();
    let blank = |store: &'static str, title: String, app_id: Option<u64>, image: Option<std::path::PathBuf>| Owned {
        store, title, dir: std::path::PathBuf::new(), image, app_id, identity: String::new(), exe: String::new(), app_entry: String::new(),
    };
    let root = library::steam_root();
    let named = src.pcvr.iter().map(|p| (p.app_id, p.title.clone())).chain(src.uevr.iter().map(|u| (u.app_id, u.name.clone())));
    for (id, title) in named {
        let Some(id) = id else { continue };
        if lib.steam.contains(&id) && !have.contains(&id) && !out.iter().any(|o| o.app_id == Some(id)) {
            out.push(blank("steam", title, Some(id), root.as_ref().and_then(|r| library::steam_art(r, id))));
        }
    }
    have_t.extend(out.iter().map(|o| same(&o.title)));
    for t in &lib.epic {
        let n = norm(t);
        if !have_t.insert(same(t)) {
            continue;
        }
        if src.pcvr.iter().any(|p| norm(&p.title) == n) || src.uevr.iter().any(|u| norm(&u.name) == n) {
            // The launcher's cache writes ™ and ® as "?".
            let title = t.replace("? ", " ").trim_end_matches('?').to_string();
            out.push(blank("epic", title, None, None));
        }
    }
    out
}

// The browser of Free Game Claimer: the one set in the settings, else a Chromium browser found on this PC.
fn browser() -> String {
    let c = settings::config();
    c["freeGamesBrowser"].as_str().filter(|b| !b.is_empty()).map(String::from).or_else(free::find_browser).unwrap_or_default()
}

fn foveal_exe() -> Value {
    Value::Null
}

fn start_sales(state: &Arc<State>, force: bool) {
    use std::sync::atomic::Ordering;
    if state.sales_busy.swap(true, Ordering::SeqCst) {
        return;
    }
    if force {
        *state.sales.lock().unwrap() = None;
    }
    let st = state.clone();
    std::thread::spawn(move || {
        let src = loop {
            if let Some(s) = st.sources.lock().unwrap().clone() {
                break s;
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        };
        let installed: Vec<crate::library::Owned> = st.games.lock().unwrap().as_ref().map(|g| g.iter().map(|x| x.owned.clone()).collect()).unwrap_or_default();
        let owned = sales::owned_here(&installed);
        let v = sales::on_sale(&src, &owned, "fr", force).unwrap_or_else(|e| json!({ "error": e, "games": [] }));
        *st.sales.lock().unwrap() = Some(v);
        st.sales_busy.store(false, Ordering::SeqCst);
    });
}

fn respond(s: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
}

fn json_reply(s: &mut TcpStream, v: &Value) {
    respond(s, "200 OK", "application/json; charset=utf-8", v.to_string().as_bytes());
}

fn image_type(p: &std::path::Path) -> &'static str {
    match p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        _ => "application/octet-stream",
    }
}

fn handle(state: &Arc<State>, mut s: TcpStream) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        let Ok(n) = s.read(&mut chunk) else { return };
        if n == 0 {
            return;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > 65536 {
            return;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or("").split_whitespace();
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let header = |name: &str| {
        head.lines().skip(1).find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()))
    };
    if header("host").as_deref() != Some(state.host.as_str()) {
        return respond(&mut s, "403 Forbidden", "text/plain", b"forbidden");
    }
    let Some(path) = target.strip_prefix(&format!("/{}/", state.token)) else {
        return respond(&mut s, "404 Not Found", "text/plain", b"not found");
    };
    let len: usize = header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0).min(65536);
    while buf.len() < head_end + len {
        let Ok(n) = s.read(&mut chunk) else { return };
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&buf[head_end..(head_end + len).min(buf.len())]).to_string();
    if method == "POST" && header("x-vrmods").as_deref() != Some("1") {
        return respond(&mut s, "403 Forbidden", "text/plain", b"forbidden");
    }
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    let index = |p: &str| p.parse::<usize>().ok();
    let with_game = |n: usize, f: &mut dyn FnMut(&Game) -> Value| -> Option<Value> { state.games.lock().unwrap().as_ref()?.get(n).map(|g| f(g)) };
    match (method, route) {
        ("GET", "") => {
            let page = PAGE.replacen("<html lang=\"fr\">", &format!("<html lang=\"{}\" data-setting=\"{}\" data-filters=\"{}\" data-installed=\"{}\">", settings::language(), settings::language_setting(), settings::filters_on(), settings::installed_filter()), 1);
            respond(&mut s, "200 OK", "text/html; charset=utf-8", page.as_bytes())
        }
        ("POST", "api/filter") => {
            let p: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let v = match settings::set_filter(p["name"].as_str().unwrap_or(""), &p["value"]) {
                Ok(()) => json!({ "ok": true }),
                Err(e) => json!({ "ok": false, "error": e }),
            };
            json_reply(&mut s, &v)
        }
        ("POST", "api/language") => {
            let p: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let v = match settings::set_language(p["language"].as_str().unwrap_or("")) {
                Ok(()) => json!({ "ok": true }),
                Err(e) => json!({ "ok": false, "error": e }),
            };
            json_reply(&mut s, &v)
        }
        // Held open by the page for as long as it is shown (an EventSource): its end is the window closed. A reload
        // or a second window opens another within the few seconds waited before ending.
        ("GET", "api/alive") => {
            use std::sync::atomic::Ordering::SeqCst;
            if s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n: open\n\n").is_err() {
                return;
            }
            state.pages.fetch_add(1, SeqCst);
            while matches!(s.read(&mut chunk), Ok(n) if n > 0) {}
            if state.pages.fetch_sub(1, SeqCst) == 1 && state.quit_when_closed.load(SeqCst) {
                std::thread::sleep(std::time::Duration::from_secs(4));
                if state.pages.load(SeqCst) == 0 {
                    let _ = std::fs::remove_file(net::home().join("ui-url.txt"));
                    std::process::exit(0);
                }
            }
        }
        ("GET", "icon.png") => respond(&mut s, "200 OK", "image/png", include_bytes!("../assets/icon.png")),
        ("GET", "api/games") => {
            let favs = settings::favorites();
            let v = match state.games.lock().unwrap().as_ref() {
                None => json!({ "loading": true }),
                Some(gs) => json!({ "games": gs.iter().enumerate().map(|(i, g)| json!({
                    "n": i, "store": g.owned.store, "title": g.owned.title, "appId": g.owned.app_id,
                    "image": g.owned.image.is_some(), "dir": g.owned.dir.display().to_string(), "mods": g.mods,
                    "installed": !g.owned.dir.as_os_str().is_empty(), "fav": favs[fav_key(&g.owned)],
                })).collect::<Vec<_>>(), "foveal": foveal_exe(), "uevr": settings::uevr_dirs(), "canInject": Os::CAN_INJECT }),
            };
            json_reply(&mut s, &v)
        }
        // Favourites: put in or out ({on}), or a UEVR game's auto-injection ({autoInject, delay, build}).
        ("POST", r) if r.starts_with("api/favorite/") => {
            let p: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let key = index(&r[13..]).and_then(|n| state.games.lock().unwrap().as_ref()?.get(n).map(|g| fav_key(&g.owned)));
            let v = match key {
                Some(k) => match if p["on"].is_boolean() { settings::set_favorite(&k, p["on"] == true) } else { settings::set_favorite_options(&k, &p) } {
                    Ok(()) => json!({ "ok": true, "fav": settings::favorites()[&k] }),
                    Err(e) => json!({ "ok": false, "error": e }),
                },
                None => json!({ "ok": false, "error": "jeu introuvable dans la liste" }),
            };
            json_reply(&mut s, &v)
        }
        // Starts a game, and injects UEVR when the favourite says so (play.rs); then its state, until it is done.
        ("POST", r) if r.starts_with("api/play/") => {
            let g = index(&r[9..]).and_then(|n| state.games.lock().unwrap().as_ref()?.get(n).map(|g| (g.owned.clone(), g.mods.clone())));
            let v = match g.ok_or_else(|| "jeu introuvable dans la liste".to_string()).and_then(|(o, m)| play_game(&o, &m)) {
                Ok(()) => json!({ "ok": true, "state": play::status() }),
                Err(e) => json!({ "ok": false, "error": e }),
            };
            json_reply(&mut s, &v)
        }
        ("GET", "api/playing") => json_reply(&mut s, &play::status()),
        ("POST", "api/playing/cancel") => {
            play::cancel();
            json_reply(&mut s, &json!({ "ok": true }))
        }
        ("GET", r) if r.starts_with("img/") => {
            let img = index(&r[4..]).and_then(|n| state.games.lock().unwrap().as_ref()?.get(n)?.owned.image.clone());
            match img.and_then(|p| std::fs::read(&p).ok().map(|b| (p, b))) {
                Some((p, b)) => respond(&mut s, "200 OK", image_type(&p), &b),
                None => respond(&mut s, "404 Not Found", "text/plain", b"no image"),
            }
        }
        // A game on sale (not installed): what is known of its VR mods, by its Steam app id.
        ("GET", r) if r.starts_with("api/report-app/") => {
            let src = state.sources.lock().unwrap().clone();
            let v = match (&src, r[15..].parse::<u64>()) {
                (Some(src), Ok(app)) => report::build(src, &app.to_string(), None),
                _ => json!({ "error": "sources pas encore lues" }),
            };
            json_reply(&mut s, &v)
        }
        ("GET", r) if r.starts_with("api/report/") => {
            let src = state.sources.lock().unwrap().clone();
            let v = index(&r[11..]).and_then(|n| {
                with_game(n, &mut |g| match &src {
                    Some(src) => {
                        let q = g.owned.app_id.map(|a| a.to_string()).unwrap_or_else(|| g.owned.title.clone());
                        let dir = Some(&g.owned.dir).filter(|d| !d.as_os_str().is_empty());
                        let mut r = report::build(src, &q, dir.map(|d| d.as_path()));
                        // The page's own field (not in vrmods/1): a mod launcher to start the game through.
                        r["modLaunchers"] = json!(library::mod_launchers(&g.owned.dir).iter().map(|p| p.display().to_string()).collect::<Vec<_>>());
                        // A game given by hand: its entry, for the page to show and edit.
                        if g.owned.store == "manual" {
                            r["manual"] = manual::find(&g.owned.identity).map(|m| m.to_json()).unwrap_or(Value::Null);
                            r["modLaunchers"] = json!([]);
                        }
                        r
                    }
                    None => json!({ "loading": true }),
                })
            });
            json_reply(&mut s, &v.unwrap_or_else(|| json!({ "error": "unknown game" })))
        }
        // A MyUEVR profile put into UEVR's folder for this game's Unreal executable (the old one kept aside).
        ("POST", r) if r.starts_with("api/import/") => {
            let id = query.split('&').find_map(|kv| kv.strip_prefix("profile=")).unwrap_or("").to_string();
            let src = state.sources.lock().unwrap().clone();
            let v = index(&r[11..]).and_then(|n| {
                with_game(n, &mut |g| {
                    let Some(src) = &src else { return json!({ "ok": false, "error": "sources not read yet" }) };
                    let t = norm(&g.owned.title);
                    let profile = src
                        .uevr
                        .iter()
                        .filter(|u| (g.owned.app_id.is_some() && u.app_id == g.owned.app_id) || norm(&u.name) == t)
                        .flat_map(|u| u.profiles.iter())
                        .find(|p| p.id == id);
                    let Some(p) = profile else { return json!({ "ok": false, "error": "unknown profile" }) };
                    let Some(archive) = p.archives.first() else { return json!({ "ok": false, "error": "this profile is downloaded elsewhere, by hand" }) };
                    let Some(exe) = uevr::find_shipping_exe(&g.owned.dir) else {
                        return json!({ "ok": false, "error": "no Unreal *-Win64-Shipping.exe in the game's folder" });
                    };
                    match uevr::import(archive, &uevr::exe_stem(&exe), &uevr::uevr_root(&exe), false) {
                        Ok(i) => json!({ "ok": true, "target": i.target.display().to_string(), "files": i.files,
                            "backup": i.backup.map(|b| b.display().to_string()), "paks": i.paks }),
                        Err(e) => json!({ "ok": false, "error": e }),
                    }
                })
            });
            json_reply(&mut s, &v.unwrap_or_else(|| json!({ "ok": false, "error": "unknown game" })))
        }
        ("GET", "api/uevr") => json_reply(&mut s, &settings::uevr_dirs()),
        ("POST", "api/uevr") => {
            let p: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let mut errors = serde_json::Map::new();
            for (kind, _, _) in settings::UEVR_KINDS {
                if let Some(d) = p[kind].as_str() {
                    if let Err(e) = settings::set_uevr_dir(kind, d) {
                        errors.insert(kind.to_string(), json!(e));
                    }
                }
            }
            json_reply(&mut s, &json!({ "ok": errors.is_empty(), "errors": errors, "uevr": settings::uevr_dirs() }))
        }
        // Free games (free.rs) and Free Game Claimer, the browser extension that claims them.
        ("GET", "api/free") | ("POST", "api/free/refresh") => {
            let mut v = free::list(method == "POST");
            v["browser"] = json!(browser());
            v["installed"] = json!(free::installed());
            v["chromePage"] = json!(free::CHROME_PAGE);
            v["firefoxPage"] = json!(free::FIREFOX_PAGE);
            json_reply(&mut s, &v)
        }
        ("POST", "api/free/browser") => {
            let p: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let v = match settings::set_program("freeGamesBrowser", p["path"].as_str().unwrap_or("")) {
                Ok(()) => json!({ "ok": true }),
                Err(e) => json!({ "ok": false, "error": e }),
            };
            json_reply(&mut s, &v)
        }
        ("POST", "api/free/claimer") => {
            let v = match free::open_claimer(&browser()) {
                Ok(url) => json!({ "ok": true, "url": url }),
                Err(e) => json!({ "ok": false, "error": e }),
            };
            json_reply(&mut s, &v)
        }
        // Steam sales of the games with a VR mod: made in the background (a few requests to Steam), then kept.
        ("GET", "api/sales") | ("POST", "api/sales/refresh") => {
            let force = method == "POST";
            let have = state.sales.lock().unwrap().clone();
            let v = match have {
                Some(v) if !force => v,
                _ => {
                    start_sales(state, force);
                    json!({ "loading": true })
                }
            };
            json_reply(&mut s, &v)
        }
        // Games outside the stores: added or edited (with its id), or removed; the list is built again.
        ("POST", "api/manual") | ("POST", "api/manual/remove") => {
            let p: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let res = if route == "api/manual" {
                manual::save(manual::Manual::from_json(&p)).map(|m| json!({ "ok": true, "id": m.id }))
            } else {
                manual::remove(p["id"].as_str().unwrap_or("")).map(|()| json!({ "ok": true }))
            };
            let v = match res {
                Ok(v) => {
                    if let Some(src) = state.sources.lock().unwrap().clone() {
                        rebuild(state, &src);
                    }
                    v
                }
                Err(e) => json!({ "ok": false, "error": e }),
            };
            json_reply(&mut s, &v)
        }
        _ => respond(&mut s, "404 Not Found", "text/plain", b"not found"),
    }
}

// A URL query value: everything but unreserved characters percent-encoded (UTF-8 bytes).
fn query_value(v: &str) -> String {
    v.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

// game: a Steam appid or a title; dir: the game's folder. The page opens on that game's page (see docs/INTERFACE.md).
pub fn serve(open: Open, game: Option<String>, dir: Option<&std::path::Path>) -> Result<(), String> {
    // A double-click while the manager is already running (Linux): its page is shown again, no second server.
    if open == Open::Window && game.is_none() && dir.is_none() && Os::show_running() {
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let state = Arc::new(State { token: token(), host: format!("127.0.0.1:{port}"), sources: Mutex::new(None), games: Mutex::new(None),
        sales: Mutex::new(None), sales_busy: std::sync::atomic::AtomicBool::new(false), pages: std::sync::atomic::AtomicUsize::new(0),
        quit_when_closed: std::sync::atomic::AtomicBool::new(Os::QUIT_WITH_LAST_PAGE && open == Open::Window) });
    let url = format!("http://127.0.0.1:{port}/{}/", state.token);
    println!("VR-mod manager: {url}");
    let _ = std::io::stdout().flush();
    let _ = std::fs::create_dir_all(net::home());
    let _ = std::fs::write(net::home().join("ui-url.txt"), &url);
    let st = state.clone();
    std::thread::spawn(move || load(st));
    let mut first = url.clone();
    let wanted: Vec<String> = [game.filter(|g| !g.trim().is_empty()).map(|g| format!("game={}", query_value(g.trim()))),
        dir.map(|d| format!("dir={}", query_value(&d.display().to_string())))].into_iter().flatten().collect();
    if !wanted.is_empty() {
        first = format!("{url}?{}", wanted.join("&"));
        println!("game page: {first}");
    }
    let accept = move || {
        for conn in listener.incoming().flatten() {
            let st = state.clone();
            std::thread::spawn(move || handle(&st, conn));
        }
    };
    match open {
        // The app's own window (a double-click): WebView2 on Windows, a browser's app window on Linux (see platform/).
        Open::Window => {
            std::thread::spawn(accept);
            Os::window(&first)
        }
        Open::Browser => {
            Os::open_url(&first);
            accept();
            Ok(())
        }
        Open::None => {
            accept();
            Ok(())
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Open {
    Window,
    Browser,
    None,
}
