//! What is open, what is selected, and what every key and click does.
use crate::colls;
use crate::gfx::*;
use crate::set::{CollDo, Sec};
use crate::prefs::*;
use crate::shell::{self, Done, Op};
use crate::work::*;
use tide_core::dir::{self, Item, Sort};
use tide_core::{kind::{Group, Kind}, now, paths, walk};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

#[derive(Clone, Debug, PartialEq)]
pub enum Act { Go(Place), Item(usize), Order(Sort), Views, View(View), Across(bool), NewWindow, Reach(PathBuf), /// The file that is looked at: dragging takes it along.
    Take(PathBuf), /// Something lies here and a click does nothing.
    Nothing, Grip(Grip), Setup(Option<Sec>), Set(&'static str, String), Slide(&'static str, f32, f32, f32, f32), Do(&'static str), Coll(CollDo), Only(Option<PathBuf>), Narrow(bool, Group), Batch(bool), BatchField(bool), Pan, In(&'static str, PathBuf), OpenIn(&'static str), Back, Forward, Up, Close, Min, Max, Field, Grid, NewFolder, Undo, Open, CopyPath, Terminal, Stash, StashItem(usize), StashClear, Big, Drag }
#[derive(Clone)]
pub struct Hot { pub r: Rect, pub act: Act }
/// Things that run their own message loop, and so must happen after the state is let go.
#[derive(Debug, Clone, PartialEq)]
pub enum After { None, Folders(String, bool), Again, Menu(Vec<PathBuf>, Option<PathBuf>), Drag(Vec<PathBuf>), Paste(PathBuf), Clip(Vec<PathBuf>, bool), New(Place, Option<PathBuf>), Close, Min, Max }

/// The lines between the pieces, which can be dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip { Side, Preview, Column(u8), Split, Size, Date, Kind }
impl Grip {
    pub fn key(self) -> &'static str { match self { Grip::Side => "side", Grip::Preview => "prev", Grip::Column(_) => "col", Grip::Split => "split", Grip::Size => "wsize", Grip::Date => "wdate", Grip::Kind => "wkind" } }
}
/// New names for everything that is selected, being thought up.
pub struct Batch { pub files: Vec<(PathBuf, String, bool)>, pub find: Edit, pub with: Edit, pub second: bool }
impl Batch {
    pub fn plan(&self) -> Vec<Result<String, String>> {
        let n: Vec<(String, String, bool)> = self.files.iter().map(|f| (f.0.parent().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default(), f.1.clone(), f.2)).collect();
        tide_core::rename::plan(&n, &self.find.text(), &self.with.text())
    }
}
/// How wide things were when they were drawn last.
#[derive(Clone, Copy, Default)]
pub struct Widths { pub rest: f32, pub list: f32, pub pane: f32, pub side: f32, pub col: f32, /// How many narrow columns there were.
    pub ways: usize, /// For which depth and width that was.
    pub ways_at: (usize, f32), /// Where the bar at the top ends.
    pub bar: f32 }
/// A place to drop folders on that is not a folder but a collection.
pub const JOIN: &str = "tide:coll/";

#[derive(Default, Clone)]
pub struct Edit { pub s: Vec<char>, pub at: usize, pub from: usize }
impl Edit {
    pub fn new(t: &str) -> Edit { let s: Vec<char> = t.chars().collect(); Edit { at: s.len(), from: s.len(), s } }
    pub fn text(&self) -> String { self.s.iter().collect() }
    pub fn span(&self) -> (usize, usize) { (self.at.min(self.from), self.at.max(self.from)) }
    pub fn put(&mut self, t: &str) {
        let (a, b) = self.span();
        let n: Vec<char> = t.chars().filter(|c| !c.is_control()).collect();
        self.at = a + n.len();
        self.from = self.at;
        self.s.splice(a..b, n);
    }
    fn word(&self, back: bool) -> usize {
        let mut i = self.at;
        if back { while i > 0 && self.s[i - 1] == ' ' { i -= 1 } while i > 0 && self.s[i - 1] != ' ' { i -= 1 } }
        else { while i < self.s.len() && self.s[i] != ' ' { i += 1 } while i < self.s.len() && self.s[i] == ' ' { i += 1 } }
        i
    }
    /// Returns true when the key belonged to the text.
    pub fn key(&mut self, k: u16, ctrl: bool, shift: bool) -> bool {
        let (a, b) = self.span();
        match k {
            0x08 | 0x2E => { if a == b { self.from = match (k, ctrl) { (0x08, true) => self.word(true), (0x08, _) => a.saturating_sub(1), (_, true) => self.word(false), _ => (a + 1).min(self.s.len()) }; } self.put(""); return true }
            0x25 => self.at = if ctrl { self.word(true) } else if a != b && !shift { a } else { self.at.saturating_sub(1) },
            0x27 => self.at = if ctrl { self.word(false) } else if a != b && !shift { b } else { (self.at + 1).min(self.s.len()) },
            0x24 => self.at = 0,
            0x23 => self.at = self.s.len(),
            0x41 if ctrl => { self.from = 0; self.at = self.s.len(); return true }
            _ => return false,
        }
        if !shift { self.from = self.at }
        true
    }
}
pub enum Seen { Wait, Picture(ID2D1Bitmap1), Text(Vec<String>), Folder(Vec<Item>, usize), Nothing }

/// Everything that belongs to one list of files. A window showing two folders keeps the one in use in
/// the `App` itself and the other here, and swaps them when the other side is used.
macro_rules! half { ($($f:ident: $t:ty),* $(,)?) => {
    #[derive(Default)]
    pub struct Half { $(pub $f: $t),* }
    impl App { fn swap(&mut self) -> bool { let Some(o) = self.other.as_mut() else { return false }; $(std::mem::swap(&mut self.$f, &mut o.$f);)* true } }
} }
half! {
    place: Place, back: Vec<(Place, Option<PathBuf>)>, fwd: Vec<(Place, Option<PathBuf>)>, all: Vec<Item>, items: Vec<Item>, hits: Option<Vec<Item>>, took: f32, query: Edit, field: bool,
    meant: bool, rename: Option<(PathBuf, Edit)>, sel: BTreeSet<usize>, cur: Option<usize>, anchor: usize, problem: Option<String>, loading: Option<Instant>, gen: u64, want: Option<PathBuf>,
    fit: Vec<usize>, scroll: Spring, room: f32, per_row: usize, page: f32, reveal: bool, enter: Spring, mark: Option<(Spring, Spring)>, spots: Vec<Rect>, area: Rect,
    quest: u64, only: Option<PathBuf>, within: bool, group: Group, sorted: Option<(Sort, bool, bool)>, unseen: bool, answered: String,
}
pub struct App {
    pub hwnd: isize,
    /// The side of a double window that is not in use, and whether the one in use is the left one.
    pub other: Option<Box<Half>>,
    pub left: bool,
    /// Working on the side not in use for a moment.
    aside: bool,
    /// Where each row lies in its list, for moving by arrow key when rows are not even.
    pub spots: Vec<Rect>,
    pub area: Rect,
    pub shape: View,
    pub picking: bool,
    /// Where the window was before it shrank to the bar.
    pub full: Option<[i32; 4]>,
    /// A menu or a drag of this window is going on, so it must not be taken away.
    pub held: bool,
    /// The window was opened for a folder that is still being looked up.
    arriving: bool,
    pub titled: Option<Place>,
    /// Which question about a path this side still waits for. Answers to older ones come too late.
    quest: u64,
    /// The one folder of a collection that is shown, when not all are.
    pub only: Option<PathBuf>,
    /// What a search is narrowed to: this folder, and one kind of thing.
    pub within: bool,
    pub group: Group,
    /// How the list was put in order last.
    sorted: Option<(Sort, bool, bool)>,
    /// There is no room for the list now, so nothing in it can be chosen.
    pub unseen: bool,
    /// The words that the results on screen were found with.
    answered: String,
    /// What the button went down on. Two clicks open that and nothing that slid under the pointer meanwhile.
    aimed: Option<PathBuf>,
    /// The program Enter was pressed on once already.
    sure: Option<PathBuf>,
    /// The text that is looked at, broken into lines of this many letters.
    pub folded: (PathBuf, usize, Vec<String>),
    /// How the file that is looked at was then: its time and size.
    looked: (u32, u64),
    /// How large the picture that is looked at was asked for.
    sharp: i32,
    pub setting: Option<Sec>,
    pub pane: Spring,
    pub pane_room: f32,
    pub pane_at: Rect,
    /// The collection whose folders are laid open in the settings.
    pub opened: Option<String>,
    pub naming: Option<(String, Edit)>,
    pub batch: Option<Batch>,
    /// Whether every folder opens in Tide, and whether Tide starts with Windows.
    pub win: (bool, bool),
    pub widths: Widths,
    /// While a line is dragged: how wide it was, where the pointer took hold, and how one goes with the other.
    pull: (f32, f32, f32),
    /// Where the inside of a file is shown, how close by, and which part of it.
    pub look_at: Rect,
    pub near: (f32, f32, f32),
    pub weights: HashMap<PathBuf, (u64, u64, bool)>,
    boarded: Instant,
    /// The newest files of each project, for the board.
    pub fresh: HashMap<PathBuf, Vec<Item>>,
    known: u64,
    count: u64,
    /// Bytes of pictures held on the graphics card.
    weight: usize,
    pub g: Option<Gfx>,
    pub work: Line,
    pub rx: mpsc::Receiver<News>,
    pub prefs: Prefs,
    pub theme: Theme,
    pub trail: HashMap<PathBuf, Vec<Item>>,
    pub who: HashMap<PathBuf, String>,
    since: Instant,
    pub leaving: bool,
    pub dropped: bool,
    /// The selection was made by a person, not by the search putting its best result first.
    pub meant: bool,
    pub tidied: bool,
    pub place: Place,
    pub back: Vec<(Place, Option<PathBuf>)>,
    pub fwd: Vec<(Place, Option<PathBuf>)>,
    all: Vec<Item>,
    pub items: Vec<Item>,
    pub tiles: [Vec<Item>; 4],
    pub flat: Vec<Item>,
    pub hits: Option<Vec<Item>>,
    pub took: f32,
    pub query: Edit,
    pub field: bool,
    pub rename: Option<(PathBuf, Edit)>,
    pub sel: BTreeSet<usize>,
    pub cur: Option<usize>,
    anchor: usize,
    pub problem: Option<String>,
    pub loading: Option<Instant>,
    gen: u64,
    want: Option<PathBuf>,
    /// The rows of the first screen that fit; the others can't be selected.
    pub fit: Vec<usize>,
    pub scroll: Spring,
    pub side: Spring,
    pub side_room: f32,
    pub side_at: Rect,
    pub room: f32,
    pub per_row: usize,
    pub page: f32,
    pub reveal: bool,
    pub hot: Vec<Hot>,
    pub glass: Vec<Rect>,
    half: Option<u16>,
    pub mouse: (f32, f32),
    pub press: Option<(f32, f32, Act, bool)>,
    pub band: Option<(f32, f32)>,
    pub drop: Option<Rect>,
    pub icons: HashMap<String, Option<ID2D1Bitmap1>>,
    asked: HashMap<String, Instant>,
    pub look: Option<(PathBuf, Seen)>,
    pub big: bool,
    pub stash: Rc<RefCell<Vec<PathBuf>>>,
    /// What was said last, when, and which entry of the undo list it offers to take back.
    pub toast: Option<(String, Instant, Option<u64>)>,
    undo: Rc<RefCell<Vec<(u64, Done)>>>,
    pub drives: Vec<walk::Drive>,
    pub open: Spring,
    pub enter: Spring,
    pub mark: Option<(Spring, Spring)>,
    pub bigness: Spring,
    pub active: bool,
    last: Instant,
}

impl App {
    pub fn new(hwnd: isize, g: Gfx, work: Line, rx: mpsc::Receiver<News>, prefs: Prefs) -> App {
        let mut a = App {
            hwnd, other: None, left: true, aside: false, spots: vec![], area: Rect::default(), shape: match prefs.shape { View::Two | View::Pill => View::Preview, v => v }, picking: false, full: None, held: false, arriving: false, titled: None, quest: 0, only: None, within: false, group: Group::All, sorted: None, unseen: false, answered: String::new(), aimed: None, sure: None, folded: Default::default(), looked: (0, 0), sharp: 0, setting: None, pane: Spring::default(), pane_room: 0.0, pane_at: Rect::default(), opened: None, naming: None, batch: None, win: (false, false), widths: Widths::default(), pull: (0.0, 0.0, 1.0), look_at: Rect::default(), near: (1.0, 0.5, 0.5), weights: HashMap::new(), boarded: Instant::now(), fresh: HashMap::new(), known: 0, count: 0, weight: 0, g: Some(g), work, rx, theme: theme(&prefs.look), trail: HashMap::new(), who: HashMap::new(), since: Instant::now(), leaving: false, dropped: false, meant: false, tidied: false, prefs, place: Place::Home, back: vec![], fwd: vec![], all: vec![], items: vec![], tiles: Default::default(), flat: vec![], hits: None, took: 0.0,
            query: Edit::default(), field: false, rename: None, sel: BTreeSet::new(), cur: None, anchor: 0, problem: None, loading: None, gen: 0, want: None, fit: vec![],
            scroll: Spring::default(), side: Spring::default(), side_room: 0.0, side_at: rect(0.0, 0.0, 0.0, 0.0), room: 0.0, per_row: 1, page: 400.0, reveal: false, hot: vec![], glass: vec![], half: None, mouse: (-1.0, -1.0), press: None, band: None, drop: None, icons: HashMap::new(), asked: HashMap::new(), look: None, big: false, stash: Default::default(), toast: None, undo: Default::default(),
            drives: walk::drives(), open: Spring::between(0.0, 1.0), enter: Spring::at(1.0), mark: None, bigness: Spring::at(0.0), active: true, last: Instant::now(),
        };
        a.work.reads.store(a.prefs.words, std::sync::atomic::Ordering::Relaxed);
        a.work.collect(&a.prefs.colls);
        a.paint(false);
        a.work.refresh_home();
        a
    }
    /// Another window beside this one, which starts with everything already fetched here.
    pub fn another(&self, hwnd: isize, g: Gfx, work: Line, rx: mpsc::Receiver<News>) -> App {
        let mut a = App::new(hwnd, g, work, rx, self.prefs.clone());
        (a.known, a.stash, a.undo, a.tiles, a.tidied, a.icons, a.fresh) = (self.known, self.stash.clone(), self.undo.clone(), self.tiles.clone(), self.tidied, self.icons.clone(), self.fresh.clone());
        a.flatten();
        a
    }
    pub fn sync(&mut self) { if self.prefs.sync(&mut self.known) { self.paint(false); } }
    /// The name of a place, for a person.
    pub fn title(&self, p: &Place) -> String { if let Place::Coll(id) = p { self.prefs.coll(id).map_or("Collection".into(), |c| if c.name.is_empty() { "No name".into() } else { c.name.clone() }) } else { crate::view::title(p) } }
    /// The place on the first screen for downloads or for screenshots.
    pub fn main_coll(&self, shots: bool) -> Option<&colls::Coll> { if shots { colls::shots(&self.prefs.colls) } else { colls::downloads(&self.prefs.colls) } }
    /// The colour of the folder that row `i` comes from, where more than one folder is shown as one.
    pub fn tint(&self, i: usize, it: &Item) -> Option<Col> {
        if self.hits.is_some() { return None; }
        let c = match &self.place {
            Place::Coll(id) => self.prefs.coll(id),
            Place::Home => { let a = self.tiles[0].len() + self.tiles[1].len(); if i < a { None } else { self.main_coll(i >= a + self.tiles[2].len()) } }
            _ => None,
        };
        c?.tint(&it.path)
    }
    /// Makes a window that was put away as good as new. The first one open gets the view used last;
    /// one opened beside others is itself the second folder.
    pub fn renew(&mut self, first: bool) {
        self.other = None;
        self.left = true;
        self.dropped = false;
        self.picking = false;
        self.big = false;
        self.press = None;
        self.toast = None;
        (self.setting, self.naming, self.batch) = (None, None, None);
        // Nothing of what the window showed before may still be chosen, or still arrive.
        self.sel.clear();
        (self.cur, self.anchor, self.arriving, self.quest, self.want) = (None, 0, false, 0, None);
        let last = self.prefs.recent.first().cloned().filter(|_| self.prefs.start == "last");
        self.enter_place(last.map_or(Place::Home, Place::Dir), None);
        self.back.clear();
        self.fwd.clear();
        self.shape = View::Preview;
        self.shape_to(match self.prefs.shape { View::Two if !first => View::Preview, View::Pill => View::Preview, v => v });
    }
    /// Uses the other side from now on.
    pub fn flip(&mut self) { if self.swap() { self.left = !self.left; if !self.aside { self.big = false; self.see(); } } }
    /// Does something to the side not in use, and comes back.
    pub fn over_there<T>(&mut self, f: impl FnOnce(&mut App) -> T) -> Option<T> {
        if self.aside || self.other.is_none() { return None; }
        self.aside = true;
        self.flip();
        let r = f(self);
        self.flip();
        self.aside = false;
        Some(r)
    }
    /// Whether this point lies on the side not in use.
    fn beyond(&self, x: f32, y: f32) -> bool { !self.picking && self.batch.is_none() && !matches!(self.hit(x, y), Some(Act::Grip(_))) && self.other.as_ref().is_some_and(|o| o.area.has(x, y)) }
    pub fn sheet(&self) -> Sheet {
        if self.hits.is_some() || self.place == Place::Home { return Sheet::Rows; }
        if let Some(s) = self.kept().and_then(|k| k.sheet) { return s; }
        if self.place == Place::Projects { return Sheet::Board; }
        if self.items.len() > 3 && self.items.iter().filter(|i| matches!(i.kind, Kind::Picture | Kind::Video)).count() * 10 > self.items.len() * 7 { Sheet::Grid } else { Sheet::Rows }
    }
    fn kept(&self) -> Option<&Kept> { let t = tag(&self.place); self.prefs.kept.iter().find(|k| k.place == t) }
    /// Which of the eight this window shows now.
    pub fn view(&self) -> View {
        if matches!(self.shape, View::Two | View::Pill) { return self.shape; }
        match self.sheet() { Sheet::Wall => View::Wall, Sheet::Time => View::Time, Sheet::Board => View::Board, _ => self.shape }
    }
    fn shape_to(&mut self, v: View) {
        if self.shape == v { return; }
        self.shape = v;
        if v == View::Two {
            let to = self.prefs.second.clone().filter(|p| Some(p) != self.here().as_ref()).map(Place::Dir).unwrap_or_else(|| self.main_coll(false).map(|c| Place::Coll(c.id.clone())).filter(|p| p != &self.place).unwrap_or(Place::Home));
            self.other = Some(Box::new(Half { per_row: 1, page: 400.0, enter: Spring::at(1.0), ..Default::default() }));
            self.over_there(|a| a.enter_place(to, None));
        } else if let Some(o) = self.other.take() {
            // The folder on the other side is there again next time.
            if let Place::Dir(d) = o.place { self.prefs.second = Some(d); }
        }
        self.want_trail();
        self.follow();
    }
    pub fn view_to(&mut self, v: View) {
        self.picking = false;
        self.setting = None;
        self.big = false;
        let tag = tag(&self.place);
        let shape = match v { View::Preview | View::List | View::Columns | View::Two | View::Pill => v, _ if matches!(self.shape, View::Two | View::Pill) => View::Preview, _ => self.shape };
        self.shape_to(shape);
        if v == shape && v != View::Pill && self.prefs.shape != v { self.prefs.shape = v; self.prefs.save(); }
        match v {
            View::Preview | View::List | View::Columns => {
                // Back from a wall, a timeline or the board to rows.
                if self.hits.is_none() && matches!(self.sheet(), Sheet::Wall | Sheet::Time | Sheet::Board) || v == View::List && self.sheet() == Sheet::Grid { let auto = v == View::Preview && self.place != Place::Projects; self.prefs.keep(&tag, |k| k.sheet = if auto { None } else { Some(Sheet::Rows) }); }
                if v == View::Columns && !matches!(self.place, Place::Dir(_)) { self.say("Open a folder to see the way to it in columns", false); }
            }
            View::Wall | View::Time => {
                if self.hits.is_some() { let p = self.place.clone(); self.enter_place(p, None); }
                if self.place == Place::Home || self.place == Place::Projects { let to = if v == View::Wall { self.main_coll(true).map(|c| Place::Coll(c.id.clone())) } else { None }; self.go(to.unwrap_or(Place::Landed), None); }
                let t = crate::app::tag(&self.place);
                self.prefs.keep(&t, |k| k.sheet = Some(if v == View::Wall { Sheet::Wall } else { Sheet::Time }));
            }
            View::Board => { if self.place != Place::Projects || self.hits.is_some() { self.go(Place::Projects, None); } self.prefs.keep("projects", |k| k.sheet = None); }
            View::Two | View::Pill => {}
        }
        self.arrange();
        self.scroll = Spring::default();
        self.enter = Spring::between(0.0, 1.0);
        self.mark = None;
        self.reveal = true;
    }
    /// The colours, taken from the wallpaper when that is the chosen look. `again`: the wallpaper changed.
    pub fn paint(&mut self, again: bool) {
        thread_local! { static WALL: RefCell<Option<Theme>> = const { RefCell::new(None) }; }
        self.theme = theme(&self.prefs.look);
        if self.prefs.look == "tint" {
            // Asking Windows for the picture takes longer than a frame may.
            let w = WALL.with(|w| { let mut w = w.borrow_mut(); if again { *w = None; } if w.is_none() { *w = shell::wallpaper().map(|p| from_wall(&p)); } w.clone() });
            if let Some(w) = w { self.theme = w; }
        }
        self.theme = self.theme.clone().with(&self.prefs.o);
    }
    /// Changes one setting. While something is being dragged it is not written to the disk yet.
    pub fn set(&mut self, k: &str, v: &str, keep: bool) {
        self.prefs.o.set(k, v);
        // Settings that only work together change together.
        match k {
            "hotkey" if v != "off" => self.prefs.o.stay = true,
            "stay" if !self.prefs.stay => self.prefs.o.hotkey = "off".into(),
            "start" if v == "last" => self.prefs.o.remember = true,
            "remember" if !self.prefs.remember => { self.prefs.o.start = "home".into(); self.prefs.recent.clear(); self.prefs.second = None; self.prefs.kept.retain(|k| !k.is_folder()); }
            _ => {}
        }
        if keep { self.prefs.save() } else { self.known = self.prefs.publish(); }
        match k {
            "words" => { self.work.reads.store(self.prefs.words, std::sync::atomic::Ordering::SeqCst); if !self.prefs.words { self.work.forget_words(); } }
            "makers" => self.who.clear(),
            _ => {}
        }
        self.paint(false);
    }
    fn reset(&mut self, keys: &[&str]) { let d = Opts::default(); for k in keys { self.prefs.o.set(k, &d.get(k)); } self.prefs.save(); self.paint(false); }
    fn recollect(&mut self) { self.prefs.save(); self.work.collect(&self.prefs.colls); self.follow(); if matches!(self.place, Place::Coll(_)) { self.reload() } }
    /// What was picked for a collection. A new one that got nothing goes away again.
    pub fn add_folders(&mut self, id: &str, v: Vec<PathBuf>, new: bool) {
        if v.is_empty() { if new { self.prefs.colls.retain(|c| c.id != id || !c.from.is_empty()); self.recollect(); self.paint(false); } return; }
        let Some(c) = self.prefs.colls.iter_mut().find(|c| c.id == id) else { return };
        let first = v.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let n = v.into_iter().filter(|p| p.is_dir()).map(|p| c.add(p)).filter(|x| *x).count();
        if n > 0 && c.name == "New collection" { if let Some(f) = first { c.name = f; } }
        let name = c.name.clone();
        self.say(&match n { 0 => format!("Already in {name}"), 1 => format!("Added to {name}"), n => format!("{n} folders added to {name}") }, false);
        self.recollect();
    }
    fn coll_do(&mut self, d: CollDo) -> After {
        let at = |a: &App, id: &str| a.prefs.colls.iter().position(|c| c.id == id);
        match d {
            CollDo::Open(id) => { self.name_done(); self.opened = if self.opened.as_ref() == Some(&id) { None } else { Some(id) }; return After::None }
            CollDo::New => {
                let mut n = now();
                while self.prefs.coll(&format!("own{n}")).is_some() { n += 1; }
                let id = format!("own{n}");
                self.prefs.colls.push(colls::Coll::new(id.clone(), "New collection", 6));
                self.opened = Some(id.clone());
                self.recollect();
                return After::Folders(id, true);
            }
            CollDo::Folders(id) => return After::Folders(id, false),
            CollDo::Rename(id) => { if let Some(c) = self.prefs.coll(&id) { let mut e = Edit::new(&c.name); e.from = 0; self.naming = Some((id, e)); } return After::None }
            CollDo::Remove(id) => if let Some(i) = at(self, &id) {
                let n = self.title(&Place::Coll(id.clone()));
                let c = self.prefs.colls.remove(i);
                if self.place == Place::Coll(id) { self.enter_place(Place::Home, None); self.setting = Some(Sec::Colls); }
                let no = self.can_undo(Done::Coll(i, c));
                self.say(&format!("{n} is off the list. Its folders and files are untouched"), false);
                if let Some(t) = &mut self.toast { t.2 = Some(no); }
            },
            CollDo::Up(id) => if let Some(i) = at(self, &id).filter(|&i| i > 0) { self.prefs.colls.swap(i, i - 1) },
            CollDo::Icon(id) => if let Some(i) = at(self, &id) { let c = &mut self.prefs.colls[i]; c.icon = (c.icon + 1) % colls::ICONS.len() },
            CollDo::Only(id, g) => if let Some(i) = at(self, &id) { self.prefs.colls[i].only = g },
            CollDo::Deep(id) => if let Some(i) = at(self, &id) { let c = &mut self.prefs.colls[i]; c.deep = !c.deep },
            CollDo::Colour(id, n) => if let Some(s) = at(self, &id).and_then(|i| self.prefs.colls[i].from.get_mut(n)) { let k = colls::COLOURS.iter().position(|c| *c == s.colour).map_or(0, |k| k + 1); s.colour = colls::COLOURS[k % colls::COLOURS.len()] },
            CollDo::Drop(id, n) => if let Some(i) = at(self, &id).filter(|&i| n < self.prefs.colls[i].from.len()) {
                let was = self.prefs.colls[i].clone();
                let t = was.label(n);
                self.prefs.colls[i].from.remove(n);
                let no = self.can_undo(Done::Coll(i, was.clone()));
                self.say(&format!("{t} is no longer part of {}", was.name), false);
                if let Some(t) = &mut self.toast { t.2 = Some(no); }
            },
            CollDo::Back => { for c in colls::found() { match self.prefs.colls.iter_mut().find(|x| x.id == c.id) { Some(x) => for s in c.from { x.add(s.path); }, None => self.prefs.colls.push(c) } } }
        }
        self.recollect();
        After::None
    }
    fn name_done(&mut self) { if let Some((id, e)) = self.naming.take() { let t = e.text().trim().to_string(); if let (false, Some(c)) = (t.is_empty(), self.prefs.colls.iter_mut().find(|c| c.id == id)) { c.name = t; self.prefs.save(); } } }
    fn do_it(&mut self, what: &str) {
        use crate::{takeover, tools};
        match what {
            "reset-look" => self.reset(&["look", "accent", "glass", "round", "gap", "feel"]),
            "reset-sizes" => self.reset(&["zoom", "rows", "thumb", "print"]),
            "widths" => { self.reset(&["side", "prev", "col", "split", "wsize", "wdate", "wkind"]); self.say("Everything has its usual width again", false) }
            "take" => match takeover::installed().map_err(|e| shell::words(&e)).and_then(|e| takeover::take(&e).map_err(|e| e.message())) {
                Ok(()) => { self.set("stay", "yes", true); self.say("Every folder opens in Tide now. The same switch gives them back", false) }
                Err(e) => self.say(&format!("Windows did not allow that: {e}"), false),
            },
            "give" => { takeover::give_back(); self.say("Folders open in Windows Explorer again", false) }
            "start-on" => if let Ok(e) = takeover::installed() { takeover::start_with(&e); self.set("stay", "yes", true) },
            "start-off" => takeover::forget_start(),
            "forget-words" => { self.set("words", "no", true); self.say("Everything that was read is forgotten, and reading is off", false) }
            "forget-recent" => { self.prefs.recent.clear(); self.prefs.second = None; self.prefs.kept.clear(); self.prefs.save(); self.say("Forgotten", false) }
            "this-coll" => if let Place::Coll(id) = self.place.clone() { self.setting = None; self.setup(Some(Sec::Colls)); self.opened = Some(id) },
            "data" => self.go(Place::Dir(crate::work::store()), None),
            "everything" => { takeover::give_back(); takeover::forget_start(); self.set("stay", "no", false); self.set("hotkey", "off", true); self.say("Windows is as it was before Tide", false) }
            w => tools::page(w),
        }
        self.win = (takeover::on(), takeover::starts());
    }
    pub fn setup(&mut self, s: Option<Sec>) {
        self.name_done();
        self.setting = if s.is_some() && self.setting != s { s } else { None };
        self.pane = Spring::default();
        self.picking = false;
        if self.setting.is_some() { self.big = false; self.win = (crate::takeover::on(), crate::takeover::starts()); }
    }
    /// Takes hold of a line between two pieces.
    fn grab(&mut self, g: Grip, x: f32) {
        let (o, w) = (&self.prefs.o, self.widths);
        self.pull = match g {
            Grip::Side => (w.side, x, 1.0), Grip::Preview => (w.pane / w.rest.max(1.0), x, -1.0 / w.rest.max(1.0)), Grip::Column(k) => (w.col, x, 1.0 / (k as f32 + 1.0)), Grip::Split => (o.split, x, 1.0 / w.list.max(1.0)),
            Grip::Size => (o.wsize, x, -1.0), Grip::Date => (o.wdate, x, -1.0), Grip::Kind => (o.wkind, x, -1.0),
        };
    }
    /// Two clicks on a line put it back where it was in the beginning.
    pub fn loose(&mut self, g: Grip) { self.press = None; self.reset(&[g.key()]); }
    fn want_trail(&mut self) {
        let (true, Place::Dir(d)) = (self.shape == View::Columns, &self.place) else { return };
        for p in d.ancestors().skip(1).take(12) { self.work.push(Job::Trail(p.to_path_buf())); }
    }
    /// The folder an action on "this" is about: the selected one, the open one, or the one a file is in.
    pub fn target(&self) -> Option<PathBuf> {
        let one = self.cur.and_then(|c| self.rows().get(c)).filter(|i| !i.path.starts_with("tide:clear"));
        one.filter(|i| i.dir).map(|i| i.path.clone()).or_else(|| self.here()).or_else(|| one.and_then(|i| i.path.parent()).map(Path::to_path_buf))
    }
    /// What another program, a second start or a caught Explorer window asks for.
    pub fn told(&mut self, t: &str) {
        if t == "--home" || t.is_empty() { if t == "--home" { self.go(Place::Home, None) } }
        else { self.ask_for(t) }
    }
    fn ask_for(&mut self, t: &str) { self.count += 1; self.quest = self.count; self.work.push(Job::Reach(t.into(), self.quest)); }
    fn ask_where(&mut self, q: String, raw: &str, p: PathBuf) { self.count += 1; self.quest = self.count; self.work.push(Job::Locate(q, raw.trim().into(), p, self.quest)); }
    /// The same for a window opened for this alone: it carries the folder's name while that is looked up.
    pub fn expect(&mut self, t: &str) {
        let p = PathBuf::from(t.strip_prefix("select:").unwrap_or(t));
        let dir = if t.starts_with("select:") { p.parent().map(Path::to_path_buf).unwrap_or(p) } else { p };
        self.place = Place::Dir(dir);
        self.loading = Some(Instant::now());
        self.arriving = true;
        self.told(t);
    }
    fn flatten(&mut self) {
        let keep: Vec<PathBuf> = if self.place == Place::Home && self.hits.is_none() { self.chosen() } else { vec![] };
        let there = self.over_there(|a| a.chosen()).unwrap_or_default();
        self.flat = self.tiles.iter().flatten().cloned().collect();
        if self.place == Place::Home && self.hits.is_none() { self.reselect(&keep); }
        self.over_there(|a| if a.place == Place::Home && a.hits.is_none() { a.reselect(&there) });
    }
    pub fn rows(&self) -> &[Item] {
        if let Some(h) = &self.hits { h } else if self.place == Place::Home { &self.flat } else { &self.items }
    }
    pub fn chosen(&self) -> Vec<PathBuf> { if self.unseen { return vec![]; } let r = self.rows(); self.sel.iter().filter_map(|&i| r.get(i)).map(|i| i.path.clone()).filter(|p| !p.starts_with("tide:clear")).collect() }
    fn reselect(&mut self, keep: &[PathBuf]) {
        let r = self.rows();
        let mut left: std::collections::HashSet<&PathBuf> = keep.iter().collect();
        let sel: BTreeSet<usize> = (0..r.len()).filter(|&i| left.remove(&r[i].path)).collect();
        self.cur = sel.first().copied();
        self.sel = sel;
        if let Some(c) = self.cur { self.anchor = c }
    }
    pub fn order(&self) -> Sort { if self.sheet() == Sheet::Time { return Sort::Newest; } self.kept().and_then(|k| k.sort).unwrap_or(match self.place { Place::Dir(_) | Place::Copies(_) => Sort::Name, _ => Sort::Newest }) }
    /// The folder new things go into, when there is one.
    pub fn here(&self) -> Option<PathBuf> {
        if self.hits.is_some() { return None; }
        match &self.place { Place::Dir(d) => Some(d.clone()), Place::Coll(id) => self.prefs.coll(id).and_then(|c| {
            let v: Vec<&PathBuf> = c.from.iter().map(|s| &s.path).filter(|p| self.only.as_ref().is_none_or(|o| o == *p)).collect();
            // This is asked while drawing, and a place on the network may take a minute to answer. So it is not asked.
            v.iter().find(|p| self.work.knows(p) && p.is_dir()).or_else(|| v.iter().find(|p| !self.work.knows(p))).map(|p| p.to_path_buf())
        }), _ => None }
    }
    /// Whether a collection holds more than is shown at once.
    pub fn brimful(&self) -> bool { matches!(self.place, Place::Coll(_)) && self.all.len() >= MOST }

    pub fn go(&mut self, p: Place, select: Option<PathBuf>) {
        if p != self.place {
            let at = self.cur.and_then(|c| self.rows().get(c)).map(|i| i.path.clone());
            self.back.push((self.place.clone(), at));
            self.fwd.clear();
        }
        self.enter_place(p, select);
    }
    fn enter_place(&mut self, p: Place, select: Option<PathBuf>) {
        self.setting = None;
        // An older question about a path is settled by going somewhere.
        self.quest = 0;
        if let (Place::Dir(d), true) = (&p, self.prefs.remember) {
            let d = d.clone();
            self.prefs.recent.retain(|r| r != &d);
            self.prefs.recent.insert(0, d);
            self.prefs.recent.truncate(20);
            self.known = self.prefs.publish();
        }
        let new = p != self.place;
        self.place = p.clone();
        self.query = Edit::default();
        self.field = false;
        // Row numbers of the results mean other files in the folder behind them.
        if self.hits.take().is_some() || select.is_some() { self.sel.clear(); self.cur = None; }
        self.rename = None;
        self.big = false;
        self.want = select;
        self.problem = None;
        if new { self.weights.clear(); self.only = None; self.within = false; self.group = Group::All; self.sel.clear(); self.cur = None; self.items.clear(); self.all.clear(); self.scroll = Spring::default(); self.enter = Spring::between(0.0, 1.0); self.mark = None; }
        self.want_trail();
        self.follow();
        if p == Place::Home { self.flatten(); self.drives = walk::drives(); self.work.refresh_home(); self.loading = None; } else { self.reload(); }
        self.see();
    }
    pub fn reload(&mut self) {
        if self.place == Place::Home { self.work.refresh_home(); return; }
        self.count += 1;
        self.gen = self.count;
        self.loading.get_or_insert_with(Instant::now);
        self.work.push(Job::List(self.place.clone(), self.gen));
    }
    pub fn reload_all(&mut self) { self.reload(); self.over_there(|a| a.reload()); }
    fn follow(&mut self) {
        let there = self.over_there(|a| a.place.clone());
        // Called for the other side: the one in use is then the one put away.
        let there = there.or_else(|| self.other.as_ref().map(|o| o.place.clone()));
        let mut v = vec![&self.place];
        v.extend(there.as_ref());
        self.work.follow(&v);
    }
    fn arrange(&mut self) {
        let keep = self.chosen();
        if let (Some(o), Place::Coll(id)) = (&self.only, &self.place) { if !self.prefs.coll(id).is_some_and(|c| c.from.iter().any(|s| s.path == *o)) { self.only = None; } }
        let mut v = self.all.clone();
        let how = (self.order(), self.prefs.hidden, self.prefs.first);
        if !how.1 { v.retain(|i| !i.hidden); }
        if let (Some(o), Place::Coll(id)) = (&self.only, &self.place) { if let Some(c) = self.prefs.coll(id) { v.retain(|i| c.source(&i.path).is_some_and(|n| c.from[n].path == *o)); } }
        dir::arrange(&mut v, how.0, how.2);
        self.sorted = Some(how);
        self.items = v;
        if self.hits.is_none() && self.place != Place::Home { self.reselect(&keep); }
    }
    pub fn news(&mut self) -> bool {
        let mut any = false;
        while let Ok(n) = self.rx.try_recv() {
            any = true;
            let theirs = self.other.as_ref().is_some_and(|o| match &n { News::List(p, gen, _) => *gen == o.gen && p == &o.place, News::Hits(q, ..) => *q != self.query.text() && *q == o.query.text(), News::Located(_, _, n) | News::Go(_, _, n) => *n != self.quest && *n == o.quest, _ => false });
            if theirs { self.over_there(|a| a.one(n)); } else { self.one(n); }
        }
        any
    }
    fn one(&mut self, n: News) {
            match n {
                News::List(p, gen, r) if p == self.place && gen == self.gen => {
                    self.loading = None;
                    match r { Ok(v) => { self.all = v; self.problem = None } Err(e) => { self.all.clear(); self.problem = Some(e) } }
                    if p == Place::Projects { self.work.push(Job::Fresh(self.all.iter().map(|i| i.path.clone()).collect())); }
                    self.arrange();
                    // Never away from something a person has selected meanwhile, nor from search results.
                    if let Some(w) = self.want.take().filter(|_| self.hits.is_none() && self.sel.is_empty()) { let low = w.to_string_lossy().to_lowercase(); if let Some(i) = self.items.iter().position(|i| i.path.to_string_lossy().to_lowercase() == low) { self.pick(i, false, false); } }
                    self.see();
                }
                News::List(..) => {}
                News::Fresh(v) => self.fresh = v.into_iter().collect(),
                News::Trail(p, v) => { self.trail.insert(p, v); }
                News::Who(p, s) => { self.who.insert(p, s); }
                News::Weight(p, b, n, all) => { self.weights.insert(p, (b, n, all)); }
                News::Moved(v) => { self.went(&v); self.over_there(|a| a.went(&v)); }
                News::Colls => { self.follow(); self.flatten(); if matches!(self.place, Place::Coll(_)) { self.reload() } self.over_there(|a| if matches!(a.place, Place::Coll(_)) { a.reload() }); }
                News::Tile(i, v) => { self.tidied |= i == 1; self.tiles[i] = v; self.flatten(); self.see(); }
                News::Icon(k, p) => { self.weight += p.as_ref().map_or(0, |p| p.data.len()); let b = p.and_then(|p| self.g.as_ref()?.bitmap(&p).ok()); self.asked.remove(&k); if self.icons.len() > 4000 || self.weight > 400 << 20 { self.icons.clear(); self.weight = 0; } self.icons.insert(k, b); }
                News::Skipped(k) => { self.asked.remove(&k); }
                News::Look(p, l) => if self.look.as_ref().is_some_and(|x| x.0 == p) {
                    // The larger one could not be had: the first is better than nothing.
                    if matches!((&l, &self.look), (Look::Nothing, Some((_, Seen::Picture(_))))) { return; }
                    let s = match l { Look::Picture(p) => self.g.as_ref().and_then(|g| g.bitmap(&p).ok()).map_or(Seen::Nothing, Seen::Picture), Look::Text(t) => Seen::Text(t), Look::Folder(v, n) => Seen::Folder(v, n), Look::Nothing => Seen::Nothing };
                    self.look = Some((p, s));
                    self.folded = Default::default();
                },
                News::Hits(q, v, ms) => if q == self.query.text() { self.took = ms; self.answered = q; self.hits = Some(v); self.sel.clear(); self.cur = None; self.mark = None; if !self.rows().is_empty() { self.pick(0, false, false); } self.meant = false; self.see(); },
                News::Located(f, q, n) => if n == self.quest && (q == self.query.text() || self.query.s.is_empty()) {
                    match f {
                        paths::Found::Here(p) => self.reach(p),
                        paths::Found::Moved(p) => { self.say(&format!("That has moved. Found it in {}", p.parent().unwrap_or(&p).display()), false); self.reach(p) }
                        paths::Found::Gone => { self.say("Not found on any drive", false); let last = q.trim_matches(['"', '\\', '/', ' ']).rsplit(['\\', '/']).next().unwrap_or("").to_string(); self.query = Edit::new(&last); self.field = true; self.asks(); }
                    }
                },
                News::Did(r) => {
                    match r {
                        Ok((d, words)) => {
                            // What undoing gives back belongs in a line for "redo", which is not there yet.
                            let d = d.filter(|d| !matches!(d, Done::Undone(..)));
                            let can = d.is_some();
                            match &d { Some(Done::Renamed(from, to)) => { self.want = Some(to.clone()); for s in self.stash.borrow_mut().iter_mut() { if s == from { *s = to.clone() } } } Some(Done::Made(p)) => if self.hits.is_none() && self.here().as_deref() == p.parent() { self.sel.clear(); self.cur = None; self.want = Some(p.clone()); let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned(); let mut e = Edit::new(&n); e.from = 0; self.rename = Some((p.clone(), e)); } Some(Done::Put(v)) => { for (from, to) in v { if let Some(s) = self.stash.borrow_mut().iter_mut().find(|s| Some(&**s) == from.as_ref()) { *s = to.clone() } } self.want = v.first().map(|v| v.1.clone()); } Some(Done::Binned(v)) => { let gone = |p: &PathBuf| v.iter().any(|v| &v.0 == p); self.stash.borrow_mut().retain(|s| !gone(s)); let clean = |a: &mut App| if let Some(h) = &mut a.hits { h.retain(|i| !gone(&i.path)); a.sel.clear(); a.cur = None; }; clean(self); self.over_there(clean); } Some(Done::Renames(v)) => { for s in self.stash.borrow_mut().iter_mut() { if let Some(m) = v.iter().find(|m| m.0 == *s) { *s = m.1.clone() } } } Some(d) => if let Some(p) = d.shows() { self.want = Some(p) }, None => {} }
                            NUDGE.set(true);
                            if let Some(o) = &mut self.other { o.want = self.want.clone(); }
                            let can = can && !matches!(d, Some(Done::Fixed(_)));
                            let no = d.map(|d| self.can_undo(d)).filter(|_| can);
                            if !words.is_empty() { self.say(&words, false); if let Some(t) = &mut self.toast { t.2 = no; } }
                        }
                        Err(e) => self.say(&e, false),
                    }
                    self.reload_all();
                }
                // A window out of sight reads its folder again when it is shown.
                News::Changed => if self.open.to > 0.0 { self.reload_all() },
                News::Kept(d) => { self.can_undo(d); }
                News::Say(t) => self.say(&t, false),
                News::Go(_, _, n) if n != self.quest => {}
                News::Go(f, point, _) => {
                    let first = std::mem::take(&mut self.arriving);
                    match f {
                        paths::Found::Gone => { if first { self.go(Place::Home, None); } self.say("Not found on any drive", false) }
                        paths::Found::Here(p) | paths::Found::Moved(p) => match p.parent().map(Path::to_path_buf) { Some(d) if point => self.go(Place::Dir(d), Some(p)), _ => self.reach(p) },
                    }
                    // The name it carried meanwhile was never really visited.
                    if first { self.back.clear(); }
                }
                // Out of sight there is nobody to keep these fresh for; showing the window asks again.
                News::Index => if self.open.to > 0.0 { if self.place == Place::Home { self.work.refresh_home() } else if self.place == Place::Landed { self.reload() } else if self.place == Place::Projects && (self.boarded.elapsed().as_secs() > 12 || self.all.is_empty()) { self.boarded = Instant::now(); self.reload() } },
            }
    }
    /// Keeps the results of a search right when files in them got another name or place.
    fn went(&mut self, v: &[(PathBuf, Option<PathBuf>)]) {
        if self.hits.is_none() || v.is_empty() { return; }
        let to: HashMap<&Path, &Option<PathBuf>> = v.iter().map(|m| (m.0.as_path(), &m.1)).collect();
        // Itself or a folder it lies in. The outer `None`: nothing happened to it.
        let now = |p: &Path| p.ancestors().find_map(|a| to.get(a).map(|t| t.as_ref().map(|t| { let r = p.strip_prefix(a).unwrap(); if r.as_os_str().is_empty() { t.clone() } else { t.join(r) } })));
        let keep: Vec<PathBuf> = self.chosen().into_iter().filter_map(|p| now(&p).unwrap_or(Some(p))).collect();
        let Some(h) = &mut self.hits else { return };
        h.retain_mut(|i| match now(&i.path) {
            None => true,
            Some(None) => false,
            Some(Some(p)) => {
                i.name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if !i.dir { i.kind = tide_core::kind::of(&i.name); }
                if !i.note.starts_with('\u{201c}') { i.note = p.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(); }
                i.path = p;
                true
            }
        });
        self.reselect(&keep);
        self.see();
    }
    /// Shows a file in its folder, or opens the folder.
    pub fn reach(&mut self, p: PathBuf) {
        if p.is_dir() { self.go(Place::Dir(p), None) } else if let Some(d) = p.parent().map(Path::to_path_buf) { self.go(Place::Dir(d), Some(p)); }
    }
    pub fn say(&mut self, t: &str, _: bool) { self.toast = Some((t.to_string(), Instant::now(), None)); }
    /// Remembers what was done, and gives back the number it goes by.
    fn can_undo(&self, d: Done) -> u64 {
        thread_local! { static NO: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
        let n = NO.with(|n| { n.set(n.get() + 1); n.get() });
        let mut u = self.undo.borrow_mut();
        u.push((n, d));
        if u.len() > 200 { u.remove(0); }
        n
    }
    /// Whether what the message offers can still be taken back: another window may have done so meanwhile.
    pub fn offers(&self) -> Option<u64> { self.toast.as_ref()?.2.filter(|n| self.undo.borrow().iter().any(|u| u.0 == *n)) }
    /// Fetches the large look at whatever is selected.
    pub fn see(&mut self) {
        if self.aside { return; }
        let Some(it) = self.cur.and_then(|c| self.rows().get(c)).cloned() else { self.look = None; self.big = false; return };
        let stamp = (it.time, it.size);
        if self.look.as_ref().is_some_and(|l| l.0 == it.path) {
            // Changed by another program: looked at again, and what was there stays until the answer comes.
            if self.looked != stamp { self.looked = stamp; self.work.push(Job::Look(it.path, it.kind, self.sharp)); }
            return;
        }
        self.looked = stamp;
        self.near = (1.0, 0.5, 0.5);
        self.look = Some((it.path.clone(), Seen::Wait));
        self.since = Instant::now();
        self.sharp = 1400;
        self.work.push(Job::Look(it.path, it.kind, 1400));
    }
    pub fn pick(&mut self, i: usize, ctrl: bool, shift: bool) {
        if i >= self.rows().len() || self.unseen { return; }
        if shift { let (a, b) = (self.anchor.min(i), self.anchor.max(i)); if !ctrl { self.sel.clear() } self.sel.extend(a..=b); }
        else if ctrl {
            self.anchor = i;
            if self.sel.remove(&i) {
                // What is looked at and acted on next is something that is still selected.
                self.cur = self.sel.range(..i).next_back().or_else(|| self.sel.range(i..).next()).copied();
                self.meant = true;
                self.see();
                return;
            }
            self.sel.insert(i);
        }
        else { self.sel = BTreeSet::from([i]); self.anchor = i }
        if self.place == Place::Home && self.hits.is_none() { let fit = std::mem::take(&mut self.fit); self.sel.retain(|i| fit.contains(i)); self.fit = fit; }
        self.cur = Some(i);
        self.meant = true;
        self.reveal = true;
        self.see();
    }
    fn asks(&mut self) {
        // Asked about one search, not about the next.
        self.sure = None;
        let q = self.query.text();
        if q.trim().is_empty() {
            // The next search begins with everything again.
            (self.within, self.group) = (false, Group::All);
            self.hits = None; self.sel.clear(); self.cur = None; self.see(); return; }
        self.scroll = Spring::default();
        if paths::read(&q).is_none() { let d = match &self.place { Place::Dir(d) if self.within => vec![d.clone()], Place::Coll(id) if self.within => self.prefs.coll(id).map(|c| c.paths()).unwrap_or_default(), _ => vec![] }; self.work.search(&q, d, self.group); }
    }
    fn open_at(&mut self, i: usize) {
        let Some(it) = self.rows().get(i).cloned() else { return };
        if self.hits.is_none() && self.place == Place::Projects && self.sheet() != Sheet::Board && it.note.contains("cop") { self.go(Place::Copies(it.path), None); return; }
        if let Some(n) = it.path.to_str().and_then(|p| p.strip_prefix("tide:clear/")).and_then(|n| n.parse().ok()) { self.go(Place::Clear(n), None); return; }
        if it.dir { self.go(Place::Dir(it.path), None) } else { self.work.push(Job::Open(it.path)) }
    }
    fn up(&mut self) {
        match self.place.clone() {
            Place::Dir(d) => match d.parent() { Some(p) => self.go(Place::Dir(p.to_path_buf()), Some(d.clone())), None => self.go(Place::Home, None) },
            Place::Copies(p) => self.go(Place::Projects, Some(p)),
            Place::Home => {}
            _ => self.go(Place::Home, None),
        }
    }
    pub fn stash_add(&mut self, v: Vec<PathBuf>) {
        for p in v { let mut s = self.stash.borrow_mut(); if !s.contains(&p) { s.push(p) } }
        NUDGE.set(true);
    }
    pub fn submit(&mut self, t: &str) {
        match paths::read(t) {
            // Only asking for a place on another computer already tells that computer who is asking.
            Some(p) if p.to_string_lossy().starts_with(r"\\") => { self.query = Edit::new(t.lines().next().unwrap_or("").trim()); self.field = true; self.say("That is on another computer. Press Enter to go there", false) }
            Some(p) => self.ask_where(self.query.text(), t, p), None => { self.query = Edit::new(t.lines().next().unwrap_or("")); self.field = true; self.asks() } }
    }
    /// Takes back the last thing, or the very one a message offered.
    fn undo_last(&mut self, which: Option<u64>) {
        let d = { let mut u = self.undo.borrow_mut(); match which { Some(n) => u.iter().position(|x| x.0 == n).map(|i| u.remove(i)), None => u.pop() } };
        match d {
            Some((_, Done::Coll(i, c))) => {
                self.toast = None;
                let n = c.name.clone();
                // Taken away as a whole, or only one of its folders.
                let whole = match self.prefs.colls.iter_mut().find(|x| x.id == c.id) { Some(x) => { x.from = c.from; false } None => { self.prefs.colls.insert(i.min(self.prefs.colls.len()), c); true } };
                self.recollect();
                self.say(&if whole { format!("{n} is back") } else { format!("{n} has its folder back") }, false);
            }
            Some((_, d)) => { self.toast = None; self.work.push(Job::Op(Op::Undo(d))) } None => self.say("Nothing to undo here", false) }
    }
    /// Copies or moves to the folder on the other side.
    pub fn send(&mut self, v: Vec<PathBuf>, cut: bool) {
        if v.is_empty() { return; }
        match self.over_there(|a| a.here()).flatten() { Some(d) => self.work.push(Job::Op(Op::Put(v, d, cut))), None => self.say(if self.other.is_some() { "Open a folder on the other side first" } else { "Show two folders side by side first" }, false) }
    }

    pub fn copy_paths(&mut self, v: &[PathBuf]) {
        if v.is_empty() { return; }
        let t = v.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\r\n");
        if shell::clip_text(Some(&t)).is_some() { self.say(if v.len() == 1 { "Path copied" } else { "Paths copied" }, false) } else { self.say("The clipboard is busy, try again", false) }
    }
    pub fn open_in(&mut self, what: &str, p: &Path) {
        let ok = crate::tools::open(what, p);
        self.say(&if ok { format!("Opening in {what}") } else { format!("Could not start {what}") }, false);
    }
    /// New names for everything selected, on one sheet.
    pub fn many(&mut self) {
        let files: Vec<(PathBuf, String, bool)> = self.sel.iter().filter_map(|&i| self.rows().get(i)).filter(|i| i.path.parent().is_some() && !i.path.starts_with("tide:clear")).map(|i| (i.path.clone(), i.path.file_name().unwrap_or_default().to_string_lossy().into_owned(), i.dir)).collect();
        if files.len() > 1 { self.batch = Some(Batch { files, find: Edit::default(), with: Edit::default(), second: true }) }
    }
    pub fn start_rename(&mut self, p: &Path) {
        let (n, dir) = (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), tide_core::dir::Item::at(p.to_path_buf()).is_some_and(|i| i.dir));
        let mut e = Edit::new(&n);
        let x = if dir { "" } else { tide_core::kind::ext(&n) };
        e.from = 0;
        e.at = e.s.len() - if x.is_empty() { 0 } else { x.chars().count() + 1 };
        self.rename = Some((p.to_path_buf(), e));
    }
    /// Something Windows did without telling: undo must not reach past it.
    pub fn outside(&mut self) { if !self.undo.borrow().is_empty() { self.can_undo(Done::Fixed("Windows did the last thing itself, so it can't be undone here. Press again for the one before".into())); } }
    pub fn act(&mut self, a: Act, ctrl: bool, shift: bool) -> After {
        let one = self.cur.and_then(|c| self.rows().get(c)).cloned();
        match a {
            Act::Go(p) => self.go(p, None),
            Act::Item(i) => self.pick(i, ctrl, shift),
            Act::Order(s) => { let t = tag(&self.place); self.prefs.keep(&t, |k| k.sort = Some(s)); self.arrange(); self.scroll.to = 0.0 }
            Act::Back => if let Some((p, s)) = self.back.pop() { let at = self.cur.and_then(|c| self.rows().get(c)).map(|i| i.path.clone()); self.fwd.push((self.place.clone(), at)); self.enter_place(p, s) },
            Act::Forward => if let Some((p, s)) = self.fwd.pop() { let at = self.cur.and_then(|c| self.rows().get(c)).map(|i| i.path.clone()); self.back.push((self.place.clone(), at)); self.enter_place(p, s) },
            Act::Up => self.up(),
            Act::Close => return After::Close,
            Act::Min => return After::Min,
            Act::Max => return After::Max,
            Act::Field => self.field = true,
            Act::Views => self.picking = !self.picking,
            Act::View(v) => self.view_to(v),
            // The best search result is not something a person chose.
            Act::Across(cut) => if self.query.s.is_empty() || self.meant { let v = self.chosen(); self.send(v, cut) },
            Act::NewWindow => return After::New(self.place.clone(), None),
            Act::Grip(_) | Act::Slide(..) | Act::Pan | Act::Take(_) | Act::Nothing => {}
            Act::Setup(s) => self.setup(s),
            Act::Set(k, v) => self.set(k, &v, true),
            Act::Do(w) => self.do_it(w),
            Act::Coll(d) => return self.coll_do(d),
            Act::Only(p) => { self.only = if self.only == p { None } else { p }; self.sel.clear(); self.cur = None; self.scroll.to = 0.0; self.arrange(); self.see() }
            Act::Narrow(w, g) => { self.within = w; self.group = g; self.asks() }
            Act::BatchField(b) => if let Some(x) = &mut self.batch { x.second = b },
            Act::Batch(ok) => {
                if !ok { self.batch = None; return After::None; }
                let Some(b) = &self.batch else { return After::None };
                let p = b.plan();
                if p.iter().any(|p| p.is_err()) { return After::None; }
                let v = b.files.iter().zip(p).filter_map(|(f, n)| Some((f.0.clone(), n.ok()?))).collect();
                self.batch = None;
                self.sel.clear();
                self.cur = None;
                self.work.push(Job::Op(Op::Renames(v)));
            }
            Act::Reach(p) => self.reach(p),
            Act::In("Terminal", p) => self.shell_at(&p),
            Act::In(what, p) => self.open_in(what, &p),
            Act::OpenIn(what) => { let p = if what != "T3 Code" { one.map(|i| i.path).filter(|p| !p.starts_with("tide:clear")).or_else(|| self.target()) } else { self.target() }; if let Some(p) = p { self.open_in(what, &p) } }
            Act::Grid => { let s = if self.sheet() == Sheet::Rows { if self.place == Place::Projects { Sheet::Board } else { Sheet::Grid } } else { Sheet::Rows }; let t = tag(&self.place); self.prefs.keep(&t, |k| k.sheet = Some(s)); self.arrange(); self.scroll = Spring::default(); self.reveal = true; self.mark = None }
            Act::NewFolder => match self.here() { Some(d) => self.work.push(Job::Op(Op::Folder(d))), None => self.say("Open a folder first", false) },
            Act::Undo => { let n = self.offers(); self.undo_last(n) }
            Act::Open => if let Some(c) = self.cur { self.open_at(c) },
            Act::CopyPath => {
                let v = match self.chosen() { v if v.is_empty() => self.here().into_iter().collect(), v => v };
                self.copy_paths(&v);
            }
            Act::Terminal => if let Some(d) = self.target() { self.shell_at(&d) },
            Act::Stash => { let v = self.chosen(); if !v.is_empty() { self.stash_add(v) } }
            Act::StashItem(i) => { let p = self.stash.borrow().get(i).cloned(); if let Some(p) = p { self.reach(p) } }
            Act::StashClear => { self.stash.borrow_mut().clear(); NUDGE.set(true) }
            Act::Big => self.big = !self.big && self.cur.is_some(),
            Act::Drag => {}
        }
        After::None
    }
    /// Opens a folder in a window of its own: the wheel button, or Ctrl and Enter.
    pub fn middle(&mut self, x: f32, y: f32) -> After {
        if self.beyond(x, y) { self.flip(); }
        match self.hit(x, y) { Some(Act::Item(i)) => self.own(i), Some(Act::Go(p)) => After::New(p, None), Some(Act::Reach(p)) => After::New(Place::Dir(p.parent().unwrap_or(&p).to_path_buf()), Some(p)), _ => After::None }
    }
    fn own(&self, i: usize) -> After {
        let Some(it) = self.rows().get(i) else { return After::None };
        if let Some(n) = it.path.to_str().and_then(|p| p.strip_prefix("tide:clear/")).and_then(|n| n.parse().ok()) { return After::New(Place::Clear(n), None); }
        if it.dir { After::New(Place::Dir(it.path.clone()), None) } else { it.path.parent().map_or(After::None, |d| After::New(Place::Dir(d.to_path_buf()), Some(it.path.clone()))) }
    }
    pub fn double(&mut self, x: f32, y: f32) -> After {
        if let (Some(Act::Item(i)), false) = (self.hit(x, y), self.prefs.single) { if self.still_there(i) { self.open_at(i) } }
        After::None
    }
    fn still_there(&self, i: usize) -> bool { self.aimed.is_some() && self.rows().get(i).map(|r| &r.path) == self.aimed.as_ref() }
    /// Later things lie on top.
    pub fn hit(&self, x: f32, y: f32) -> Option<Act> { self.hot.iter().rev().find(|h| h.r.has(x, y)).map(|h| h.act.clone()) }

    pub fn key(&mut self, k: u16, ctrl: bool, shift: bool, alt: bool) -> After {
        if let Some(b) = &mut self.batch {
            match k { 0x0D => return self.act(Act::Batch(true), false, false), 0x1B => self.batch = None, 0x09 => b.second = !b.second, _ => { let e = if b.second { &mut b.with } else { &mut b.find }; if k == 0x56 && ctrl { if let Some(t) = shell::clip_text(None) { e.put(t.lines().next().unwrap_or("")) } } else { e.key(k, ctrl, shift); } } }
            return After::None;
        }
        if let Some((_, e)) = &mut self.naming {
            match k { 0x0D | 0x09 => self.name_done(), 0x1B => self.naming = None, 0x56 if ctrl => { if let Some(t) = shell::clip_text(None) { e.put(t.lines().next().unwrap_or("")) } } _ => { e.key(k, ctrl, shift); } }
            return After::None;
        }
        if self.setting.is_some() { match k {
            0x1B => { self.setup(None); return After::None }
            0x28 | 0x26 if !ctrl => { self.pane.to += if k == 0x28 { 70.0 } else { -70.0 }; return After::None }
            0x21 | 0x22 => { self.pane.to += if k == 0x22 { 420.0 } else { -420.0 }; return After::None }
            // Nothing behind the settings is meant now.
            0x2E | 0x0D | 0x71 | 0x75 | 0x08 => return After::None,
            0x41 | 0x43 | 0x58 | 0x56 | 0x44 | 0x45 | 0x47 | 0x4A if ctrl => return After::None,
            0x4E if ctrl && shift => return After::None,
            0x54 if ctrl && !shift => return After::None,
            // Taking back means the settings here, never a file nobody sees.
            0x5A if ctrl => { let n = self.undo.borrow().last().filter(|u| matches!(u.1, Done::Coll(..))).map(|u| u.0); if n.is_some() { self.undo_last(n) } else { self.say("Close the settings to undo what was done with files", false) } return After::None }
            _ => {}
        } }
        if let Some((p, e)) = &mut self.rename {
            match k { 0x0D => { let (p, n) = (p.clone(), e.text()); self.rename = None; self.work.push(Job::Op(Op::Rename(p, n))) } 0x1B => self.rename = None, 0x56 if ctrl => { if let Some(t) = shell::clip_text(None) { e.put(t.lines().next().unwrap_or("")) } } _ => { e.key(k, ctrl, shift); } }
            return After::None;
        }
        let n = self.rows().len();
        let typing = !self.query.s.is_empty() || self.field;
        // Text keys win while there is text, except the ones that move through the results.
        if typing && !alt && !(matches!(k, 0x24 | 0x23) && self.query.s.is_empty()) && !(ctrl && k == 0x41 && !self.sel.is_empty() && self.query.s.is_empty()) && !(k == 0x2E && self.meant && !self.sel.is_empty() && self.query.at == self.query.s.len()) {
            let before = self.query.text();
            if self.query.key(k, ctrl, shift) { if self.query.text() != before { self.asks() } return After::None; }
        }
        // Larger, smaller, and as it was.
        if ctrl && !alt && matches!(k, 0x30 | 0x60 | 0xBB | 0x6B | 0xBD | 0x6D) {
            const Z: [f32; 10] = [70.0, 80.0, 90.0, 100.0, 110.0, 125.0, 140.0, 150.0, 175.0, 200.0];
            let z = self.prefs.zoom;
            let to = match k { 0x30 | 0x60 => 100.0, 0xBB | 0x6B => Z.into_iter().find(|x| *x > z + 1.0).unwrap_or(200.0), _ => Z.into_iter().rev().find(|x| *x < z - 1.0).unwrap_or(70.0) };
            self.set("zoom", &to.to_string(), true);
            self.say(&format!("Everything at {to} %"), false);
            return After::None;
        }
        if self.picking { match k { 0x1B => { self.picking = false; return After::None } 0x31..=0x38 => { self.view_to(View::ALL[(k - 0x31) as usize]); return After::None } _ => {} } }
        let per = self.per_row.max(1);
        let step = |a: &mut App, d: isize| {
            if a.place == Place::Home && a.hits.is_none() {
                let at = a.cur.and_then(|c| a.fit.iter().position(|&i| i == c));
                if let Some(&i) = a.fit.get(at.map_or(0, |p| (p as isize + d).clamp(0, a.fit.len() as isize - 1) as usize)) { a.pick(i, false, shift) }
                return;
            } let c = match a.cur { Some(c) => (c as isize + d).clamp(0, n as isize - 1), None => 0 }; if n > 0 { a.pick(c as usize, false, shift) } };
        match k {
            0x25 if alt => return self.act(Act::Back, false, false),
            0x27 if alt => return self.act(Act::Forward, false, false),
            0x26 if alt => self.up(),
            0x28 | 0x26 if self.spots.len() == n && n > 0 && self.cur.is_some_and(|c| c < n) && matches!(self.sheet(), Sheet::Time | Sheet::Board) => { let i = beside(&self.spots, self.cur.unwrap(), k == 0x28); self.pick(i, false, shift) }
            0x28 => step(self, per as isize),
            0x26 => step(self, -(per as isize)),
            0x09 if self.other.is_some() => self.flip(),
            0x75 => return self.act(Act::Across(!shift), false, false),
            0x31..=0x38 if ctrl => self.view_to(View::ALL[(k - 0x31) as usize]),
            0x0D if ctrl => return match self.cur { Some(c) => self.own(c), None => After::New(self.place.clone(), None) },
            0x25 if per > 1 => step(self, -1),
            0x27 if per > 1 => step(self, 1),
            0x21 | 0x22 => { let h = self.spots.first().map_or(self.prefs.rows, |r| r.h).max(8.0); let d = ((self.page / h) as isize).max(1) * per as isize; step(self, if k == 0x21 { -d } else { d }) }
            0x24 | 0x23 if self.place == Place::Home && self.hits.is_none() => step(self, if k == 0x24 { -9999 } else { 9999 }),
            0x24 if n > 0 => self.pick(0, false, shift),
            0x23 if n > 0 => self.pick(n - 1, false, shift),
            0x0D => { let q = self.query.text(); if let Some(p) = paths::read(&q) { self.ask_where(q.clone(), &q, p) }
                // The results on screen still belong to the letters before. In a moment they are right.
                else if !q.trim().is_empty() && self.answered != q {}
                else if let Some(it) = self.cur.and_then(|c| self.rows().get(c)).cloned() {
                    // A name that came up by itself may not start a program at the first touch.
                    if self.hits.is_some() && !self.meant && !it.dir && tide_core::kind::starts(&it.name) && self.sure.as_ref() != Some(&it.path) { self.say(&format!("Press Enter again to start {}", it.name), false); self.sure = Some(it.path); }
                    else { self.sure = None; self.open_at(self.cur.unwrap()) }
                } }
            0x1B => if self.big { self.big = false } else if typing { self.query = Edit::default(); self.field = false; self.asks() } else { self.sel.clear(); self.cur = None; self.see() },
            0x08 => self.up(),
            0x74 => { self.drives = walk::drives(); self.reload_all() }
            0x71 if self.sel.len() > 1 => self.many(),
            0x71 => if let Some(p) = self.cur.and_then(|c| self.rows().get(c)).map(|i| i.path.clone()).filter(|p| !p.starts_with("tide:clear") && p.parent().is_some()) { self.start_rename(&p) },
            0x2E => { let v = self.chosen(); if !v.is_empty() { self.work.push(Job::Op(Op::Bin(v))) } }
            0x5D => { let v = self.chosen(); return if v.is_empty() { After::Menu(vec![], self.here()) } else { After::Menu(v, None) } }
            0x43 if ctrl && shift => return self.act(Act::CopyPath, false, false),
            0x4E if ctrl && shift => return self.act(Act::NewFolder, false, false),
            0x4E if ctrl => return self.act(Act::NewWindow, false, false),
            0x58 if ctrl && !self.query.s.is_empty() && !self.meant => {}
            0x43 | 0x58 if ctrl => { let v = self.chosen(); if !v.is_empty() { self.say(&format!("{} {}", if v.len() == 1 { v[0].file_name().unwrap_or_default().to_string_lossy().into_owned() } else { format!("{} items", v.len()) }, if k == 0x43 { "copied" } else { "ready to move" }), false); return After::Clip(v, k == 0x58) } }
            0x70 => self.setup(Some(Sec::Keys)),
            0xBC if ctrl => self.setup(Some(Sec::Look)),
            0x54 if ctrl && shift => return After::Again,
            0x56 if ctrl => if let (true, Some(d), Some(p)) = (!shell::clip_has_files() && self.query.s.is_empty(), self.here(), shell::clip_picture()) { self.work.push(Job::Op(Op::Picture(d, p))) } else if shell::clip_has_files() { match self.here() { Some(d) => return After::Paste(d), None => self.say("Open a folder to paste into", false) } } else if let Some(t) = shell::clip_text(None) { if self.query.s.is_empty() { self.submit(&t) } else { self.query.put(t.lines().next().unwrap_or("")); self.asks() } },
            0x57 if ctrl => return After::Close,
            0x41 if ctrl && !self.unseen => { self.sel = if self.place == Place::Home && self.hits.is_none() { self.fit.iter().copied().collect() } else { (0..n).collect() }; self.meant = true; if self.cur.is_none() { self.cur = self.sel.first().copied() } }
            // While writing, this key means the writing, unless the offer to undo is on screen.
            0x5A if ctrl => if self.query.s.is_empty() || self.offers().is_some() { self.undo_last(None) },
            0x48 if ctrl => { let h = !self.prefs.hidden; self.set("hidden", if h { "yes" } else { "no" }, true); self.say(if h { "Showing hidden files" } else { "Hidden files are out of sight" }, false) }
            0x4C | 0x46 if ctrl => self.field = true,
            0x44 if ctrl => return self.act(Act::Stash, false, false),
            0x47 if ctrl => return self.act(Act::Grid, false, false),
            0x45 if ctrl => if let Some(t) = crate::tools::editor() { return self.act(Act::OpenIn(t.name), false, false) },
            0x4A if ctrl && crate::tools::found().iter().any(|t| t.name == "T3 Code") => return self.act(Act::OpenIn("T3 Code"), false, false),
            0x54 if ctrl => return self.act(Act::Terminal, false, false),
            _ => {}
        }
        After::None
    }
    pub fn char(&mut self, c: char) {
        if c.is_control() || self.picking { return; }
        if let Some(b) = &mut self.batch { if b.second { &mut b.with } else { &mut b.find }.put(&c.to_string()); return; }
        if let Some((_, e)) = &mut self.naming { e.put(&c.to_string()); return; }
        if let Some((_, e)) = &mut self.rename { e.put(&c.to_string()); return; }
        if self.setting.is_some() && c == ' ' { return; }
        // Writing is searching, whatever was open.
        self.setting = None;
        if c == ' ' && self.query.s.is_empty() { if self.cur.is_some() { self.big = !self.big } return; }
        self.big = false;
        self.query.put(&c.to_string());
        self.asks();
    }
    /// Letters beyond the first 65,536 arrive in two messages.
    pub fn surrogate(&mut self, u: u16) -> Option<char> {
        if (0xd800..0xdc00).contains(&u) { self.half = Some(u); return None; }
        match self.half.take() { Some(h) => char::decode_utf16([h, u]).next()?.ok(), None => char::from_u32(u as u32) }
    }
    pub fn pressed(&mut self, x: f32, y: f32, ctrl: bool, shift: bool) {
        self.mouse = (x, y);
        if self.rename.is_some() && self.beyond(x, y) { if let Some((p, e)) = self.rename.take() { self.work.push(Job::Op(Op::Rename(p, e.text()))); } }
        if self.beyond(x, y) { self.flip(); }
        let h = self.hit(x, y);
        self.aimed = if let Some(Act::Item(i)) = h { self.rows().get(i).map(|r| r.path.clone()) } else { None };
        if self.naming.is_some() { self.name_done(); }
        if self.rename.is_some() { if let Some((p, e)) = self.rename.take() { self.work.push(Job::Op(Op::Rename(p, e.text()))); } }
        match h {
            Some(Act::Item(i)) => {
                let held = self.sel.contains(&i);
                // Pressing on one of several must not drop the others: they may be about to be dragged.
                if !(held && self.sel.len() > 1) || ctrl || shift { self.pick(i, ctrl, shift); }
                self.press = Some((x, y, Act::Item(i), held && !ctrl && !shift));
            }
            Some(a) => { match &a { Act::Grip(g) => self.grab(*g, x), Act::Pan => self.pull = (self.near.1, self.near.2, 0.0), _ => {} } self.press = Some((x, y, a.clone(), false)); if matches!(a, Act::Slide(..)) { self.slide(&a, x, false); } }
            // A gap between the pieces of the settings is not a place to choose from.
            None if self.setting.is_some() && self.pane_at.has(x, y) || self.batch.is_some() => {}
            None => { if !ctrl { self.sel.clear(); self.cur = None; self.see(); } self.band = Some((x, y)); self.press = Some((x, y, Act::Big, false)); }
        }
    }
    fn slide(&mut self, a: &Act, x: f32, keep: bool) { if let Act::Slide(k, lo, hi, x0, w) = a { let v = lo + ((x - x0) / w.max(1.0)).clamp(0.0, 1.0) * (hi - lo); self.set(k, &format!("{v:.0}"), keep); } }
    /// Moves a line between two pieces along with the pointer.
    fn tug(&mut self, g: Grip, x: f32, keep: bool) { let (was, from, by) = self.pull; self.set(g.key(), &format!("{:.4}", was + (x - from) * by), keep); }
    pub fn moved(&mut self, x: f32, y: f32) -> After {
        self.mouse = (x, y);
        let Some((px, py, act, _)) = self.press.clone() else { return After::None };
        match &act {
            Act::Grip(g) => { self.tug(*g, x, false); return After::None }
            Act::Slide(..) => { self.slide(&act, x, false); return After::None }
            Act::Pan => { let (r, k) = (self.look_at, self.near.0); self.near.1 = (self.pull.0 - (x - px) / (r.w * k).max(1.0)).clamp(0.0, 1.0); self.near.2 = (self.pull.1 - (y - py) / (r.h * k).max(1.0)).clamp(0.0, 1.0); return After::None }
            _ => {}
        }
        if let Some((bx, by)) = self.band {
            let r = rect(bx.min(x), by.min(y), (bx - x).abs(), (by - y).abs());
            let area = self.area;
            self.sel = self.hot.iter().filter_map(|h| match h.act { Act::Item(i) if h.r.w > 0.0 && area.has(h.r.x + h.r.w / 2.0, h.r.y + h.r.h / 2.0) && h.r.x < r.right() && h.r.right() > r.x && h.r.y < r.bottom() && h.r.bottom() > r.y => Some(i), _ => None }).collect();
            self.cur = self.sel.first().copied();
            return After::None;
        }
        if (x - px).hypot(y - py) < 5.0 { return After::None; }
        match act {
            Act::Item(_) => { self.press = None; After::Drag(self.chosen()) }
            Act::Reach(p) | Act::Take(p) => { self.press = None; After::Drag(vec![p]) }
            Act::StashItem(_) => { self.press = None; After::Drag(self.stash.borrow().clone()) }
            Act::Drag if !self.stash.borrow().is_empty() && py > self.widths.bar => { self.press = None; After::Drag(self.stash.borrow().clone()) }
            _ => After::None,
        }
    }
    pub fn released(&mut self, x: f32, y: f32, ctrl: bool, shift: bool) -> After {
        let was = self.press.take();
        if self.band.take().is_some() { self.see(); return After::None; }
        match was {
            Some((_, _, Act::Item(i), true)) if self.sel.len() > 1 => { self.pick(i, false, false); After::None }
            Some((_, _, Act::Item(i), _)) if self.prefs.single && !ctrl && !shift && self.sel.len() == 1 && self.hit(x, y) == Some(Act::Item(i)) && self.still_there(i) => { self.open_at(i); After::None }
            Some((_, _, Act::Item(_), _)) | None => After::None,
            Some((_, _, Act::Grip(g), _)) => { self.tug(g, x, true); After::None }
            Some((_, _, a @ Act::Slide(..), _)) => { self.slide(&a, x, true); After::None }
            Some((_, _, a, _)) => if self.hit(x, y) == Some(a.clone()) { self.act(a, ctrl, shift) } else { After::None },
        }
    }
    pub fn context(&mut self, x: f32, y: f32) -> After {
        self.mouse = (x, y);
        if self.beyond(x, y) { self.flip(); }
        match self.hit(x, y) {
            Some(Act::Item(i)) => { if !self.sel.contains(&i) { self.pick(i, false, false) } After::Menu(self.chosen(), None) }
            Some(Act::Go(Place::Dir(p)) | Act::Reach(p) | Act::Take(p)) => After::Menu(vec![p], None),
            Some(Act::Go(Place::Coll(id))) => { self.setting = None; self.setup(Some(Sec::Colls)); self.opened = Some(id); After::None }
            None if self.batch.is_some() || self.setting.is_some() && self.pane_at.has(x, y) => After::None,
            Some(Act::StashItem(i)) => After::Menu(self.stash.borrow().get(i).cloned().into_iter().collect(), None),
            None => { self.sel.clear(); self.cur = None; self.see(); match self.here() { Some(d) => After::Menu(vec![], Some(d)), None => After::None } }
            _ => After::None,
        }
    }
    /// The folder that would receive something dropped here, and where to show it.
    pub fn landing(&mut self, x: f32, y: f32) -> Option<(PathBuf, Rect)> {
        if self.beyond(x, y) { return self.over_there(|a| a.lands(x, y)).flatten(); }
        self.lands(x, y)
    }
    fn lands(&self, x: f32, y: f32) -> Option<(PathBuf, Rect)> {
        let h = self.hot.iter().rev().find(|h| h.r.has(x, y));
        match h.map(|h| (&h.act, h.r)) {
            Some((Act::Item(i), r)) => if let Some(it) = self.rows().get(*i) { if it.dir { return Some((it.path.clone(), r)); } },
            Some((Act::Go(Place::Dir(p)), r)) => return Some((p.clone(), r)),
            Some((Act::Reach(p), r)) => return p.parent().map(|d| (d.to_path_buf(), r)),
            Some((Act::Go(Place::Coll(id)), r)) => return Some((format!("{JOIN}{id}").into(), r)),
            Some((Act::Take(_) | Act::Pan | Act::Nothing, _)) => return None,
            Some((Act::Only(Some(p)), r)) => return Some((p.clone(), r)),
            _ => {}
        }
        if self.batch.is_some() || self.setting.is_some() && self.pane_at.has(x, y) { return None; }
        let list = self.glass.iter().find(|g| g.has(x, y)).copied()?;
        // Between the files of several folders there is no saying which one is meant.
        if let (Place::Coll(id), None, None) = (&self.place, &self.hits, &self.only) { if self.prefs.coll(id).is_none_or(|c| c.from.len() != 1) { return None; } }
        self.here().map(|d| (d, list))
    }
    pub fn wheel(&mut self, d: f32, ctrl: bool) {
        let (x, y) = self.mouse;
        if self.setting.is_some() && self.pane_at.has(x, y) { self.pane.to -= d * 90.0; return; }
        if self.look_at.has(x, y) {
            match &self.look { Some((_, Seen::Text(_))) => if ctrl { let v = self.prefs.print * 1.1f32.powf(d); self.set("print", &v.to_string(), true) } else { self.near.2 = (self.near.2 - d * 3.0).clamp(0.0, self.folded.2.len().saturating_sub(4) as f32) }
                // Closer to what the pointer is on.
                Some((_, Seen::Picture(_))) => { let (r, k) = (self.look_at, self.near.0); let n = (k * 1.25f32.powf(d)).clamp(1.0, 24.0); let (px, py) = ((x - r.x) / r.w - 0.5, (y - r.y) / r.h - 0.5); let hold = |c: f32, p: f32| (c + p / k - p / n).clamp(0.0, 1.0); self.near = if n <= 1.001 { (1.0, 0.5, 0.5) } else { (n, hold(self.near.1, px), hold(self.near.2, py)) } }
                _ => {} }
            return;
        }
        if ctrl {
            // Larger or smaller pictures where there are pictures, taller or lower lines elsewhere.
            if self.beyond(x, y) { self.flip(); }
            let (k, v) = if self.sheet() == Sheet::Rows { ("rows", self.prefs.rows + d * 3.0) } else { ("thumb", self.prefs.thumb * 1.12f32.powf(d)) };
            self.set(k, &v.to_string(), true);
            return;
        }
        if self.side_at.has(self.mouse.0, self.mouse.1) { self.side.to = (self.side.to - d * 68.0).clamp(0.0, self.side_room); return; }
        let by = |a: &mut App| a.scroll.to = (a.scroll.to - d * 3.0 * a.prefs.rows.max(30.0)).clamp(0.0, a.room);
        if self.beyond(self.mouse.0, self.mouse.1) { self.over_there(by); } else { by(self) }
    }

    /// A picture for `it`, asked for the first time it is seen.
    pub fn icon(&mut self, it: &Item, px: i32, thumb: bool) -> Option<ID2D1Bitmap1> {
        let real = thumb && matches!(it.kind, Kind::Picture | Kind::Video);
        let ext = tide_core::kind::ext(&it.name).to_lowercase();
        let own = matches!(ext.as_str(), "exe" | "lnk" | "ico" | "url" | "msi");
        let size = if px > 512 && real { 1024 } else if px > 256 && real { 512 } else if px > 64 { 256 } else { 64 };
        let k = if real { format!("t{size}|{}|{}", it.path.display(), it.time) } else if it.dir { if it.path.parent().is_none() { it.path.display().to_string() } else { format!("d{size}") } } else if own { format!("f{size}|{}", it.path.display()) } else { format!("e{size}|{ext}") };
        if let Some(b) = self.icons.get(&k) {
            if b.is_some() || !real { return b.clone(); }
            return self.icon(&Item { kind: Kind::Other, ..it.clone() }, px, false);
        }
        if !self.asked.contains_key(&k) {
            self.asked.insert(k.clone(), Instant::now());
            self.work.push(Job::Icon(k, if it.dir && it.path.parent().is_some() { std::env::var_os("SystemRoot").unwrap_or_default().into() } else { it.path.clone() }, size, real));
        }
        None
    }
    pub fn tick(&mut self) -> bool {
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        let (t, d) = feel(&self.prefs.feel);
        self.bigness.to = if self.big { 1.0 } else { 0.0 };
        self.side.to = self.side.to.clamp(0.0, self.side_room);
        self.pane.to = self.pane.to.clamp(0.0, self.pane_room);
        // Another window may have changed the order this folder is kept in.
        let right = |a: &mut App| if a.sorted.is_some_and(|s| s != (a.order(), a.prefs.hidden, a.prefs.first)) { a.arrange() };
        right(self);
        self.over_there(right);
        let firm = |k: f32| if d <= 0.0 { d } else { d.max(k) };
        let mut m = self.open.step(dt, t, firm(0.85));
        m |= self.bigness.step(dt, t * 0.9, firm(0.85));
        m |= self.side.step(dt, (t * 0.6).min(0.28), 1.0);
        m |= self.pane.step(dt, (t * 0.6).min(0.28), 1.0);
        let glide = |a: &mut App| {
            a.scroll.to = a.scroll.to.clamp(0.0, a.room);
            let mut m = a.enter.step(dt, t, d);
            m |= a.scroll.step(dt, (t * 0.6).min(0.28), 1.0);
            if let Some((y, h)) = &mut a.mark { m |= y.step(dt, t * 0.55, firm(0.7)); m |= h.step(dt, t * 0.55, firm(1.0)); }
            m
        };
        m |= glide(self);
        m |= self.over_there(glide).unwrap_or(false);
        // Only for something looked at for a moment, not for everything passed on the way.
        if self.since.elapsed().as_millis() > 450 {
            if let Some(i) = self.cur.and_then(|c| self.rows().get(c)).filter(|i| !i.dir).map(|i| (i.path.clone(), i.landed)) {
                if !self.who.contains_key(&i.0) { self.who.insert(i.0.clone(), String::new()); self.work.push(Job::Who(i.0, i.1, self.prefs.makers)); }
            }
            if let Some(p) = self.cur.and_then(|c| self.rows().get(c)).filter(|i| i.dir && !i.path.starts_with("tide:clear") && i.path.parent().is_some()).map(|i| i.path.clone()) {
                if !self.weights.contains_key(&p) { self.weights.insert(p.clone(), (0, 0, false)); self.work.push(Job::Weigh(p)); }
            }
            // Seen large or from close by, a picture is fetched once more with all its detail.
            if let (Some((p, Seen::Picture(b))), true) = (&self.look, self.sharp == 1400) {
                let have = unsafe { b.GetPixelSize() };
                let need = self.look_at.w.max(self.look_at.h) * self.g.as_ref().map_or(1.0, |g| g.scale) * self.near.0;
                if need > 1500.0 && have.width.max(have.height) >= 1390 { self.sharp = 4200; self.work.push(Job::Look(p.clone(), Kind::Picture, 4200)); }
            }
        } else { m = true }
        if self.toast.as_ref().is_some_and(|t| t.1.elapsed().as_secs_f32() > if t.2.is_some() { 9.0 } else { 5.0 }) { self.toast = None; m = true; }
        m
    }
    pub fn count_words(&self) -> String {
        let (n, busy) = self.work.status();
        let num = |n: usize| if n >= 1_000_000 { format!("{:.1} million", n as f32 / 1e6) } else { format!("{}", n) };
        if busy && n == 0 { let s = self.work.seen.load(std::sync::atomic::Ordering::Relaxed); if s > 0 { format!("Reading your drives, {} files so far", num(s)) } else { "Getting ready".into() } } else { format!("{} files{}", num(n), if busy { ", still reading" } else { "" }) }
    }
    pub fn ago(&self, t: u32) -> String { if t == 0 { String::new() } else if self.prefs.dates == "date" { crate::view::day_words(t) } else { dir::age_words(t, now()) } }
    fn shell_at(&mut self, d: &Path) { if !crate::tools::terminal(d) { self.say("Could not open a terminal here", false) } }
}
/// The name a place is remembered under.
fn tag(p: &Place) -> String {
    match p { Place::Dir(d) => d.to_string_lossy().to_lowercase(), Place::Copies(d) => format!("copies {}", d.to_string_lossy().to_lowercase()), Place::Coll(id) => id.clone(), p => format!("{p:?}").to_lowercase() }
}
/// The nearest one in the next line up or down.
fn beside(v: &[Rect], at: usize, down: bool) -> usize {
    let c = v[at];
    let line = |y: f32| (0..v.len()).filter(|&i| (v[i].y - y).abs() < 1.0).min_by(|&a, &b| (v[a].x - c.x).abs().total_cmp(&(v[b].x - c.x).abs())).unwrap_or(at);
    if down { v[at..].iter().find(|r| r.y > c.y + 1.0).map_or(v.len() - 1, |r| line(r.y)) } else { v[..at].iter().rev().find(|r| r.y < c.y - 1.0).map_or(0, |r| line(r.y)) }
}
