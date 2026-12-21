#![windows_subsystem = "windows"]
// SPDX-License-Identifier: GPL-3.0-or-later
// VR Mods Assistant: what a PC game needs to be played in VR. UEVR profiles and builds, R.E.A.L. VR, and the other VR
// mods known to community catalogues. A standalone tool; other programs read its reports in the open format
// documented in docs/INTERFACE.md.
//
// This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public
// License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later
// version. It is distributed WITHOUT ANY WARRANTY; see the LICENSE file.
mod install;
mod library;
mod manual;
mod net;
mod realvr;
mod report;
mod free;
mod sales;
mod settings;
mod sources;
mod uevr;
mod ui;

use serde_json::json;
use std::path::{Path, PathBuf};

const VALUED: [&str; 7] = ["--dir", "--exe", "--profile", "--archive", "--out", "--uevr-dir", "--game"];

struct Args {
    pos: Vec<String>,
    all: Vec<String>,
}

impl Args {
    fn new(raw: Vec<String>) -> Args {
        let mut pos = Vec::new();
        let mut i = 0;
        while i < raw.len() {
            if VALUED.contains(&raw[i].as_str()) {
                i += 2;
                continue;
            }
            if !raw[i].starts_with("--") {
                pos.push(raw[i].clone());
            }
            i += 1;
        }
        Args { pos, all: raw }
    }
    fn flag(&self, n: &str) -> bool {
        self.all.iter().any(|a| a == n)
    }
    fn opt(&self, n: &str) -> Option<String> {
        self.all.iter().position(|a| a == n).and_then(|i| self.all.get(i + 1)).cloned()
    }
}

const USAGE: &str = "VR Mods Assistant 0.1 (GPL-3.0-or-later)

