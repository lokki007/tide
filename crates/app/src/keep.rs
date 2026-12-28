//! Settings, and looks somebody made, as files of their own: written down, looked at, and taken over.
use crate::app::*;
use crate::lang::tr;
use crate::prefs::*;
use std::path::{Path, PathBuf};

const HEAD: &str = "tide settings 1";
const LOOK: &str = "tide look 1";

pub fn text(p: &Path) -> Result<String, String> {
    tide_core::store::read(p, LARGEST).map(|b| String::from_utf8_lossy(&b).into_owned()).map_err(|e| if e.kind() == std::io::ErrorKind::InvalidData { "This is not a file from Tide".into() } else { crate::shell::words(&e) })
}
/// Everything that was chosen, and nothing of what was done: no search, no folder that was only opened.
pub fn backup(p: &Prefs) -> String {
    let mut q = p.clone();
    (q.recent, q.asked, q.shown, q.second, q.window) = (vec![], vec![], vec![], None, None);
    q.kept.retain(|k| !k.is_folder());
    format!("{HEAD}\n{}", q.write())
}
/// What the settings would be with that file, and what would change, in words.
pub fn compare(now: &Prefs, t: &str) -> Result<(Prefs, Vec<(String, String)>), String> {
    let Some(t) = t.trim_start_matches('\u{feff}').strip_prefix(HEAD) else { return Err("This file holds no settings of Tide".into()) };
    let mut p = Prefs::read(t);
    (p.recent, p.asked, p.shown, p.second, p.window) = (now.recent.clone(), now.asked.clone(), now.shown.clone(), now.second.clone(), now.window);
    p.o.toured = now.o.toured;
    let had: Vec<Kept> = now.kept.iter().filter(|k| k.is_folder() && !p.kept.iter().any(|o| o.place == k.place)).cloned().collect();
    p.kept.retain(|k| !k.is_folder());
    p.kept.extend(had);
    // The file may come from somebody else, and a folder on another computer would be asked for at once, which tells
    // that computer who asks.
    let ours: Vec<PathBuf> = now.pins.iter().chain(&now.skip).cloned().chain(now.colls.iter().flat_map(|c| c.paths())).collect();
    let fine = |d: &PathBuf| ours.contains(d) || tide_core::dir::on_this_pc(d);
    p.pins.retain(fine);
    p.skip.retain(fine);
    for c in &mut p.colls { c.from.retain(|s| fine(&s.path)); }
    let mut v: Vec<(String, String)> = vec![];
    for k in Opts::NAMES { let (a, b) = (now.o.get(k), p.o.get(k)); if a != b { v.push((tr(label(k)).into_owned(), format!("{}  \u{2192}  {}", said(k, &a), said(k, &b)))); } }
    if now.shape != p.shape { v.push((tr("How files are shown").into_owned(), format!("{}  \u{2192}  {}", tr(now.shape.name()), tr(p.shape.name())))); }
    let mut count = |name: &str, same: bool, a: usize, b: usize| if !same { v.push((tr(name).into_owned(), if a == b { tr("Changed").into_owned() } else { format!("{a}  \u{2192}  {b}") })) };
    count("Pinned folders", now.pins == p.pins && now.label == p.label, now.pins.len(), p.pins.len());
    count("Collections", now.colls == p.colls, now.colls.len(), p.colls.len());
    count("Keys of your own", now.binds == p.binds, now.binds.len(), p.binds.len());
    count("Folders left out of the search", now.skip == p.skip, now.skip.len(), p.skip.len());
    let places = |p: &Prefs| p.kept.iter().filter(|k| !k.is_folder()).cloned().collect::<Vec<_>>();
    let (a, b) = (places(now), places(&p));
    count("Places with a view of their own", a == b, a.len(), b.len());
    count("Looks of your own", now.looks == p.looks, now.looks.len(), p.looks.len());
    // What a key does and which folders come in is told one by one: a file from somebody else may want something with them.
    for b in p.binds.iter().filter(|b| !now.binds.contains(b)) { v.push((crate::cmds::cmd(&b.0).map_or(b.0.clone(), |c| tr(c.name).into_owned()), if b.1.is_empty() { tr("No key").into_owned() } else { b.1.clone() })); }
    let new = p.pins.iter().chain(&p.skip).cloned().chain(p.colls.iter().flat_map(|c| c.paths())).filter(|d| !ours.contains(d));
    let mut had = vec![];
    for d in new { if !had.contains(&d) { v.push((tr("A folder").into_owned(), d.to_string_lossy().into_owned())); had.push(d); } }
    Ok((p, v))
}
/// What a setting is called where it can be changed.
pub fn label(k: &str) -> &'static str {
    match k {
        "look" => "Theme", "feel" => "Movement", "accent" => "Highlight colour", "glass" => "Glass", "round" => "Corners", "gap" => "Space between the pieces",
        "zoom" => "Text and buttons", "rows" => "Height of a line", "thumb" => "Pictures in a grid or on the wall", "print" => "Text in the preview",
        "side" => "How wide the side bar is", "prev" => "How wide the preview is", "col" => "How wide the columns are", "split" => "Where two sides meet",
        "wsize" | "wdate" | "wkind" | "wcame" | "wend" | "wtags" | "wplace" => "How wide a column of the list is",
        "hidden" => "Hidden files", "first" => "Folders first", "single" => "Open with one click", "leap" => "Letters jump to a name", "dates" => "Dates", "glow" => "Mark what just came in",
        "stay" => "Stay ready after the last window closes", "start" => "When Tide starts", "hotkey" => "Slide down with a key", "code" => "Projects and tools",
        "words" => "Find words in screenshots", "makers" => "Say which AI agent made a file", "remember" => "Remember folders and searches",
        "auto" => "Follow the light and dark of Windows", "day" => "By day", "night" => "By night", "own" => "Your own look", "font" => "Font",
        "blocks" => "On the first screen", "parts" => "In the side bar", "folded" => "What is folded up", "sums" => "Sizes of folders", "git" => "Changes that Git knows of",
        "large" => "Large files start at", "months" => "Old files start at", "loud" => "Sound", "linux" => "Paths in Linux style", "lang" => "Language", "plain" => "Notes and tables as plain text",
        _ => "Something else",
    }
}
fn said(k: &str, v: &str) -> String {
    let named = |l: &[(&str, &str)]| l.iter().find(|x| x.0 == v).map(|x| tr(x.1).into_owned());
    match (k, v) {
        (_, "yes") => tr("On").into_owned(), (_, "no") => tr("Off").into_owned(),
        (_, "") => "\u{2013}".into(),
        ("look" | "day" | "night", _) => named(&LOOKS).unwrap_or(v.into()),
        ("blocks", _) => v.split(',').filter_map(|w| BLOCKS.iter().find(|b| b.0 == w)).map(|b| tr(b.1).into_owned()).collect::<Vec<_>>().join(", "),
        ("parts", _) => v.split(',').filter_map(|w| PARTS.iter().find(|b| b.0 == w)).map(|b| tr(b.1).into_owned()).collect::<Vec<_>>().join(", "),
        ("lang", _) => crate::lang::LANGS.iter().find(|l| l.0 == v).map_or(tr("As Windows has it").into_owned(), |l| l.1.into()),
        _ => v.into(),
    }
}
/// A look to give to somebody else.
pub fn look_file(name: &str, own: &str) -> String { format!("{LOOK}\nname={}\nown={}\n", plain(name), Own::read(own).word()) }
pub fn look_from(t: &str) -> Option<(String, String)> {
    let t = t.trim_start_matches('\u{feff}').strip_prefix(LOOK)?;
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('='));
    let n = plain(get("name").unwrap_or(""));
    // Read and written again, so that nothing but colours comes in.
    Some((if n.is_empty() { "A look".into() } else { n }, Own::read(get("own")?).word()))
}
pub fn plain(n: &str) -> String { n.chars().filter(|c| !c.is_control() && *c != '|').take(40).collect::<String>().trim().into() }

