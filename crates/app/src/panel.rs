//! What comes up over the window for a moment: lists to pick from, one question, and the sheets for a plan,
//! converting and the tour. All of them work from the keyboard alone.
use crate::app::*;
use crate::cmds;
use crate::colls::{self, Coll};
use crate::gfx::*;
use crate::lang::tr;
use crate::locks::Holder;
use crate::prefs::{By, Field, FIELDS};
use crate::set::CollDo;
use crate::shell::{self, Done, Op};
use crate::view::V;
use crate::work::{Job, Place};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use tide_core::dir::{self, size_words, Item};
use tide_core::{marks, now, paths, rules};

pub type Hand = Rc<dyn Fn(&mut App) -> After>;
#[derive(Clone)]
pub struct Line { pub glyph: String, pub text: String, pub note: String, pub dot: Option<u32>, pub on: Option<bool>, /// The list stays, for the next one.
    pub stay: bool, /// The text is a name of a file or a person's own words.
    pub own: bool, pub go: Hand }
impl Line {
    pub fn new(glyph: &str, text: impl Into<String>, go: impl Fn(&mut App) -> After + 'static) -> Line { Line { glyph: glyph.into(), text: text.into(), note: String::new(), dot: None, on: None, stay: false, own: false, go: Rc::new(go) } }
    pub fn note(mut self, n: impl Into<String>) -> Line { self.note = n.into(); self }
    pub fn own(mut self) -> Line { self.own = true; self }
    pub fn on(mut self, on: bool) -> Line { self.on = Some(on); self.stay = true; self }
    pub fn dot(mut self, c: u32) -> Line { self.dot = Some(c); self }
    fn words(&self) -> String { if self.own { self.text.clone() } else { tr(&self.text).into_owned() } }
}
pub struct List { pub id: &'static str, title: String, hint: String, pub edit: Edit, make: Rc<dyn Fn(&mut App, &str) -> Vec<Line>>, pub lines: Vec<Line>, /// Found a moment later.
    pub extra: Vec<Line>, pub at: usize, top: usize, from: Option<(f32, f32)>, fits: usize }
impl List {
    pub fn line(&self, i: usize) -> Option<&Line> { self.lines.iter().chain(&self.extra).nth(i) }
    /// What it is for.
    pub fn heading(&self) -> &str { if self.title.is_empty() { &self.hint } else { &self.title } } }
pub struct Ask { pub title: String, pub help: String, pub edit: Option<Edit>, pub go: String, pub done: Rc<dyn Fn(&mut App, &str) -> After> }
pub enum Sheet {
    Plan { title: String, help: String, rows: Vec<(String, String)>, go: String, done: Hand, top: usize },
    Locked { files: Vec<PathBuf>, by: Option<Vec<Holder>>, asking: bool },
    Convert { files: Vec<PathBuf>, size: usize, kind: usize, place: bool },
    Tour(usize),
}
pub enum Panel { List(List), Ask(Ask), Sheet(Sheet), Menu(crate::menu::Menu) }
/// What can be clicked on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum On { Shade, Body, Line(usize), Go, No, Pick(u8, usize), Step(i32), Entry(u8, usize) }

const SIZES: [(&str, Option<u32>); 6] = [("As it is", None), ("4096", Some(4096)), ("2560", Some(2560)), ("1920", Some(1920)), ("1280", Some(1280)), ("640", Some(640))];
const KINDS: [&str; 3] = ["As it is", "JPG", "PNG"];
pub const STEPS: usize = 5;
const TOUR: [(&str, &str); STEPS] = [
    ("Type, and it is found", "Any letter searches every drive at once. Try “pdf last week”, “over 1 GB” or “inside: invoice” to look inside files."),
    ("Look without opening", "Choose a file and it shows itself on the right: pictures, films, PDFs, tables, code and zips. Space makes it large."),
    ("Everything has one box", "Ctrl+Shift+P opens a box with everything Tide can do, each with its key. Whatever you forget, it is there."),
    ("Eight ways to look", "The small drawing at the top right changes the view: a list, columns, two folders side by side, a picture wall, a timeline."),
    ("Nothing is lost", "Ctrl+Z takes things back, also many at once, and deleting goes to the Recycle Bin. The wheel at the top has all settings. Windows itself is not changed until you say so there."),
];

pub fn file_name(p: &Path) -> String { p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().trim_end_matches('\\').into()) }
pub fn many(v: &[PathBuf]) -> String { if v.len() == 1 { file_name(&v[0]) } else { format!("{} items", v.len()) } }

