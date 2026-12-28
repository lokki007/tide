//! What a right click opens: a short list of what fits the thing that was clicked, drawn by Tide itself, so that it is
//! there at once. The full menu of Windows, with what other programs put into it, is its last line, or Shift with the click.
use crate::app::*;
use crate::cmds::{self, unreal};
use crate::colls;
use crate::gfx::*;
use crate::lang::tr;
use crate::look::Seen;
use crate::panel::{file_name, many, sheet, shade, On, Panel};
use crate::prefs::{Sheet, View};
use crate::set::{CollDo, Sec};
use crate::shell::{self, Op};
use crate::view::V;
use crate::work::{Job, Place};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tide_core::dir::Sort;
use tide_core::kind::{self, Kind};

/// What a line does, to what was clicked.
#[derive(Clone, Debug, PartialEq)]
pub enum Own { Cmd(&'static str), Act(Act), Window(Place), Open, With, Side(bool), Into(String), Order(Sort), Props, Windows, /// What it is called in the side bar.
    Called, Real, /// Which folders a collection shows.
    Folders(String), /// The words that are chosen in the preview.
    Words }
#[derive(Clone, Debug, PartialEq)]
pub enum Does { Go(Own), More(Vec<Entry>), /// Only a line between two groups.
    Gap }
#[derive(Clone, Debug, PartialEq)]
pub struct Entry { pub glyph: &'static str, pub text: String, pub key: String, pub on: Option<bool>, pub does: Does }
impl Entry {
    fn new(glyph: &'static str, text: &str, does: Own) -> Entry { Entry { glyph, text: tr(text).into_owned(), key: String::new(), on: None, does: Does::Go(does) } }
    fn more(glyph: &'static str, text: &str, v: Vec<Entry>) -> Entry { Entry { glyph, text: tr(text).into_owned(), key: String::new(), on: None, does: Does::More(tidy(v)) } }
    fn gap() -> Entry { Entry { glyph: "", text: String::new(), key: String::new(), on: None, does: Does::Gap } }
    /// A name a person gave.
    fn called(mut self, t: &str) -> Entry { self.text = t.into(); self }
    fn on(mut self, on: bool) -> Entry { self.on = Some(on); self }
    fn key(mut self, k: &str) -> Entry { self.key = k.into(); self }
    fn high(&self) -> f32 { if self.does == Does::Gap { 9.0 } else { ROW } }
}
const ROW: f32 = 32.0;
const STRIP: f32 = 58.0;

/// No line at the beginning, at the end, or twice in a row.
fn tidy(v: Vec<Entry>) -> Vec<Entry> {
    let mut o: Vec<Entry> = vec![];
    for e in v { if e.does != Does::Gap || o.last().is_some_and(|l| l.does != Does::Gap) { o.push(e) } }
    if o.last().is_some_and(|l| l.does == Does::Gap) { o.pop(); }
    o
}
/// Which line the pointer or the keyboard is on: the part (0 the signs on top, 1 the lines, 2 the lines beside them) and its number.
pub type Spot = (u8, usize);
pub struct Menu { /// Said by a screen reader when it opens.
    pub about: String, v: Vec<PathBuf>, back: Option<PathBuf>, /// The menu of Windows makes sense here.
    whole: bool, pub strip: Vec<Entry>, pub rows: Vec<Entry>, /// The line whose own lines are open.
    pub open: Option<usize>, pub at: Option<Spot>, tops: [f32; 2], from: (f32, f32), wish: Option<(Option<usize>, Instant)>, pub grow: Spring }
impl Menu {
    pub fn under(&self) -> &[Entry] { match self.open.and_then(|i| self.rows.get(i)).map(|e| &e.does) { Some(Does::More(v)) => v, _ => &[] } }
    pub fn part(&self, p: u8) -> &[Entry] { match p { 0 => &self.strip, 1 => &self.rows, _ => self.under() } }
    pub fn entry(&self, s: Spot) -> Option<&Entry> { self.part(s.0).get(s.1) }
    /// The next one that can be chosen. The signs on top count as one line.
    fn step(&self, on: bool) -> Option<Spot> {
        let part = if self.at.is_some_and(|a| a.0 == 2) { 2 } else { 1 };
        let mut all: Vec<Spot> = if part == 1 && !self.strip.is_empty() { vec![(0, self.at.filter(|a| a.0 == 0).map_or(0, |a| a.1))] } else { vec![] };
        all.extend(self.part(part).iter().enumerate().filter(|e| e.1.does != Does::Gap).map(|e| (part, e.0)));
        let n = all.len();
        let now = self.at.and_then(|a| all.iter().position(|x| *x == a));
        // Down from nothing leads to the first line, not to the signs.
        let first = all.iter().position(|a| a.0 > 0).unwrap_or(0);
        if n == 0 { return None; }
        Some(all[match (now, on) { (Some(i), true) => (i + 1) % n, (Some(i), false) => (i + n - 1) % n, (None, true) => first, (None, false) => n - 1 }])
    }
    /// The next one that begins with this letter.
    fn letter(&self, c: char) -> Option<Spot> {
        let p = self.at.map_or(1, |a| a.0.max(1));
        let v = self.part(p);
        let from = self.at.filter(|a| a.0 == p).map_or(0, |a| a.1 + 1);
        let c: String = c.to_lowercase().collect();
        (0..v.len()).map(|k| (from + k) % v.len()).find(|&i| v[i].text.to_lowercase().starts_with(&c)).map(|i| (p, i))
    }
    /// The line that goes by this key, wherever it is.
    fn by_key(&self, k: &str) -> Option<Own> {
        let all = self.rows.iter().flat_map(|e| match &e.does { Does::More(v) => v.iter().collect(), _ => vec![e] });
        self.strip.iter().chain(all).find(|e| e.key == k).and_then(|e| match &e.does { Does::Go(o) => Some(o.clone()), _ => None })
    }
    /// For checks.
    pub fn words(&self) -> String {
        let one = |e: &Entry| match &e.does { Does::Gap => "-".into(), Does::More(v) => format!("{} > [{}]", e.text, v.iter().map(|e| if e.does == Does::Gap { "-".into() } else { format!("{}{}", e.text, if e.on == Some(true) { " *" } else { "" }) }).collect::<Vec<_>>().join(", ")), _ => if e.key.is_empty() { e.text.clone() } else { format!("{} ({})", e.text, e.key) } };
        format!("menu {:?} top: {} rows: {} at {:?} open {:?}", self.about, self.strip.iter().map(one).collect::<Vec<_>>().join(" | "), self.rows.iter().map(one).collect::<Vec<_>>().join(" | "), self.at, self.open)
    }
}

/// Makes the lines for one thing. `chosen`: it is what is selected, so all commands and their keys are true for it.
struct Maker<'a> { a: &'a App, chosen: bool }
impl Maker<'_> {
    fn cmd(&self, id: &'static str, glyph: &'static str) -> Entry { self.said(id, glyph, cmds::cmd(id).map_or("", |c| c.name)) }
    fn said(&self, id: &'static str, glyph: &'static str, text: &str) -> Entry { Entry::new(glyph, text, Own::Cmd(id)).key(&if self.chosen { cmds::key_of(&self.a.prefs, id) } else { String::new() }) }
    fn places(&self, d: &Path, key: &str) -> Entry {
        let mut v = vec![Entry::new("\u{E78B}", "New window", Own::Window(Place::Dir(d.into()))).key(key), Entry::new("\u{E756}", "Terminal", Own::Act(Act::In("Terminal", d.into())))];
        if self.a.prefs.code { for t in crate::tools::found() { v.push(Entry::new(t.glyph, t.name, Own::Act(Act::In(t.name, d.into())))) } }
        v.push(Entry::new("\u{EC50}", "Windows Explorer", Own::Act(Act::In("Windows Explorer", d.into()))));
        Entry::more("\u{E8A7}", "Open in", v)
    }
    fn pin(&self, d: &Path) -> Entry { let on = self.a.prefs.pins.iter().any(|p| p == d); Entry::new(if on { "\u{E77A}" } else { "\u{E718}" }, if on { "Unpin from the side" } else { "Pin to the side" }, Own::Cmd("pin")) }
    fn skip(&self, d: &Path) -> Entry { Entry::new("\u{E721}", if self.a.prefs.skip.iter().any(|p| colls::same(p, d)) { "Search in this folder again" } else { "Leave this folder out of the search" }, Own::Cmd("skip")) }
}
const MORE: &str = "\u{E712}";
fn last(whole: bool) -> Vec<Entry> { if whole { vec![Entry::gap(), Entry::new("\u{E946}", "Properties", Own::Props).key("Alt+Enter"), Entry::new("\u{E71D}", "Show more options", Own::Windows)] } else { vec![] } }

impl App {
    /// The list knows, and only for what is not in it the disk is asked.
    pub fn is_folder(&self, p: &Path) -> bool { self.rows().iter().find(|i| i.path == p).map_or_else(|| p.is_dir(), |i| i.dir) }
    /// One or more files or folders.
    fn about_files(&self, v: &[PathBuf]) -> (Vec<Entry>, Vec<Entry>) {
        let chosen = v == self.chosen();
        let m = Maker { a: self, chosen };
        let one = (v.len() == 1).then(|| v[0].as_path());
        let folders = if chosen { self.sel.iter().filter(|&&i| self.rows().get(i).is_some_and(|i| i.dir)).count() } else { v.iter().filter(|p| self.is_folder(p)).count() };
        let folder = one.filter(|_| folders == 1);
        let of = |k: Kind| folders == 0 && v.iter().all(|p| kind::of(&file_name(p)) == k);
        let (pics, drive) = (of(Kind::Picture), v.iter().any(|p| p.parent().is_none()));
        let strip = if chosen && !drive { [("cut", "\u{E8C6}", "Cut"), ("copy", "\u{E8C8}", "Copy"), ("rename", "\u{E8AC}", "Rename"), ("delete", "\u{E74D}", "Delete")].map(|(id, g, t)| m.said(id, g, t)).into() } else { vec![] };
        let mut o = vec![];
        if let Some(p) = one {
            o.push(Entry::new(if folder.is_some() { "\u{E838}" } else { "\u{E8E5}" }, "Open", Own::Open).key(if chosen { "Enter" } else { "" }));
            if folder.is_some() { o.push(m.places(p, if chosen { "Ctrl+Enter" } else { "" })); }
            else { o.push(Entry::new("\u{E7AC}", "Open with", Own::With)); }
            // In a list of files from many places it helps to know where this one lives.
            if folder.is_none() && self.here().is_none_or(|d| p.parent() != Some(&d) || self.hits.is_some()) { o.push(Entry::new("\u{E8DA}", "Show it in its folder", Own::Act(Act::Reach(p.into())))) }
        }
        if chosen && folders == 0 && v.iter().any(|p| tide_core::pack::opens(&p.to_string_lossy())) { o.push(m.cmd("unpack", "\u{E7B8}")) }
        o.push(Entry::gap());
        o.push(Entry::new("\u{E71B}", "Copy as path", Own::Act(Act::CopyPath)).key(&if chosen { cmds::key_of(&self.prefs, "copy-path") } else { String::new() }));
        if !drive {
            if chosen && self.other.is_some() { o.push(Entry::new("\u{E8AB}", "Move to the other side", Own::Side(true)).key("F6")); o.push(Entry::new("\u{F413}", "Copy to the other side", Own::Side(false)).key("Shift+F6")); }
            o.push(m.cmd("move-to", "\u{E8DE}"));
            o.push(m.cmd("copy-to", "\u{F413}"));
            o.push(m.cmd("stash", "\u{E7B8}"));
        }
        o.push(Entry::gap());
        if chosen && pics {
            let mut p = vec![m.cmd("turn-right", "\u{E7AD}"), m.cmd("turn-left", "\u{E7A7}"), m.cmd("convert", "\u{E744}")];
            if one.is_some() { p.extend([Entry::gap(), m.cmd("copy-picture", "\u{E8C8}"), m.cmd("picture-words", "\u{E8D2}")]) }
            o.push(Entry::more("\u{E8B9}", "Picture", p));
        }
        if let Some(d) = folder { o.push(m.pin(d)) }
        if chosen { let on = v.iter().all(|p| self.mark(p).is_some_and(|m| m.star)); o.push(m.said("star", if on { "\u{E735}" } else { "\u{E734}" }, if on { "Take the star away" } else { "Star" })) }
        if !drive { o.push(m.cmd("tag", "\u{E8EC}")) }
        if folders == v.len() {
            let to: Vec<Entry> = self.prefs.colls.iter().filter(|c| c.ask.is_empty() && !v.iter().all(|p| c.from.iter().any(|s| colls::same(&s.path, p)))).take(20).map(|c| { let e = Entry::new(colls::ICONS[c.icon % colls::ICONS.len()], "No name", Own::Into(c.id.clone())); if c.name.is_empty() { e } else { e.called(&c.name) } }).collect();
            if !to.is_empty() { o.push(Entry::more("\u{F168}", "Show in a collection", to)) }
        }
        let mut more = vec![];
        if !drive { if chosen { more.push(m.cmd("twice", "\u{E8C8}")) } more.push(m.cmd("zip", "\u{E7B8}")); if chosen { more.push(m.cmd("gather", "\u{E8F4}")) } more.push(Entry::gap()); }
        if chosen { more.push(m.cmd("copy-linux", "\u{E71B}")); if folders == 0 { more.push(m.cmd("copy-words", "\u{E8A5}")) } }
        if folder.is_some() { more.push(m.cmd("copy-tree", "\u{E8FD}")) }
        more.push(Entry::gap());
        if let Some(d) = folder { more.push(m.skip(d)) }
        more.push(m.cmd("who", "\u{E72E}"));
        o.push(Entry::more(MORE, "More from Tide", more));
        o.extend(last(true));
        (strip, tidy(o))
    }
    /// The empty room in a folder, a collection or another place.
    fn about_here(&self, d: Option<&Path>) -> Vec<Entry> {
        let m = Maker { a: self, chosen: true };
        let mut o = vec![];
        let now = self.view();
        let mut look: Vec<Entry> = View::ALL.into_iter().enumerate().filter(|v| v.1 != View::Board || self.prefs.code).map(|(i, w)| Entry::new("", w.name(), Own::Act(Act::View(w))).on(w == now).key(&cmds::key_of(&self.prefs, &format!("view{}", i + 1)))).collect();
        look.extend([Entry::gap(), m.cmd("grid", "\u{F0E2}"), m.cmd("columns", "\u{E9D5}"), m.cmd("hidden", "\u{E7B3}").on(self.prefs.hidden)]);
        o.push(Entry::more("\u{ECA5}", "View", look));
        if self.sheet() != Sheet::Time && self.place != Place::Home {
            let by = self.order();
            let mut v: Vec<Entry> = [(Sort::Name, "Name"), (Sort::Changed, "Date modified"), (Sort::Newest, "Date added"), (Sort::Kind, "Type"), (Sort::Largest, "Size"), (Sort::Ending, "File extension")].into_iter().map(|(s, n)| Entry::new("", n, Own::Order(s)).on(s == by)).collect();
            v.extend([Entry::gap(), m.cmd("reverse", "\u{E8CB}")]);
            o.extend([Entry::more("\u{E8CB}", "Sort by", v), m.cmd("groups", "\u{F168}")]);
        }
        o.push(m.said("refresh", "\u{E72C}", "Refresh"));
        if !self.sources().is_empty() {
            o.push(Entry::gap());
            if shell::clip_has_files() { o.push(m.said("paste", "\u{E77F}", "Paste")) }
            o.extend([m.cmd("new-folder", "\u{E8F4}"), m.cmd("new-text", "\u{E8A5}")]);
        }
        if let Some(d) = d {
            o.extend([Entry::gap(), m.places(d, &cmds::key_of(&self.prefs, "new-window"))]);
            o.push(m.said("copy-path", "\u{E71B}", "Copy as path"));
            o.push(m.pin(d));
            o.push(Entry::more(MORE, "More from Tide", vec![m.cmd("copy-linux", "\u{E71B}"), m.cmd("copy-tree", "\u{E8FD}"), Entry::gap(), m.skip(d)]));
            o.extend(last(true));
        }
        tidy(o)
    }
    /// A button that leads somewhere: a drive, a folder in the side bar, a collection, a tag.
    fn about_place(&self, p: &Place, pinned: bool) -> Vec<Entry> {
        let m = Maker { a: self, chosen: false };
        let mut o = vec![Entry::new("\u{E838}", "Open", Own::Act(Act::Go(p.clone())))];
        if !matches!(p, Place::Dir(_)) { o.push(Entry::new("\u{E78B}", "Open in a new window", Own::Window(p.clone()))) }
        match p {
            Place::Dir(d) => {
                o.push(m.places(d, ""));
                o.extend([Entry::gap(), Entry::new("\u{E71B}", "Copy as path", Own::Act(Act::CopyPath)), m.pin(d)]);
                if pinned { o.push(Entry::new("\u{E8AC}", "Another name here", Own::Called)); if self.prefs.called(d).is_some() { o.push(Entry::new("\u{E777}", "Its real name", Own::Real)) } }
                else if d.parent().is_some() { o.push(m.cmd("tag", "\u{E8EC}")) }
                o.push(Entry::more(MORE, "More from Tide", vec![m.cmd("copy-tree", "\u{E8FD}"), m.skip(d), m.cmd("who", "\u{E72E}")]));
                o.extend(last(true));
            }
            Place::Coll(id) => o.extend([Entry::gap(), Entry::new("\u{E8AC}", "Rename", Own::Act(Act::Coll(CollDo::Rename(id.clone())))), Entry::new("\u{E713}", "Folders and colours", Own::Folders(id.clone())), Entry::gap(), Entry::new("\u{E74D}", "Take it off the list", Own::Act(Act::Coll(CollDo::Remove(id.clone()))))]),
            Place::Tag(_) => o.extend([Entry::gap(), Entry::new("\u{E8EC}", "Change or remove tags", Own::Act(Act::Do("tags")))]),
            Place::Bin => o.extend([Entry::gap(), Entry::new("\u{E74D}", "Empty the Recycle Bin", Own::Cmd("empty-bin"))]),
            _ => {}
        }
        tidy(o)
    }
    /// What lies in the Recycle Bin.
    fn about_bin(&self) -> Vec<Entry> { vec![Entry::new("\u{E7A7}", "Put back", Own::Cmd("put-back")), Entry::gap(), Entry::new("\u{E74D}", "Delete for good", Own::Cmd("delete")).key("Delete")] }

