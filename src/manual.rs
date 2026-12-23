// SPDX-License-Identifier: GPL-3.0-or-later
// Games outside the stores (20/12): an emulator with its VR port, a game installed by hand. The player gives the title,
// the folder, the program that starts it (an .exe, or a .bat/.cmd run by cmd.exe) and its arguments; optionally the VR
// mod's name, its page and a note. Kept in <home>\manual-games.json; nothing in the game's folder is written.
use crate::library::Owned;
use crate::net;
use crate::platform::{Os, Platform};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Manual {
    pub id: String,
    pub title: String,
    pub dir: String,
    pub program: String,
    pub arguments: String,
    pub mod_name: String,
    pub mod_source: String,
    pub note: String,
    // 20/12: the game's pictures (absolute paths, PNG or JPEG), else found in its folder (images()).
    pub cover: String,
    pub banner: String,
    pub shot: String,
    // 20/12: the game's own program when the one above is a script or a launcher (Farpoint: pc-vr\shadps4.exe).
    pub game_exe: String,
}

const KEYS: [&str; 12] = ["id", "title", "dir", "program", "arguments", "modName", "modSource", "note", "cover", "banner", "shot", "gameExe"];

impl Manual {
    pub fn from_json(v: &Value) -> Manual {
        let f = |k: &str| v[k].as_str().unwrap_or("").to_string();
        Manual {
            id: f("id"), title: f("title"), dir: f("dir"), program: f("program"), arguments: f("arguments"),
            mod_name: f("modName"), mod_source: f("modSource"), note: f("note"),
            cover: f("cover"), banner: f("banner"), shot: f("shot"), game_exe: f("gameExe"),
        }
    }
    pub fn to_json(&self) -> Value {
        let vals = [&self.id, &self.title, &self.dir, &self.program, &self.arguments, &self.mod_name, &self.mod_source, &self.note,
            &self.cover, &self.banner, &self.shot, &self.game_exe];
        Value::Object(KEYS.iter().zip(vals).map(|(k, v)| (k.to_string(), json!(v))).collect())
    }
}

fn path() -> PathBuf {
    net::home().join("manual-games.json")
}

pub fn list() -> Vec<Manual> {
    let v: Value = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    v.as_array().into_iter().flatten().map(Manual::from_json).collect()
}

fn write(all: &[Manual]) -> Result<(), String> {
    std::fs::create_dir_all(net::home()).map_err(|e| e.to_string())?;
    let p = path();
    let part = p.with_extension("json.part");
    std::fs::write(&part, serde_json::to_string_pretty(&all.iter().map(Manual::to_json).collect::<Vec<_>>()).unwrap()).map_err(|e| e.to_string())?;
    std::fs::rename(&part, &p).map_err(|e| e.to_string())
}

fn clean(s: &str) -> String {
    s.trim().trim_matches('"').trim().to_string()
}

// Checked, then added (no id) or put in place of the one with its id.
pub fn save(m: Manual) -> Result<Manual, String> {
    let mut m = Manual {
        title: m.title.trim().to_string(),
        dir: clean(&m.dir),
        program: clean(&m.program),
        arguments: m.arguments.trim().to_string(),
        mod_name: m.mod_name.trim().to_string(),
        mod_source: m.mod_source.trim().to_string(),
        note: m.note.trim().to_string(),
        cover: clean(&m.cover),
        banner: clean(&m.banner),
        shot: clean(&m.shot),
        game_exe: clean(&m.game_exe),
        id: m.id,
    };
    for (name, f) in [("vignette", &m.cover), ("bannière", &m.banner), ("capture", &m.shot)] {
        if !f.is_empty() && !is_picture(Path::new(f)) {
            return Err(format!("{name} : un fichier PNG ou JPEG, par son chemin complet"));
        }
    }
    if m.title.is_empty() {
        return Err("titre manquant".into());
    }
    if !(Path::new(&m.dir).is_absolute() && Path::new(&m.dir).is_dir()) {
        return Err("dossier du jeu introuvable".into());
    }
    let p = Path::new(&m.program);
    if !(p.is_absolute() && p.is_file() && Os::is_program(p, &["exe", "bat", "cmd"])) {
        return Err("programme introuvable (un .exe, .bat ou .cmd)".into());
    }
    let ge = Path::new(&m.game_exe);
    if !m.game_exe.is_empty() && !(ge.is_absolute() && ge.is_file() && Os::is_program(ge, &["exe"])) {
        return Err("programme du jeu introuvable (un .exe)".into());
    }
    if !m.mod_source.is_empty() && !m.mod_source.starts_with("https://") {
        return Err("la page du mod doit commencer par https://".into());
    }
    let mut all = list();
    match all.iter_mut().find(|x| !m.id.is_empty() && x.id == m.id) {
        Some(x) => *x = m.clone(),
        None => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            m.id = format!("m{now:x}");
            all.push(m.clone());
        }
    }
    write(&all)?;
    Ok(m)
}