impl App {
    /// What stands on the panel now, for checks.
    pub fn panel_words(&self) -> String {
        match &self.panel {
            None => "none".into(),
            Some(Panel::List(l)) => format!("list {} {:?}: {}", l.id, l.title, l.lines.iter().chain(&l.extra).map(|x| if x.note.is_empty() { x.text.clone() } else { format!("{} ({})", x.text, x.note) }).collect::<Vec<_>>().join(" | ")),
            Some(Panel::Menu(m)) => m.words(),
            Some(Panel::Ask(q)) => format!("ask {:?} {:?} [{}] {}", q.title, q.help, q.edit.as_ref().map(|e| e.text()).unwrap_or_default(), q.go),
            Some(Panel::Sheet(s)) => match s {
                Sheet::Plan { title, help, rows, .. } => format!("plan {title:?} {help:?}: {}", rows.iter().map(|r| format!("{} -> {}", r.0, r.1)).collect::<Vec<_>>().join(" | ")),
                Sheet::Locked { by, .. } => format!("locked {:?}", by.as_ref().map(|b| b.len())),
                Sheet::Convert { files, size, kind, place } => format!("convert {} {size} {kind} {place}", files.len()),
                Sheet::Tour(n) => format!("tour {n}"),
            },
        }
    }
    pub fn list(&mut self, id: &'static str, title: &str, hint: &str, from: Option<(f32, f32)>, make: impl Fn(&mut App, &str) -> Vec<Line> + 'static) {
        let make: Rc<dyn Fn(&mut App, &str) -> Vec<Line>> = Rc::new(make);
        self.bring(Panel::List(List { id, title: title.into(), hint: hint.into(), edit: Edit::default(), make: make.clone(), lines: vec![], extra: vec![], at: 0, top: 0, from, fits: 12 }));
        self.relist(false);
    }
    /// Brings something up over the window. Nothing that was pressed or pointed at before is about this.
    pub fn bring(&mut self, p: Panel) { self.turn += 1; (self.press, self.late) = (None, None); self.hot.clear(); self.panel = Some(p); }
    /// Like `later`, for an answer that comes up as a question. It is dropped when something else came up meanwhile, and keys that were
    /// on their way to the window don't answer it.
    fn asked<R: Send + 'static>(&mut self, f: impl FnOnce(&std::sync::Arc<crate::work::Work>) -> R + Send + 'static, then: impl FnOnce(&mut App, R) + Send + 'static) {
        self.turn += 1;
        let t = self.turn;
        self.work.later(f, move |a, r| if a.turn == t && a.panel.is_none() { then(a, r); if a.panel.is_some() { a.late = Some(Instant::now()) } });
    }
    /// Makes the lines again, for other words or after one of them changed something.
    pub fn relist(&mut self, keep: bool) {
        let Some(Panel::List(l)) = &self.panel else { return };
        let (make, t) = (l.make.clone(), l.edit.text());
        let all = make(self, &t);
        let low: Vec<String> = t.to_lowercase().split_whitespace().map(String::from).collect();
        let mut v: Vec<(i32, Line)> = all.into_iter().filter_map(|l| {
            let w = l.words().to_lowercase();
            // Words that stand at the beginning say most. In another language the English ones still find it.
            let t = format!("{w} {} {}", l.text.to_lowercase(), l.note.to_lowercase());
            if !low.iter().all(|q| t.contains(q.as_str())) { return None; }
            Some((low.iter().map(|q| if w.starts_with(q.as_str()) { 3 } else if w.split(' ').any(|x| x.starts_with(q.as_str())) { 2 } else { 0 }).sum(), l))
        }).collect();
        if !low.is_empty() { v.sort_by_key(|x| -x.0); }
        if let Some(Panel::List(l)) = &mut self.panel {
            let at = l.line(l.at).map(|x| (x.text.clone(), x.note.clone()));
            let had: Vec<String> = l.lines.iter().map(|x| x.text.clone()).collect();
            l.lines = v.into_iter().map(|x| x.1).collect();
            // Other lines stand there now, so a press on the old ones means none of them.
            if !had.iter().eq(l.lines.iter().map(|x| &x.text)) { self.press = None; self.hot.clear(); }
            if !keep { l.at = 0; l.top = 0; l.extra.clear(); }
            else if let Some(i) = l.lines.iter().chain(&l.extra).position(|x| at.as_ref().is_some_and(|a| *a == (x.text.clone(), x.note.clone()))) { l.at = i }
            l.at = l.at.min((l.lines.len() + l.extra.len()).saturating_sub(1));
        }
    }
    pub fn ask(&mut self, title: &str, help: &str, text: Option<&str>, go: &str, done: impl Fn(&mut App, &str) -> After + 'static) {
        self.bring(Panel::Ask(Ask { title: title.into(), help: help.into(), edit: text.map(|t| { let mut e = Edit::new(t); e.from = 0; e }), go: go.into(), done: Rc::new(done) }));
    }
    pub fn plan(&mut self, title: &str, help: &str, rows: Vec<(String, String)>, go: &str, done: impl Fn(&mut App) -> After + 'static) { self.bring(Panel::Sheet(Sheet::Plan { title: title.into(), help: help.into(), rows, go: go.into(), done: Rc::new(done), top: 0 })); }
    pub fn shut(&mut self) -> After {
        if matches!(self.panel, Some(Panel::Sheet(Sheet::Tour(_)))) && !self.prefs.toured {
            self.set("toured", "yes", true);
            if crate::install::passing_by() {
                self.ask("Keep Tide on this PC?", "It goes into the Start menu and the list of installed apps, where it can be removed again. No administrator is needed, and folders stay with Windows Explorer until you say so.", None, "Install", |a, _| { a.settle_in(); After::None });
                return After::None;
            }
        }
        self.panel = None;
        After::None
    }
    fn run_line(&mut self, i: usize) -> After {
        let Some(Panel::List(l)) = &mut self.panel else { return After::None };
        let n = l.lines.len();
        let Some(x) = (if i < n { l.lines.get(i) } else { l.extra.get(i - n) }).cloned() else { return After::None };
        l.at = i;
        if x.stay { let r = (x.go)(self); self.relist(true); return r; }
        self.panel = None;
        (x.go)(self)
    }
    pub fn panel_do(&mut self, o: On) -> After {
        if matches!(o, On::Go) && self.late.is_some_and(|t| t.elapsed().as_millis() < 500) { return After::None; }
        match (o, &mut self.panel) {
            (On::Shade | On::No, _) => return self.shut(),
            (On::Line(i), _) => return self.run_line(i),
            (On::Entry(p, i), _) => return self.menu_do((p, i)),
            (On::Go, Some(Panel::Ask(q))) => { let (d, t) = (q.done.clone(), q.edit.as_ref().map(|e| e.text()).unwrap_or_default()); self.panel = None; return d(self, t.trim()); }
            (On::Go, Some(Panel::Sheet(Sheet::Plan { done, .. }))) => { let d = done.clone(); self.panel = None; return d(self); }
            (On::Go, Some(Panel::Sheet(Sheet::Locked { files, by: Some(by), asking }))) => {
                *asking = true;
                let (by, f): (Vec<Holder>, _) = (by.iter().filter(|h| h.can_ask).cloned().collect(), files.clone());
                let t = self.turn;
                self.work.later(move |_| { let r = crate::locks::ask_to_close(&by, Duration::from_secs(12)); (r, crate::locks::who(&f)) }, move |a, (r, by)| {
                    if a.turn != t { if let Err(e) = r { a.say(&e) } return; }
                    if let Some(Panel::Sheet(Sheet::Locked { by: b, asking, .. })) = &mut a.panel { *asking = false; let free = by.is_empty(); *b = Some(by); if free { a.panel = None; a.say("The file is free now"); return; } }
                    if let Err(e) = r { a.say(&e) }
                });
            }
            (On::Pick(0, i), Some(Panel::Sheet(Sheet::Convert { size, .. }))) => *size = i,
            (On::Pick(1, i), Some(Panel::Sheet(Sheet::Convert { kind, .. }))) => *kind = i,
            (On::Pick(2, _), Some(Panel::Sheet(Sheet::Convert { place, .. }))) => *place = !*place,
            (On::Go, Some(Panel::Sheet(Sheet::Convert { files, size, kind, place }))) => { let x = (files.clone(), SIZES[*size].1, *kind, *place); self.panel = None; self.converted(x.0, x.1, x.2, x.3) }
            (On::Go | On::Step(1), Some(Panel::Sheet(Sheet::Tour(n)))) => if *n + 1 < STEPS { *n += 1 } else { return self.shut() },
            (On::Step(_), Some(Panel::Sheet(Sheet::Tour(n)))) => *n = n.saturating_sub(1),
            _ => {}
        }
        After::None
    }
    /// `None`: nothing is up, so the key is about the window.
    pub fn panel_key(&mut self, k: u16, ctrl: bool, shift: bool, alt: bool) -> Option<After> {
        if matches!(self.panel, Some(Panel::Menu(_))) { return Some(self.menu_key(k, ctrl, shift, alt)); }
        match self.panel.as_mut()? {
            Panel::List(l) => {
                let n = l.lines.len() + l.extra.len();
                match k {
                    0x1B => return Some(self.shut()),
                    0x0D => { let i = l.at; return Some(self.run_line(i)) }
                    0x28 | 0x09 if !shift && n > 0 => l.at = (l.at + 1) % n,
                    0x26 | 0x09 if n > 0 => l.at = (l.at + n - 1) % n,
                    0x22 => l.at = (l.at + l.fits).min(n.saturating_sub(1)),
                    0x21 => l.at = l.at.saturating_sub(l.fits),
                    0x56 if ctrl => { if let Some(t) = shell::clip_text(None) { l.edit.put(t.lines().next().unwrap_or("")); self.relist(false) } }
                    _ => { let was = l.edit.text(); l.edit.key(k, ctrl, shift); if l.edit.text() != was { self.relist(false) } }
                }
            }
            Panel::Menu(_) => {}
            Panel::Ask(q) => match k { 0x1B => return Some(self.shut()), 0x0D => return Some(self.panel_do(On::Go)), 0x56 if ctrl => { if let (Some(t), Some(e)) = (shell::clip_text(None), &mut q.edit) { e.put(&t.lines().collect::<Vec<_>>().join(" ")) } } _ => { if let Some(e) = &mut q.edit { e.key(k, ctrl, shift); } } },
            Panel::Sheet(s) => match (k, s) {
                (0x1B, _) => return Some(self.shut()),
                (0x0D, _) => return Some(self.panel_do(On::Go)),
                (0x25 | 0x26, Sheet::Tour(_)) => return Some(self.panel_do(On::Step(-1))),
                (0x27 | 0x28, Sheet::Tour(_)) => return Some(self.panel_do(On::Step(1))),
                (0x26 | 0x28 | 0x21 | 0x22, Sheet::Plan { rows, top, .. }) => { let d = match k { 0x26 => -1i64, 0x28 => 1, 0x21 => -10, _ => 10 }; *top = (*top as i64 + d).clamp(0, rows.len().saturating_sub(4) as i64) as usize }
                _ => {}
            },
        }
        Some(After::None)
    }
    pub fn panel_char(&mut self, c: char) -> bool {
        match &mut self.panel {
            None => return false,
            Some(Panel::List(l)) => { l.edit.put(&c.to_string()); self.relist(false) }
            Some(Panel::Ask(q)) => if let Some(e) = &mut q.edit { e.put(&c.to_string()) },
            Some(Panel::Sheet(_)) => {}
            Some(Panel::Menu(_)) => self.menu_char(c),
        }
        true
    }
    pub fn panel_wheel(&mut self, d: f32) -> bool {
        match &mut self.panel {
            None => return false,
            Some(Panel::Menu(m)) => m.wheel(d),
            Some(Panel::List(l)) => { let n = l.lines.len() + l.extra.len(); l.top = (l.top as f32 - d * 3.0).clamp(0.0, n.saturating_sub(l.fits) as f32) as usize; l.at = l.at.clamp(l.top, (l.top + l.fits).saturating_sub(1)).min(n.saturating_sub(1)) }
            Some(Panel::Sheet(Sheet::Plan { rows, top, .. })) => *top = (*top as f32 - d * 3.0).clamp(0.0, rows.len().saturating_sub(4) as f32) as usize,
            _ => {}
        }
        true
    }

    // ---- the lists ----
    pub fn command_box(&mut self) {
        self.list("box", "", "What do you want to do?", None, |a, t| {
            let mut v: Vec<Line> = cmds::CMDS.iter().filter(|c| c.id != "box" && (a.prefs.code || !matches!(c.id, "terminal" | "editor" | "t3" | "projects" | "view7")) && (c.id != "agents" || a.prefs.makers)).map(|c| { let id = c.id; Line::new("", c.name, move |a| a.run(id)).note(cmds::key_of(&a.prefs, c.id)) }).collect();
            if t.trim().chars().count() > 1 {
                for p in a.prefs.recent.clone().into_iter().take(12) { let q = p.clone(); v.push(Line::new("\u{E8B7}", file_name(&p), move |a| { a.go(Place::Dir(q.clone()), None); After::None }).note(p.to_string_lossy()).own()); }
                for c in &a.prefs.colls { let id = c.id.clone(); v.push(Line::new(colls::ICONS[c.icon % colls::ICONS.len()], c.name.clone(), move |a| { a.go(Place::Coll(id.clone()), None); After::None }).own()); }
            }
            v
        });
    }
    pub fn folder_line(p: PathBuf, go: impl Fn(&mut App, PathBuf) -> After + 'static) -> Line { let q = p.clone(); Line::new("\u{E8B7}", file_name(&p), move |a| go(a, q.clone())).note(p.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default()).own() }
    /// The folders used last that are still there.
    pub fn recent_now(&self, n: usize) -> Vec<PathBuf> { self.prefs.recent.iter().filter(|p| self.work.there(p)).take(n).cloned().collect() }
    pub fn recents(&mut self) { self.list("recent", "Recent folders", "Find one", None, |a, _| a.recent_now(20).into_iter().map(|p| App::folder_line(p, |a, p| { a.go(Place::Dir(p), None); After::None })).collect()) }
    pub fn neighbours(&mut self, d: PathBuf) {
        let Some(up) = d.parent().map(Path::to_path_buf) else { return };
        let from = Some((self.mouse.0 - 30.0, 60.0));
        self.list("beside", &format!("In {}", file_name(&up)), "Find one", from, |_, _| vec![]);
        let t = self.turn;
        self.work.later(move |_| { let mut v = dir::list(&up).unwrap_or_default(); v.retain(|i| i.dir && !i.hidden); dir::sort(&mut v, dir::Sort::Name); v }, move |a, v| {
            if a.turn != t { return; }
            if let Some(Panel::List(l)) = &mut a.panel { let d = d.clone(); l.make = Rc::new(move |_, _| v.iter().map(|i| { let here = i.path == d; let mut l = App::folder_line(i.path.clone(), |a, p| { a.go(Place::Dir(p), None); After::None }).note(""); l.on = here.then_some(true); l }).collect()); }
            a.relist(false);
        });
    }
    /// The way back or forward, several steps at once.
    pub fn past(&mut self, back: bool) {
        let from = Some((if back { 10.0 } else { 46.0 }, 60.0));
        self.list("past", if back { "Back to" } else { "Forward to" }, "Find one", from, move |a, _| {
            let v = if back { a.back.clone() } else { a.fwd.clone() };
            v.iter().enumerate().rev().take(30).map(|(i, (p, _))| { let n = v.len() - i; let own = matches!(p, Place::Dir(_) | Place::Coll(_)); let note = if let Place::Dir(d) = p { d.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default() } else { String::new() }; let mut l = Line::new("", a.title(p), move |a| { for _ in 0..n { a.act(if back { Act::Back } else { Act::Forward }, false, false); } After::None }).note(note); l.own = own; l }).collect()
        });
    }
    pub fn old_searches(&mut self) {
        self.list("asked", "Recent searches", "Find one", None, |a, _| {
            let mut v: Vec<Line> = a.prefs.asked.iter().map(|q| { let q2 = q.clone(); Line::new("\u{E81C}", q.clone(), move |a| { a.seek(&q2); After::None }).own() }).collect();
            if v.is_empty() { v.push(Line::new("", "Nothing yet", |_| After::None)) } else { v.push(Line::new("\u{E74D}", "Forget them", |a| { a.prefs.asked.clear(); a.prefs.save(); a.say("Forgotten"); After::None })) }
            v
        })
    }
    pub fn seek(&mut self, q: &str) { self.setting = None; self.query = Edit::new(q); self.field = true; self.asks() }
    pub fn history(&mut self) {
        self.list("done", "What can be undone", "Find one", None, |a, _| {
            let u = a.undo.borrow();
            let n = u.len();
            if n == 0 { return vec![Line::new("", "Nothing to undo here", |_| After::None)]; }
            u.iter().enumerate().rev().take(60).map(|(i, (no, d))| { let (no, after, ids) = (*no, n - 1 - i, u[i..].iter().map(|x| x.0).collect::<Vec<_>>()); let l = Line::new("\u{E7A7}", d.said(), move |a| {
                if after == 0 { a.undo_last(Some(no)); return After::None; }
                let ids = ids.clone();
                let fixed = a.undo.borrow().iter().any(|x| ids.contains(&x.0) && matches!(x.1, Done::Fixed(..)));
                if fixed { a.ask("Undo this one and what came after it?", &format!("{after} newer things are undone first, but what can't be undone stays as it is."), None, "Undo them all", move |a, _| { a.undo_to(&ids); After::None }); return After::None; }
                a.ask("Undo this one and what came after it?", &if after == 1 { "One newer thing is undone first.".to_string() } else { format!("{after} newer things are undone first, the last one first.") }, None, "Undo them all", move |a, _| { a.undo_to(&ids); After::None });
                After::None
            }); if after > 0 { l.note(format!("and {after} after it")) } else { l } }).collect()
        })
    }
    /// Where to move or copy these: folders used lately, pins, collections, or any folder by name.
    pub fn move_to(&mut self, v: Vec<PathBuf>, cut: bool) {
        let t = format!("{} {} to", if cut { "Move" } else { "Copy" }, many(&v));
        let v = Rc::new(v);
        self.list("pick", &t, "Type the name of a folder, or paste a path", None, move |a, t| {
            let send = { let v = v.clone(); move |a: &mut App, d: PathBuf| { a.work.push(Job::Op(Op::Put(v.to_vec(), d, cut))); After::None } };
            let mut had: Vec<PathBuf> = v.iter().filter_map(|p| p.parent()).map(Path::to_path_buf).collect();
            had.dedup();
            let mut out = vec![];
            if let Some(p) = paths::read(t).filter(|p| p.is_absolute() && !p.to_string_lossy().starts_with(r"\\") && if dir::own_drive(p) { dir::abroad(p).is_none() && p.is_dir() } else { matches!(a.work.seen(p), Some(Some(i)) if i.dir) }) { let p = shell::spelled(&p); had.push(p.clone()); let mut l = App::folder_line(p.clone(), send.clone()); l.note = format!("{t} {}", l.note); out.push(l); }
            let other = a.over_there(|a| a.here()).flatten();
            let colls: Vec<PathBuf> = a.prefs.colls.iter().flat_map(|c| c.paths()).collect();
            for p in other.into_iter().chain(a.recent_now(20)).chain(a.prefs.pins.clone()).chain(colls) { if had.contains(&p) || v.contains(&p) { continue; } had.push(p.clone()); out.push(App::folder_line(p, send.clone())); }
            let q = t.trim().to_string();
            if q.chars().count() > 1 {
                let send = send.clone();
                let hand = Rc::new(send) as Rc<dyn Fn(&mut App, PathBuf) -> After>;
                // The hand stays on this thread; only names travel.
                a.pending = Some((q.clone(), hand));
                let ask = tide_core::ask::Ask { group: tide_core::kind::Group::Folders, ..tide_core::ask::Ask::plain(&q) };
                a.work.later(move |w| w.found(&crate::work::Quest { no: 0, q: q.clone(), within: vec![], group: tide_core::kind::Group::Folders, sort: None }, &ask, Some(40)), move |a, h| {
                    let Some((q, hand)) = a.pending.clone().filter(|p| p.0 == h.q) else { return };
                    if let Some(Panel::List(l)) = &mut a.panel { if l.id == "pick" && l.edit.text().trim() == q { let had: Vec<String> = l.lines.iter().map(|l| format!("{}\\{}", l.note, l.text)).collect(); l.extra = h.items.into_iter().filter(|i| i.dir && !had.contains(&i.path.to_string_lossy().into_owned())).take(30).map(|i| { let hand = hand.clone(); App::folder_line(i.path, move |a, p| hand(a, p)) }).collect(); } }
                });
            }
            out
        });
    }
    pub fn mark(&self, p: &Path) -> Option<marks::Mark> { self.work.marked().get(p).cloned() }
    pub fn tags(&mut self, v: Vec<PathBuf>) {
        let t = many(&v);
        let v = Rc::new(v);
        self.list("tags", &format!("Tags for {t}"), "Find a tag, or write a new one", None, move |a, t| {
            const FIRST: [(&str, u32); 6] = [("Red", 0xe06c60), ("Orange", 0xe3a04c), ("Green", 0x8cbf5f), ("Blue", 0x5fa3e0), ("Purple", 0xb088d8), ("Important", 0xe8c94f)];
            let mut all: Vec<(String, u32)> = a.work.marked().tags().iter().map(|t| (t.name.clone(), t.colour)).collect();
            if all.is_empty() { all = FIRST.map(|(n, c)| (tr(n).into_owned(), c)).to_vec(); }
            let known = all.iter().any(|x| x.0.to_lowercase() == t.trim().to_lowercase());
            let mut out: Vec<Line> = all.into_iter().map(|(n, c)| { let on = v.iter().all(|p| a.mark(p).is_some_and(|m| m.has(&n))); let v = v.clone(); let name = n.clone(); Line::new("", n, move |a| { let (v, n) = (v.clone(), name.clone()); a.work.mark(|m| { for p in v.iter() { m.tag(p, &n, !on); } if !on { m.colour(&n, c); } }); After::None }).own().dot(c).on(on) }).collect();
            if !t.trim().is_empty() && !known { let (n, v) = (t.trim().to_string(), v.clone()); let mut l = Line::new("\u{E710}", format!("New tag {n}"), move |a| { let n = n.clone(); a.work.mark(|m| for p in v.iter() { m.tag(p, &n, true); }); After::None }); l.note = t.into(); out.push(l) }
            if t.is_empty() && !a.work.marked().tags().is_empty() { out.push(Line::new("\u{E713}", "Change or remove tags", |a| { a.tag_list(); After::None })) }
            out
        });
    }
    pub fn tag_list(&mut self) {
        self.list("tag-list", "Change or remove tags", "Find one", None, |a, _| { let v: Vec<marks::Tag> = a.work.marked().tags().to_vec(); v.into_iter().map(|t| { let n = t.name.clone(); Line::new("", t.name, move |a| { a.one_tag(n.clone()); After::None }).own().dot(t.colour) }).collect() })
    }
    fn one_tag(&mut self, n: String) {
        self.list("tag", &format!("Tag {n}"), "", None, move |_, _| {
            let (a1, b1, c1) = (n.clone(), n.clone(), n.clone());
            let mut v = vec![
                Line::new("\u{E70F}", "Another name", move |a| { let n = a1.clone(); a.ask("Another name for this tag", "", Some(&a1), "Rename", move |a, t| { let (n, t) = (n.clone(), t.to_string()); if !t.is_empty() { a.work.mark(|m| { m.rename_tag(&n, &t); }) } After::None }); After::None }),
                Line::new("\u{E721}", "Show everything with it", move |a| { a.go(Place::Tag(b1.clone()), None); After::None }),
                Line::new("\u{E74D}", "Remove the tag everywhere", move |a| { let n = c1.clone(); a.ask("Remove this tag from every file?", "The files themselves are untouched.", None, "Remove", move |a, _| { let n = n.clone(); a.work.mark(|m| { m.drop_tag(&n); }); After::None }); After::None }),
            ];
            for c in colls::COLOURS { let n = n.clone(); v.push(Line::new("", "This colour", move |a| { let n = n.clone(); a.work.mark(|m| { m.colour(&n, c); }); After::None }).dot(c)) }
            v
        })
    }
    pub fn groups_menu(&mut self) {
        self.list("groups", "Group by", "", None, |a, _| [(By::Nothing, "None"), (By::Date, "Date"), (By::Kind, "Type"), (By::Size, "Size")].into_iter().map(|(b, n)| { let mut l = Line::new("", n, move |a| { let t = a.tag(); a.prefs.keep(&t, |k| k.by = Some(b)); a.shut_groups.clear(); a.arrange(); a.reveal = true; After::None }); l.on = Some(a.by() == b); l }).collect())
    }
    pub fn columns_menu(&mut self) {
        let from = Some((self.mouse.0 - 200.0, self.mouse.1 + 10.0));
        self.list("columns", "Columns here", "", from, |a, _| {
            let now = a.columns_now();
            let mut v: Vec<Line> = Field::ALL.into_iter().map(|f| Line::new("", f.name(), move |a| { let mut c = a.columns_now(); if let Some(i) = c.iter().position(|x| *x == f) { c.remove(i); } else { c.push(f) } a.columns_to(Some(c)); After::None }).on(now.contains(&f))).collect();
            for (i, f) in now.iter().enumerate().skip(1) { let f = *f; let mut l = Line::new("\u{E76B}", format!("{} further left", tr(f.name())), move |a| { let mut c = a.columns_now(); if i < c.len() && c[i] == f { c.swap(i, i - 1) } a.columns_to(Some(c)); After::None }); l.stay = true; v.push(l) }
            v.push(Line::new("\u{E777}", "As they came", |a| { a.columns_to(None); After::None }));
            v
        })
    }
    pub fn columns_now(&self) -> Vec<Field> { let t = self.tag(); self.prefs.kept.iter().find(|k| k.place == t).and_then(|k| k.cols.clone()).unwrap_or_else(|| FIELDS.to_vec()) }
    pub fn columns_to(&mut self, c: Option<Vec<Field>>) { let t = self.tag(); self.prefs.keep(&t, |k| k.cols = c); }
    pub fn skip(&mut self, d: PathBuf) {
        if let Some(i) = self.prefs.skip.iter().position(|p| colls::same(p, &d)) { self.prefs.skip.remove(i); self.say(&format!("{} is searched again", file_name(&d))); self.prefs.save(); self.wants(); return; }
        let name = file_name(&d);
        // A whole drive is more than anybody leaves out by a slip.
        if d.parent().is_none() { self.ask(&format!("Leave all of {name} out of the search?"), "Nothing on it will be found any more. The settings show what is left out and bring it back.", None, "Leave it out", move |a, _| { a.skip_now(d.clone()); After::None }) } else { self.skip_now(d) }
    }
    fn skip_now(&mut self, d: PathBuf) {
        self.say(&format!("{} is left out of the search. The settings bring it back", file_name(&d)));
        self.prefs.skip.push(d);
        self.prefs.save();
        self.wants();
    }
    pub fn pin(&mut self, d: PathBuf) { if self.prefs.pins.contains(&d) { self.prefs.pins.retain(|p| p != &d); self.say(&format!("{} is no longer pinned", file_name(&d))) } else { self.say(&format!("{} is pinned to the side", file_name(&d))); self.prefs.pins.push(d) } self.prefs.save() }

    // ---- what they do ----
    pub fn clip(&mut self, t: &str, ok: &str) { if shell::clip_text(Some(t)).is_some() { self.say(ok) } else { self.say("The clipboard is busy, try again") } }
    pub fn copy_tree(&mut self, d: PathBuf) {
        self.list("depth", &format!("The layout of {}", file_name(&d)), "", None, move |_, _| [("Only what lies right in it", 1u32), ("Two folders deep", 2), ("Three folders deep", 3), ("Five folders deep", 5), ("All of it", 40)].into_iter().map(|(t, n)| { let d = d.clone(); Line::new("\u{E8B7}", t, move |a| {
            let d = d.clone();
            a.work.later(move |_| tide_core::tree::layout(&d, n, 3000, &AtomicBool::new(false)), |a, (t, cut)| { let n = t.lines().count(); a.clip(&t, &if cut { format!("The layout is copied, cut off after {n} lines") } else { format!("The layout is copied, {n} lines") }) });
            After::None
        }) }).collect())
    }
    pub fn copy_inside(&mut self, v: Vec<PathBuf>) {
        let n = v.len();
        self.work.later(move |_| if v.len() == 1 { let one = tide_core::tree::bundle(&v, 8 << 20); if one.1.is_empty() { (tide_core::tree::whole(&v[0], 8 << 20).map(|t| t.trim_start_matches('\u{feff}').to_string()).unwrap_or(one.0), one.1) } else { one } } else { tide_core::tree::bundle(&v, 8 << 20) }, move |a, (t, not)| {
            if t.trim().is_empty() { return a.say("There is no text in there to copy"); }
            let words = t.len() / 4;
            let mut s = if n == 1 { "What is in the file is copied".to_string() } else { format!("What is in {} files is copied, each under its path", n - not.len()) };
            if !not.is_empty() { s = format!("{s}. {} left out: no text, or too large", not.len()) }
            if words > 25_000 { s = format!("{s}. That is long: about {} thousand tokens", words / 1000) }
            a.clip(&t, &s)
        });
    }
    pub fn zip(&mut self, v: Vec<PathBuf>) {
        let p = if v.len() == 1 { file_name(&v[0]) } else { v[0].parent().map(file_name).unwrap_or_else(|| "Files".into()) };
        let stem = if v.len() == 1 && !self.is_folder(&v[0]) { Path::new(&p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(p.clone()) } else { p };
        self.ask(&if v.len() == 1 { "Put it in a zip".to_string() } else { format!("Put {} items in one zip", v.len()) }, "The files stay where they are. The zip lands beside them.", Some(&stem.clone()), "Make the zip", move |a, t| { a.work.push(Job::Op(Op::Pack(v.clone(), Some(if t.is_empty() { stem.clone() } else { t.trim_end_matches(".zip").to_string() })))); After::None });
    }
    pub fn who_holds(&mut self, v: Vec<PathBuf>) {
        self.bring(Panel::Sheet(Sheet::Locked { files: v.clone(), by: None, asking: false }));
        let t = self.turn;
        self.work.later(move |_| crate::locks::who(&v), move |a, r| if let (true, Some(Panel::Sheet(Sheet::Locked { by, .. }))) = (a.turn == t, &mut a.panel) { *by = Some(r) });
    }
    pub fn sort_down(&mut self) {
        let dirs: Vec<PathBuf> = colls::downloads(&self.prefs.colls).map(|c| c.paths()).unwrap_or_default().into_iter().take(1).collect();
        let Some(d) = self.here().filter(|_| matches!(self.place, Place::Dir(_))).filter(|h| self.prefs.colls.iter().any(|c| c.id == "downloads" && c.from.iter().any(|s| colls::same(&s.path, h)))).or(dirs.first().cloned()) else { return self.say("There is no Downloads collection") };
        self.sort_folder(d)
    }
    /// Puts the files of one folder into folders by their kind. Shown first, and undone in one go.
    pub fn sort_folder(&mut self, d: PathBuf) {
        let name = file_name(&d);
        self.asked(move |_| { let v: Vec<Item> = dir::list(&d).unwrap_or_default().into_iter().filter(|i| !i.dir && i.name.to_lowercase() != "desktop.ini").collect(); rules::by_kind(&v) }, move |a, p| {
            if p.is_empty() { return a.say("There is nothing to sort in there"); }
            a.show_plan(&format!("Sort {name} by kind"), p)
        });
    }
    pub fn show_plan(&mut self, title: &str, p: Vec<(PathBuf, PathBuf, usize)>) {
        let rows = p.iter().map(|(a, b, _)| (file_name(a), b.parent().map(|d| if a.parent().is_some_and(|x| d.starts_with(x)) { file_name(d) } else { d.to_string_lossy().into_owned() }).unwrap_or_default())).collect();
        let v: Vec<(PathBuf, PathBuf)> = p.into_iter().map(|p| (p.0, p.1)).collect();
        self.plan(title, &format!("{} files move. It can be undone in one go.", v.len()), rows, "Move them", move |a| { a.work.push(Job::Op(Op::Sort(v.clone()))); After::None })
    }
    pub fn empty_bin(&mut self) {
        self.asked(|_| crate::bin::size(), |a, size| {
            let help = match size { Some((_, 0)) => return a.say("The Recycle Bin is empty"), Some((bytes, n)) => format!("{} items, {}. This can't be undone.", crate::view::thousands(n), size_words(bytes)), None => "This can't be undone.".into() };
            a.ask("Empty the Recycle Bin?", &help, None, "Delete for good", |a, _| {
                a.say("Emptying the Recycle Bin");
                a.work.toil(|_| crate::bin::empty(), |a, r| { a.say(&match r { Ok(()) => "The Recycle Bin is empty".to_string(), Err(e) => e }); a.reload_all() });
                After::None
            })
        });
    }
    pub fn for_good(&mut self, v: Vec<PathBuf>) {
        let hwnd = self.hwnd;
        self.ask(&if v.len() == 1 { "Delete it for good?".to_string() } else { format!("Delete {} items for good?", v.len()) }, "This can't be undone.", None, "Delete for good", move |a, _| { let v = v.clone(); a.work.toil(move |_| crate::bin::drop_for_good(hwnd, &v), |a, r| { a.say(&match r { Ok(t) | Err(t) => t }); a.reload_all() }); After::None });
    }
    pub fn put_back(&mut self) {
        let v = self.chosen();
        if v.is_empty() { return self.say("Select something first"); }
        self.work.toil(move |w| crate::bin::put_back(&v).map(|(d, t, back)| { w.carry(&[], back); (d, t) }), |a, r| { match r { Ok((d, t)) => a.did(Ok((Some(d), t)), false), Err(e) => a.say(&e) } a.reload_all() });
    }
    pub fn convert(&mut self, files: Vec<PathBuf>) { self.bring(Panel::Sheet(Sheet::Convert { files, size: 3, kind: 0, place: false })) }
    fn converted(&mut self, files: Vec<PathBuf>, size: Option<u32>, kind: usize, place: bool) {
        let hwnd = self.hwnd;
        self.work.toil(move |_| {
            let flow = shell::going(hwnd, format!("Making {} pictures", files.len()), true);
            let (mut out, mut bad) = (vec![], None);
            for (n, f) in files.iter().enumerate() {
                flow.at(n as u64, files.len() as u64);
                if flow.stopped() { break; }
                let to = match kind { 1 => Some(crate::pics_win::Kind::Jpg(88)), 2 => Some(crate::pics_win::Kind::Png), _ => None };
                let ending = match kind { 1 => "jpg".into(), 2 => "png".into(), _ => tide_core::kind::ext(&f.to_string_lossy()).to_lowercase() };
                let stem = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let name = format!("{stem}{}.{ending}", size.map(|s| format!(" {s}")).unwrap_or_default());
                let into = tide_core::rename::free(f.parent().unwrap_or(f), &name, false, &|p| dir::here(p));
                match crate::pics_win::resize(f, size, to, into, place) { Ok(p) => out.push(p), Err(e) => bad = Some(format!("{}: {e}", file_name(f))) }
            }
            (out, bad)
        }, |a, (v, bad)| { if let Some(e) = bad { a.say(&e) } if !v.is_empty() { a.swap = Some(a.chosen()); a.work.push(Job::Op(Op::Made(v))) } });
    }
    pub fn tour(&mut self) { self.setting = None; self.bring(Panel::Sheet(Sheet::Tour(0))) }
    /// The search that is on screen, as a collection that is asked again each time.
    pub fn keep_search(&mut self) {
        let q = self.query.text().trim().to_string();
        if q.is_empty() || self.hits.is_none() || paths::read(&q).is_some() { return self.say("Search for something first, then it can be kept"); }
        if q.to_lowercase().contains("inside:") { return self.say("A search inside files can't be kept: it would read them all each time"); }
        if self.colls_full() { return; }
        let within = if self.within { match &self.place { Place::Dir(d) => vec![d.clone()], Place::Coll(id) => self.prefs.coll(id).map(|c| c.paths()).unwrap_or_default(), _ => vec![] } } else { vec![] };
        let g = self.group;
        let name = q.clone();
        self.ask("Keep this search as a collection", "It stands in the side bar and is looked up again each time you open it.", Some(&name), "Keep", move |a, t| {
            let mut n = now();
            while a.prefs.coll(&format!("own{n}")).is_some() { n += 1; }
            let mut c = Coll::new(format!("own{n}"), if t.is_empty() { &q } else { t }, 7);
            (c.ask, c.only) = (q.clone(), g);
            for p in &within { c.add(p.clone()); }
            let id = c.id.clone();
            a.prefs.colls.push(c);
            a.recollect();
            a.go(Place::Coll(id), None);
            After::None
        });
    }
    /// Does again what was undone last.
    pub fn redo_last(&mut self) {
        let d = self.redo.borrow_mut().pop();
        match d {
            Some(Done::Coll(_, c, None)) => { self.coll_do(CollDo::Remove(c.id)); }
            Some(Done::Coll(_, c, Some(n))) => if let Some(i) = c.from.get(n).and_then(|s| self.prefs.coll(&c.id)?.from.iter().position(|x| x.path == s.path)) { self.coll_do(CollDo::Drop(c.id, i)); },
            Some(d) => { self.toast = None; self.work.push(Job::Op(Op::Undo(d))) }
            None => self.say("Nothing to do again"),
        }
    }
    /// Takes back these, the last one first. They are what the question named: when something was done since, nothing happens.
    fn undo_to(&mut self, ids: &[u64]) {
        let v: Vec<Done> = {
            let mut u = self.undo.borrow_mut();
            let i = u.len().saturating_sub(ids.len());
            if !u[i..].iter().map(|x| x.0).eq(ids.iter().copied()) { drop(u); return self.say("Something else was done meanwhile. Look at the list again"); }
            u.drain(i..).rev().map(|x| x.1).collect()
        };
        self.queue = v.into_iter().filter(|d| !matches!(d, Done::Fixed(..))).rev().collect();
        self.next_undo()
    }
    pub fn next_undo(&mut self) { if let Some(d) = self.queue.pop() { if let Done::Coll(..) = d { self.uncoll(d); self.next_undo() } else { self.work.push(Job::Op(Op::Undo(d))) } } }
}

pub fn shade(v: &mut V, w: f32, h: f32, k: f32) { v.g.fill(rect(0.0, 0.0, w, h), 0.0, Col(0, k)); v.on(rect(0.0, 0.0, w, h), Act::Panel(On::Shade)); }
pub fn sheet(v: &mut V, a: &App, r: Rect) {
    for i in 1..9 { let e = i as f32 * 1.6; v.g.line(rect(r.x - e, r.y - e, r.w + 2.0 * e, r.h + 2.0 * e), v.rad + e, Col(0, 0.12 / i as f32)); }
    v.g.fill(r, v.rad, Col(a.theme.tint.0, 1.0));
    v.g.line(r, v.rad, a.theme.rim);
    v.on(r, Act::Panel(On::Body));
}
fn foot(v: &mut V, r: Rect, go: &str, able: bool) {
    let (go, no) = (tr(go).into_owned(), tr("Cancel").into_owned());
    let (gw, nw) = (v.g.width(&go, Font::Text) + 24.0, v.g.width(&no, Font::Text) + 24.0);
    let b = rect(r.right() - 22.0 - gw, r.bottom() - 50.0, gw, 34.0);
    if able { v.g.line(b, 12.0, v.acc); }
    v.button(rect(b.x - nw - 8.0, b.y, nw, 34.0), "", &no, Act::Panel(On::No), false, true);
    v.button(b, "", &go, Act::Panel(On::Go), false, able);
}
pub fn draw(a: &mut App, v: &mut V, w: f32, h: f32) {
    let Some(mut p) = a.panel.take() else { return };
    match &mut p { Panel::List(l) => list(a, v, l, w, h), Panel::Ask(q) => ask(a, v, q, w, h), Panel::Sheet(s) => sheets(a, v, s, w, h), Panel::Menu(m) => crate::menu::draw(a, v, m, w, h) }
    if a.panel.is_none() { a.panel = Some(p) }
}
fn list(a: &mut App, v: &mut V, l: &mut List, w: f32, h: f32) {
    let g = v.g;
    shade(v, w, h, if l.from.is_some() { 0.0 } else { 0.18 });
    let menu = l.from.is_some() && l.hint.is_empty();
    let wide = if menu { 330.0 } else if l.from.is_some() { 420.0 } else { 620.0f32.min(w - 24.0) };
    let head = if l.title.is_empty() { 0.0 } else { 34.0 };
    let field = if l.hint.is_empty() { 0.0 } else { 50.0 };
    let n = l.lines.len() + l.extra.len();
    let row = 34.0;
    let y = l.from.map_or((h * 0.1).max(54.0), |f| f.1);
    let room = h - 12.0 - head - field - 20.0;
    l.fits = (((if l.from.is_some() { room - 10.0 } else { room - y }) / row) as usize).clamp(3, if menu { 24 } else { 13 });
    let shown = n.clamp(1, l.fits);
    let high = head + field + shown as f32 * row + 18.0;
    let r = rect(l.from.map_or((w - wide) / 2.0, |f| f.0.min(w - wide - 10.0).max(10.0)), y.min(h - high - 8.0).max(8.0), wide, high);
    sheet(v, a, r);
    let mut y = r.y + 8.0;
    if head > 0.0 { v.put(&l.title, Font::Strong, rect(r.x + 20.0, y, r.w - 40.0, 30.0), Side::Left, v.t); y += head; }
    if field > 0.0 {
        let f = rect(r.x + 12.0, y + 2.0, r.w - 24.0, 38.0);
        g.fill(f, 11.0, v.well);
        g.text("\u{E721}", Font::Glyph, rect(f.x + 11.0, f.y, 20.0, f.h), Side::Left, v.d);
        if l.edit.s.is_empty() { v.put(&l.hint, Font::Text, rect(f.x + 40.0, f.y, f.w - 50.0, f.h), Side::Left, v.d); }
        v.edit(&l.edit, rect(f.x + 36.0, f.y, f.w - 46.0, f.h), Font::Text);
        y += field;
    }
    if l.at < l.top { l.top = l.at } else if l.at >= l.top + shown { l.top = l.at + 1 - shown }
    l.top = l.top.min(n.saturating_sub(shown));
    if n == 0 { v.put("Nothing like that", Font::Text, rect(r.x, y, r.w, row), Side::Mid, v.d); }
    for (k, i) in (l.top..(l.top + shown).min(n)).enumerate() {
        let x = if i < l.lines.len() { &l.lines[i] } else { &l.extra[i - l.lines.len()] };
        let b = rect(r.x + 8.0, y + k as f32 * row, r.w - 16.0, row);
        if v.over(b) && a.stirred { l.at = i; }
        if l.at == i { g.fill(b, 10.0, v.s.a(1.3)); }
        let mut at = b.x + 12.0;
        if let Some(c) = x.dot { g.fill(rect(at, b.y + 11.0, 12.0, 12.0), 6.0, Col(c, 1.0)); at += 24.0; }
        if !x.glyph.is_empty() { g.text(&x.glyph, Font::Glyph, rect(at, b.y, 20.0, row), Side::Left, x.dot.map_or(v.d, |c| Col(c, 1.0))); at += 28.0; }
        let t = x.words();
        let nw = if x.note.is_empty() { 0.0 } else { g.width(&x.note, Font::Small) };
        let tick = if x.on.is_some() { 28.0 } else { 0.0 };
        let room = b.right() - at - 14.0 - tick;
        let tw = g.width(&t, Font::Text).min(room);
        g.text(&t, Font::Text, rect(at, b.y, tw + 2.0, row), Side::Left, v.t);
        if nw > 0.0 && room - tw > 40.0 { let nw = nw.min(room - tw - 14.0); g.text(&x.note, Font::Small, rect(b.right() - 14.0 - tick - nw, b.y, nw, row), Side::Right, v.d); }
        if x.on == Some(true) { g.text("\u{E73E}", Font::Glyph, rect(b.right() - 32.0, b.y, 20.0, row), Side::Right, v.acc); }
        v.named(b, Act::Panel(On::Line(i)), &t);
    }
    if n > shown { let bar = shown as f32 * row; let k = (bar * shown as f32 / n as f32).max(24.0); g.fill(rect(r.right() - 7.0, y + (bar - k) * l.top as f32 / (n - shown) as f32, 3.0, k), 1.5, v.d.a(0.5)); }
}
fn ask(a: &mut App, v: &mut V, q: &mut Ask, w: f32, h: f32) {
    shade(v, w, h, 0.35);
    let wide = 520.0f32.min(w - 24.0);
    let help = tr(&q.help).into_owned();
    // Measured first, so that the sheet is as tall as what stands on it.
    let hh = if help.is_empty() { 0.0 } else { v.g.tall(&help, Font::Text, wide - 48.0) + 8.0 };
    let high = 60.0 + hh + if q.edit.is_some() { 54.0 } else { 0.0 } + 66.0;
    let r = rect((w - wide) / 2.0, ((h - high) * 0.38).max(8.0), wide, high);
    sheet(v, a, r);
    v.put(&q.title, Font::Title, rect(r.x + 24.0, r.y + 16.0, r.w - 48.0, 34.0), Side::Left, v.t);
    if hh > 0.0 { v.g.para(&help, Font::Text, r.x + 24.0, r.y + 56.0, r.w - 48.0, v.d); }
    if let Some(e) = &q.edit { let f = rect(r.x + 24.0, r.y + 60.0 + hh, r.w - 48.0, 40.0); v.g.fill(f, 10.0, v.well); v.g.line(f, 10.0, v.acc); v.edit(e, f.pad(12.0, 0.0), Font::Text); }
    foot(v, r, &q.go, true);
}
fn sheets(a: &mut App, v: &mut V, s: &mut Sheet, w: f32, h: f32) {
    let g = v.g;
    match s {
        Sheet::Plan { title, help, rows, go, top, .. } => {
            shade(v, w, h, 0.35);
            let r = rect((w - 760.0f32.min(w - 16.0)) / 2.0, 56.0, 760.0f32.min(w - 16.0), (170.0 + rows.len() as f32 * 28.0).min(h - 72.0).max(240.0));
            sheet(v, a, r);
            v.put(title, Font::Title, rect(r.x + 22.0, r.y + 12.0, r.w - 44.0, 34.0), Side::Left, v.t);
            v.put(help, Font::Small, rect(r.x + 22.0, r.y + 46.0, r.w - 44.0, 24.0), Side::Left, v.d);
            let body = rect(r.x + 22.0, r.y + 80.0, r.w - 44.0, r.h - 146.0);
            let half = body.w * 0.55;
            *top = (*top).min(rows.len().saturating_sub((body.h / 28.0) as usize));
            g.clip(body, || for (k, (x, y)) in rows.iter().skip(*top).take((body.h / 28.0) as usize + 1).enumerate() {
                let at = body.y + k as f32 * 28.0;
                for (s, b, c) in [(x, rect(body.x, at, half - 34.0, 28.0), v.d), (y, rect(body.x + half, at, body.w - half - 12.0, 28.0), v.t)] {
                    g.ends(s, Font::Text, b, Side::Left, c);
                    if g.width(s, Font::Text) > b.w { v.tips.push((b.clip(&body), s.clone(), String::new())); }
                }
                g.text("\u{E72A}", Font::Glyph, rect(body.x + half - 28.0, at, 20.0, 28.0), Side::Mid, v.d.a(0.6));
            });
            // How much there is above and below.
            let fits = body.h / 28.0;
            if rows.len() as f32 > fits { let (n, h) = (rows.len() as f32, (body.h * fits / rows.len() as f32).max(24.0)); g.fill(rect(r.right() - 10.0, body.y + (body.h - h) * (*top as f32 / (n - fits.floor())).min(1.0), 4.0, h), 2.0, v.d.a(0.6)); }
            foot(v, r, go, true);
        }
        Sheet::Locked { files, by, asking } => {
            shade(v, w, h, 0.35);
            let n = by.as_ref().map_or(1, |b| b.len().max(1)).min(10);
            let r = rect((w - 560.0f32.min(w - 16.0)) / 2.0, h * 0.2, 560.0f32.min(w - 16.0), 170.0 + n as f32 * 44.0);
            sheet(v, a, r);
            v.put(&format!("What holds {}", many(files)), Font::Title, rect(r.x + 22.0, r.y + 12.0, r.w - 44.0, 34.0), Side::Left, v.t);
            let y = r.y + 58.0;
            let line = rect(r.x + 22.0, y, r.w - 44.0, 40.0);
            match by {
                None => { v.put("Looking", Font::Text, line, Side::Left, v.d); }
                Some(b) if b.is_empty() => { v.put("No program holds it now", Font::Text, line, Side::Left, v.d); }
                Some(b) => for (k, h) in b.iter().take(10).enumerate() {
                    let l = rect(line.x, y + k as f32 * 44.0, line.w, 40.0);
                    g.fill(l, 10.0, v.s.a(0.5));
                    let say = tr(if h.system { "part of Windows" } else if h.can_ask { "can be asked to close" } else { "close it yourself" }).into_owned();
                    let nw = g.text(&say, Font::Small, l.pad(14.0, 0.0), Side::Right, v.d);
                    g.text(&h.name, Font::Text, rect(l.x + 14.0, l.y, l.w - nw - 40.0, l.h), Side::Left, v.t);
                },
            }
            let can = by.as_ref().is_some_and(|b| b.iter().any(|h| h.can_ask)) && !*asking;
            v.put(if *asking { "Asked. It may want to save something first" } else if can { "It is closed the usual way and may ask you to save. Nothing is forced" } else { "" }, Font::Small, rect(r.x + 22.0, r.bottom() - 88.0, r.w - 44.0, 26.0), Side::Left, v.d);
            foot(v, r, "Ask it to close", can);
        }
        Sheet::Convert { files, size, kind, place } => {
            shade(v, w, h, 0.35);
            let r = rect((w - 560.0f32.min(w - 16.0)) / 2.0, h * 0.18, 560.0f32.min(w - 16.0), 330.0);
            sheet(v, a, r);
            v.put(&format!("Another size or format for {}", many(files)), Font::Title, rect(r.x + 22.0, r.y + 12.0, r.w - 44.0, 34.0), Side::Left, v.t);
            let pick = |v: &mut V, y: f32, t: &str, n: u8, now: usize, all: &[&str]| {
                v.put(t, Font::Small, rect(r.x + 22.0, y, 300.0, 22.0), Side::Left, v.d);
                let mut x = r.x + 20.0;
                for (i, t) in all.iter().enumerate() { let t = tr(t).into_owned(); let bw = g.width(&t, Font::Text) + 24.0; let b = rect(x, y + 26.0, bw, 32.0); if i == now { g.line(b, 12.0, v.acc); } v.button(b, "", &t, Act::Panel(On::Pick(n, i)), i == now, true); x += bw + 3.0; }
            };
            pick(v, r.y + 58.0, "The longer side, in dots", 0, *size, &SIZES.map(|s| s.0));
            pick(v, r.y + 130.0, "Format", 1, *kind, &KINDS);
            let b = rect(r.x + 14.0, r.y + 206.0, r.w - 28.0, 34.0);
            v.button(b, if *place { "\u{E73A}" } else { "\u{E739}" }, &tr("Keep where the picture was taken"), Act::Panel(On::Pick(2, 0)), false, true);
            v.put("Always as new files beside the old ones. Smaller ones are never made larger.", Font::Small, rect(r.x + 22.0, r.y + 242.0, r.w - 44.0, 24.0), Side::Left, v.d);
            foot(v, r, "Make them", *size > 0 || *kind > 0);
        }
        Sheet::Tour(n) => {
            shade(v, w, h, 0.3);
            let wide = 480.0f32.min(w - 24.0);
            let (t, s) = TOUR[*n];
            let s = tr(s).into_owned();
            let hh = g.tall(&s, Font::Text, wide - 48.0);
            let r = rect((w - wide) / 2.0, ((h - 170.0 - hh) * 0.4).max(8.0), wide, 150.0 + hh);
            sheet(v, a, r);
            v.put(t, Font::Title, rect(r.x + 24.0, r.y + 18.0, r.w - 48.0, 34.0), Side::Left, v.t);
            g.para(&s, Font::Text, r.x + 24.0, r.y + 60.0, r.w - 48.0, v.d);
            for i in 0..STEPS { g.fill(rect(r.x + 26.0 + i as f32 * 16.0, r.bottom() - 36.0, 8.0, 8.0), 4.0, if i == *n { v.acc } else { v.d.a(0.35) }); }
            let last = *n + 1 == STEPS;
            let go = tr(if last { "Start" } else { "Next" }).into_owned();
            let skip = tr("Skip").into_owned();
            let gw = g.width(&go, Font::Text) + 28.0;
            let b = rect(r.right() - 22.0 - gw, r.bottom() - 50.0, gw, 34.0);
            g.line(b, 12.0, v.acc);
            v.button(b, "", &go, Act::Panel(On::Go), false, true);
            let sw = g.width(&skip, Font::Text) + 24.0;
            if !last { v.button(rect(b.x - sw - 6.0, b.y, sw, 34.0), "", &skip, Act::Panel(On::No), false, true); }
        }
    }
}
