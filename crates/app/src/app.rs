//! What is open, what is selected, and what every key and click does.
use crate::cmds;
use crate::colls;
use crate::fun::Beat;
use crate::gfx::*;
use crate::lang::tr;
use crate::look::{Peek, Read, Seen};
use crate::panel::{self, Panel};
use crate::set::{CollDo, Sec};
use crate::prefs::*;
use crate::shell::{self, Done, Op};
use crate::work::*;
use tide_core::dir::{self, Item, Sort};
use tide_core::{git, index, kind::{Group, Kind}, now, paths, pics, rename, walk, Sorted};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

#[path = "hands.rs"]
mod hands;

#[derive(Clone, Debug, PartialEq)]
pub enum Act { /// Into a folder that leads to another computer, although it does.
    Pass, Go(Place), Item(usize), Order(Sort), Views, View(View), Across(bool), NewWindow, Reach(PathBuf), /// The file that is looked at: dragging takes it along.
    Take(PathBuf), /// Something lies here and a click does nothing.
    Nothing, Grip(Grip), Setup(Option<Sec>), Set(&'static str, String), Slide(&'static str, f32, f32, f32, f32), Do(&'static str), Coll(CollDo), Only(Option<PathBuf>), Narrow(bool, Group), Batch(bool), BatchField(bool), Pan, In(&'static str, PathBuf), OpenIn(&'static str), Back, Forward, Up, Close, Min, Max, Field, Grid, NewFolder, Undo, Open, CopyPath, Terminal, Stash, StashItem(usize), StashClear, Big, Drag,
    /// Something from the table of commands.
    Cmd(&'static str), Peek(Peek), Panel(panel::On), /// The folders beside this one.
    Beside(PathBuf), StashHere(bool), StashDrop(usize), BatchPick(u8, i32), /// Holds a copy, lets it go on, or stops it.
    Flow(u64, bool), /// Folds or unfolds a heading of a list, or a part of the side bar.
    Fold(String), FoldPart(String), /// Opens or shuts a folder in the tree.
    Branch(PathBuf), Seek(String), /// Waits for the key a command shall have.
    Bind(&'static str), Unbind(&'static str), Unskip(usize), Raise(&'static str, &'static str), Flip(&'static str, &'static str), OwnColour(u8, u32) }
/// What a control is for somebody who can't see it.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Role { #[default] Button, Row, Switch(bool), Slider, Text }
#[derive(Clone)]
pub struct Hot { pub r: Rect, pub act: Act, pub name: String, pub role: Role }
/// Things that run their own message loop, and so must happen after the state is let go.
#[derive(Debug, Clone, PartialEq)]
pub enum After { None, Folders(String, bool), Again, Menu(Vec<PathBuf>, Option<PathBuf>), Drag(Vec<PathBuf>), /// The window Windows has for picking a program, and the one about a file.
    With(PathBuf), Props(Vec<PathBuf>), Paste(PathBuf), Clip(Vec<PathBuf>, bool), New(Place, Option<PathBuf>), Close, Min, Max, SaveSettings, LoadSettings, SaveLook, LoadLook, /// A place only Windows has, such as This PC with its phones and cameras.
    Windows(String) }

/// The stash, and what could only be written beside it.
fn stash_files() -> (PathBuf, PathBuf) { let d = crate::work::store(); (d.join("stash.txt"), d.join("stash-more.txt")) }
/// The stash as it was saved. `None` when it is there and can't be read just now.
fn read_stash() -> Option<Vec<PathBuf>> {
    let (f, more) = stash_files();
    let mut v: Vec<PathBuf> = vec![];
    for f in [f, more] {
        match tide_core::store::own(&f, 4 << 20) {
            Err(e) if !matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData) => return None,
            t => for l in String::from_utf8_lossy(&t.unwrap_or_default()).lines() {
                if let Some((a, b)) = l.strip_prefix('\t').and_then(|l| l.split_once('\t')) { v = follow(v, &[(a.into(), Some(PathBuf::from(b)).filter(|b| b.is_absolute()))]); continue; }
                let p = PathBuf::from(l);
                if p.is_absolute() && !v.contains(&p) { v.push(p) }
            },
        }
    }
    Some(v)
}
fn follow(v: Vec<PathBuf>, w: &[(PathBuf, Option<PathBuf>)]) -> Vec<PathBuf> { let now = moves(w); v.into_iter().filter_map(|p| now(&p).unwrap_or(Some(p))).collect() }
/// What went elsewhere while the stash of last time could not be read.
static WAITS: std::sync::Mutex<Vec<Vec<(PathBuf, Option<PathBuf>)>>> = std::sync::Mutex::new(vec![]);
/// The stash of last time is there but could not be read.
pub static UNREAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The lines between the pieces, which can be dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip { Side, Preview, Column(u8), Split, Wide(Field) }
impl Grip {
    pub fn key(self) -> &'static str { match self { Grip::Side => "side", Grip::Preview => "prev", Grip::Column(_) => "col", Grip::Split => "split", Grip::Wide(f) => f.key() } }
}
/// New names for everything that is selected, being thought up.
pub struct Batch { pub files: Vec<(PathBuf, rename::Old)>, pub find: Edit, pub with: Edit, pub second: bool, pub start: usize }
impl Batch {
    pub fn plan(&self) -> Vec<Result<String, String>> {
        let n: Vec<rename::Old> = self.files.iter().map(|f| f.1.clone()).collect();
        rename::plan_all(&n, &rename::Way { find: self.find.text(), with: self.with.text(), start: self.start })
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
pub const BIN: &str = "tide:bin";

#[derive(Default, Clone)]
pub struct Edit { pub s: Vec<char>, pub at: usize, pub from: usize, /// What stood there before, for Ctrl+Z, and whether single letters are being written.
    was: Vec<(Vec<char>, usize)>, letters: bool }
impl Edit {
    pub fn new(t: &str) -> Edit { let s: Vec<char> = t.chars().collect(); Edit { at: s.len(), from: s.len(), s, ..Default::default() } }
    /// The same with all of it chosen, so that writing takes its place.
    pub fn whole(t: &str) -> Edit { Edit { from: 0, ..Edit::new(t) } }
    pub fn text(&self) -> String { self.s.iter().collect() }
    pub fn span(&self) -> (usize, usize) { (self.at.min(self.from), self.at.max(self.from)) }
    pub fn put(&mut self, t: &str) {
        let (a, b) = self.span();
        let n: Vec<char> = t.chars().filter(|c| !c.is_control()).collect();
        // Letters written one after another are taken back together.
        let one = n.len() == 1 && n[0] != ' ' && a == b;
        if !(one && self.letters) { self.was.push((self.s.clone(), self.at)); if self.was.len() > 100 { self.was.remove(0); } }
        self.letters = one;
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
        if !(0x30..=0x5A).contains(&k) { self.letters = false }
        match k {
            0x43 | 0x58 if ctrl => { if a != b && shell::clip_text(Some(&self.s[a..b].iter().collect::<String>())).is_some() && k == 0x58 { self.put("") } return true }
            0x56 if ctrl => { if let Some(t) = shell::clip_text(None) { self.put(t.lines().find(|l| !l.trim().is_empty()).unwrap_or("")) } return true }
            0x5A if ctrl => { if let Some((s, at)) = self.was.pop() { (self.s, self.at, self.from, self.letters) = (s, at, at, false) } return true }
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

/// Everything that belongs to one list of files. A window showing two folders keeps the one in use in
/// the `App` itself and the other here, and swaps them when the other side is used.
/// Where a path is after these moves: through itself or a folder it lies in. The outer `None`: nothing happened to it.
/// Their names, with as much of the way there as it takes that no two look alike.
fn tell_apart(v: &[&Path]) -> Vec<String> {
    let end = |p: &Path, n: usize| { let c: Vec<_> = p.components().collect(); c[c.len().saturating_sub(n)..].iter().collect::<PathBuf>().to_string_lossy().into_owned() };
    let mut long = vec![1; v.len()];
    loop {
        let names: Vec<String> = v.iter().zip(&long).map(|(p, n)| end(p, *n)).collect();
        let mut seen: HashMap<String, usize> = Default::default();
        for n in &names { *seen.entry(n.to_lowercase()).or_default() += 1; }
        let mut more = false;
        for (i, n) in names.iter().enumerate() { if seen[&n.to_lowercase()] > 1 && long[i] < v[i].components().count() { long[i] += 1; more = true; } }
        if !more { return names; }
    }
}
fn moves(v: &[(PathBuf, Option<PathBuf>)]) -> impl Fn(&Path) -> Option<Option<PathBuf>> + use<> {
    let key = |p: &Path| p.to_string_lossy().to_lowercase();
    let to: HashMap<String, Option<PathBuf>> = v.iter().map(|m| (key(&m.0), m.1.clone())).collect();
    move |p| p.ancestors().find_map(|a| to.get(&key(a)).map(|t| t.as_ref().map(|t| { let r = p.strip_prefix(a).unwrap(); if r.as_os_str().is_empty() { t.clone() } else { t.join(r) } })))
}
macro_rules! half { ($($f:ident: $t:ty),* $(,)?) => {
    #[derive(Default)]
    pub struct Half { $(pub $f: $t),* }
    impl App { fn swap(&mut self) -> bool { let Some(o) = self.other.as_mut() else { return false }; $(std::mem::swap(&mut self.$f, &mut o.$f);)* true } }
} }
half! {
    place: Place, back: Vec<(Place, Option<PathBuf>)>, fwd: Vec<(Place, Option<PathBuf>)>, all: Vec<Item>, items: Rc<Vec<Item>>, seen_much: bool, hits: Option<Rc<Vec<Item>>>, took: f32, query: Edit, field: bool,
    meant: bool, rename: Option<(PathBuf, Edit)>, sel: BTreeSet<usize>, cur: Option<usize>, anchor: usize, problem: Option<String>, loading: Option<Instant>, gen: u64, want: Option<PathBuf>,
    fit: Vec<usize>, scroll: Spring, room: f32, per_row: usize, page: f32, reveal: bool, enter: Spring, mark: Option<(Spring, Spring)>, spots: Vec<Rect>, area: Rect, rows_at: Rect,
    quest: u64, hunt: u64, only: Option<PathBuf>, within: bool, group: Group, sorted: Option<(Sort, bool, bool, bool, By)>, unseen: bool, answered: String,
    heads: Vec<(usize, String)>, shut_groups: HashSet<String>, hit_order: Option<Sort>, said: String, close: bool, more: bool,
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
    /// The part of it that the rows move in.
    pub rows_at: Rect,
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
    /// Which search this side waits for.
    hunt: u64,
    /// The one folder of a collection that is shown, when not all are.
    pub only: Option<PathBuf>,
    /// What a search is narrowed to: this folder, and one kind of thing.
    pub within: bool,
    pub group: Group,
    /// How the list was put in order last.
    sorted: Option<(Sort, bool, bool, bool, By)>,
    /// Where each heading of a list gathered by kind, date or size stands, and which are folded up.
    pub heads: Vec<(usize, String)>,
    pub shut_groups: HashSet<String>,
    /// The order the results were asked for in, and what is known about them.
    pub hit_order: Option<Sort>,
    pub said: String,
    pub close: bool,
    pub more: bool,
    /// There is no room for the list now, so nothing in it can be chosen.
    pub unseen: bool,
    /// The words that the results on screen were found with.
    answered: String,
    /// What the button went down on. Two clicks open that and nothing that slid under the pointer meanwhile.
    aimed: Option<PathBuf>,
    /// The program Enter was pressed on once already.
    sure: Option<PathBuf>,
    /// What comes up over the window for a moment.
    pub panel: Option<Panel>,
    /// Counts what came up, so that an answer that comes late knows whether it is still wanted. And when a question came up by itself.
    pub turn: u64, pub late: Option<Instant>,
    pub pending: Option<(String, Rc<dyn Fn(&mut App, PathBuf) -> After>)>,
    /// More that is to be undone, one after another.
    pub queue: Vec<Done>,
    /// What was selected when something new was asked for that takes its place.
    pub swap: Option<Vec<PathBuf>>,
    /// The tree has yet to be turned to where one is.
    pub turn_tree: bool,
    pub redo: Rc<RefCell<Vec<Done>>>,
    /// What the first screen was made from.
    laid: String,
    /// How far one is with reading the file that is looked at.
    pub read: Read,
    pub read_of: Option<PathBuf>,
    /// The preview was clicked, so keys are about it.
    pub peeking: bool,
    /// When to draw again although nothing happens, in milliseconds.
    pub again: Option<u32>,
    pub loud_was: f32,
    /// How much folders hold. An empty answer is one that is still being worked out.
    pub sums: HashMap<PathBuf, Option<index::Total>>,
    pub sum_asks: Vec<PathBuf>,
    /// What Git says about the files of a folder, and which branch it is on.
    pub gits: HashMap<PathBuf, (HashMap<PathBuf, git::Mark>, Option<String>)>,
    pub idle: Instant,
    pub stirred: bool,
    /// The control the keyboard is on, and where it was.
    pub focus: Option<(Act, f32, f32)>,
    /// From here on lies what covers the window now.
    pub hot_from: usize,
    pub beats: crate::fun::Beats,
    pub ate: bool,
    pub tips: Vec<(Rect, String, String)>,
    pressed_at: Instant,
    /// Where the pinned folders and their headings stand, and the one that is being moved.
    pub pin_spots: Vec<(Rect, PathBuf)>,
    pub lifted: Option<PathBuf>,
    /// Folders of the tree that are open.
    pub branches: BTreeSet<PathBuf>,
    /// The command that waits for a key.
    pub binding: Option<&'static str>,
    /// Something else than undo that a message offers.
    pub offer: Option<(String, Act)>,
    /// Somebody has the screen read out.
    pub listens: bool,
    /// The pointer is on something that opens like a link.
    pub hand: bool,
    pub field_at: Rect,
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
    pub win: (bool, bool, bool),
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
    pub items: Rc<Vec<Item>>,
    /// Whether most of them are pictures.
    pub seen_much: bool,
    pub tiles: [Vec<Item>; 6],
    pub flat: Rc<Vec<Item>>,
    pub hits: Option<Rc<Vec<Item>>>,
    pub took: f32,
    pub query: Edit,
    pub field: bool,
    /// The text field the mouse is marking something in.
    pub writing: Option<usize>,
    /// A second click on a name that was chosen already: it gets changed, unless something else happens first.
    pub slow: Option<(Instant, PathBuf)>,
    pub woke: Instant,
    /// The letters of a name that is looked for in the list, and when the last one came.
    pub leap: (String, Instant),
    /// What was chosen before a box was drawn with Ctrl held down.
    pub band_was: BTreeSet<usize>,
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
    /// Where the right button went down.
    pub right: Option<(f32, f32)>,
    pub band: Option<(f32, f32)>,
    pub drop: Option<Rect>,
    pub icons: HashMap<String, Option<ID2D1Bitmap1>>,
    asked: std::collections::HashSet<String>,
    pub look: Option<(PathBuf, Seen)>,
    pub big: bool,
    pub stash: Rc<RefCell<Vec<PathBuf>>>,
    /// What was said last, when, and which entry of the undo list it offers to take back.
    pub toast: Option<(String, Instant, Option<u64>)>,
    pub undo: Rc<RefCell<Vec<(u64, Done)>>>,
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
            beats: Default::default(), hunt: 0, swap: None, turn_tree: false, listens: false, hwnd, other: None, left: true, aside: false, spots: vec![], area: Rect::default(), shape: match prefs.shape { View::Two | View::Pill => View::Preview, v => v }, picking: false, full: None, held: false, arriving: false, titled: None, quest: 0, only: None, within: false, group: Group::All, sorted: None, unseen: false, answered: String::new(), aimed: None, sure: None, heads: vec![], shut_groups: HashSet::new(), hit_order: None, said: String::new(), close: false, more: false, panel: None, pending: None, queue: vec![], redo: Default::default(), laid: String::new(), turn: 0, late: None, right: None, read: Read::default(), read_of: None, peeking: false, again: None, loud_was: 60.0, sums: HashMap::new(), sum_asks: vec![], gits: HashMap::new(), idle: Instant::now(), stirred: false, focus: None, hot_from: 0, ate: false, tips: vec![], pressed_at: Instant::now(), pin_spots: vec![], lifted: None, branches: BTreeSet::new(), binding: None, offer: None, hand: false, field_at: Rect::default(), looked: (0, 0), sharp: 0, setting: None, pane: Spring::default(), pane_room: 0.0, pane_at: Rect::default(), opened: None, naming: None, batch: None, win: (false, false, false), widths: Widths::default(), pull: (0.0, 0.0, 1.0), look_at: Rect::default(), near: (1.0, 0.5, 0.5), weights: HashMap::new(), boarded: Instant::now(), fresh: HashMap::new(), known: 0, count: 0, weight: 0, g: Some(g), work, rx, theme: theme(&prefs.look), trail: HashMap::new(), who: HashMap::new(), since: Instant::now(), leaving: false, dropped: false, meant: false, tidied: false, prefs, place: Place::Home, back: vec![], fwd: vec![], all: vec![], items: Default::default(), seen_much: false, tiles: Default::default(), flat: Default::default(), hits: None, took: 0.0,
            query: Edit::default(), field: false, writing: None, slow: None, woke: Instant::now(), leap: (String::new(), Instant::now()), band_was: BTreeSet::new(), rows_at: Rect::default(), rename: None, sel: BTreeSet::new(), cur: None, anchor: 0, problem: None, loading: None, gen: 0, want: None, fit: vec![],
            scroll: Spring::default(), side: Spring::default(), side_room: 0.0, side_at: rect(0.0, 0.0, 0.0, 0.0), room: 0.0, per_row: 1, page: 400.0, reveal: false, hot: vec![], glass: vec![], half: None, mouse: (-1.0, -1.0), press: None, band: None, drop: None, icons: HashMap::new(), asked: Default::default(), look: None, big: false, stash: Default::default(), toast: None, undo: Default::default(),
            drives: vec![], open: Spring::between(0.0, 1.0), enter: Spring::at(1.0), mark: None, bigness: Spring::at(0.0), active: true, last: Instant::now(),
        };
        a.work.reads.store(a.prefs.words, std::sync::atomic::Ordering::Relaxed);
        a.work.collect(&a.prefs.colls);
        crate::lang::set(&a.prefs.lang);
        a.wants();
        a.paint(false);
        a.look_drives();
        a.work.refresh_home();
        a.fetch_stash();
        if std::mem::take(&mut a.prefs.older) {
            a.say("Some keys mean what they mean in Explorer now, such as Backspace, F6 and Ctrl+R");
            a.offer = Some(("All keys".into(), Act::Cmd("keys")));
            a.prefs.save();
        }
        if let Some(t) = crate::prefs::TROUBLE.get() { a.say(t); }
        a
    }
    /// Another window beside this one, which starts with everything already fetched here.
    pub fn another(&self, hwnd: isize, g: Gfx, work: Line, rx: mpsc::Receiver<News>) -> App {
        let mut a = App::new(hwnd, g, work, rx, self.prefs.clone());
        a.drives = self.drives.clone();
        (a.known, a.stash, a.undo, a.redo, a.tiles, a.tidied, a.icons, a.fresh) = (self.known, self.stash.clone(), self.undo.clone(), self.redo.clone(), self.tiles.clone(), self.tidied, self.icons.clone(), self.fresh.clone());
        a.flatten();
        a
    }
    /// A drive may take its time to say how full it is.
    pub fn look_drives(&self) { self.work.later(|_| walk::drives(), |a, d| a.drives = d) }
    pub fn sync(&mut self) { if self.prefs.sync(&mut self.known) { crate::lang::set(&self.prefs.lang); self.paint(false); self.wants(); } }
    /// Tells the workers what the settings ask of them.
    pub fn wants(&self) { let p = &self.prefs; self.work.want(Wants { skip: p.skip.clone(), blocks: p.blocks.clone(), makers: p.makers, large: (p.large as u64) << 20, months: p.months as u32 }) }
    /// The name of a place, for a person.
    pub fn title(&self, p: &Place) -> String { if let Place::Coll(id) = p { self.prefs.coll(id).map_or("Collection".into(), |c| if c.name.is_empty() { "No name".into() } else { c.name.clone() }) } else { crate::view::title(p) } }
    /// The place on the first screen for downloads or for screenshots.
    pub fn main_coll(&self, shots: bool) -> Option<&colls::Coll> { if shots { colls::shots(&self.prefs.colls) } else { colls::downloads(&self.prefs.colls) } }
    /// The colour of the folder that row `i` comes from, where more than one folder is shown as one.
    pub fn tint(&self, i: usize, it: &Item) -> Option<Col> {
        if self.hits.is_some() { return None; }
        let c = match &self.place {
            Place::Coll(id) => self.prefs.coll(id),
            Place::Home => match self.block_of(i) { Some(2) => self.main_coll(false), Some(3) => self.main_coll(true), _ => None },
            _ => None,
        };
        c?.tint(&it.path)
    }
    /// Which of the blocks of the first screen this row is in, by the number of its pile.
    pub fn block_of(&self, i: usize) -> Option<usize> { let mut n = 0; for (t, _) in self.blocks() { n += self.tiles[t].len(); if i < n { return Some(t); } } None }
    /// The blocks of the first screen in the order a person has them: the pile, and the row it begins with.
    pub fn blocks(&self) -> Vec<(usize, usize)> {
        let mut at = 0;
        self.prefs.blocks.split(',').filter_map(|b| match b { "landed" => Some(0), "clear" => Some(1), "downloads" => Some(2), "shots" => Some(3), "agents" => Some(4).filter(|_| self.prefs.makers), "starred" => Some(5), _ => None }).map(|t| { let x = (t, at); at += self.tiles[t].len(); x }).collect()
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
        (self.panel, self.offer, self.focus, self.binding, self.lifted, self.peeking) = (None, None, None, None, None, false);
        self.turn += 1;
        self.queue.clear();
        (self.swap, self.pending) = (None, None);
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
    /// The pictures of the old graphics card are of no use any more.
    pub fn no_icons(&mut self) { self.icons.clear(); self.weight = 0; }
    fn beyond(&self, x: f32, y: f32) -> bool { !self.picking && self.batch.is_none() && !matches!(self.hit(x, y), Some(Act::Grip(_))) && self.other.as_ref().is_some_and(|o| o.area.has(x, y)) }
    pub fn sheet(&self) -> Sheet {
        if self.hits.is_some() || matches!(self.place, Place::Home | Place::Bin) { return Sheet::Rows; }
        if let Some(s) = self.kept().and_then(|k| k.sheet) { return s; }
        if self.place == Place::Projects { return Sheet::Board; }
        if self.seen_much { Sheet::Grid } else { Sheet::Rows }
    }
    pub fn kept(&self) -> Option<&Kept> { let t = tag(&self.place); self.prefs.kept.iter().find(|k| k.place == t) }
    /// The name this place is remembered under.
    pub fn tag(&self) -> String { tag(&self.place) }
    pub fn turned(&self) -> bool { self.hits.is_none() && self.kept().is_some_and(|k| k.turn) }
    /// What the list is gathered under.
    pub fn by(&self) -> By { if self.hits.is_some() || self.place == Place::Home { By::Nothing } else { self.kept().and_then(|k| k.by).unwrap_or(By::Nothing) } }
    fn how(&self) -> (Sort, bool, bool, bool, By) { (self.order(), self.prefs.hidden, self.prefs.first, self.turned(), self.by()) }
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
                if v == View::Columns && !matches!(self.place, Place::Dir(_)) { self.say("Open a folder to see the way to it in columns"); }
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
    /// Pictures of four sizes, or lines: what Ctrl+Shift+1 to 6 mean in Explorer.
    pub fn sized(&mut self, n: u16) {
        if self.hits.is_some() || matches!(self.place, Place::Home | Place::Bin) { return; }
        let t = tag(&self.place);
        self.prefs.keep(&t, |k| k.sheet = Some(if n < 4 { Sheet::Grid } else { Sheet::Rows }));
        if n < 4 { self.set("thumb", ["260", "160", "100", "60"][n as usize], true) }
        self.arrange();
        (self.scroll, self.reveal, self.mark) = (Spring::default(), true, None);
    }
    /// The colours, taken from the wallpaper when that is the chosen look. `again`: the wallpaper changed.
    pub fn paint(&mut self, again: bool) {
        thread_local! { static WALL: RefCell<Option<Theme>> = const { RefCell::new(None) }; }
        let (look, t) = look_now(&self.prefs.o);
        self.theme = t;
        if let Some(g) = &mut self.g { if g.face != self.prefs.font { g.set_face(&self.prefs.font) } }
        if look == "tint" {
            // Asking Windows for the picture takes longer than a frame may.
            let w = WALL.with(|w| { let mut w = w.borrow_mut(); if again { *w = None; } if w.is_none() { *w = shell::wallpaper().map(|p| from_wall(&p)); } w.clone() });
            if let Some(w) = w { self.theme = w; }
        }
        self.theme = if look == "contrast" { self.theme.clone().with(&Opts { round: self.prefs.round, gap: self.prefs.gap, ..Default::default() }) } else { self.theme.clone().with(&self.prefs.o) };
    }
    /// Changes one setting. While something is being dragged it is not written to the disk yet.
    pub fn set(&mut self, k: &str, v: &str, keep: bool) {
        // The place in a film is no setting, but the slider for it is like all others.
        if k == "@seek" { if let (Some(p), Ok(v)) = (self.player(), v.parse::<f64>()) { p.seek(p.state().long.max(0.0) * v / 100_000.0) } return; }
        if k.starts_with('@') {
            let mut o = Own::read(&self.prefs.own);
            if crate::set::own_slid(&mut o, k, v.parse().unwrap_or(0.0)) { self.prefs.o.own = o.word(); if keep { self.prefs.save() } else { self.known = self.prefs.publish(); } self.paint(false); }
            return;
        }
        self.prefs.o.set(k, v);
        // Settings that only work together change together.
        match k {
            "hotkey" if v != "off" => self.prefs.o.stay = true,
            "stay" if !self.prefs.stay => self.prefs.o.hotkey = "off".into(),
            "start" if v != "home" => self.prefs.o.remember = true,
            "remember" if !self.prefs.remember => { self.prefs.o.start = "home".into(); self.prefs.recent.clear(); self.prefs.asked.clear(); self.prefs.shown.clear(); self.prefs.second = None; self.prefs.kept.retain(|k| !k.is_folder()); }
            _ => {}
        }
        if keep { self.prefs.save() } else { self.known = self.prefs.publish(); }
        match k {
            "words" => { self.work.reads.store(self.prefs.words, std::sync::atomic::Ordering::SeqCst); if !self.prefs.words { self.work.forget_words(); } }
            "makers" => self.who.clear(),
            "loud" => if let Some(p) = self.player() { p.loud(self.prefs.loud / 100.0) },
            "lang" => { crate::lang::set(&self.prefs.lang); self.work.later(|w| w.tell_tidy(), |_, _| {}) }
            "sums" => { self.sums.clear(); self.sum_asks.clear() }
            "git" => { self.gits.clear(); self.git_look() }
            "plain" => self.read.key = Default::default(),
            _ => {}
        }
        if matches!(k, "blocks" | "makers" | "large" | "months") { self.wants() }
        if !matches!(k, "loud" | "side" | "prev" | "col" | "split") { self.paint(false); }
    }
    fn reset(&mut self, keys: &[&str]) { let d = Opts::default(); for k in keys { self.prefs.o.set(k, &d.get(k)); } self.prefs.save(); self.paint(false); }
    pub fn recollect(&mut self) { self.prefs.save(); self.work.collect(&self.prefs.colls); self.follow(); if matches!(self.place, Place::Coll(_)) { self.reload() } }
    /// What was picked for a collection. A new one that got nothing goes away again.
    pub fn add_folders(&mut self, id: &str, v: Vec<PathBuf>, new: bool) {
        if v.is_empty() { if new { self.prefs.colls.retain(|c| c.id != id || !c.from.is_empty()); self.recollect(); self.paint(false); } return; }
        let Some(c) = self.prefs.colls.iter_mut().find(|c| c.id == id) else { return };
        let first = v.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let n = v.into_iter().filter(|p| p.is_dir()).map(|p| c.add(p)).filter(|x| *x).count();
        if n > 0 && c.name == "New collection" { if let Some(f) = first { c.name = f; } }
        let name = c.name.clone();
        self.say(&match n { 0 => format!("Already in {name}"), 1 => format!("Added to {name}"), n => format!("{n} folders added to {name}") });
        self.recollect();
    }
    /// There is room for a certain number, and one more would be gone at the next start.
    pub fn colls_full(&mut self) -> bool { let full = self.prefs.colls.len() >= crate::prefs::COLLS; if full { self.say("There is no room for another collection. Remove one first"); } full }
    pub fn coll_do(&mut self, d: CollDo) -> After {
        let at = |a: &App, id: &str| a.prefs.colls.iter().position(|c| c.id == id);
        match d {
            CollDo::Open(id) => { self.name_done(); self.opened = if self.opened.as_ref() == Some(&id) { None } else { Some(id) }; return After::None }
            CollDo::New => {
                if self.colls_full() { return After::None; }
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
                let no = self.can_undo(Done::Coll(i, c, None));
                self.say(&format!("{n} is off the list. Its folders and files are untouched"));
                if let Some(t) = &mut self.toast { t.2 = Some(no); }
            },
            CollDo::Up(id) => if let Some(i) = at(self, &id).filter(|&i| i > 0) { self.prefs.colls.swap(i, i - 1) },
            CollDo::Icon(id) => if let Some(i) = at(self, &id) { let c = &mut self.prefs.colls[i]; c.icon = (c.icon + 1) % colls::ICONS.len() },
            CollDo::Only(id, g) => if let Some(i) = at(self, &id) { self.prefs.colls[i].only = g },
            CollDo::Deep(id) => if let Some(i) = at(self, &id) { let c = &mut self.prefs.colls[i]; c.deep = !c.deep },
            CollDo::Colour(id, n) => if let Some(from) = at(self, &id).map(|i| &mut self.prefs.colls[i].from).filter(|f| n < f.len()) {
                // The next one that no other folder in it has, as long as there is one.
                let all = colls::COLOURS;
                let k = all.iter().position(|c| *c == from[n].colour).map_or(0, |k| k + 1);
                let c = (0..all.len()).map(|i| all[(k + i) % all.len()]).find(|c| !from.iter().any(|s| s.colour == *c)).unwrap_or(all[k % all.len()]);
                from[n].colour = c;
            },
            CollDo::Drop(id, n) => if let Some(i) = at(self, &id).filter(|&i| n < self.prefs.colls[i].from.len()) {
                let was = self.prefs.colls[i].clone();
                let t = was.label(n);
                self.prefs.colls[i].from.remove(n);
                let no = self.can_undo(Done::Coll(i, was.clone(), Some(n)));
                self.say(&format!("{t} is no longer part of {}", was.name));
                if let Some(t) = &mut self.toast { t.2 = Some(no); }
            },
            CollDo::Back => { for c in colls::found() { match self.prefs.colls.iter_mut().find(|x| x.id == c.id) { Some(x) => for s in c.from { x.add(s.path); }, None => self.prefs.colls.push(c) } } }
        }
        self.recollect();
        After::None
    }
    fn name_done(&mut self) { if let Some((id, e)) = self.naming.take() { let t = e.text().trim().to_string(); if let (false, Some(c)) = (t.is_empty(), self.prefs.colls.iter_mut().find(|c| c.id == id)) { c.name = t; self.prefs.save(); } } }
    fn refused(&mut self, e: &str) { self.say(&format!("Windows did not allow that: {e}")) }
    /// Folders open here, or in Explorer again. It is only said when it is so.
    pub fn stand_in(&mut self, on: bool) {
        use crate::takeover::{give_back, take};
        let r = if on { crate::install::installed().and_then(|e| take(&e).map_err(|e| e.message())) } else { give_back().map_err(|e| e.message()) };
        match r {
            Ok(()) if on => { self.set("stay", "yes", true); self.say("Every folder opens in Tide now. The same switch gives them back") }
            Ok(()) => self.say("Folders open in Windows Explorer again"),
            Err(e) => self.refused(&e),
        }
        self.win = (crate::takeover::on(), crate::takeover::starts(), crate::install::is_in());
    }
    /// Into its own folder, the Start menu and the list of installed apps. The Tide that lies there goes on from here.
    pub fn settle_in(&mut self) {
        match crate::install::installed() {
            Ok(to) => if std::process::Command::new(to).arg("--after").current_dir(crate::tools::system()).spawn().is_ok() { crate::leave() } else { self.say("Tide is in the Start menu now") },
            Err(e) => self.refused(&e),
        }
    }
    fn do_it(&mut self, what: &str) {
        use crate::{takeover, tools};
        match what {
            "reset-look" => self.reset(&["look", "accent", "glass", "round", "gap", "feel"]),
            "reset-sizes" => self.reset(&["zoom", "rows", "thumb", "print"]),
            "widths" => { self.reset(&["side", "prev", "col", "split", "wsize", "wdate", "wkind", "wcame", "wend", "wtags", "wplace"]); self.say("Everything has its usual width again") }
            "take" => self.stand_in(true),
            "give" => self.stand_in(false),
            "start-on" => match crate::install::installed().and_then(|e| takeover::start_with(&e).map_err(|e| e.message())) { Ok(()) => self.set("stay", "yes", true), Err(e) => self.refused(&e) },
            "start-off" => takeover::forget_start(),
            "everything" => { takeover::forget_start(); self.set("stay", "no", false); self.set("hotkey", "off", true); match takeover::give_back() { Ok(()) => self.say("Windows is as it was before Tide"), Err(e) => self.refused(&e.message()) } }
            "install" => self.settle_in(),
            // Windows' own list of installed apps does the same. It asks first, and stops this Tide by itself.
            "remove" => if std::process::Command::new(crate::install::place()).arg("--uninstall").current_dir(tools::system()).spawn().is_err() { self.say("The program itself could not be removed. It can be deleted by hand") },
            "forget-words" => { self.set("words", "no", true); self.say("Everything that was read is forgotten, and reading is off") }
            "forget-recent" => { self.prefs.recent.clear(); self.prefs.asked.clear(); self.prefs.shown.clear(); self.prefs.second = None; self.prefs.kept.clear(); self.prefs.save(); self.say("Forgotten") }
            "this-coll" => if let Place::Coll(id) = self.place.clone() { self.setting = None; self.setup(Some(Sec::Colls)); self.opened = Some(id) },
            "data" => self.go(Place::Dir(crate::work::store()), None),
            "hit-order" => { let from = Some((self.mouse.0 - 120.0, self.mouse.1 + 16.0)); self.list("hit-order", "In which order", "", from, |a, _| [(None, "What fits best"), (Some(Sort::Newest), "Newest first"), (Some(Sort::Largest), "Largest first"), (Some(Sort::Name), "By name")].into_iter().map(|(s, t)| { let mut l = panel::Line::new("", t, move |a| { a.hit_order = s; a.asks(); After::None }); l.on = Some(a.hit_order == s); l }).collect()) }
            "reset-keys" => { self.prefs.binds.clear(); self.prefs.save(); self.say("Every key is as it came") }
            "reset-blocks" => self.reset(&["blocks", "parts", "folded"]),
            "tour" => self.tour(),
            w => tools::page(w),
        }
        self.win = (takeover::on(), takeover::starts(), crate::install::is_in());
    }
    pub fn setup(&mut self, s: Option<Sec>) {
        self.name_done();
        self.setting = if s.is_some() && self.setting != s { s } else { None };
        self.pane = Spring::default();
        self.picking = false;
        if self.setting.is_some() { self.big = false; self.win = (crate::takeover::on(), crate::takeover::starts(), crate::install::is_in()); }
    }
    /// Takes hold of a line between two pieces.
    fn grab(&mut self, g: Grip, x: f32) {
        let (o, w) = (&self.prefs.o, self.widths);
        self.pull = match g {
            Grip::Side => (w.side, x, 1.0), Grip::Preview => (w.pane / w.rest.max(1.0), x, -1.0 / w.rest.max(1.0)), Grip::Column(k) => (w.col, x, 1.0 / (k as f32 + 1.0)), Grip::Split => (o.split, x, 1.0 / w.list.max(1.0)),
            Grip::Wide(f) => (o.get(f.key()).parse().unwrap_or(100.0), x, -1.0),
        };
    }
    /// Two clicks on a line put it back where it was in the beginning.
    pub fn loose(&mut self, g: Grip) { self.press = None; self.reset(&[g.key()]); }
    fn want_trail(&mut self) {
        let Place::Dir(d) = &self.place else { return };
        // The tree opens down to where one is.
        if crate::prefs::has(&self.prefs.parts, "tree") && self.work.knows(d) { for p in d.ancestors().skip(1) { self.branches.insert(p.to_path_buf()); } for p in &self.branches { self.work.push(Job::Trail(p.clone())); } self.turn_tree = true; }
        if self.shape != View::Columns { return; }
        for p in d.ancestors().skip(1).take(12) { self.work.push(Job::Trail(p.to_path_buf())); }
    }
    /// The folder an action on "this" is about: the selected one, the open one, or the one a file is in.
    pub fn target(&self) -> Option<PathBuf> {
        let one = self.cur.and_then(|c| self.rows().get(c)).filter(|i| !cmds::unreal(&i.path) && !self.in_bin());
        one.filter(|i| i.dir).map(|i| i.path.clone()).or_else(|| self.here()).or_else(|| one.and_then(|i| i.path.parent()).map(Path::to_path_buf))
    }
    /// What another program, a second start or a caught Explorer window asks for.
    pub fn told(&mut self, t: &str) {
        if t == "--home" { self.go(Place::Home, None) } else if !t.is_empty() { self.ask_for(t) }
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
        self.laid = format!("{} {}", self.prefs.blocks, self.prefs.makers);
        let keep: Vec<PathBuf> = if self.place == Place::Home && self.hits.is_none() { self.chosen() } else { vec![] };
        let there = self.over_there(|a| a.chosen()).unwrap_or_default();
        self.flat = Rc::new(self.blocks().iter().flat_map(|b| self.tiles[b.0].iter()).cloned().collect());
        if self.place == Place::Home && self.hits.is_none() { self.reselect(&keep); }
        self.over_there(|a| if a.place == Place::Home && a.hits.is_none() { a.reselect(&there) });
    }
    /// The rows and the picture are made from the same blocks, whoever changed them: a switch, another window, or a file with settings.
    pub fn laid_out(&mut self) { if self.laid != format!("{} {}", self.prefs.blocks, self.prefs.makers) { self.flatten() } }
    /// The same list, shared: drawing holds on to it without a copy.
    pub fn held_rows(&self) -> Rc<Vec<Item>> { self.hits.as_ref().unwrap_or(if self.place == Place::Home { &self.flat } else { &self.items }).clone() }
    pub fn rows(&self) -> &[Item] {
        if let Some(h) = &self.hits { h } else if self.place == Place::Home { &self.flat } else { &self.items }
    }
    pub fn chosen(&self) -> Vec<PathBuf> { if self.unseen { return vec![]; } let r = self.rows(); self.sel.iter().filter_map(|&i| r.get(i)).map(|i| i.path.clone()).filter(|p| !p.starts_with("tide:clear")).collect() }
    /// The same for what changes files. The best result of a search is not something a person chose.
    pub fn meant_ones(&self) -> Vec<PathBuf> { if self.offered() { vec![] } else { self.chosen() } }
    /// What is chosen was put forward by a search, and nobody said yes to it.
    pub fn offered(&self) -> bool { !self.meant && (self.hits.is_some() || !self.query.s.is_empty()) }
    fn reselect(&mut self, keep: &[PathBuf]) {
        let r = self.rows();
        let mut left: std::collections::HashSet<&PathBuf> = keep.iter().collect();
        let sel: BTreeSet<usize> = (0..r.len()).filter(|&i| left.remove(&r[i].path)).collect();
        self.cur = sel.first().copied();
        self.sel = sel;
        self.unfolded();
        if let Some(c) = self.cur { self.anchor = c }
    }
    /// Whether this row is put away under its heading.
    pub fn folded(&self, i: usize) -> bool { !self.shut_groups.is_empty() && self.hits.is_none() && self.heads.get(self.heads.partition_point(|h| h.0 <= i).wrapping_sub(1)).is_some_and(|h| self.shut_groups.contains(&h.1)) }
    /// Nobody may open, move or delete what is folded up.
    pub fn unfolded(&mut self) {
        if self.shut_groups.is_empty() { return; }
        let mut sel = std::mem::take(&mut self.sel);
        sel.retain(|&i| !self.folded(i));
        self.sel = sel;
        if self.cur.is_some_and(|c| self.folded(c)) { self.cur = self.sel.first().copied() }
    }
    pub fn order(&self) -> Sort { if self.sheet() == Sheet::Time { return Sort::Newest; } self.kept().and_then(|k| k.sort).unwrap_or(match self.place { Place::Dir(_) | Place::Copies(_) => Sort::Name, _ => Sort::Newest }) }
    /// The folders new things may go into: the open one, or those of the open collection that are there.
    pub fn sources(&self) -> Vec<PathBuf> {
        if self.hits.is_some() { return vec![]; }
        match &self.place {
            Place::Dir(d) => vec![d.clone()],
            // This is asked while drawing, and a place on the network may take a minute to answer. So it is not asked.
            Place::Coll(id) => self.prefs.coll(id).map(|c| c.from.iter().map(|s| s.path.clone()).filter(|p| self.only.as_ref().is_none_or(|o| o == p) && self.work.there(p)).collect()).unwrap_or_default(),
            _ => vec![],
        }
    }
    /// The folder that is open, when it is one and not several shown as one.
    pub fn here(&self) -> Option<PathBuf> { let mut v = self.sources(); if v.len() == 1 { v.pop() } else { None } }
    /// Does something with the open folder. Where several are shown as one, a person says which.
    pub fn into(&mut self, go: impl Fn(&mut App, PathBuf) -> After + 'static) -> After { let v = self.sources(); self.which(v, go) }
    fn which(&mut self, mut v: Vec<PathBuf>, go: impl Fn(&mut App, PathBuf) -> After + 'static) -> After {
        match v.len() {
            0 => { self.say("Open a folder first"); After::None }
            1 => go(self, v.remove(0)),
            _ => {
                let go = std::rc::Rc::new(go);
                self.list("into", "Into which folder?", "Find one", None, move |a, _| v.iter().map(|p| { let go = go.clone(); let l = App::folder_line(p.clone(), move |a, p| go(a, p)); match a.prefs.colls.iter().find_map(|c| c.from.iter().find(|s| s.path == *p)) { Some(s) => l.dot(s.colour), None => l } }).collect());
                After::None
            }
        }
    }
    /// How many are selected, and how much that is. Where a folder among them was not counted, nothing is said about it.
    pub fn sel_words(&self, rows: &[Item]) -> String {
        let mut size = Some(0);
        for i in self.sel.iter().filter_map(|&i| rows.get(i)) { let one = if i.dir { self.sums.get(&i.path).copied().flatten().filter(|t| !t.part).map(|t| t.bytes) } else { Some(i.size) }; size = size.zip(one).map(|(a, b)| a + b); }
        let (n, of) = (crate::view::thousands(self.sel.len() as u64), crate::view::thousands(rows.len() as u64));
        tr(&match size { Some(s) => format!("{n} of {of} selected, {}", dir::size_words(s)), None => format!("{n} of {of} selected") }).into_owned()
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
        if new { self.beat(Beat::Here) }
        self.place = p.clone();
        self.query = Edit::default();
        self.work.quiet(std::mem::take(&mut self.hunt));
        self.field = false;
        // Row numbers of the results mean other files in the folder behind them.
        if self.hits.take().is_some() || select.is_some() { self.sel.clear(); self.cur = None; }
        self.rename = None;
        self.big = false;
        (self.peeking, self.focus, self.hit_order) = (false, None, None);
        self.said.clear();
        self.want = select;
        self.problem = None;
        if new { self.weights.clear(); self.only = None; self.within = false; self.group = Group::All; self.sel.clear(); self.cur = None; self.items = Default::default(); self.all.clear(); self.scroll = Spring::default(); self.enter = Spring::between(0.0, 1.0); self.mark = None; self.heads.clear(); self.shut_groups.clear(); }
        self.want_trail();
        self.follow();
        if p == Place::Home { self.flatten(); self.look_drives(); self.work.refresh_home(); self.loading = None; } else { self.reload(); }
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
    pub fn arrange(&mut self) {
        let keep = self.chosen();
        if let (Some(o), Place::Coll(id)) = (&self.only, &self.place) { if !self.prefs.coll(id).is_some_and(|c| c.from.iter().any(|s| s.path == *o)) { self.only = None; } }
        let mut v = self.all.clone();
        let how = self.how();
        if !how.1 { v.retain(|i| !i.hidden); }
        if let (Some(o), Place::Coll(id)) = (&self.only, &self.place) { if let Some(c) = self.prefs.coll(id) { v.retain(|i| c.source(&i.path).is_some_and(|n| c.from[n].path == *o)); } }
        dir::arrange(&mut v, how.0, how.2);
        let split = if how.2 { v.iter().position(|i| !i.dir).unwrap_or(v.len()) } else { 0 };
        if how.0 == Sort::Largest && self.prefs.sums { let sums = &self.sums; v[..split].order_by(&mut |i| std::cmp::Reverse(sums.get(&i.path).copied().flatten().map_or(0, |t| t.bytes))); }
        // Folders stay in front, only the order within turns around.
        if how.3 { v[..split].reverse(); v[split..].reverse(); }
        self.heads = gather(&mut v, how.4, &self.place, how.3 && how.0 == Sort::Newest);
        self.sorted = Some(how);
        self.seen_much = v.len() > 3 && v.iter().filter(|i| matches!(i.kind, Kind::Picture | Kind::Video)).count() * 10 > v.len() * 7;
        self.items = Rc::new(v);
        if self.hits.is_none() && self.place != Place::Home { self.reselect(&keep); }
    }
    pub fn news(&mut self) -> bool {
        let mut any = false;
        while let Ok(n) = self.rx.try_recv() {
            any = true;
            let theirs = self.other.as_ref().is_some_and(|o| match &n { News::List(p, gen, _) => *gen == o.gen && p == &o.place, News::Hits(h) => h.no == o.hunt, News::Located(.., n) | News::Go(.., n) => *n != self.quest && *n == o.quest, _ => false });
            if theirs { self.over_there(|a| a.one(n)); } else { self.one(n); }
        }
        any
    }
    fn one(&mut self, n: News) {
            match n {
                News::List(p, gen, r) if p == self.place && gen == self.gen => {
                    self.loading = None;
                    match r { Ok(v) => { self.all = v; self.problem = None; self.git_look() } Err(e) => { self.all.clear(); self.problem = Some(e) } }
                    if self.prefs.sums { let v: Vec<PathBuf> = self.all.iter().filter(|i| i.dir && self.sums.contains_key(&i.path)).map(|i| i.path.clone()).collect(); self.sum_asks.extend(v); }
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
                News::Icon(k, p) => { self.weight += p.as_ref().map_or(0, |p| p.data.len()); let b = p.and_then(|p| self.g.as_ref()?.bitmap(&p).ok()); self.asked.remove(&k); if self.icons.len() > 4000 || self.weight > 400 << 20 { self.no_icons(); } self.icons.insert(k, b); }
                News::Skipped(k) => { self.asked.remove(&k); }
                News::Look(p, l) => if self.look.as_ref().is_some_and(|x| x.0 == p) {
                    // The larger one could not be had: the first is better than nothing.
                    if matches!((&l, &self.look), (Look::Nothing | Look::Sorry(..), Some((_, Seen::Picture(_))))) { return; }
                    if matches!(self.look, Some((_, Seen::Wait))) { self.beat(Beat::Look) }
                    self.looked(p, l);
                },
                // The question may have been left behind meanwhile, with nothing asked in its place.
                News::Hits(h) => if h.no == self.hunt && h.q == self.query.text() {
                    // More of the same search: what a person has chosen meanwhile stays chosen.
                    let keep = if self.meant && self.answered == h.q && self.hits.is_some() { self.chosen() } else { vec![] };
                    (self.took, self.answered, self.said, self.close, self.more) = (h.ms, h.q, h.said, h.close, h.more);
                    if crate::cmds::of_windows(&self.answered).is_some() { self.said = tr("Enter opens it in Windows Explorer").into_owned(); }
                    self.hits = Some(Rc::new(h.items));
                    self.sel.clear(); self.cur = None; self.mark = None;
                    self.reselect(&keep);
                    if self.sel.is_empty() { if !self.rows().is_empty() { self.pick(0, false, false); } self.meant = false; }
                    self.see();
                },
                News::Then(f) => f(self),
                News::Marks => { NUDGE.set(true); if matches!(self.place, Place::Starred | Place::Tag(_)) { self.reload() } self.work.refresh_home(); self.over_there(|a| if matches!(a.place, Place::Starred | Place::Tag(_)) { a.reload() }); }
                News::Located(f, q, dir, n) => if n == self.quest && (q == self.query.text() || self.query.s.is_empty()) {
                    match f {
                        paths::Found::Here(p) => self.arrive(p, dir),
                        paths::Found::Moved(p) => { self.say(&format!("That has moved. Found it in {}", p.parent().unwrap_or(&p).display())); self.arrive(p, dir) }
                        paths::Found::Gone => { self.say("Not found on any drive"); let last = q.trim_matches(['"', '\\', '/', ' ']).rsplit(['\\', '/']).next().unwrap_or("").to_string(); self.query = Edit::new(&last); self.field = true; self.asks(); }
                    }
                },
                News::Did(r, back) => self.did(r, back),
                // A window out of sight reads its folder again when it is shown.
                News::Changed => if self.open.to > 0.0 { self.reload_all() },
                News::Kept(d) => self.unspoilt(d),
                News::Grew(d, v) => self.grew(d, v),
                News::Stash => self.keep_stash(),
                News::Parted(r) => {
                    let off = |a: &mut App| {
                        if let Some(h) = &mut a.hits { let n = h.len(); Rc::make_mut(h).retain(|i| !i.path.starts_with(&r)); if h.len() != n { a.sel.clear(); a.cur = None; a.see(); } }
                        // Answers that are still on their way know nothing of it.
                        if !a.query.s.is_empty() && !a.untouched() { a.asks(); }
                        a.reload();
                    };
                    off(self);
                    self.over_there(off);
                }
                News::Say(t) => self.say(&t),
                // Something that is drawn turned out to be there, or gone.
                News::Glance => self.relist(true),
                News::Go(.., n) if n != self.quest => {}
                News::Go(f, point, dir, _) => {
                    let first = std::mem::take(&mut self.arriving);
                    match f {
                        paths::Found::Gone => { if first { self.go(Place::Home, None); } self.say("Not found on any drive") }
                        paths::Found::Here(p) | paths::Found::Moved(p) => match p.parent().map(Path::to_path_buf) { Some(d) if point => self.go(Place::Dir(d), Some(p)), _ => self.arrive(p, dir) },
                    }
                    // The name it carried meanwhile was never really visited.
                    if first { self.back.clear(); }
                }
                // Out of sight there is nobody to keep these fresh for; showing the window asks again.
                News::Index => if self.open.to > 0.0 { if self.place == Place::Home { self.work.refresh_home() } else if self.place == Place::Landed { self.reload() } else if self.place == Place::Projects && (self.boarded.elapsed().as_secs() > 12 || self.all.is_empty()) { self.boarded = Instant::now(); self.reload() } },
            }
    }
    /// One of the small moments, for whoever likes things to move.
    pub fn beat(&mut self, b: Beat) { if self.prefs.feel != "none" { self.beats.go(b) } }
    /// Something was done with files, or could not be.
    /// `back`: it was something taken back, or done again after that.
    pub fn did(&mut self, r: Result<(Option<Done>, String), String>, back: bool) {
        match r {
            Ok((Some(d @ Done::Undone(..)), words)) => {
                self.redo.borrow_mut().push(d.clone());
                if let Some(p) = d.shows() { self.want = Some(p) }
                self.rejoin(&d.went());
                if !words.is_empty() { self.say(&words); }
                self.next_undo();
            }
            Ok((d, words)) => {
                let can = d.is_some();
                // Something new was done, so what was undone before can't be done again on top of it.
                if can && !back { self.redo.borrow_mut().clear(); }
                if let Some(d) = &d {
                    self.rejoin(&d.went());
                    if !d.over().is_empty() { for x in self.undo.borrow_mut().iter_mut().map(|x| &mut x.1).chain(self.redo.borrow_mut().iter_mut()) { x.retire(d.over()) } }
                }
                if self.swap.take().is_some_and(|v| d.is_some() && v == self.chosen()) { self.sel.clear(); self.cur = None; }
                match d.as_ref().map(Done::bare) {
                    Some(Done::Binned(v)) => { self.beat(Beat::Bin); let gone = |p: &PathBuf| v.iter().any(|v| &v.0 == p); let clean = |a: &mut App| if let Some(h) = &mut a.hits { Rc::make_mut(h).retain(|i| !gone(&i.path)); a.sel.clear(); a.cur = None; }; clean(self); self.over_there(clean); }
                    Some(d) => {
                        if let Some(p) = d.shows() { self.want = Some(p) }
                        if let (Some(p), false) = (d.to_name().cloned(), back) { if self.hits.is_none() && self.sources().iter().any(|d| Some(d.as_path()) == p.parent()) { self.sel.clear(); self.cur = None; self.start_rename(&p); self.want = Some(p); } }
                    }
                    None => {}
                }
                if let Some(o) = &mut self.other { o.want = self.want.clone(); }
                let can = can && !matches!(d, Some(Done::Fixed(..)));
                let no = d.map(|d| self.can_undo(d)).filter(|_| can);
                if !words.is_empty() { self.say(&words); if let Some(t) = &mut self.toast { t.2 = no; } if no.is_some() { self.beat(Beat::Done) } }
                if back { self.next_undo(); }
            }
            Err(e) => { if back { self.wait_on(); } if !e.is_empty() && e != tide_core::pack::STOPPED { self.say(&e) } }
        }
        NUDGE.set(true);
        self.reload_all();
    }
    /// The stash, pinned folders, and the folders of collections go along with what was moved or renamed. The stash loses what is gone;
    /// a folder a person chose stays chosen, for it may come back.
    fn rejoin(&mut self, v: &[(PathBuf, Option<PathBuf>)]) {
        if v.is_empty() { return; }
        let now = moves(v);
        let late = UNREAD.load(std::sync::atomic::Ordering::Relaxed);
        if late { WAITS.lock().unwrap_or_else(|e| e.into_inner()).push(v.to_vec()); }
        let any = late | { let mut s = self.stash.borrow_mut(); let was = s.clone(); s.retain_mut(|p| match now(p) { Some(Some(n)) => { *p = n; true } Some(None) => false, None => true }); was != *s };
        if any { self.keep_stash() }
        let mut any = false;
        let mut follow = |p: &mut PathBuf| if let Some(Some(n)) = now(p) { *p = n; any = true; };
        let q = &mut self.prefs;
        for p in q.pins.iter_mut().chain(&mut q.skip).chain(&mut q.recent).chain(&mut q.second) { follow(p) }
        for c in &mut q.colls { for s in &mut c.from { follow(&mut s.path) } }
        q.label = std::mem::take(&mut q.label).into_iter().map(|(mut p, n)| { follow(&mut p); (p, n) }).collect();
        for k in q.kept.iter_mut().filter(|k| k.is_folder()) { let mut p = PathBuf::from(&k.place); follow(&mut p); k.place = p.to_string_lossy().to_lowercase(); }
        if any { self.recollect(); self.wants(); self.flatten(); }
    }
    /// Keeps the results of a search right when files in them got another name or place.
    fn went(&mut self, v: &[(PathBuf, Option<PathBuf>)]) {
        if self.hits.is_none() || v.is_empty() { return; }
        let now = moves(v);
        let keep: Vec<PathBuf> = self.chosen().into_iter().filter_map(|p| now(&p).unwrap_or(Some(p))).collect();
        let Some(h) = &mut self.hits else { return };
        Rc::make_mut(h).retain_mut(|i| match now(&i.path) {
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
    pub fn reach(&mut self, p: PathBuf) { self.count += 1; self.quest = self.count; self.work.push(Job::To(p, self.quest)) }
    fn arrive(&mut self, p: PathBuf, dir: bool) {
        if dir { self.go(Place::Dir(p), None) } else if let Some(d) = p.parent().map(Path::to_path_buf) { self.go(Place::Dir(d), Some(p)); }
    }
    pub fn say(&mut self, t: &str) { self.toast = Some((t.to_string(), Instant::now(), None)); self.offer = None; }
    /// Remembers what was done, and gives back the number it goes by.
    pub fn can_undo(&self, d: Done) -> u64 {
        thread_local! { static NO: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
        let n = NO.with(|n| { n.set(n.get() + 1); n.get() });
        let mut u = self.undo.borrow_mut();
        u.push((n, d));
        if u.len() > 200 { u.remove(0); }
        n
    }
    /// It could not be taken back, so it stands in its line again, on top of those that were to follow.
    pub fn unspoilt(&mut self, d: Done) { if matches!(d, Done::Undone(..)) { self.redo.borrow_mut().push(d) } else { self.wait_on(); self.can_undo(d); } }
    /// Undoing would take something along that came later. That is asked first; until then the step stands in its line again.
    fn grew(&mut self, d: Done, v: Vec<shell::Grown>) {
        let redo = matches!(d, Done::Undone(..));
        let n = if redo { self.redo.borrow_mut().push(d); None } else { self.wait_on(); Some(self.can_undo(d)) };
        let named = tell_apart(&v.iter().map(|g| g.at.as_path()).collect::<Vec<_>>());
        let rows = v.iter().zip(named).map(|(g, n)| (n, g.to.as_deref().and_then(Path::parent).map_or_else(|| crate::lang::tr("Recycle Bin").into_owned(), shell::place))).collect();
        let (title, help) = if v.iter().any(|g| g.sure) { ("Something has changed since", "What was added or changed goes along:") } else { ("Something may have changed since", "Tide can't tell. What was added or changed would go along:") };
        let named: Vec<PathBuf> = v.into_iter().map(|g| g.at).collect();
        self.plan(title, help, rows, if redo { "Redo anyway" } else { "Undo anyway" }, move |a| {
            let d = match n { Some(n) => { let mut u = a.undo.borrow_mut(); u.iter().position(|x| x.0 == n).map(|i| u.remove(i).1) } None => a.redo.borrow_mut().pop() };
            match d { Some(d) => { a.toast = None; a.work.push(Job::Op(Op::Sure(d, named.clone()))) } None => a.say("Something else was done meanwhile. Look at the list again") }
            After::None
        });
    }
    /// What was still to be undone after the one that failed goes back in the line.
    fn wait_on(&mut self) { for d in std::mem::take(&mut self.queue) { self.can_undo(d); } }
    /// Whether what the message offers can still be taken back: another window may have done so meanwhile.
    pub fn offers(&self) -> Option<u64> { self.toast.as_ref()?.2.filter(|n| self.undo.borrow().iter().any(|u| u.0 == *n)) }
    /// Fetches the large look at whatever is selected.
    pub fn see(&mut self) {
        if self.aside { return; }
        let Some(it) = self.cur.and_then(|c| self.rows().get(c)).cloned() else { self.look = None; self.big = false; self.peeking = false; return };
        let stamp = (it.time, it.size);
        if self.look.as_ref().is_some_and(|l| l.0 == it.path) {
            // Changed by another program: looked at again, and what was there stays until the answer comes.
            if self.looked != stamp { self.looked = stamp; self.work.push(Job::Look(it.path, it.kind, self.sharp)); }
            return;
        }
        self.looked = stamp;
        self.near = (1.0, 0.5, 0.5);
        self.peeking = false;
        self.read.find = None;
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
        self.unfolded();
        self.cur = Some(i);
        self.meant = true;
        self.reveal = true;
        self.see();
    }
    pub fn asks(&mut self) {
        // Asked about one search, not about the next.
        self.sure = None;
        let q = self.query.text();
        if q.trim().is_empty() {
            // The next search begins with everything again.
            (self.within, self.group, self.hit_order) = (false, Group::All, None);
            self.work.quiet(std::mem::take(&mut self.hunt));
            self.hits = None; self.sel.clear(); self.cur = None; self.see(); return; }
        // What was chosen among the answers to other words is not chosen among these.
        if q != self.answered { self.meant = false; }
        self.scroll = Spring::default();
        if paths::read(&q).is_none() { let d = match &self.place { Place::Dir(d) if self.within => vec![d.clone()], Place::Coll(id) if self.within => self.prefs.coll(id).map(|c| c.paths()).unwrap_or_default(), _ => vec![] }; self.hunt = self.work.search(self.hunt, Quest { no: 0, q, within: d, group: self.group, sort: self.hit_order }); } else { self.work.quiet(std::mem::take(&mut self.hunt)); }
    }
    pub fn open_at(&mut self, i: usize) {
        let Some(it) = self.rows().get(i).cloned() else { return };
        if self.in_bin() { return self.say("Put it back first, then it opens"); }
        if self.hits.is_some() { let q = self.query.text(); self.prefs.searched(&q); }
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
    pub fn stash_add(&mut self, v: Vec<PathBuf>) { self.beat(Beat::Stash);
        for p in v { let mut s = self.stash.borrow_mut(); if !s.contains(&p) { s.push(p) } }
        self.keep_stash();
        if UNREAD.load(std::sync::atomic::Ordering::Relaxed) { self.say("Another program has the file of the stash open. It is saved as soon as that is over"); }
    }
    /// The stash is there again after a restart.
    fn keep_stash(&self) {
        if UNREAD.load(std::sync::atomic::Ordering::Relaxed) {
            // What was in it comes first, and what was put there meanwhile after it.
            let Some(mut v) = read_stash() else { return };
            // What was moved meanwhile, these did not hear of.
            for w in std::mem::take(&mut *WAITS.lock().unwrap_or_else(|e| e.into_inner())) { v = follow(v, &w); }
            UNREAD.store(false, std::sync::atomic::Ordering::Relaxed);
            let mut s = self.stash.borrow_mut();
            v.extend(s.drain(..).filter(|p| !v.contains(p)).collect::<Vec<_>>());
            *s = v;
        }
        let (f, more) = stash_files();
        // What the last Tide could only write beside it is in there now, too.
        if more.exists() { if tide_core::store::keep(&f, self.stash_text().as_bytes()).is_ok() { let _ = std::fs::remove_file(more); } }
        else { tide_core::store::later(f, self.stash_text().into()); }
        NUDGE.set(true);
    }
    fn stash_text(&self) -> String { self.stash.borrow().iter().map(|p| p.to_string_lossy().into_owned()).filter(|p| !p.chars().any(char::is_control)).map(|p| p + "\n").collect() }
    /// Tide ends. What was put in the stash while its file could not be read goes in now, or beside it for the next time.
    pub fn stash_rest(&self) {
        let late = || UNREAD.load(std::sync::atomic::Ordering::Relaxed);
        for _ in 0..20 { if !late() { return; } self.keep_stash(); if late() { std::thread::sleep(std::time::Duration::from_millis(50)); } }
        if !late() { return; }
        let more = stash_files().1;
        // The one before may have ended the same way.
        let mut t = String::from_utf8_lossy(&tide_core::store::read(&more, 4 << 20).unwrap_or_default()).into_owned();
        for (a, b) in WAITS.lock().unwrap_or_else(|e| e.into_inner()).iter().flatten() { t.push_str(&format!("\t{}\t{}\n", a.display(), b.as_deref().map(|b| b.display().to_string()).unwrap_or_default())); }
        t.push_str(&self.stash_text());
        if !t.is_empty() { let _ = tide_core::store::save(&more, t.as_bytes()); }
    }
    /// What was thrown away meanwhile leaves the stash. A drive that isn't there now may come back, so its files stay.
    fn fetch_stash(&mut self) {
        let mut t = read_stash();
        // Another program has it open for a moment. If it stays so, nothing is written over it until it can be read.
        for _ in 0..20 { if t.is_some() { break; } std::thread::sleep(std::time::Duration::from_millis(50)); t = read_stash(); }
        UNREAD.store(t.is_none(), std::sync::atomic::Ordering::Relaxed);
        let v = t.unwrap_or_default();
        if stash_files().1.exists() && !UNREAD.load(std::sync::atomic::Ordering::Relaxed) { *self.stash.borrow_mut() = v.clone(); self.keep_stash(); }
        if v.is_empty() { return; }
        *self.stash.borrow_mut() = v.clone();
        self.work.later(move |_| v.into_iter().filter(|p| tide_core::dir::thrown_away(p)).collect::<Vec<_>>(), |a, gone| if !gone.is_empty() { a.stash.borrow_mut().retain(|p| !gone.contains(p)); a.keep_stash(); });
    }
    /// Draws again after so many milliseconds, although nothing happens.
    pub fn soon(&mut self, ms: u32) { self.again = Some(self.again.map_or(ms, |a| a.min(ms))); }
    /// Asks Git about the open folder, when that is wanted.
    pub fn git_look(&mut self) {
        let (true, Place::Dir(d)) = (self.prefs.git, &self.place) else { return };
        let d = d.clone();
        self.work.later(move |_| { let m = git::marks(&d, &std::sync::atomic::AtomicBool::new(false)); let b = if m.is_some() { git::branch(&d) } else { None }; (d, m, b) }, |a, (d, m, b)| { if let Some(m) = m { if a.gits.len() > 40 { a.gits.clear() } a.gits.insert(d, (m, b)); } });
    }
    /// A page somebody else linked to. Never opened without asking, and nothing but a page of the web.
    pub fn link(&mut self, l: &str) {
        let low = l.to_lowercase();
        if low.starts_with("https://") || low.starts_with("http://") {
            let l = l.to_string();
            self.ask("Open this page in the browser?", &l.clone(), None, "Open", move |a, _| { if !shell::page(&l) { a.say("That address could not be opened") } After::None });
        } else if let (false, Some((p, _))) = (l.contains(':') || l.starts_with(['\\', '/', '#']), &self.look) {
            // To a file beside it.
            let t = l.split(['#', '?']).next().unwrap_or("").replace("%20", " ").replace('/', "\\");
            // A document may come from anybody. Where a link of it goes is looked at from the drive down before anything is asked
            // for there, so that it can't send this PC to another computer.
            let to = p.parent().and_then(|d| dir::within(d, Path::new(&t)).filter(|_| !t.contains("..")).or_else(|| std::path::absolute(d.join(&t)).ok().filter(|t| !dir::strays(t) && !dir::leads_out(t))));
            match to.filter(|t| dir::here(t)) { Some(t) => self.reach(t), None => self.say("There is no such file beside this one") }
        } else { self.say("Only links to web pages and to files beside this one are followed") }
    }
    /// A pinned folder that is moved follows the pointer among the others.
    fn lift(&mut self, p: PathBuf, y: f32) {
        self.lifted = Some(p.clone());
        let spots = self.pin_spots.clone();
        let near = |r: &Rect| y >= r.y && y < r.bottom();
        if let Some((r, q)) = spots.iter().find(|s| near(&s.0) && s.1 != p) {
            let me = spots.iter().find(|s| s.1 == p).map(|s| s.0.y);
            // Only past the middle, or two of different heights would change places for ever.
            let down = me.is_some_and(|m| m < r.y);
            if down && y < r.y + r.h * 0.4 || !down && y > r.y + r.h * 0.6 { return; }
            if let Some(i) = self.prefs.pins.iter().position(|x| x == &p) { let x = self.prefs.pins.remove(i); let j = self.prefs.pins.iter().position(|x| x == q).map_or(i, |j| j + down as usize); self.prefs.pins.insert(j.min(self.prefs.pins.len()), x); }
        }
    }
    pub fn paste(&mut self) -> After {
        if let (true, Some(p)) = (!shell::clip_has_files() && self.query.s.is_empty() && !self.sources().is_empty(), shell::clip_picture()) { return self.into(move |a, d| { a.work.push(Job::Op(Op::Picture(d, p.clone()))); After::None }) }
        else if shell::clip_has_files() { return self.into(|_, d| After::Paste(d)); }
        else if let Some(t) = shell::clip_text(None) { if self.query.s.is_empty() { self.submit(&t) } else { self.query.put(t.lines().next().unwrap_or("")); self.asks() } }
        After::None
    }
    pub fn submit(&mut self, t: &str) {
        match paths::read(t) {
            // Only asking for a place on another computer already tells that computer who is asking.
            Some(p) if p.to_string_lossy().starts_with(r"\\") => { self.query = Edit::new(t.lines().next().unwrap_or("").trim()); self.field = true; self.say("That is on another computer. Press Enter to go there") }
            Some(p) => self.ask_where(self.query.text(), t, p), None => { self.query = Edit::new(t.lines().next().unwrap_or("")); self.field = true; self.asks() } }
    }
    /// Takes back the last thing, or the very one a message offered.
    pub fn undo_last(&mut self, which: Option<u64>) {
        // Several are being taken back one after another; a new one must not come in between.
        if !self.queue.is_empty() { return; }
        let d = { let mut u = self.undo.borrow_mut(); match which { Some(n) => u.iter().position(|x| x.0 == n).map(|i| u.remove(i)), None => u.pop() } };
        match d { Some((_, d @ Done::Coll(..))) => self.uncoll(d), Some((_, d)) => { self.toast = None; self.work.push(Job::Op(Op::Undo(d))) } None => self.say("Nothing to undo here") }
    }
    /// Brings back a collection, or the folder that was taken out of it.
    pub fn uncoll(&mut self, d: Done) {
        let Done::Coll(i, c, one) = &d else { return };
        let (i, one, c) = (*i, *one, c.clone());
        self.toast = None;
        let name = c.name.clone();
        // Taken away as a whole, or only one of its folders. What else was changed since stays.
        let words = match (self.prefs.colls.iter_mut().find(|x| x.id == c.id), one) {
            (Some(x), Some(n)) => { if let Some(s) = c.from.get(n).filter(|s| !x.from.iter().any(|y| y.path == s.path)) { x.from.insert(n.min(x.from.len()), s.clone()) } format!("{name} has its folder back") }
            (None, None) => { self.prefs.colls.insert(i.min(self.prefs.colls.len()), c); format!("{name} is back") }
            (Some(_), None) => format!("{name} is back"),
            (None, Some(_)) => return self.say("This collection is not there any more"),
        };
        self.redo.borrow_mut().push(d);
        self.recollect();
        self.say(&words);
    }
    /// Copies or moves to the folder on the other side.
    pub fn send(&mut self, v: Vec<PathBuf>, cut: bool) {
        if v.is_empty() { return; }
        if self.in_bin() { return self.say("Put it back first"); }
        let to = self.over_there(|a| a.sources()).unwrap_or_default();
        if to.is_empty() { return self.say(if self.other.is_some() { "Open a folder on the other side first" } else { "Show two folders side by side first" }); }
        self.which(to, move |a, d| { a.work.push(Job::Op(Op::Put(v.clone(), d, cut))); After::None });
    }

    pub fn copy_paths(&mut self, v: &[PathBuf]) {
        if v.is_empty() { return; }
        let t = v.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\r\n");
        if shell::clip_text(Some(&t)).is_some() { self.say(if v.len() == 1 { "Path copied" } else { "Paths copied" }) } else { self.say("The clipboard is busy, try again") }
    }
    pub fn open_in(&mut self, what: &str, p: &Path) {
        let ok = crate::tools::open(what, p);
        self.say(&if ok { format!("Opening in {what}") } else { format!("Could not start {what}") });
    }
    /// New names for everything selected, on one sheet.
    pub fn many(&mut self) {
        let v: Vec<Item> = self.picked().into_iter().filter(|i| i.path.parent().is_some()).collect();
        if v.len() < 2 { return; }
        let files: Vec<(PathBuf, rename::Old)> = v.iter().map(|i| (i.path.clone(), rename::Old { folder: i.path.parent().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default(), name: i.path.file_name().unwrap_or_default().to_string_lossy().into_owned(), dir: i.dir, changed: Some(i.time).filter(|t| *t > 0).map(rename::local), taken: None })).collect();
        self.batch = Some(Batch { files, find: Edit::default(), with: Edit::default(), second: true, start: 1 });
        // When pictures were taken stands inside them, so that comes a moment later.
        let v: Vec<PathBuf> = v.into_iter().filter(|i| i.kind == Kind::Picture).map(|i| i.path).take(5000).collect();
        if !v.is_empty() { self.work.later(move |_| v.into_iter().filter_map(|p| { let t = pics::facts(&p)?.taken?; Some((p, t)) }).collect::<HashMap<_, _>>(), |a, t| if let Some(b) = &mut a.batch { for f in &mut b.files { if let Some(t) = t.get(&f.0) { f.1.taken = Some(*t) } } }); }
    }
    pub fn start_rename(&mut self, p: &Path) {
        let (n, dir) = (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), self.rows().iter().find(|r| r.path == p).is_some_and(|i| i.dir));
        let mut e = Edit::new(&n);
        let x = if dir { "" } else { tide_core::kind::ext(&n) };
        e.from = 0;
        e.at = e.s.len() - if x.is_empty() { 0 } else { x.chars().count() + 1 };
        self.rename = Some((p.to_path_buf(), e));
    }
    /// Ends the writing of a name. False when it can't be that one: then it stays there to be changed.
    pub fn name_ready(&mut self) -> bool {
        let Some((p, e)) = &self.rename else { return true };
        let (p, n) = (p.clone(), e.text());
        if n == p.file_name().unwrap_or_default().to_string_lossy() { self.rename = None; return true; }
        if !self.name_goes(&p, &n) { return false; }
        self.rename = None;
        let ending = |s: &str| tide_core::kind::ext(rename::tidy(s)).to_lowercase();
        let (was, to, dir) = (ending(&p.to_string_lossy()), ending(&n), self.rows().iter().find(|r| r.path == p).is_some_and(|r| r.dir));
        if !dir && !was.is_empty() && was != to {
            let words = if to.is_empty() { format!("Without “.{was}” Windows no longer knows which program opens it.") } else { format!("From “.{was}” to “.{to}”. Another program may open it then, or none.") };
            self.ask("Change the ending of the name?", &words, None, "Change it", move |a, _| { a.work.push(Job::Op(Op::Rename(p.clone(), n.clone()))); After::None });
        } else { self.work.push(Job::Op(Op::Rename(p, n))) }
        true
    }
    /// Whether this can be its name. If not, that is said and what was typed stays to be changed. Only looks at what is
    /// on the screen, so it never waits for a disk.
    fn name_goes(&mut self, p: &Path, name: &str) -> bool {
        let n = rename::tidy(name);
        let to = p.with_file_name(n);
        let no = rename::wrong(n).or_else(|| (!colls::same(&to, p) && self.rows().iter().any(|r| colls::same(&r.path, &to))).then(|| "Something with that name is already there".into()));
        if let Some(w) = &no { self.say(w) }
        no.is_none()
    }
    /// Something Windows did without telling: undo must not reach past it.
    pub fn outside(&mut self) { if !self.undo.borrow().is_empty() { self.can_undo(Done::Fixed("Windows did the last thing itself, so it can't be undone here. Press again for the one before".into(), vec![], vec![])); } }
    pub fn act(&mut self, a: Act, ctrl: bool, shift: bool) -> After {
        let one = self.cur.and_then(|c| self.rows().get(c)).cloned();
        match a {
            Act::Go(p) => self.go(p, None),
            Act::Item(i) => self.pick(i, ctrl, shift),
            Act::Order(s) => self.order_by(s),
            Act::Cmd(id) => return self.run(id),
            Act::Panel(o) => return self.panel_do(o),
            Act::Peek(p) => { self.peeking = true; self.peek(p, false) }
            Act::Beside(d) => self.neighbours(d),
            Act::StashHere(cut) => { let v = self.stash.borrow().clone(); if !v.is_empty() { return self.into(move |a, d| { a.work.push(Job::Op(Op::Put(v.clone(), d, cut))); After::None }) } }
            Act::StashDrop(i) => { { let mut s = self.stash.borrow_mut(); if i < s.len() { s.remove(i); } } self.keep_stash() }
            Act::BatchPick(k, n) => if let Some(b) = &mut self.batch { if k == 1 { b.start = (b.start as i64 + n as i64).clamp(0, 99_999) as usize } else { b.second = true; b.with.put(["{name}", "{n}", "{n:001}", "{date:yyyy-mm-dd}", "{taken:yyyy-mm-dd}"][n.clamp(0, 4) as usize]) } },
            Act::Flow(id, stop) => if stop { shell::cancel(id); } else { let on = shell::flows().iter().find(|f| f.id == id).is_some_and(|f| !f.paused); shell::hold(id, on) },
            Act::Fold(g) => { if !self.shut_groups.remove(&g) { self.shut_groups.insert(g); self.unfolded(); self.see(); } self.enter = Spring::between(0.6, 1.0) }
            Act::FoldPart(k) => { let v = flip(&self.prefs.folded, &k); self.set("folded", &v, true) }
            Act::Branch(d) => { if !self.branches.remove(&d) { self.work.push(Job::Trail(d.clone())); self.branches.insert(d); } }
            Act::Seek(q) => self.seek(&q),
            Act::Bind(id) => self.binding = if self.binding == Some(id) { None } else { Some(id) },
            Act::Unbind(id) => { self.prefs.binds.retain(|b| b.0 != id); self.prefs.save() }
            Act::Unskip(n) => { if n < self.prefs.skip.len() { self.prefs.skip.remove(n); self.prefs.save(); self.wants() } }
            Act::Raise(k, w) => { let v = raise(&self.prefs.get(k), w); self.set(k, &v, true) }
            Act::Flip(k, w) => { let v = flip(&self.prefs.get(k), w); self.set(k, &v, true) }
            Act::OwnColour(n, c) => { let mut o = Own::read(&self.prefs.own); match n { 0 => o.back = c, 1 => o.text = c, 3 => o.one = c == 1, _ => o.accent = c } let v = o.word(); self.prefs.o.look = "own".into(); self.set("own", &v, true) }
            Act::Back => if let Some((p, s)) = self.back.pop() { let at = self.cur.and_then(|c| self.rows().get(c)).map(|i| i.path.clone()); self.fwd.push((self.place.clone(), at)); self.enter_place(p, s) },
            Act::Forward => if let Some((p, s)) = self.fwd.pop() { let at = self.cur.and_then(|c| self.rows().get(c)).map(|i| i.path.clone()); self.back.push((self.place.clone(), at)); self.enter_place(p, s) },
            Act::Up => self.up(),
            Act::Close => return After::Close,
            Act::Min => return After::Min,
            Act::Max => return After::Max,
            Act::Field => self.address(),
            Act::Views => self.picking = !self.picking,
            Act::View(v) => self.view_to(v),
            // The best search result is not something a person chose.
            Act::Across(cut) => { let v = self.meant_ones(); self.send(v, cut) }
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
            Act::Pass => { if let Place::Dir(d) = self.place.clone() { self.work.pass(&d); self.problem = None; self.want_trail(); self.reach(d); } }
            Act::In("Terminal", p) => self.shell_at(&p),
            Act::In(what, p) => self.open_in(what, &p),
            Act::OpenIn(what) => { let p = if what != "T3 Code" { one.map(|i| i.path).filter(|p| !cmds::unreal(p)).or_else(|| self.target()) } else { self.target() }; if let Some(p) = p { self.open_in(what, &p) } }
            Act::Grid => { let s = if self.sheet() == Sheet::Rows { if self.place == Place::Projects { Sheet::Board } else { Sheet::Grid } } else { Sheet::Rows }; let t = tag(&self.place); self.prefs.keep(&t, |k| k.sheet = Some(s)); self.arrange(); self.scroll = Spring::default(); self.reveal = true; self.mark = None }
            Act::NewFolder => return self.into(|a, d| { a.work.push(Job::Op(Op::Folder(d))); After::None }),
            Act::Undo => { let n = self.offers(); self.undo_last(n) }
            Act::Open => if let Some(c) = self.cur { self.open_at(c) },
            Act::CopyPath => {
                let v = match self.chosen() { v if v.is_empty() => self.here().into_iter().collect(), v => v };
                self.copy_paths(&v);
            }
            Act::Terminal => if let Some(d) = self.target() { self.shell_at(&d) },
            Act::Stash => { let v = self.chosen(); if self.in_bin() { self.say("Put it back first") } else if !v.is_empty() { self.stash_add(v) } }
            Act::StashItem(i) => { let p = self.stash.borrow().get(i).cloned(); if let Some(p) = p { self.reach(p) } }
            Act::StashClear => { self.stash.borrow_mut().clear(); self.keep_stash() }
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
        let Some(it) = self.rows().get(i).filter(|_| !self.in_bin()) else { return After::None };
        if let Some(n) = it.path.to_str().and_then(|p| p.strip_prefix("tide:clear/")).and_then(|n| n.parse().ok()) { return After::New(Place::Clear(n), None); }
        if it.dir { After::New(Place::Dir(it.path.clone()), None) } else { it.path.parent().map_or(After::None, |d| After::New(Place::Dir(d.to_path_buf()), Some(it.path.clone()))) }
    }
    pub fn double(&mut self, x: f32, y: f32) -> After {
        self.slow = None;
        match self.hit(x, y) { Some(Act::Peek(Peek::Text)) => { self.read_word(x, y); return After::None } Some(Act::Peek(p)) => { self.peek(p, true); return After::None } _ => {} }
        if let (Some(Act::Item(i)), false) = (self.hit(x, y), self.prefs.single) { if self.still_there(i) { self.open_at(i) } }
        After::None
    }
    fn still_there(&self, i: usize) -> bool { self.aimed.is_some() && self.rows().get(i).map(|r| &r.path) == self.aimed.as_ref() }
    /// Later things lie on top.
    pub fn hit(&self, x: f32, y: f32) -> Option<Act> { self.hot.iter().rev().find(|h| h.r.has(x, y)).map(|h| h.act.clone()) }

    /// Gives a command another key. One that another command has already is asked about first.
    pub fn bind(&mut self, id: &'static str, key: String) {
        if cmds::taken(&key) { return self.say(&format!("{key} is needed for writing or by Windows. Choose another one")); }
        let put = move |a: &mut App, key: &str, from: Option<&'static str>| {
            if let Some(o) = from { a.prefs.binds.retain(|b| b.0 != o); a.prefs.binds.push((o.into(), String::new())); }
            a.prefs.binds.retain(|b| b.0 != id);
            if cmds::cmd(id).is_none_or(|c| c.key != key) { a.prefs.binds.push((id.into(), key.into())); }
            a.prefs.save();
        };
        match cmds::by_key(&self.prefs, &key) {
            Some(o) if o != id => { let name = cmds::cmd(o).map_or("", |c| c.name); self.ask(&format!("{key} is already the key for “{name}”"), "Use it for this one from now on? The other one then has none.", None, "Use it here", move |a, _| { put(a, &key, Some(o)); After::None }) }
            _ => put(self, &key, None),
        }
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
        if self.asked.insert(k.clone()) {
            self.work.push(Job::Icon(k, if it.dir && it.path.parent().is_some() { std::env::var_os("SystemRoot").unwrap_or_default().into() } else { it.path.clone() }, size, real));
        }
        None
    }
    pub fn tick(&mut self) -> bool {
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        let (t, d) = feel(if shell::lively() { &self.prefs.feel } else { "none" });
        self.bigness.to = if self.big { 1.0 } else { 0.0 };
        self.side.to = self.side.to.clamp(0.0, self.side_room);
        self.pane.to = self.pane.to.clamp(0.0, self.pane_room);
        // Another window may have changed the order this folder is kept in.
        let right = |a: &mut App| if a.sorted.is_some_and(|s| s != a.how()) { a.arrange() };
        right(self);
        self.over_there(right);
        let firm = |k: f32| if d <= 0.0 { d } else { d.max(k) };
        let mut m = self.open.step(dt, t, firm(0.85));
        m |= self.held_on(dt);
        m |= self.beats.on();
        m |= self.bigness.step(dt, t * 0.9, firm(0.85));
        m |= self.side.step(dt, (t * 0.6).min(0.28), 1.0);
        m |= self.pane.step(dt, (t * 0.6).min(0.28), 1.0);
        self.read.y.to = self.read.y.to.clamp(0.0, self.read.room);
        m |= self.read.y.step(dt, (t * 0.6).min(0.28), 1.0);
        // Held down, these show where they have been.
        if let Some((_, _, a @ (Act::Back | Act::Forward), _)) = &self.press { let back = *a == Act::Back; if self.pressed_at.elapsed() > Duration::from_millis(450) { self.press = None; self.past(back); m = true } else { m = true } }
        if !self.sum_asks.is_empty() {
            let v: Vec<PathBuf> = std::mem::take(&mut self.sum_asks);
            for p in &v { self.sums.entry(p.clone()).or_insert(None); }
            self.work.later(move |w| w.fill(&v), |a, v| { for (p, s) in v { a.sums.insert(p, s); } if a.order() == Sort::Largest && a.prefs.sums { a.arrange(); a.over_there(|a| a.arrange()); } });
        }
        if let Some(Panel::Menu(x)) = &mut self.panel { m |= x.grow.step(dt, (t * 0.4).min(0.16), 1.0) }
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
            if let Some(i) = self.cur.and_then(|c| self.rows().get(c)).filter(|i| !i.dir && !self.in_bin()).map(|i| (i.path.clone(), i.landed)) {
                if !self.who.contains_key(&i.0) { self.who.insert(i.0.clone(), String::new()); self.work.push(Job::Who(i.0, i.1, self.prefs.makers)); }
            }
            if let Some(p) = self.cur.and_then(|c| self.rows().get(c)).filter(|i| i.dir && !cmds::unreal(&i.path) && !self.in_bin() && i.path.parent().is_some()).map(|i| i.path.clone()) {
                if !self.weights.contains_key(&p) { self.weights.insert(p.clone(), (0, 0, false)); self.work.push(Job::Weigh(p)); }
            }
            // Seen large or from close by, a picture is fetched once more with all its detail.
            if let (Some((p, Seen::Picture(b))), true) = (&self.look, self.sharp == 1400) {
                let have = unsafe { b.GetPixelSize() };
                let need = self.look_at.w.max(self.look_at.h) * self.g.as_ref().map_or(1.0, |g| g.scale) * self.near.0;
                if need > 1500.0 && have.width.max(have.height) >= 1390 { self.sharp = 4200; self.work.push(Job::Look(p.clone(), Kind::Picture, 4200)); }
            }
        } else { m = true }
        if self.toast.as_ref().is_some_and(|t| t.1.elapsed().as_secs_f32() > if self.offer.is_some() { 20.0 } else if t.2.is_some() { 9.0 } else { 5.0 }) { self.toast = None; self.offer = None; m = true; }
        m
    }
    pub fn count_words(&self) -> String {
        let (n, busy) = self.work.status();
        let num = |n: usize| if n >= 1_000_000 { format!("{:.1} million", n as f32 / 1e6).replacen('.', &crate::lang::marks().0.to_string(), 1) } else { crate::view::thousands(n as u64) };
        if busy && n == 0 { let s = self.work.seen.load(std::sync::atomic::Ordering::Relaxed); if s > 0 { format!("Reading your drives, {} files so far", num(s)) } else { "Getting ready".into() } } else if n == 1 && !busy { "1 file".into() } else { format!("{} files{}", num(n), if busy { ", still reading" } else { "" }) }
    }
    pub fn ago(&self, t: u32) -> String { if t == 0 { String::new() } else if self.prefs.dates == "date" { crate::view::day_words(t) } else { tr(&dir::age_words(t, now())).into_owned() } }
    fn shell_at(&mut self, d: &Path) { if !crate::tools::terminal(d) { self.say("Could not open a terminal here") } }
}
/// The name a place is remembered under.
fn tag(p: &Place) -> String {
    match p { Place::Dir(d) => d.to_string_lossy().to_lowercase(), Place::Copies(d) => format!("copies {}", d.to_string_lossy().to_lowercase()), Place::Coll(id) => id.clone(), p => format!("{p:?}").to_lowercase() }
}
/// Puts what belongs together side by side, and says where each group begins.
fn gather(v: &mut Vec<Item>, by: By, place: &Place, old_first: bool) -> Vec<(usize, String)> {
    let mid = crate::work::midnight();
    let key = |i: &Item| -> (u32, String) { match by {
        By::Nothing => (0, i.note.clone()),
        By::Date => { let t = if i.time == 0 { i.landed } else { i.time }; let w = crate::view::when(t, mid); let n = if t >= mid { 0 } else if t >= mid - 86_400 { 1 } else if t >= mid - 6 * 86_400 { 2 } else if t >= mid - 30 * 86_400 { 3 } else if t >= mid - 180 * 86_400 { 4 } else { 5 }; (if old_first { 5 - n } else { n }, w.into()) }
        By::Kind => (if i.dir { 0 } else { 1 + i.kind as u32 }, if i.dir { "Folders".into() } else { crate::view::kinds(i.kind).into() }),
        By::Size => if i.dir { (0, "Folders".into()) } else { let n = [1u64 << 30, 100 << 20, 1 << 20, 1].iter().position(|m| i.size >= *m).unwrap_or(4); (1 + n as u32, ["Over 1 GB", "100 MB to 1 GB", "1 to 100 MB", "Under 1 MB", "Empty"][n].into()) },
    } };
    match (by, place) {
        (By::Nothing, Place::Agents) => { let mut first: Vec<String> = vec![]; for i in v.iter() { if !first.contains(&i.note) { first.push(i.note.clone()) } } v.order_by(&mut |i| first.iter().position(|f| *f == i.note)); }
        (By::Nothing, _) => return vec![],
        _ => v.order_by(&mut |i| key(i).0),
    }
    let mut out: Vec<(usize, String)> = vec![];
    for (n, i) in v.iter().enumerate() { let k = key(i).1; if out.last().is_none_or(|o| o.1 != k) { out.push((n, k)) } }
    out
}
/// The nearest one in the next line up or down.
fn beside(v: &[Rect], at: usize, down: bool) -> usize {
    let c = v[at];
    let line = |y: f32| (0..v.len()).filter(|&i| (v[i].y - y).abs() < 1.0).min_by(|&a, &b| (v[a].x - c.x).abs().total_cmp(&(v[b].x - c.x).abs())).unwrap_or(at);
    if down { v[at..].iter().find(|r| r.y > c.y + 1.0).map_or(v.len() - 1, |r| line(r.y)) } else { v[..at].iter().rev().find(|r| r.y < c.y - 1.0).map_or(0, |r| line(r.y)) }
}