impl App {
    /// Settings from a file: what would change is shown first.
    pub fn take_settings(&mut self, t: &str) {
        let (p, v) = match compare(&self.prefs, t) { Ok(x) => x, Err(e) => return self.say(&e) };
        if v.is_empty() { return self.say("Everything in this file is set like that already"); }
        self.plan("Take these settings?", "This is what changes. Your files stay as they are.", v, "Take them", move |a| {
            let mut p = p.clone();
            p.older = false;
            // Something else may have been changed while the list was open; what is not a setting stays as it is now.
            (p.recent, p.asked, p.window) = (a.prefs.recent.clone(), a.prefs.asked.clone(), a.prefs.window);
            if !p.remember { p.recent.clear(); p.asked.clear(); p.shown.clear(); }
            let words = a.prefs.words;
            a.prefs = p;
            a.prefs.save();
            a.work.reads.store(a.prefs.words, std::sync::atomic::Ordering::SeqCst);
            if words && !a.prefs.words { a.work.forget_words(); }
            crate::lang::set(&a.prefs.lang);
            a.sums.clear();
            a.sum_asks.clear();
            a.recollect();
            a.wants();
            a.paint(false);
            a.reload_all();
            a.say("The settings are taken over");
            After::None
        });
    }
    pub fn take_look(&mut self, t: &str) {
        match look_from(t) { Some((n, own)) => { self.keep_look(&n, &own); self.prefs.o.look = "own".into(); self.set("own", &own, true); self.say("This is your look now") } None => self.say("This file holds no look for Tide") }
    }
    /// Keeps a look under a name. The same name again replaces it.
    pub fn keep_look(&mut self, name: &str, own: &str) {
        let n = plain(name);
        if n.is_empty() { return; }
        match self.prefs.looks.iter_mut().find(|l| l.0 == n) { Some(l) => l.1 = own.into(), None => { self.prefs.looks.push((n, own.into())); if self.prefs.looks.len() > 40 { self.prefs.looks.remove(0); } } }
        self.prefs.save();
    }
    pub fn name_look(&mut self) {
        let old = self.look_name().unwrap_or_default();
        self.ask("Keep this look", "Under which name?", Some(&old), "Keep", |a, t| { let own = Own::read(&a.prefs.own).word(); if plain(t).is_empty() { return After::None; } a.keep_look(t, &own); a.say("Kept"); After::None });
    }
    /// The name the look in use was kept under.
    pub fn look_name(&self) -> Option<String> { let w = Own::read(&self.prefs.own).word(); self.prefs.looks.iter().find(|l| l.1 == w).map(|l| l.0.clone()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn full() -> Prefs {
        let mut p = Prefs { pins: vec![r"C:\a".into()], recent: vec![r"C:\secret".into()], asked: vec!["tax".into()], ..Default::default() };
        p.o.rows = 40.0;
        p.binds = vec![("star".into(), "Ctrl+D".into())];
        p
    }
    #[test]
    fn a_copy_holds_what_was_chosen_and_not_what_was_done() {
        let p = full();
        let t = backup(&p);
        assert!(!t.contains("secret") && !t.contains("tax"));
        let (q, v) = compare(&p, &t).unwrap();
        assert!(v.is_empty(), "{v:?}");
        assert!(q.recent == p.recent && q.asked == p.asked);
        let (q, v) = compare(&Prefs::default(), &t).unwrap();
        assert!(q.rows == 40.0 && q.pins == p.pins && v.iter().any(|x| x.0 == "Height of a line"));
    }
    #[test]
    fn names_are_those_of_the_settings() {
        let set = include_str!("set.rs");
        for k in Opts::NAMES { for l in set.lines().filter(|l| ["Switch", "Slide", "Pick"].iter().any(|c| l.contains(&format!("Ctl::{c}(\"{k}\"")))) { if l.contains("v, p, \"") && *k != "remember" { assert!(l.contains(&format!("v, p, \"{}\"", label(k))), "{k}: {l}"); } } }
    }
    #[test]
    fn a_large_copy_comes_back_whole() {
        let mut p = full();
        p.kept = vec![Kept { place: "bin".into(), turn: true, ..Default::default() }];
        p.colls = (0..COLLS).map(|n| { let mut c = crate::colls::Coll::new(format!("own{n}"), &"x".repeat(200), 1); for i in 0..60 { c.add(format!(r"C:\{}\{i}", "y".repeat(200)).into()); } c }).collect();
        let f = std::env::temp_dir().join(format!("tide-large-{}.txt", std::process::id()));
        std::fs::write(&f, backup(&p)).unwrap();
        let t = text(&f);
        let _ = std::fs::remove_file(&f);
        let t = t.unwrap();
        assert!(t.len() > 700_000);
        let (q, v) = compare(&Prefs::default(), &t).unwrap();
        assert!(q.colls.len() == COLLS && q.colls == p.colls);
        assert!(v.iter().any(|x| x.0 == "Places with a view of their own"), "{:?}", v.iter().map(|x| &x.0).collect::<Vec<_>>());
    }
    #[test]
    fn a_strange_file_changes_nothing() {
        assert!(compare(&full(), "look=black").is_err() && compare(&full(), "").is_err());
        let (q, v) = compare(&full(), &format!("{HEAD}\npin=\\\\evil\\share\npin=//evil/share\npin=\\??\\UNC\\evil\\share\npin=\\\\?\\UNC\\evil\\s\npin=\\\\.\\pipe\\x\npin=\\x\npin=C:x\npin=C:\\a\\..\\b\npin=C:\\x\nbind=delete|Ctrl+B\nzoom=99999\nlook=<b>\n")).unwrap();
        assert_eq!(q.pins, vec![PathBuf::from(r"C:\x")]);
        assert!(v.iter().any(|x| x.1 == r"C:\x") && v.iter().any(|x| x.1 == "Ctrl+B"), "{v:?}");
        assert!(q.zoom == 200.0 && q.look == "tint");
    }
    #[test]
    fn a_look_travels() {
        let own = Own { back: 0x102030, text: 0xffffff, accent: 0xff8800, solid: 70.0, one: true }.word();
        assert_eq!(look_from(&look_file("Sea|side\n", &own)), Some(("Seaside".into(), own)));
        assert!(look_from("name=x").is_none());
    }
}