    fn menu(&mut self, about: String, v: Vec<PathBuf>, back: Option<PathBuf>, strip: Vec<Entry>, rows: Vec<Entry>) {
        if rows.is_empty() { return; }
        self.read_up();
        let whole = rows.iter().any(|e| e.does == Does::Go(Own::Windows));
        self.stirred = false;
        self.bring(Panel::Menu(Menu { about, v, back, whole, strip, rows, open: None, at: None, tops: [0.0; 2], from: self.mouse, wish: None, grow: Spring::between(0.0, 1.0) }));
    }
    pub fn files_menu(&mut self, v: Vec<PathBuf>) {
        if v.is_empty() || v.iter().any(|p| unreal(p)) { return; }
        let (s, r) = self.about_files(&v);
        self.menu(many(&v), v, None, s, r)
    }
    pub fn here_menu(&mut self) { let d = self.here(); let r = self.about_here(d.as_deref()); let t = self.title(&self.place.clone()); self.menu(tr(&t).into_owned(), vec![], d, vec![], r) }
    pub fn place_menu(&mut self, p: Place, pinned: bool) {
        let r = self.about_place(&p, pinned);
        let t = self.title(&p);
        self.menu(tr(&t).into_owned(), if let Place::Dir(d) = &p { vec![d.clone()] } else { vec![] }, None, vec![], r)
    }
    pub fn bin_menu(&mut self) { let v = self.chosen(); if !v.is_empty() { let r = self.about_bin(); self.menu(many(&v), v, None, vec![], r) } }
    /// Something in the stash.
    pub fn stash_menu(&mut self, i: usize) {
        let Some(p) = self.stash.borrow().get(i).cloned() else { return };
        let r = tidy([vec![Entry::new("\u{E8DA}", "Show it in its folder", Own::Act(Act::Reach(p.clone()))), Entry::new("\u{E71B}", "Copy as path", Own::Act(Act::CopyPath)), Entry::gap(), Entry::new("\u{E711}", "Take it out of the stash", Own::Act(Act::StashDrop(i))), Entry::new("\u{E894}", "Empty the stash", Own::Act(Act::StashClear))], last(true)].concat());
        self.menu(file_name(&p), vec![p], None, vec![], r)
    }
    /// The words of the file that is shown.
    pub fn words_menu(&mut self) {
        let m = Maker { a: self, chosen: true };
        let mut r = vec![];
        if self.read.span().is_some() { r.push(Entry::new("\u{E8C8}", "Copy", Own::Words).key("Ctrl+C")) }
        r.extend([m.cmd("copy-words", "\u{E8A5}"), m.said("find", "\u{E721}", "Find in it"), Entry::gap(), m.said("big", "\u{E740}", "Large, and back")]);
        if matches!(&self.look, Some((_, Seen::Text(_)))) { r.push(m.cmd("plain", "\u{E8D2}").on(self.prefs.plain)) }
        self.menu(tr("Preview").into_owned(), vec![], None, vec![], tidy(r))
    }
    /// Shift with the right click asks for the menu of Windows right away.
    pub fn natively(&mut self) -> Option<After> { match &self.panel { Some(Panel::Menu(m)) if m.whole => { let r = After::Menu(m.v.clone(), m.back.clone()); self.panel = None; Some(r) } _ => None } }

