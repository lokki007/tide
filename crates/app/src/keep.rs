//! Settings, and looks somebody made, as files of their own: written down, looked at, and taken over.
use crate::app::*;
use crate::lang::tr;
use crate::prefs::*;
use std::path::{Path, PathBuf};

const HEAD: &str = "tide settings 1";
const LOOK: &str = "tide look 1";
/// Nothing of ours is ever larger, so what is was not written by Tide.
const MOST: u64 = 1 << 20;

pub fn text(p: &Path) -> Result<String, String> {
    match std::fs::metadata(p) { Ok(m) if m.is_file() && m.len() <= MOST => {} Ok(_) => return Err("This is not a file from Tide".into()), Err(e) => return Err(crate::shell::words(&e)) }
    std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).map_err(|e| crate::shell::words(&e))
}
/// A plain path that begins with a drive letter. All the other ways to write one can name another computer.
fn on_drive(p: &Path) -> bool {
    use std::path::{Component, Prefix};
    let mut c = p.components();
    matches!(c.next(), Some(Component::Prefix(d)) if matches!(d.kind(), Prefix::Disk(_))) && c.next() == Some(Component::RootDir) && c.all(|c| matches!(c, Component::Normal(_)))
}
/// Everything that was chosen, and nothing of what was done: no search, no folder that was only opened.
pub fn backup(p: &Prefs) -> String {
    let mut q = p.clone();
    (q.recent, q.asked, q.shown, q.second, q.window) = (vec![], vec![], vec![], None, None);
    q.o.warned.clear();
    q.kept.retain(|k| !k.is_folder());
    format!("{HEAD}\n{}", q.write())
}
/// What the settings would be with that file, and what would change, in words.
pub fn compare(now: &Prefs, t: &str) -> Result<(Prefs, Vec<(String, String)>), String> {
    let Some(t) = t.trim_start_matches('\u{feff}').strip_prefix(HEAD) else { return Err("This file holds no settings of Tide".into()) };
    let mut p = Prefs::read(t);
    (p.recent, p.asked, p.shown, p.second, p.window) = (now.recent.clone(), now.asked.clone(), now.shown.clone(), now.second.clone(), now.window);
    p.o.warned = now.o.warned.clone();
    p.o.toured = now.o.toured;
    let had: Vec<Kept> = now.kept.iter().filter(|k| k.is_folder() && !p.kept.iter().any(|o| o.place == k.place)).cloned().collect();
    p.kept.retain(|k| !k.is_folder());
    p.kept.extend(had);
    // The file may come from somebody else. A rule moves files, so a new one waits until it is switched on here;
    // and a folder on another computer would be asked for at once, which tells that computer who asks.
    for r in &mut p.moves { if !now.moves.contains(r) { r.on = false; } }
    let ours: Vec<PathBuf> = now.pins.iter().chain(&now.skip).cloned().chain(now.colls.iter().flat_map(|c| c.paths())).chain(now.moves.iter().flat_map(|r| [r.folder.clone(), r.to.clone()])).collect();
    let fine = |d: &PathBuf| on_drive(d) || ours.contains(d);
    p.pins.retain(fine);
    p.skip.retain(fine);
    p.moves.retain(|r| fine(&r.folder) && fine(&r.to));
    for c in &mut p.colls { c.from.retain(|s| fine(&s.path)); }
    let mut v: Vec<(String, String)> = vec![];
    for k in Opts::NAMES { let (a, b) = (now.o.get(k), p.o.get(k)); if a != b { v.push((tr(label(k)).into_owned(), format!("{}  \u{2192}  {}", said(k, &a), said(k, &b)))); } }
    let mut count = |name: &str, same: bool, a: usize, b: usize| if !same { v.push((tr(name).into_owned(), if a == b { tr("Changed").into_owned() } else { format!("{a}  \u{2192}  {b}") })) };
    count("Pinned folders", now.pins == p.pins && now.label == p.label && now.group == p.group, now.pins.len(), p.pins.len());
    count("Collections", now.colls == p.colls, now.colls.len(), p.colls.len());
    count("Rules", now.moves == p.moves, now.moves.len(), p.moves.len());
    count("Keys of your own", now.binds == p.binds, now.binds.len(), p.binds.len());
    count("Folders left out of the search", now.skip == p.skip, now.skip.len(), p.skip.len());
    count("Looks of your own", now.looks == p.looks, now.looks.len(), p.looks.len());
    Ok((p, v))
}
/// What a setting is called where it can be changed.
pub fn label(k: &str) -> &'static str {
    match k {
        "look" => "Theme", "feel" => "Movement", "accent" => "Highlight colour", "glass" => "Glass", "round" => "Corners", "gap" => "Space between the pieces",
        "zoom" => "Text and buttons", "rows" => "Height of a line", "thumb" => "Pictures in a grid or on the wall", "print" => "Text in the preview",
        "side" => "How wide the side bar is", "prev" => "How wide the preview is", "col" => "How wide the columns are", "split" => "Where two sides meet",
        "wsize" | "wdate" | "wkind" | "wcame" | "wend" | "wtags" | "wplace" => "How wide a column of the list is",
        "hidden" => "Hidden files", "first" => "Folders first", "single" => "Open with one click", "dates" => "Dates", "glow" => "Mark what just came in",
        "stay" => "Stay ready after the last window closes", "start" => "A new window shows", "hotkey" => "Slide down with a key", "code" => "Projects and tools",
        "words" => "Find words in screenshots", "makers" => "Say which AI agent made a file", "remember" => "Remember folders",
        "auto" => "Follow the light and dark of Windows", "day" => "By day", "night" => "By night", "own" => "Your own look", "font" => "Font",
        "blocks" => "On the first screen", "parts" => "In the side bar", "folded" => "What is folded up", "sums" => "Sizes of folders", "counts" => "How many things are in a folder", "bars" => "A bar for the size", "git" => "Changes that Git knows of", "binzip" => "Delete the zip after unpacking",
        "full" => "Tell when a drive is nearly full", "large" => "Large files start at", "months" => "Old files start at", "loud" => "Sound", "secs" => "A picture of the slideshow stays", "linux" => "Paths in Linux style", "lang" => "Language", "rules" => "Rules", "plain" => "Plain text in the preview",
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
        let (p, v) = match compare(&self.prefs, t) { Ok(x) => x, Err(e) => return self.say(&e, false) };
        if v.is_empty() { return self.say("Everything in this file is set like that already", false); }
        let rules = p.moves.iter().any(|r| !r.on);
        self.plan("Take these settings?", if rules { "This is what changes. New rules come in switched off." } else { "This is what changes. Your files stay as they are." }, v, "Take them", move |a| {
            let mut p = p.clone();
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
            a.say("The settings are taken over", false);
            After::None
        });
    }
    pub fn take_look(&mut self, t: &str) {
        match look_from(t) { Some((n, own)) => { self.keep_look(&n, &own); self.prefs.o.look = "own".into(); self.set("own", &own, true); self.say("This is your look now", false) } None => self.say("This file holds no look for Tide", false) }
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
        self.ask("Keep this look", "Under which name?", Some(&old), "Keep", |a, t| { let own = Own::read(&a.prefs.own).word(); if plain(t).is_empty() { return After::None; } a.keep_look(t, &own); a.say("Kept", false); After::None });
    }
    /// The name the look in use was kept under.
    pub fn look_name(&self) -> Option<String> { let w = Own::read(&self.prefs.own).word(); self.prefs.looks.iter().find(|l| l.1 == w).map(|l| l.0.clone()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tide_core::rules::Rule;
    fn full() -> Prefs {
        let mut p = Prefs { pins: vec![r"C:\a".into()], recent: vec![r"C:\secret".into()], asked: vec!["tax".into()], ..Default::default() };
        p.o.rows = 40.0;
        p.binds = vec![("star".into(), "Ctrl+D".into())];
        p.moves = vec![Rule { on: true, kind: None, bigger: None, smaller: None, name: "*.pdf".into(), folder: r"C:\a".into(), to: r"C:\b".into() }];
        p
    }
    #[test]
    fn a_copy_holds_what_was_chosen_and_not_what_was_done() {
        let p = full();
        let t = backup(&p);
        assert!(!t.contains("secret") && !t.contains("tax"));
        let (q, v) = compare(&p, &t).unwrap();
        assert!(v.is_empty(), "{v:?}");
        assert!(q.moves[0].on && q.recent == p.recent && q.asked == p.asked);
        let (q, v) = compare(&Prefs::default(), &t).unwrap();
        assert!(!q.moves[0].on, "a rule that is new here waits");
        assert!(q.rows == 40.0 && q.pins == p.pins && v.iter().any(|x| x.0 == "Height of a line"));
    }
    #[test]
    fn a_strange_file_changes_nothing() {
        assert!(compare(&full(), "look=black").is_err() && compare(&full(), "").is_err());
        let (q, _) = compare(&full(), &format!("{HEAD}\npin=\\\\evil\\share\npin=//evil/share\npin=\\??\\UNC\\evil\\share\npin=\\\\?\\UNC\\evil\\s\npin=\\\\.\\pipe\\x\npin=\\x\npin=C:x\npin=C:\\a\\..\\b\npin=D:\\x\nzoom=99999\nlook=<b>\n")).unwrap();
        assert_eq!(q.pins, vec![PathBuf::from(r"D:\x")]);
        assert!(q.zoom == 200.0 && q.look == "tint");
    }
    #[test]
    fn a_look_travels() {
        let own = Own { back: 0x102030, text: 0xffffff, accent: 0xff8800, solid: 70.0, one: true }.word();
        assert_eq!(look_from(&look_file("Sea|side\n", &own)), Some(("Seaside".into(), own)));
        assert!(look_from("name=x").is_none());
    }
}
