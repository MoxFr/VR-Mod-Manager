// SPDX-License-Identifier: GPL-3.0-or-later
// Starting a favourite game (23/12) and, for a UEVR game whose auto-injection is on, loading the player's own UEVR in it
// after the delay chosen (15 to 50 s from the game's start). What UEVR's own injector does, for that one launch only:
// a game started elsewhere is left alone, and so is a game with an anti-cheat. The manager must stay open meanwhile.
// Nothing of UEVR ships with the manager: the DLLs are those of the folder set by the UEVR button.
use crate::library::{self, Owned};
use crate::platform::{Os, Platform};
use crate::{manual, uevr};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DELAY_MIN: u64 = 15;
pub const DELAY_MAX: u64 = 50;
pub const DELAY: u64 = 20;
// How long the game's program is waited for after the launch (a launcher, shaders, an update).
const START_MAX: Duration = Duration::from_secs(300);

// The last launch: what the page shows of it. Each has a number: a new one, or "cancel", ends the previous one's wait.
static LAST: Mutex<Value> = Mutex::new(Value::Null);
static RUN: AtomicU64 = AtomicU64::new(0);

pub struct Injection {
    pub dir: PathBuf,
    pub delay: u64,
}

pub fn status() -> Value {
    LAST.lock().unwrap().clone()
}

fn say(run: u64, title: &str, phase: &str, left: u64, error: &str) {
    let mut l = LAST.lock().unwrap();
    if RUN.load(SeqCst) == run {
        *l = json!({ "run": run, "title": title, "phase": phase, "left": left, "error": error });
    }
}

pub fn cancel() {
    let mut l = LAST.lock().unwrap();
    RUN.fetch_add(1, SeqCst);
    *l = Value::Null;
}

// UEVR's files in the order its own injector loads them: the game's own VR plugins put out of the way, the OpenXR
// loader, the Lua library the backend needs, the backend.
fn dlls(dir: &Path) -> Vec<PathBuf> {
    ["UEVRPluginNullifier.dll", "openxr_loader.dll", "LuaVR.dll", "UEVRBackend.dll"].iter().map(|n| dir.join(n)).filter(|p| p.is_file()).collect()
}

// The program UEVR goes in: the Unreal game's own, not its small starter.
pub fn game_program(g: &Owned) -> Option<PathBuf> {
    if g.store == "manual" {
        let m = manual::find(&g.identity)?;
        let p = PathBuf::from(if m.game_exe.is_empty() { m.program } else { m.game_exe });
        return uevr::find_shipping_exe(&g.dir).or(Some(p)).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")));
    }
    uevr::find_shipping_exe(&g.dir)
}

// Starts the game the way its store does.
fn start(g: &Owned) -> Result<(), String> {
    match (g.store, g.app_id) {
        ("steam", Some(id)) => Os::open_url(&format!("steam://rungameid/{id}")),
        ("epic", _) if !g.identity.is_empty() => Os::open_url(&format!("com.epicgames.launcher://apps/{}?action=launch&silent=true", crate::net::encode(&g.identity))),
        ("gamepass", _) => {
            let family = library::family_name(&g.identity).ok_or("paquet Game Pass introuvable")?;
            std::process::Command::new("explorer.exe").arg(format!("shell:AppsFolder\\{family}!{}", g.app_entry)).spawn().map_err(|e| e.to_string())?;
        }
        ("manual", _) => {
            let m = manual::find(&g.identity).ok_or("jeu introuvable dans la liste")?;
            let (program, args) = manual::launch(&m);
            let dir = Path::new(&m.program).parent().filter(|d| d.is_dir()).map(Path::to_path_buf).unwrap_or_else(|| g.dir.clone());
            std::process::Command::new(&program).args(args).current_dir(dir).spawn().map_err(|e| format!("{program}: {e}"))?;
        }
        _ if Path::new(&g.exe).is_file() => {
            std::process::Command::new(&g.exe).current_dir(&g.dir).spawn().map_err(|e| format!("{}: {e}", g.exe))?;
        }
        _ => return Err("lancement inconnu pour ce jeu".into()),
    }
    Ok(())
}

pub fn play(g: &Owned, injection: Option<Injection>) -> Result<(), String> {
    let program = match &injection {
        Some(_) => Some(game_program(g).and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).ok_or("programme Unreal (…-Win64-Shipping.exe) introuvable dans le dossier du jeu")?),
        None => None,
    };
    let run = {
        let _l = LAST.lock().unwrap();
        RUN.fetch_add(1, SeqCst) + 1
    };
    let title = g.title.clone();
    // Already open: not started twice; the delay runs from now.
    if !program.as_deref().is_some_and(|p| Os::find_process(p).is_some()) {
        start(g)?;
    }
    let (Some(program), Some(i)) = (program, injection) else {
        say(run, &title, "launched", 0, "");
        return Ok(());
    };
    say(run, &title, "waiting", 0, "");
    std::thread::spawn(move || match inject(run, &title, &program, &i) {
        Ok(true) => say(run, &title, "injected", 0, ""),
        Ok(false) => {}
        Err(e) => say(run, &title, "error", 0, &e),
    });
    Ok(())
}

// Waits for the game's program, then the delay, then loads UEVR. False: cancelled.
fn inject(run: u64, title: &str, program: &str, i: &Injection) -> Result<bool, String> {
    let live = || RUN.load(SeqCst) == run;
    let limit = Instant::now() + START_MAX;
    'wait: loop {
        let pid = loop {
            if !live() {
                return Ok(false);
            }
            if let Some(p) = Os::find_process(program) {
                break p;
            }
            if Instant::now() > limit {
                return Err("le jeu n’a pas démarré en 5 minutes".into());
            }
            std::thread::sleep(Duration::from_millis(500));
        };
        let until = Instant::now() + Duration::from_secs(i.delay);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            if !live() {
                return Ok(false);
            }
            // The program ended: a game that starts itself again (its first run, a store's check) is waited for anew.
            if Os::find_process(program) != Some(pid) {
                say(run, title, "waiting", 0, "");
                continue 'wait;
            }
            say(run, title, "countdown", left.as_secs() + 1, "");
            std::thread::sleep(Duration::from_millis(250));
        }
        if !live() {
            return Ok(false);
        }
        if Os::has_module(pid, "UEVRBackend.dll") {
            return Ok(true);
        }
        for d in dlls(&i.dir) {
            Os::load_dll(pid, &d)?;
        }
        return Ok(true);
    }
}