usage:
  vrmods ui [--game <steam appid | name>] [--dir <game folder>]
                                           VR-mod manager: your Steam and Game Pass games, in the browser
                                           (--game: opened on that game's page, else on the list searched for it)
  vrmods library                           your installed Steam and Game Pass games
  vrmods refresh                           fetch every source again (otherwise once a day)
  vrmods install [--quiet]                 install for this user (Start menu and desktop shortcuts, Windows' apps list)
  vrmods uninstall [--quiet]               remove it (the settings and cache are kept unless you say so)
  vrmods sales [--refresh]                 games with a VR mod on sale now: Steam, GOG, Game Pass, Epic (France)
  vrmods game <steam appid | name> [--dir <game folder>] [--json]
  vrmods export <appid | name>... --out <file.json> [--dir <game folder>]
  vrmods uevr-builds                       UEVR releases, nightlies and joeyhodge's fork
  vrmods import-uevr <appid | name> (--exe <...-Win64-Shipping.exe> | --dir <game folder>)
                     [--profile <id>] [--archive <name>] [--uevr-dir <folder>] [--dry]
  vrmods realvr <game folder | exe> [--openxr]
";

fn main() {
    // A windows program (no console at a double-click); from a terminal, its output goes to that terminal.
    #[cfg(windows)]
    {
        extern "system" {
            fn AttachConsole(id: u32) -> i32;
        }
        unsafe { AttachConsole(u32::MAX) };
    }
    let args = Args::new(std::env::args().skip(1).collect());
    if let Err(e) = run(&args) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(a: &Args) -> Result<(), String> {
    let cmd = a.pos.first().map(String::as_str).unwrap_or("");
    // The release's installer: this program under a name holding "setup".
    if cmd.is_empty() && install::started_as_setup() {
        return install::install(false);
    }
    let dir = a.opt("--dir").map(PathBuf::from);
    match cmd {
        // A double-click (no command): the app's own window. `ui --browser`: the default browser; `--no-browser`: neither.
        "" | "ui" => ui::serve(
            if a.flag("--no-browser") { ui::Open::None } else if a.flag("--browser") { ui::Open::Browser } else { ui::Open::Window },
            a.opt("--game"),
            dir.as_deref(),
        ),
        "install" => install::install(a.flag("--quiet")),
        "uninstall" => install::uninstall(a.flag("--quiet")),
        "library" => {
            let mut g = library::steam_games();
            g.extend(library::gamepass_games());
            g.extend(library::epic_games());
            g.extend(library::gog_games());
            for x in &g {
                println!("{:9} {:45} art {}  {}", x.store, x.title, if x.image.is_some() { "yes" } else { "no " }, x.dir.display());
            }
            println!("{} game(s)", g.len());
            Ok(())
        }
        "sales" => {
            let s = report::Sources::load(false);
            let v = sales::on_sale(&s, &sales::OwnedSet::default(), "fr", a.flag("--refresh"))?;
            for g in v["games"].as_array().into_iter().flatten() {
                let mods = [(g["realvr"] == true).then_some("R.E.A.L. VR"), (g["uevr"] == true).then_some("UEVR")].into_iter().flatten().collect::<Vec<_>>().join(", ");
                println!("-{:>2}%  {:>9}  {:8} {:45} {}", g["discount"], g["final"].as_str().unwrap_or(""), g["shop"].as_str().unwrap_or(""), g["title"].as_str().unwrap_or(""), mods);
            }
            println!("{} on sale among {} games with a VR mod", v["games"].as_array().map_or(0, |a| a.len()), v["checked"]);
            Ok(())
        }
        "refresh" => {
            let s = report::Sources::load(true);
            println!(
                "MyUEVR {} games, PCVR Central {} games, Hub {} mods, {} UEVR releases",
                s.uevr.len(), s.pcvr.len(), s.hub.len(), s.releases.len()
            );
            Ok(())
        }
        "game" => {
            let q = a.pos.get(1).ok_or(USAGE)?;
            let s = report::Sources::load(false);
            let r = report::build(&s, q, dir.as_deref());
            if a.flag("--json") {
                println!("{}", serde_json::to_string_pretty(&r).unwrap());
            } else {
                report::print_human(&r);
            }
            Ok(())
        }
        "export" => {
            let out = a.opt("--out").ok_or("export needs --out <file.json>")?;
            let qs = &a.pos[1..];
            if qs.is_empty() {
                return Err(USAGE.into());
            }
            let s = report::Sources::load(false);
            let games: Vec<_> = qs.iter().map(|q| report::build(&s, q, dir.as_deref())).collect();
            let doc = json!({ "schema": report::SCHEMA, "generatedUnix": net::now_unix(), "games": games });
            let tmp = format!("{out}.part");
            std::fs::write(&tmp, serde_json::to_string_pretty(&doc).unwrap()).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
            println!("{} game(s) written to {out}", qs.len());
            Ok(())
        }
        "uevr-builds" => {
            for r in sources::uevr_releases(false).iter().filter(|r| r.repo != "praydog/UEVR-nightly").chain(
                sources::uevr_releases(false).iter().filter(|r| r.repo == "praydog/UEVR-nightly").take(5),
            ) {
                println!("{:22} {:50} {}  {}", r.repo, r.tag, r.date.get(..10).unwrap_or(""), r.url);
            }
            Ok(())
        }
        "import-uevr" => import_uevr(a, dir.as_deref()),
        "realvr" => {
            let p = PathBuf::from(a.pos.get(1).ok_or(USAGE)?);
            let r = realvr::status(&p);
            if !r.installed() {
                return Err(format!("no R.E.A.L. VR (RealVR64.dll / RealVR.ini) in {}", r.dir.display()));
            }
            println!("R.E.A.L. VR in {}: runtime {}", r.dir.display(), r.api_name());
            if a.flag("--openxr") {
                match realvr::set_openxr(&r)? {
                    realvr::Change::Already => println!("already on OpenXR"),
                    realvr::Change::Set { backup } => println!("set to OpenXR (PreferredAPI2=2), copy kept as {}", backup.display()),
                    realvr::Change::NoKey => println!("no PreferredAPI2 in RealVR.ini (older version, or the mod not started yet): left unchanged"),
                }
            }
            Ok(())
        }
        _ => {
            print!("{USAGE}");
            Ok(())
        }
    }
}

fn import_uevr(a: &Args, dir: Option<&Path>) -> Result<(), String> {
    let q = a.pos.get(1).ok_or(USAGE)?;
    let exe = match (a.opt("--exe"), dir) {
        (Some(e), _) => PathBuf::from(e),
        (None, Some(d)) => uevr::find_shipping_exe(d).ok_or_else(|| format!("no *-Win64-Shipping.exe under {}", d.display()))?,
        _ => return Err("import-uevr needs --exe or --dir".into()),
    };
    let s = report::Sources::load(false);
    let r = report::build(&s, q, None);
    let profiles = r["uevr"]["profiles"].as_array().cloned().unwrap_or_default();
    let p = match a.opt("--profile") {
        Some(id) => profiles.iter().find(|p| p["id"] == id.as_str()).ok_or(format!("no profile {id} for this game"))?,
        None => profiles.first().ok_or("MyUEVR has no profile for this game")?,
    };
    let archive = match a.opt("--archive") {
        Some(n) => n,
        None => match p["archives"][0].as_str() {
            Some(a) => a.to_string(),
            None => {
                let ext: Vec<&str> = p["externalLinks"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).collect();
                return Err(if ext.is_empty() {
                    "the profile has no archive on MyUEVR".into()
                } else {
                    format!("the profile is downloaded elsewhere, by hand: {}", ext.join(", "))
                });
            }
        },
    };
    let dest = a.opt("--uevr-dir").map(PathBuf::from).unwrap_or_else(uevr::uevr_root);
    let i = uevr::import(&archive, &uevr::exe_stem(&exe), &dest, a.flag("--dry"))?;
    println!(
        "{} profile {} by {} ({}): {} file(s) {} {}",
        if i.dry { "[dry run]" } else { "imported" },
        p["id"].as_str().unwrap_or(""),
        p["author"].as_str().unwrap_or(""),
        i.archive,
        i.files,
        if i.dry { "would go to" } else { "in" },
        i.target.display()
    );
    if let Some(b) = &i.backup {
        println!("  the profile already there {} {}", if i.dry { "would be kept as" } else { "kept as" }, b.display());
    }
    if !i.paks.is_empty() {
        println!("  .pak files in the profile (see its notes for where they go): {}", i.paks.join(", "));
    }
    let b = &r["uevr"]["recommendedBuild"];
    if !b.is_null() {
        println!("  UEVR build: {} {} - {}", b["repo"].as_str().unwrap_or(""), b["tag"].as_str().unwrap_or(""), b["note"].as_str().unwrap_or(""));
    }
    Ok(())
}