    /// "Rename" in the menu of Windows.
    pub fn rename_these(&mut self, v: &[PathBuf]) { if v.len() > 1 && v == self.chosen() { self.many() } else if v.len() == 1 && self.rows().iter().any(|r| r.path == v[0]) { self.start_rename(&v[0]) } else { self.say("Open the folder it is in to rename it") } }
    pub fn menu_do(&mut self, s: Spot) -> After {
        let Some(Panel::Menu(m)) = &mut self.panel else { return After::None };
        match m.entry(s).map(|e| e.does.clone()) {
            Some(Does::More(_)) => { let keys = !self.stirred; (m.open, m.wish, m.tops[1]) = (Some(s.1), None, 0.0); m.at = Some(if keys { (2, 0) } else { s }); After::None }
            Some(Does::Go(o)) => self.menu_goes(o),
            _ => After::None,
        }
    }
    pub fn menu_goes(&mut self, o: Own) -> After {
        let Some(Panel::Menu(m)) = self.panel.take() else { return After::None };
        self.does(o, m.v, m.back)
    }
    /// Does what was picked, to what was clicked.
    pub fn does(&mut self, w: Own, v: Vec<PathBuf>, back: Option<PathBuf>) -> After {
        let chosen = v.is_empty() || v == self.chosen();
        if chosen && !v.is_empty() { self.meant = true; }
        let one = v.first().cloned().or(back.clone());
        match (w, one) {
            (Own::Window(p), _) => return After::New(p, None),
            (Own::Windows, _) => return After::Menu(v, back),
            (Own::Words, _) => { self.peeking = true; self.read_key(0x43, true, false); }
            (Own::Order(s), _) => if self.order() != s { self.order_by(s) },
            (Own::Act(Act::CopyPath), Some(one)) => self.copy_paths(if v.is_empty() { std::slice::from_ref(&one) } else { &v }),
            (Own::Act(Act::In("Windows Explorer", d)), _) => { crate::takeover::leave_be(); crate::takeover::explorer(Some(&d)); }
            (Own::Act(Act::Do("tags")), _) => self.tag_list(),
            (Own::Folders(id), _) => { self.setting = None; self.setup(Some(Sec::Colls)); self.opened = Some(id) }
            (Own::Act(a), _) => return self.act(a, false, false),
            (Own::Cmd(id @ ("empty-bin" | "put-back")), _) => return self.run(id),
            (Own::Open, Some(p)) => if let (true, Some(i)) = (chosen, self.sel.first().copied()) { self.open_at(i) } else if self.is_folder(&p) { self.go(Place::Dir(p), None) } else { self.work.push(Job::Open(p)) },
            (Own::With, Some(p)) => return After::With(p),
            (Own::Props, Some(p)) => return After::Props(if v.is_empty() { vec![p] } else { v }),
            (Own::Side(cut), _) => self.send(v, cut),
            (Own::Into(id), _) => self.add_folders(&id, v, false),
            (Own::Called, Some(p)) => {
                let old = self.prefs.called(&p).cloned().unwrap_or_else(|| file_name(&p));
                self.ask("What to call it here", "Only in the side bar. The folder keeps its name. Leave it empty for the real one.", Some(&old), "Keep", move |a, t| { if t.is_empty() || t == file_name(&p) { a.prefs.label.remove(&p); } else { a.prefs.label.insert(p.clone(), t.into()); } a.prefs.save(); After::None });
            }
            (Own::Real, Some(p)) => { self.prefs.label.remove(&p); self.prefs.save() }
            (Own::Cmd("new-folder"), Some(d)) if v.is_empty() => self.work.push(Job::Op(Op::Folder(d))),
            (Own::Cmd("new-text"), Some(d)) if v.is_empty() => self.work.push(Job::Op(Op::Text(d))),
            (Own::Cmd("pin"), Some(d)) => self.pin(d),
            (Own::Cmd("skip"), Some(d)) => self.skip(d),
            (Own::Cmd("copy-tree"), Some(d)) => self.copy_tree(d),
            (Own::Cmd(id), _) if chosen => return self.run(id),
            (Own::Cmd(id @ ("move-to" | "copy-to")), _) => self.move_to(v, id == "move-to"),
            (Own::Cmd("stash"), _) => self.stash_add(v),
            (Own::Cmd("zip"), _) => self.zip(v),
            (Own::Cmd("who"), _) => self.who_holds(v),
            (Own::Cmd("tag"), _) => self.tags(v),
            _ => {}
        }
        After::None
    }
    pub fn menu_key(&mut self, k: u16, ctrl: bool, shift: bool, alt: bool) -> After {
        self.stirred = false;
        let Some(Panel::Menu(m)) = &mut self.panel else { return After::None };
        let at = m.at;
        match k {
            _ if ctrl || alt => if let Some(o) = cmds::chord(k, ctrl, shift, alt).and_then(|c| m.by_key(&c)) { return self.menu_goes(o); },
            0x1B | 0x25 if at.is_some_and(|a| a.0 == 2) => { m.at = m.open.map(|i| (1, i)); m.open = None }
            0x1B | 0x5D | 0x79 => return self.shut(),
            0x28 | 0x09 if !shift => m.at = m.step(true),
            0x26 | 0x09 => m.at = m.step(false),
            0x24 | 0x23 => { let p = at.map_or(1, |a| a.0.max(1)); let v: Vec<usize> = m.part(p).iter().enumerate().filter(|e| e.1.does != Does::Gap).map(|e| e.0).collect(); m.at = if k == 0x24 { v.first() } else { v.last() }.map(|&i| (p, i)) }
            0x25 | 0x27 if at.is_some_and(|a| a.0 == 0) => { let n = m.strip.len(); m.at = at.map(|a| (0, if k == 0x27 { (a.1 + 1) % n } else { (a.1 + n - 1) % n })) }
            0x27 => if let Some(s) = at.filter(|s| matches!(m.entry(*s).map(|e| &e.does), Some(Does::More(_)))) { return self.menu_do(s) },
            0x0D | 0x20 => if let Some(s) = at { self.ate = k == 0x20; return self.menu_do(s) },
            _ => if let Some(o) = cmds::chord(k, ctrl, shift, alt).and_then(|c| m.by_key(&c)) { return self.menu_goes(o); },
        }
        After::None
    }
    pub fn menu_char(&mut self, c: char) { self.stirred = false; if let Some(Panel::Menu(m)) = &mut self.panel { if let Some(s) = m.letter(c) { m.at = Some(s) } } }
}
impl Menu {
    pub fn wheel(&mut self, d: f32) { let p = self.at.is_some_and(|a| a.0 == 2) as usize; self.tops[p] = (self.tops[p] - d * ROW * 2.0).max(0.0) }
}

/// How wide the lines need it.
fn wide(v: &V, l: &[Entry], least: f32, w: f32) -> f32 {
    let most = l.iter().map(|e| v.g.width(&e.text, Font::Text) + if e.key.is_empty() { 0.0 } else { v.g.width(&tr(&e.key), Font::Small) + 26.0 } + if matches!(e.does, Does::More(_)) { 26.0 } else { 0.0 }).fold(0.0, f32::max);
    (most + 74.0).clamp(least, least.max(400.0)).min(w - 16.0)
}
fn lines(v: &mut V, a: &App, m: &mut Menu, part: u8, r: Rect, hides: Option<Rect>) -> Option<Spot> {
    let list = m.part(part).to_vec();
    let all: f32 = list.iter().map(Entry::high).sum();
    let body = r.pad(0.0, 7.0);
    let k = part as usize - 1;
    if let (Some((p, i)), false) = (m.at, a.stirred) { if p == part { let (y, h) = (list[..i].iter().map(Entry::high).sum::<f32>(), list[i].high()); m.tops[k] = m.tops[k].min(y).max(y + h - body.h); } }
    m.tops[k] = m.tops[k].clamp(0.0, (all - body.h).max(0.0));
    let mut y = body.y - m.tops[k];
    let mut on = None;
    v.g.clip(body, || for (i, e) in list.iter().enumerate() {
        let b = rect(r.x + 7.0, y, r.w - 14.0, e.high());
        y += e.high();
        if b.bottom() < body.y || b.y > body.bottom() { continue; }
        if e.does == Does::Gap { v.g.fill(rect(b.x + 9.0, b.y + 4.0, b.w - 18.0, 1.0), 0.0, v.s.a(1.3)); continue; }
        if a.stirred && v.over(b.clip(&body)) && !hides.is_some_and(|h| v.over(h)) { on = Some((part, i)); }
        let lit = on.or(m.at) == Some((part, i)) || part == 1 && m.open == Some(i);
        if lit { v.g.fill(b.pad(0.0, 1.0), 9.0, v.s.a(1.3)); }
        v.g.text(e.glyph, Font::Glyph, rect(b.x + 10.0, b.y, 20.0, b.h), Side::Left, if lit { v.t } else { v.d });
        if e.on == Some(true) { v.g.text("\u{E73E}", Font::Glyph, if e.glyph.is_empty() { rect(b.x + 10.0, b.y, 20.0, b.h) } else { rect(b.right() - 30.0, b.y, 20.0, b.h) }, Side::Left, v.acc); }
        let mut end = b.right() - 11.0;
        if matches!(e.does, Does::More(_)) { v.g.text("\u{E76C}", Font::Glyph, rect(end - 14.0, b.y, 14.0, b.h), Side::Right, v.d); end -= 22.0; }
        else if !e.key.is_empty() { let key = tr(&e.key).into_owned(); let kw = v.g.width(&key, Font::Small); v.g.text(&key, Font::Small, rect(end - kw - 1.0, b.y, kw + 1.0, b.h), Side::Right, v.d); end -= kw + 14.0; }
        v.g.text(&e.text, Font::Text, rect(b.x + 38.0, b.y, end - b.x - 38.0, b.h), Side::Left, v.t);
        v.role(b.clip(&body), Act::Panel(On::Entry(part, i)), &e.text, e.on.map_or(Role::Button, Role::Switch));
    });
    // More lies above or below.
    if all > body.h + 1.0 { let t = (body.h * body.h / all).max(24.0); v.g.fill(rect(r.right() - 5.0, body.y + (body.h - t) * m.tops[k] / (all - body.h), 3.0, t), 1.5, v.d.a(0.5)); }
    on
}
pub fn draw(a: &mut App, v: &mut V, m: &mut Menu, w: f32, h: f32) {
    shade(v, w, h, 0.0);
    let strip = if m.strip.is_empty() { 0.0 } else { STRIP };
    // All four words of the strip can be read, in every language.
    let least = m.strip.iter().map(|e| v.g.width(&e.text, Font::Small) + 12.0).fold(0.0, f32::max) * m.strip.len() as f32 + 14.0;
    let rw = wide(v, &m.rows, if strip > 0.0 { least.clamp(292.0, 440.0) } else { 232.0 }, w);
    let all = m.rows.iter().map(Entry::high).sum::<f32>() + 14.0 + strip;
    let high = all.min(h - 16.0);
    // Beside the pointer, and on its other side where there is no room.
    let r = rect((m.from.0 + 2.0).min(w - rw - 8.0).max(8.0), if m.from.1 + high + 8.0 <= h { m.from.1 + 2.0 } else if m.from.1 - high >= 8.0 { m.from.1 - high } else { h - high - 8.0 }, rw, high);
    // Where the lines beside one of these stand.
    let under = m.open.map(|i| {
        let l = m.under();
        let sw = wide(v, l, 200.0, w);
        let sh = (l.iter().map(Entry::high).sum::<f32>() + 14.0).min(h - 16.0);
        let y = r.y + strip + m.rows[..i].iter().map(Entry::high).sum::<f32>() - m.tops[0];
        let x = if r.right() + sw <= w - 4.0 { r.right() - 5.0 } else if r.x - sw >= 4.0 { r.x - sw + 5.0 } else { w - sw - 8.0 };
        rect(x, y.min(h - sh - 8.0).max(8.0), sw, sh)
    });
    let k = m.grow.x.clamp(0.0, 1.0);
    let shows = rect(r.x - 16.0, r.y - 16.0, r.w + 32.0, (r.h + 32.0) * (0.4 + 0.6 * k));
    let mut on = v.g.clip(shows, || {
        sheet(v, a, r);
        let mut on = None;
        if strip > 0.0 {
            let cw = (r.w - 14.0) / m.strip.len() as f32;
            for (i, e) in m.strip.iter().enumerate() {
                let b = rect(r.x + 7.0 + i as f32 * cw, r.y + 7.0, cw, STRIP - 10.0);
                if a.stirred && v.over(b) && !under.is_some_and(|u| v.over(u)) { on = Some((0, i)); }
                let lit = on.or(m.at) == Some((0, i));
                if lit { v.g.fill(b.pad(1.0, 0.0), 10.0, v.s.a(1.3)); }
                let c = if lit { v.t } else { v.d };
                v.g.text(e.glyph, Font::Glyph, rect(b.x, b.y + 4.0, b.w, 22.0), Side::Mid, c);
                v.g.text(&e.text, Font::Small, rect(b.x + 3.0, b.y + 25.0, b.w - 6.0, 18.0), Side::Mid, c);
                v.named(b, Act::Panel(On::Entry(0, i)), &e.text);
                v.tip(b, &e.text, &e.key);
            }
            v.g.fill(rect(r.x + 16.0, r.y + STRIP + 1.0, r.w - 32.0, 1.0), 0.0, v.s.a(1.3));
        }
        lines(v, a, m, 1, rect(r.x, r.y + strip, r.w, r.h - strip), under).or(on)
    });
    if let Some(u) = under { sheet(v, a, u); on = lines(v, a, m, 2, u, None).or(on); }
    let Some(on) = on else { return };
    m.at = Some(on);
    // The lines beside open by themselves when the pointer rests, and a hand on its way to them may cross others.
    let want = match on { (1, i) => matches!(m.rows[i].does, Does::More(_)).then_some(i), (0, _) => None, _ => m.open };
    if want == m.open { m.wish = None; return; }
    let since = match m.wish { Some((x, t)) if x == want => t, _ => { let t = Instant::now(); m.wish = Some((want, t)); t } };
    let wait = Duration::from_millis(if m.open.is_none() { 110 } else { 280 });
    if since.elapsed() >= wait { (m.open, m.wish, m.tops[1]) = (want, None, 0.0); a.soon(1) } else { a.soon((wait - since.elapsed()).as_millis() as u32 + 1) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(t: &str) -> Entry { if t == "-" { Entry::gap() } else { Entry { glyph: "", text: t.into(), key: String::new(), on: None, does: Does::Go(Own::Open) } } }
    fn m(strip: &[&str], rows: &[&str]) -> Menu {
        let mut rows: Vec<Entry> = rows.iter().map(|t| e(t)).collect();
        for r in &mut rows { if r.text == "More from Tide" { r.does = Does::More(vec![e("one").key("Ctrl+1"), e("two")]) } }
        Menu { about: String::new(), v: vec![], back: None, whole: false, strip: strip.iter().map(|t| e(t)).collect(), rows, open: None, at: None, tops: [0.0; 2], from: (0.0, 0.0), wish: None, grow: Spring::at(1.0) }
    }
    #[test]
    fn no_needless_lines() {
        let t = |v: &[&str]| tidy(v.iter().map(|t| e(t)).collect()).iter().map(|e| if e.does == Does::Gap { "-".to_string() } else { e.text.clone() }).collect::<Vec<_>>().join("");
        assert_eq!((t(&["-", "-", "a", "-", "-", "b", "-"]), t(&["-"]), t(&[])), ("a-b".into(), String::new(), String::new()));
    }
    #[test]
    fn the_keys_go_round_and_never_rest_on_a_line_between() {
        let mut x = m(&["cut", "copy"], &["Open", "-", "Stash", "More from Tide"]);
        let mut seen = vec![];
        for _ in 0..5 { x.at = x.step(true); seen.push(x.at.unwrap()); }
        assert_eq!(seen, [(1, 0), (1, 2), (1, 3), (0, 0), (1, 0)]);
        x.at = x.step(false);
        assert_eq!(x.at, Some((0, 0)));
        x.at = Some((0, 1));
        assert_eq!((x.step(true), x.step(false)), (Some((1, 0)), Some((1, 3))));
        (x.open, x.at) = (Some(3), Some((2, 1)));
        assert_eq!((x.step(true), x.step(false)), (Some((2, 0)), Some((2, 0))));
        assert_eq!(m(&[], &[]).step(true), None);
    }
    #[test]
    fn a_letter_and_a_key_find_their_line() {
        let mut x = m(&[], &["Open", "-", "Move", "More from Tide"]);
        x.at = x.letter('m');
        assert_eq!(x.at, Some((1, 2)));
        x.at = x.letter('M');
        assert_eq!(x.at, Some((1, 3)));
        assert_eq!((x.letter('m'), x.letter('q')), (Some((1, 2)), None));
        assert!(x.by_key("Ctrl+1").is_some() && x.by_key("Ctrl+2").is_none(), "also one that lies under another line");
    }
}