pub fn remove(id: &str) -> Result<(), String> {
    let mut all = list();
    let before = all.len();
    all.retain(|x| x.id != id);
    if all.len() == before {
        return Err("jeu introuvable dans la liste".into());
    }
    write(&all)
}

pub fn find(id: &str) -> Option<Manual> {
    list().into_iter().find(|x| x.id == id)
}

// As the library's other games: store "manual", the entry's id in `identity`.
pub fn owned() -> Vec<Owned> {
    list()
        .into_iter()
        .map(|m| Owned {
            store: "manual",
            title: m.title.clone(),
            dir: PathBuf::from(&m.dir),
            image: images(&m).cover.map(PathBuf::from),
            app_id: None,
            identity: m.id.clone(),
            exe: Path::new(&m.program).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            app_entry: String::new(),
        })
        .collect()
}

fn is_picture(p: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    p.is_absolute() && std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut head)).is_ok()
        && (head == *b"\x89PNG" || head[..3] == [0xFF, 0xD8, 0xFF])
}

// A PS4 game (an emulator's): its sce_sys folder, a few levels down the game's folder.
fn sce_sys(dir: &Path, depth: u32) -> Option<PathBuf> {
    let s = dir.join("sce_sys");
    if s.join("param.sfo").is_file() {
        return Some(s);
    }
    if depth == 0 {
        return None;
    }
    let mut subs: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    subs.sort();
    subs.iter().find_map(|d| sce_sys(d, depth - 1))
}

#[derive(Debug, Default, PartialEq)]
pub struct Images {
    pub cover: Option<String>,
    pub banner: Option<String>,
    pub shot: Option<String>,
}

// The pictures the player gave, else what the game's folder holds: a PS4 game's title picture (sce_sys\pic1.png or
// pic0.png, 1920x1080) for the cover and the banner, its icon (icon0.png) for the cover when there is no title picture.
// No screenshot is guessed: a game's folder holds none.
pub fn images(m: &Manual) -> Images {
    let given = |f: &str| (!f.is_empty() && is_picture(Path::new(f))).then(|| f.to_string());
    let sce = sce_sys(Path::new(&m.dir), 5);
    let pick = |names: &[&str]| sce.as_ref().and_then(|s| names.iter().map(|n| s.join(n)).find(|p| is_picture(p))).map(|p| p.display().to_string());
    let title = pick(&["pic1.png", "pic0.png"]);
    Images {
        cover: given(&m.cover).or_else(|| title.clone()).or_else(|| pick(&["icon0.png"])),
        banner: given(&m.banner).or(title),
        shot: given(&m.shot),
    }
}


// Arguments as a command line types them: split at spaces, "..." kept together (the quotes dropped).
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

// What starts it: the program itself, or cmd.exe /c for a .bat/.cmd.
pub fn launch(m: &Manual) -> (String, Vec<String>) {
    let args = split_args(&m.arguments);
    let ext = Path::new(&m.program).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !["bat", "cmd"].contains(&ext.as_str()) {
        return (m.program.clone(), args);
    }
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut a = vec!["/c".to_string(), m.program.clone()];
    a.extend(args);
    (format!(r"{root}\System32\cmd.exe"), a)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_split_like_a_command_line() {
        assert_eq!(split_args(r#"-g "D:\a b\eboot.bin" -x"#), vec!["-g", r"D:\a b\eboot.bin", "-x"]);
        assert_eq!(split_args("  "), Vec::<String>::new());
        assert_eq!(split_args(r#""""#), vec![""]);
    }

    #[test]
    fn a_ps4_games_pictures_are_found_in_its_sce_sys() {
        let d = std::env::temp_dir().join(format!("vrmods-sce-{}", std::process::id()));
        let s = d.join("games").join("CUSA0").join("uroot").join("sce_sys");
        std::fs::create_dir_all(&s).unwrap();
        std::fs::write(s.join("param.sfo"), b"x").unwrap();
        std::fs::write(s.join("pic1.png"), b"\x89PNG....").unwrap();
        std::fs::write(s.join("icon0.png"), b"\x89PNG....").unwrap();
        let m = Manual { dir: d.display().to_string(), ..Default::default() };
        let i = images(&m);
        assert_eq!(i.cover.as_deref(), Some(s.join("pic1.png").display().to_string().as_str()));
        assert_eq!(i.banner, i.cover);
        assert_eq!(i.shot, None);
        let _ = std::fs::remove_dir_all(&d);
    }

}
