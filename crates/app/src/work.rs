//! Everything slow happens here, never on the thread that draws.
use crate::colls::{self, Coll};
use crate::gfx::Pixels;
use crate::lang::tr;
use crate::shell;
use tide_core::{ask::{Ask, Mark}, clear, dir, dir::Item, index::{self, Volume}, kind::{Group, Kind}, landed, marks::{self, Marks}, now, paths, projects, walk, Sorted};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Eq, Debug, Hash, Default)]
pub enum Place { #[default] Home, Dir(PathBuf), Coll(String), Projects, Landed, Copies(PathBuf), /// Old installers, exact copies, leftover logs, large old files, empty folders, pictures that look alike.
    Clear(u8), Bin, Starred, Tag(String), Agents }
impl Place {
    /// As it is written down, for the windows that open again after a restart.
    pub fn word(&self) -> String {
        match self { Place::Home => "home".into(), Place::Dir(d) => d.to_string_lossy().into_owned(), Place::Coll(c) => format!("coll:{c}"), Place::Projects => "projects".into(), Place::Landed => "landed".into(), Place::Copies(d) => format!("copies:{}", d.to_string_lossy()), Place::Clear(n) => format!("clear:{n}"), Place::Bin => "bin".into(), Place::Starred => "starred".into(), Place::Tag(t) => format!("tag:{t}"), Place::Agents => "agents".into() }
    }
    pub fn read(s: &str) -> Option<Place> {
        Some(match s { "home" => Place::Home, "projects" => Place::Projects, "landed" => Place::Landed, "bin" => Place::Bin, "starred" => Place::Starred, "agents" => Place::Agents, _ => match s.split_once(':')? { ("coll", c) => Place::Coll(c.into()), ("copies", d) => Place::Copies(d.into()), ("clear", n) => Place::Clear(n.parse().ok().filter(|n| *n < 4)?), ("tag", t) => Place::Tag(t.into()), _ => Place::Dir(Some(s.into()).filter(|p: &PathBuf| p.is_absolute())?) } })
    }
}
pub enum Job {
    List(Place, u64),
    Icon(String, PathBuf, i32, bool),
    Look(PathBuf, Kind, i32),
    Locate(String, PathBuf, PathBuf, u64),
    Trail(PathBuf),
    /// The last one: whether the coding agents' own records may be read for it.
    Who(PathBuf, u32, bool),
    /// How much a folder holds, counted on the disk itself.
    Weigh(PathBuf),
    Op(shell::Op),
    /// Something another program asked for: exactly that path if it exists, else read as pasted text.
    Reach(String, u64),
    /// The same for a place that is known.
    To(PathBuf, u64),
    /// Whether something that is drawn is still there.
    Glance(PathBuf),
    /// The newest files of each of these projects.
    Fresh(Vec<PathBuf>),
    Open(PathBuf),
}
pub use crate::look::Look;
/// Nobody goes there through a link without being asked.
pub const AWAY: &str = "This folder leads to another computer, which then learns who opens it";
/// What was found for one question.
pub struct Hits { pub no: u64, pub q: String, pub items: Vec<Item>, pub ms: f32, /// More is still being looked for.
    pub more: bool, /// What was understood besides plain words.
    pub said: String, /// Nothing is called that; these are close.
    pub close: bool }
/// A search: the words, the folders it is about, the kind of thing, and in which order.
pub struct Quest { /// Which one it is: an answer to an earlier one is not shown, and each side of a window has its own.
    pub no: u64, pub q: String, pub within: Vec<PathBuf>, pub group: Group, pub sort: Option<dir::Sort> }
/// What the settings say about work out of sight.
#[derive(Clone, Default, PartialEq)]
pub struct Wants { pub skip: Vec<PathBuf>, pub blocks: String, pub makers: bool, pub large: u64, pub months: u32 }
pub enum News {
    List(Place, u64, Result<Vec<Item>, String>),
    Tile(usize, Vec<Item>),
    Icon(String, Option<Pixels>),
    /// Scrolled past before its turn came; ask again when it is back on screen.
    Skipped(String),
    Look(PathBuf, Look),
    Hits(Hits),
    /// The last but one: whether it is a folder.
    Located(paths::Found, String, bool, u64),
    Trail(PathBuf, Vec<Item>),
    Who(PathBuf, String),
    /// Bytes, files, and whether that is all of it.
    Weight(PathBuf, u64, u64, bool),
    /// Not taken back yet: somebody did something with these since, and it would go along.
    Grew(shell::Done, Vec<shell::Grown>),
    /// This drive is gone.
    Parted(String),
    /// The stash of last time may be there to read now.
    Stash,
    /// And whether it was something taken back, or done again after that.
    Did(Result<(Option<shell::Done>, String), String>, bool),
    Changed,
    /// Files that have another name or place now, or none.
    Moved(Vec<(PathBuf, Option<PathBuf>)>),
    Say(String),
    /// An undo that could not be done yet and may be tried again.
    Kept(shell::Done),
    /// Found, and whether to show it in its folder even when it is a folder itself.
    Go(paths::Found, bool, bool, u64),
    Glance,
    /// The collections, or what is in them, changed.
    Colls,
    Fresh(Vec<(PathBuf, Vec<Item>)>),
    Index,
    /// Something a window wanted done with an answer, once there is one.
    Then(Box<dyn FnOnce(&mut crate::app::App) + Send>),
    /// Tags or stars changed.
    Marks,
}
/// One window: where its answers go, and which folders it shows.
struct Desk { out: mpsc::Sender<News>, wake: Box<dyn Fn() + Send + Sync>, open: Vec<String>, /// The same for folders that are shown with all that lies deeper in them.
    deep: Vec<String>, touched: bool, no: u64, busy: usize }
/// Files are being changed for a window: until this is gone, Tide does not quit, whatever goes wrong meanwhile.
struct Toil(Arc<Work>, isize);
impl Toil { fn on(w: &Arc<Work>, id: isize) -> Toil { w.busy.fetch_add(1, SeqCst); if let Some(d) = w.desks.hold().get_mut(&id) { d.busy += 1 } Toil(w.clone(), id) } }
impl Drop for Toil { fn drop(&mut self) { if let Some(d) = self.0.desks.hold().get_mut(&self.1) { d.busy -= 1 } self.0.busy.fetch_sub(1, SeqCst); } }
/// A window's own line to the work that all windows share.
pub struct Line { work: Arc<Work>, id: isize }
impl std::ops::Deref for Line { type Target = Work; fn deref(&self) -> &Work { &self.work } }
impl Line {
    pub fn push(&self, j: Job) { self.work.push(self.id, j) }
    pub fn mark(&self, f: impl FnOnce(&mut Marks)) { self.work.mark(f) }
    /// `old` is the search it takes the place of.
    pub fn search(&self, old: u64, q: Quest) -> u64 {
        static LAST: AtomicU64 = AtomicU64::new(0);
        self.quiet(old);
        let no = LAST.fetch_add(1, Relaxed) + 1;
        self.work.ask.hold().push_back((self.id, Quest { no, ..q }));
        self.work.ask_bell.notify_one();
        no
    }
    /// Nobody waits for the last search any more.
    pub fn quiet(&self, no: u64) { self.work.ask.hold().retain(|x| x.1.no != no); if let Some(s) = self.work.hunts.hold().remove(&no) { s.1.store(true, SeqCst) } }
    /// The same as `later`, for what changes files.
    pub fn toil<R: Send + 'static>(&self, f: impl FnOnce(&Arc<Work>) -> R + Send + 'static, then: impl FnOnce(&mut crate::app::App, R) + Send + 'static) {
        let t = Toil::on(&self.work, self.id);
        self.later(f, move |a, r| { then(a, r); drop(t); })
    }
    /// Works something out on a thread of its own, and hands it to the window that asked.
    pub fn later<R: Send + 'static>(&self, f: impl FnOnce(&Arc<Work>) -> R + Send + 'static, then: impl FnOnce(&mut crate::app::App, R) + Send + 'static) {
        let (w, id, on) = (self.work.clone(), self.id, Under::way(&self.work));
        std::thread::spawn(move || unsafe {
            let _on = on;
            let _ = windows::Win32::System::Ole::OleInitialize(None);
            let r = f(&w);
            w.tell(id, News::Then(Box::new(move |a| then(a, r))));
            windows::Win32::System::Ole::OleUninitialize()
        });
    }
    /// Keeps what is on screen right when something else changes it.
    pub fn follow(&self, p: &[&Place]) { self.work.follow(self.id, p) }
}
/// What is known of one file or folder: when it was last asked for, and what came back.
#[derive(Default)]
struct Glance { at: Option<std::time::Instant>, item: Option<Option<Item>> }
impl Line {
    /// Something that is drawn without being in a list. The disk is asked on another thread and the window told when the answer changes,
    /// for a drive may sleep. `None`: not known yet.
    pub fn seen(&self, p: &Path) -> Option<Option<Item>> {
        let mut m = self.work.glances.hold();
        if m.len() > 600 { m.clear(); }
        let g = m.entry(p.into()).or_default();
        let ask = g.at.is_none_or(|t| t.elapsed().as_secs() >= if self.knows(p) { 3 } else { 30 });
        if ask { g.at = Some(Instant::now()); }
        let i = g.item.clone();
        drop(m);
        if ask { self.push(Job::Glance(p.into())); }
        i
    }
    /// Whether a folder is there, as far as is known. Drives that come and go are not asked at all.
    pub fn there(&self, p: &Path) -> bool { !self.knows(p) || self.seen(p).is_none_or(|i| i.is_some_and(|i| i.dir)) }
}
impl Drop for Line { fn drop(&mut self) {
    self.work.ask.hold().retain(|x| x.0 != self.id);
    self.work.hunts.hold().retain(|_, h| { if h.0 == self.id { h.1.store(true, SeqCst) } h.0 != self.id });
    self.work.desks.hold().remove(&self.id);
} }
/// One more thing under way, for as long as this is kept.
struct Under(Arc<Work>);
impl Under { fn way(w: &Arc<Work>) -> Under { w.under.fetch_add(1, SeqCst); Under(w.clone()) } }
impl Drop for Under { fn drop(&mut self) { self.0.under.fetch_sub(1, SeqCst); } }
/// One drive and the list of its names.
struct Slot { root: String, spins: bool, vol: RwLock<Option<Volume>>,
    /// Held by whoever changes the list, and by those who read it for long or ask a disk meanwhile. Somebody who waits to
    /// change it would stop everybody who comes after to read it; so that one waits here, and a search never does.
    pen: Mutex<()>,
    /// What was heard and not looked at yet.
    due: Mutex<Rels>, heard: Condvar,
    /// While the drive is read: everything that has to be asked again afterwards.
    scanning: AtomicBool, missed: Mutex<Rels>,
    /// More changed at once than could be followed, or nobody listened for a while.
    lost: Mutex<bool>, bell: Condvar,
    /// The file no longer says the same.
    dirty: AtomicBool,
    /// The drive was taken away, and those who look after it may stop.
    gone: AtomicBool }
type Rels = HashMap<String, u8>;
impl Slot {
    fn new(root: String, spins: bool) -> Slot { Slot { root, spins, vol: Default::default(), pen: Default::default(), due: Default::default(), heard: Condvar::new(), scanning: AtomicBool::new(false), gone: AtomicBool::new(false), missed: Default::default(), lost: Mutex::new(true), bell: Condvar::new(), dirty: AtomicBool::new(false) } }
    fn file(&self) -> PathBuf { store().join(format!("{}.idx", &self.root[..1])) }
    fn lose(&self) { *self.lost.hold() = true; self.bell.notify_one(); }
    /// Takes in what the disk said. `haste`: a person waits for it.
    fn learn(&self, seen: Vec<index::Seen>, haste: bool, mark: Option<(u64, u64)>, stop: &AtomicBool) -> usize {
        let seen = if mark.is_some() { seen } else { index::deepen(&self.vol, &self.root, seen, haste, stop) };
        let _pen = self.pen.hold();
        let mut g = self.vol.change();
        let Some(v) = g.as_mut() else { return 0 };
        // A list that was left in the middle of a change is not to be believed.
        let Ok(n) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| v.refresh_all(&seen))) else { *g = None; self.lose(); return 0 };
        if let Some(m) = mark { v.mark = m; }
        if n > 0 { self.dirty.store(true, Relaxed); }
        n
    }
    fn save(&self) {
        if !self.dirty.swap(false, Relaxed) { return; }
        let _pen = self.pen.hold();
        if self.vol.look().as_ref().is_some_and(|v| v.save(&self.file()).is_err()) { self.dirty.store(true, Relaxed); }
    }
}
/// A thread that fell over must not take along everybody who needs the same thing later: what it held is still good.
pub trait Held<T> { fn hold(&self) -> MutexGuard<'_, T>; }
impl<T> Held<T> for Mutex<T> { fn hold(&self) -> MutexGuard<'_, T> { self.lock().unwrap_or_else(PoisonError::into_inner) } }
pub trait Open<T> { fn look(&self) -> RwLockReadGuard<'_, T>; fn change(&self) -> RwLockWriteGuard<'_, T>; }
impl<T> Open<T> for RwLock<T> {
    fn look(&self) -> RwLockReadGuard<'_, T> { self.read().unwrap_or_else(PoisonError::into_inner) }
    fn change(&self) -> RwLockWriteGuard<'_, T> { self.write().unwrap_or_else(PoisonError::into_inner) }
}
/// Waits until there is something.
fn wait<'a, T>(bell: &Condvar, g: MutexGuard<'a, T>, none: impl FnMut(&mut T) -> bool) -> MutexGuard<'a, T> { bell.wait_while(g, none).unwrap_or_else(PoisonError::into_inner) }
/// The most files a collection shows at once: the newest ones.
pub const MOST: usize = 20_000;
pub struct Work {
    /// Lane 0 answers clicks, lane 1 fetches pictures, so neither waits for the other.
    jobs: [Mutex<VecDeque<(isize, Job)>>; 2],
    bell: [Condvar; 2],
    home_due: Mutex<bool>,
    home_bell: Condvar,
    words: crate::words::Words,
    clear: Mutex<[Vec<Item>; 4]>,
    marks: Mutex<Marks>,
    glances: Mutex<HashMap<PathBuf, Glance>>,
    /// Folders that lead to another computer and were opened all the same.
    passed: Mutex<Vec<PathBuf>>,
    wants: RwLock<Wants>,
    /// The slow part of each search, whose it is, and how to stop it.
    hunts: Mutex<HashMap<u64, (isize, Arc<AtomicBool>)>>,
    /// Questions and lists that are being answered now.
    under: AtomicUsize,
    made: Mutex<Option<(Instant, Vec<Item>)>>,
    /// When the clearing-out lists were last made, and whether that is going on now.
    tidied: Mutex<(Option<Instant>, bool)>,
    pub busy: AtomicUsize,
    ask: Mutex<VecDeque<(isize, Quest)>>,
    ask_bell: Condvar,
    slots: RwLock<Vec<Arc<Slot>>>,
    /// Goes up with every change that was heard of.
    stirs: AtomicUsize,
    pub seen: AtomicUsize,
    colls: RwLock<Vec<Coll>>,
    /// Whether the text in screenshots may be read.
    pub reads: AtomicBool,
    desks: Mutex<HashMap<isize, Desk>>,
    /// Rings when a folder that is shown was touched.
    desk_bell: Condvar,
    watch_no: AtomicU64,
    stop: AtomicBool,
}
fn spelled(f: paths::Found) -> paths::Found { match f { paths::Found::Here(p) => paths::Found::Here(shell::spelled(&p)), paths::Found::Moved(p) => paths::Found::Moved(shell::spelled(&p)), f => f } }
fn named(n: &str, f: impl FnOnce() + Send + 'static) { let _ = std::thread::Builder::new().name(n.into()).spawn(f); }
/// `TIDE_STORE` points checks at a place of their own.
pub fn store() -> PathBuf { if let Some(p) = std::env::var_os("TIDE_STORE") { return p.into(); } PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Tide") }

/// What was understood of a question, for a person.
fn heard(q: &tide_core::ask::Ask) -> String { q.said().iter().map(|s| tr(s).into_owned()).collect::<Vec<_>>().join(", ") }
impl Work {
    pub fn start(live: bool) -> Arc<Work> {
        let drives = walk::drives();
        let mut slots: Vec<Arc<Slot>> = drives.into_iter().filter(|d| d.fixed).map(|d| Arc::new(Slot::new(d.root, d.spins))).collect();
        slots.sort_by_key(|s| s.spins);
        let w = Arc::new(Work { jobs: Default::default(), bell: Default::default(), home_due: Mutex::new(false), home_bell: Condvar::new(), words: Default::default(), clear: Default::default(), marks: Mutex::new(Marks::load(&store().join("marks.txt"))), wants: Default::default(), glances: Default::default(), passed: Default::default(), hunts: Default::default(), under: AtomicUsize::new(0), made: Default::default(), tidied: Default::default(), busy: AtomicUsize::new(0), ask: Default::default(), ask_bell: Condvar::new(), slots: RwLock::new(slots), stirs: AtomicUsize::new(0), seen: AtomicUsize::new(0), colls: Default::default(), reads: AtomicBool::new(false), desks: Default::default(), desk_bell: Condvar::new(), watch_no: AtomicU64::new(0), stop: AtomicBool::new(false) });
        { let w = w.clone(); let _ = tide_core::store::FAILED.set(Box::new(move |p, e| { let stash = p.ends_with("stash.txt"); w.all(|| News::Say(if stash { format!("The stash could not be saved: {}", shell::words(e)) } else { format!("The settings could not be saved: {}", shell::words(e)) })) })); }
        if live { named("sweeps", || tide_core::store::sweep(&store())); }
        for lane in [0, 0, 0, 1, 1, 1, 1] { let w = w.clone(); named(if lane == 0 { "lists" } else { "pictures" }, move || w.labour(lane)); }
        { let w = w.clone(); named("home", move || w.homemaker()); }
        if live { let w = w.clone(); named("words", move || w.reader()); }
        if live { let w = w.clone(); named("open folder", move || loop { for d in wait(&w.desk_bell, w.desks.hold(), |d| !d.values().any(|d| d.touched)).values_mut() { if std::mem::take(&mut d.touched) { let _ = d.out.send(News::Changed); (d.wake)(); } } std::thread::sleep(Duration::from_millis(150)); }); }
        { let w = w.clone(); named("search", move || w.searcher()); }
        if live { let w = w.clone(); named("keeper", move || w.keeper()); }
        for s in w.drives() { let w = w.clone(); named("drive", move || w.keep(s, live)); }
        w
    }
    pub fn desk(self: &Arc<Self>, id: isize, wake: impl Fn() + Send + Sync + 'static) -> (Line, mpsc::Receiver<News>) {
        let (out, rx) = mpsc::channel();
        self.desks.hold().insert(id, Desk { out, wake: Box::new(wake), open: vec![], deep: vec![], touched: false, no: 0, busy: 0 });
        (Line { work: self.clone(), id }, rx)
    }
    /// What the collections are now. Every window that shows one is told.
    pub fn collect(&self, v: &[Coll]) {
        // Text from when reading was still on has no business here once it is off, whatever switched it off. Settings that
        // can't be read say nothing about it.
        if !self.reads.load(SeqCst) && !crate::prefs::BLIND.load(Relaxed) { let _ = self.words.forget(); }
        self.stirs.fetch_add(1, Relaxed);
        { let mut c = self.colls.change(); if *c == v { return; } *c = v.to_vec(); }
        self.tidied.hold().0 = None;
        self.all(|| News::Colls);
        self.refresh_home();
    }
    pub fn want(&self, n: Wants) { { let mut w = self.wants.change(); if *w == n { return; } let old = std::mem::replace(&mut *w, n); if (old.large, old.months) != (w.large, w.months) { self.tidied.hold().0 = None; } } self.refresh_home(); }
    /// Changes tags and stars. Seen at once in every window, and written down.
    pub fn mark(self: &Arc<Self>, f: impl FnOnce(&mut Marks)) {
        f(&mut self.marks.hold());
        self.all(|| News::Marks);
        let w = self.clone();
        std::thread::spawn(move || w.write_marks());
    }
    /// The marks go along with what moved, and with what came back out of the bin.
    pub fn carry(&self, trail: &[(PathBuf, Option<PathBuf>)], back: Vec<(PathBuf, PathBuf)>) {
        { let mut m = self.marks.hold(); m.moved(trail, now()); m.moved(&back.into_iter().map(|(b, p)| (b, Some(p))).collect::<Vec<_>>(), now()); }
        self.write_marks();
    }
    pub fn marked(&self) -> std::sync::MutexGuard<'_, Marks> { self.marks.hold() }
    fn write_marks(&self) {
        if marks::late(&self.marks) { self.all(|| News::Marks); }
        // Said once, not with every try.
        static TOLD: AtomicBool = AtomicBool::new(false);
        let r = marks::save(&self.marks);
        let told = TOLD.swap(r.is_err(), Relaxed);
        if let (Err(e), false) = (r, told) { self.all(|| News::Say(format!("The tags could not be saved: {}", shell::words(&e)))) }
    }
    /// Whether a link leads to another computer that nobody said yes to. Then nothing at `p` may be asked for.
    fn away(&self, p: &Path) -> bool { dir::abroad(p).is_some_and(|l| !self.passed.hold().iter().any(|d| dir::same(&l, d))) }
    /// Somebody said yes.
    pub fn pass(&self, p: &Path) { if let Some(l) = dir::abroad(p) { self.passed.hold().push(l) } }
    fn folder(&self, f: &paths::Found) -> bool { match f { paths::Found::Here(p) | paths::Found::Moved(p) => self.away(p) || p.is_dir(), _ => false } }
    pub fn forget_words(&self) { if let Err(e) = self.words.forget() { self.all(|| News::Say(format!("The words from your pictures could not be deleted: {}", shell::words(&e)))) } }
    /// Whether Windows is still doing something this window asked for.
    pub fn working(&self, id: isize) -> bool { self.desks.hold().get(&id).is_some_and(|d| d.busy > 0) }
    /// Whether files on this drive are known by name.
    pub fn knows(&self, p: &Path) -> bool { let p = p.to_string_lossy().to_lowercase(); self.drives().iter().any(|s| p.starts_with(&s.root.to_lowercase())) }
    fn tell(&self, id: isize, n: News) { if let Some(d) = self.desks.hold().get(&id) { let _ = d.out.send(n); (d.wake)(); } }
    fn all(&self, n: impl Fn() -> News) { for d in self.desks.hold().values() { let _ = d.out.send(n()); (d.wake)(); } }
    /// Newest first: what is on screen now matters more than what was scrolled past.
    fn push(self: &Arc<Self>, id: isize, j: Job) {
        // Copying can take an hour and opening can hang, so neither may use up the threads that list folders.
        // A place on the network can keep one waiting for minutes, too.
        let far = |p: &Path| !self.knows(p);
        let slow = match &j { Job::List(Place::Dir(p), _) | Job::Trail(p) | Job::Locate(_, _, p, _) | Job::To(p, _) | Job::Glance(p) => far(p),
            Job::List(Place::Coll(id), _) => self.coll(id).is_some_and(|c| c.from.iter().any(|s| far(&s.path))),
            // Counting a large folder takes a while, and so does looking at every picture, or into an archive.
            Job::Weigh(_) | Job::List(Place::Bin | Place::Agents | Place::Clear(_), _) => true, Job::Look(p, k, _) => far(p) || matches!(k, Kind::Archive | Kind::Pdf | Kind::Sheet), Job::Reach(t, _) => far(Path::new(t.strip_prefix("select:").unwrap_or(t))), _ => false };
        if slow { let (w, on) = (self.clone(), Under::way(self)); std::thread::spawn(move || { let _on = on; unsafe { let _ = windows::Win32::System::Ole::OleInitialize(None); } w.clone().doing(id, j); unsafe { windows::Win32::System::Ole::OleUninitialize() } }); return; }
        if matches!(j, Job::Op(_) | Job::Open(_)) {
            let w = self.clone();
            // It ends after the window heard of it, or that window could be taken away first.
            let on = matches!(j, Job::Op(_)).then(|| Toil::on(self, id));
            std::thread::spawn(move || {
                let _on = on;
                unsafe { let _ = windows::Win32::System::Ole::OleInitialize(None); }
                match j {
                    // Asked again when there is more by now than what the question named.
                    Job::Op(shell::Op::Undo(d)) if w.asks(id, &d, &[]) => {}
                    Job::Op(shell::Op::Sure(d, named)) if w.asks(id, &d, &named) => {}
                    Job::Op(o) => { let o = if let shell::Op::Sure(d, _) = o { shell::Op::Undo(d) } else { o };
                        let again = match &o { shell::Op::Undo(d) if d.stays() => Some(d.clone()), _ => None };
                        let back = matches!(o, shell::Op::Undo(_));
                        let returned = if let shell::Op::Undo(d) = &o { d.returns() } else { vec![] };
                        let r = shell::run_op(id, o);
                        for g in w.glances.hold().values_mut() { g.at = None; }
                        // Known by name at once, not a second later: the list is read again right after this.
                        let (mut moved, paths, trail) = match &r { Ok((Some(d), _)) => (d.went(), d.paths(), d.trail()), _ => Default::default() };
                        w.notice(&paths);
                        if !moved.is_empty() || !paths.is_empty() {
                            // Only what really came back: something else may have that name now.
                            w.carry(&trail, returned.into_iter().filter(|x| paths.contains(&x.1)).collect());
                        }
                        // Where a copy replaced something, a list still has a file of that name.
                        if let Ok((Some(d), _)) = &r { let over = d.over(); let to: Vec<PathBuf> = moved.iter().filter_map(|m| m.1.clone()).collect(); moved.retain(|m| m.1.is_some() || !over.contains(&m.0) || to.contains(&m.0)); }
                        if !moved.is_empty() { w.all(|| News::Moved(moved.clone())); }
                        if let (Err(_), Some(d)) = (&r, again) { w.tell(id, News::Kept(d)) } w.tell(id, News::Did(r, back)); }
                    Job::Open(p) => if !shell::open(&p) { w.tell(id, News::Say("Nothing on this PC opens that kind of file".into())) },
                    _ => {}
                }
                unsafe { windows::Win32::System::Ole::OleUninitialize() }
            });
            return;
        }
        let lane = matches!(j, Job::Icon(..) | Job::Look(..) | Job::Who(..)) as usize;
        let mut q = self.jobs[lane].hold();
        // A file action must never wait behind pictures, and is never dropped.
        q.push_front((id, j));
        if q.len() > 600 { if let Some(i) = q.iter().rposition(|j| matches!(j, (_, Job::Icon(_, _, _, true)))) { if let Some((id, Job::Icon(k, ..))) = q.remove(i) { drop(q); self.tell(id, News::Skipped(k)); self.bell[lane].notify_one(); return; } } }
        drop(q);
        self.bell[lane].notify_one();
    }
    /// Whether taking this back would move something along that came since, and was not named yet. Then the window asks.
    fn asks(&self, id: isize, d: &shell::Done, named: &[PathBuf]) -> bool {
        let v = d.grown();
        let more = v.iter().any(|g| !named.contains(&g.at));
        if more { self.tell(id, News::Grew(d.clone(), v)) }
        more
    }
    /// Brings what is known by name up to date for these.
    fn notice(&self, v: &[PathBuf]) {
        for s in self.drives() {
            let n = s.root.len();
            let rel: Vec<(String, u8)> = v.iter().map(|p| p.to_string_lossy()).filter(|p| p.len() > n && p.get(..n).is_some_and(|r| r.eq_ignore_ascii_case(&s.root))).map(|p| p[n..].to_string()).filter(|p| worth(p)).map(|p| (p, 0)).collect();
            if rel.is_empty() { continue; }
            s.learn(index::ask(&s.root, rel), true, None, &self.stop);
        }
    }
    /// The program ends: what was learned is kept, unless a disk takes too long for that.
    pub fn close(&self) {
        self.stop.store(true, Relaxed);
        tide_core::store::again();
        // A star that was given a moment ago.
        self.write_marks();
        for _ in 0..20 { if !self.marks.hold().waiting() { break; } std::thread::sleep(Duration::from_millis(50)); if marks::late(&self.marks) { let _ = marks::save(&self.marks); } }
        let _ = marks::aside(&self.marks);
        let (tx, rx) = mpsc::channel();
        for s in self.drives() { let tx = tx.clone(); named("last", move || { s.save(); let _ = tx.send(()); }); }
        drop(tx);
        while rx.recv_timeout(Duration::from_secs(3)).is_ok() {}
    }
    fn drives(&self) -> Vec<Arc<Slot>> { self.slots.look().clone() }
    /// Whether everything that was asked is answered. Checks wait for it: how long that takes is up to the PC.
    pub fn rests(&self) -> bool { self.jobs.iter().all(|q| q.hold().is_empty()) && self.ask.hold().is_empty() && self.under.load(SeqCst) == 0 }
    /// Whether every list of names is in line with its drive.
    pub fn caught_up(&self) -> bool { self.drives().iter().all(|s| !*s.lost.hold() && !s.scanning.load(SeqCst)) }
    /// (names known, still reading)
    pub fn status(&self) -> (usize, bool) {
        let mut n = 0;
        let mut busy = false;
        for s in self.drives() { match s.vol.try_read() { Ok(v) => match &*v { Some(v) => n += v.len(), None => busy = true }, _ => busy = true } }
        (n, busy)
    }
    fn vols<T>(&self, f: impl FnOnce(&[&Volume]) -> T) -> T {
        let s = self.drives();
        let g: Vec<_> = s.iter().map(|s| s.vol.look()).collect();
        f(&g.iter().filter_map(|g| g.as_ref()).collect::<Vec<_>>())
    }
    /// The same for a question that a disk is asked for as well.
    fn slowly<T>(&self, f: impl FnOnce(&[&Volume]) -> T) -> T { let s = self.drives(); let _pens: Vec<_> = s.iter().map(|s| s.pen.hold()).collect(); self.vols(f) }
    fn labour(self: Arc<Self>, lane: usize) {
        unsafe { let _ = windows::Win32::System::Ole::OleInitialize(None); }
        loop {
            let ((id, j), _on) = { let mut q = wait(&self.bell[lane], self.jobs[lane].hold(), |q| q.is_empty()); let Some(j) = q.pop_front() else { continue }; (j, Under::way(&self)) };
            // A file nobody foresaw must not take the worker with it: four of them, and there would be no pictures until a restart.
            let me = self.clone();
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| me.doing(id, j)));
        }
    }
    fn doing(self: Arc<Self>, id: isize, j: Job) {
        {
            match j {
                Job::List(p, n) => {
                    let r = if matches!(&p, Place::Dir(d) if self.away(d)) { Err(AWAY.into()) } else { self.list(&p) };
                    self.tell(id, News::List(p, n, r));
                }
                Job::Trail(p) => { let mut v = if self.away(&p) { vec![] } else { dir::list(&p).unwrap_or_default() }; v.retain(|i| i.dir && !i.hidden); dir::sort(&mut v, dir::Sort::Name); self.tell(id, News::Trail(p, v)) }
                Job::Who(p, t, agents) => {
                    let s = match tide_core::clear::source(&p) { Some(s) => format!("Downloaded from {s}"), None => agents.then(|| crate::words::agent(&p, t)).flatten().map(|a| format!("Probably made by {a}")).unwrap_or_default() };
                    self.tell(id, News::Who(p, s))
                }
                Job::Icon(k, p, px, thumb) => {
                    // One picture serves every file with this ending, so ask about an empty one of our own: the first
                    // one met may be gone already, and then all of them would stay blank.
                    let own = k.starts_with('e').then(|| store().join("kinds").join(format!("file.{}", k.rsplit('|').next().unwrap_or("")).trim_end_matches('.')));
                    if let Some(o) = &own { if !o.exists() { let _ = std::fs::create_dir_all(store().join("kinds")); let _ = std::fs::File::create(o); } }
                    let from = own.as_deref().filter(|o| o.exists()).unwrap_or(&p);
                    let mut i = shell::picture(from, px, thumb);
                    // Windows sometimes says "not yet" to the first question, and one blank would stand for all.
                    for n in 1..6 { if i.is_some() || thumb || !from.exists() { break; } std::thread::sleep(Duration::from_millis(60 * n)); i = shell::picture(from, px, thumb); } self.tell(id, News::Icon(k, i)) }
                Job::Look(p, k, px) => { let l = crate::look::fetch(&p, k, px); self.tell(id, News::Look(p, l)) }
                Job::Locate(q, asis, p, n) => {
                    // A folder may really be called "100%TEMP%" or end in a comma: as it was written comes first.
                    let f = if self.away(&asis) { paths::Found::Here(asis) } else if asis.is_absolute() && asis.exists() { spelled(paths::Found::Here(asis)) } else if self.away(&p) { paths::Found::Here(p) } else { spelled(self.slowly(|v| paths::locate(&p, v))) };
                    let dir = self.folder(&f);
                    self.tell(id, News::Located(f, q, dir, n)) }
                Job::To(p, n) => { let f = paths::Found::Here(p); let dir = self.folder(&f); self.tell(id, News::Go(f, false, dir, n)) }
                Job::Glance(p) => {
                    let i = Item::at(p.clone());
                    let key = |i: &Item| (i.dir, i.size, i.time);
                    let news = { let mut m = self.glances.hold(); let g = m.entry(p).or_default(); let same = g.item.as_ref().is_some_and(|o| o.as_ref().map(key) == i.as_ref().map(key)); g.item = Some(i); !same };
                    if news { self.all(|| News::Glance); }
                }
                Job::Weigh(p) => { let (b, n, all) = weigh(&p, || self.desks.hold().contains_key(&id)); self.tell(id, News::Weight(p, b, n, all)) }
                Job::Fresh(v) => {
                    let f = self.slowly(|vols| {
                        let mut p = projects::find(vols);
                        p.retain(|p| v.contains(&p.path));
                        let f = projects::newest(vols, &p, 5, now());
                        p.into_iter().map(|p| p.path).zip(f).collect()
                    });
                    self.tell(id, News::Fresh(f))
                }
                Job::Reach(t, n) => {
                    let (t, point) = match t.strip_prefix("select:") { Some(t) => (t.to_string(), true), None => (t, false) };
                    let p = PathBuf::from(&t);
                    let f = if self.away(&p) { paths::Found::Here(p) } else if p.is_absolute() && p.exists() { spelled(paths::Found::Here(p)) } else { match paths::read(&t) { Some(p) if self.away(&p) => paths::Found::Here(p), Some(p) => spelled(self.slowly(|v| paths::locate(&p, v))), None => paths::Found::Gone } };
                    let dir = self.folder(&f);
                    self.tell(id, News::Go(f, point, dir, n))
                }
                Job::Op(_) | Job::Open(_) => {}
            }
        }
    }
    fn searcher(self: Arc<Self>) {
        unsafe { let _ = windows::Win32::System::Ole::OleInitialize(None); }
        loop {
            let ((id, q), on) = { let mut a = wait(&self.ask_bell, self.ask.hold(), |a| a.is_empty()); let Some(q) = a.pop_front() else { continue }; (q, Under::way(&self)) };
            let whole = Ask { group: q.group, skip: self.wants.look().skip.clone(), ..Ask::parse(&q.q, midnight(), now()) };
            // What has to be looked for in the files themselves gets a thread of its own, or the next letter would wait for it.
            if whole.inside.is_some() {
                let stop = Arc::new(AtomicBool::new(false));
                self.hunts.hold().insert(q.no, (id, stop.clone()));
                let w = self.clone();
                let no = q.no;
                named("hunt", move || { let _on = on; w.clone().hunt(id, q, whole, &stop); w.hunts.hold().remove(&no); });
                continue;
            }
            let t = Instant::now();
            // A question nobody foresaw must not end all searching.
            let Ok(h) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.found(&q, &whole, None))) else { continue };
            self.tell(id, News::Hits(Hits { ms: t.elapsed().as_secs_f32() * 1000.0, ..h }));
        }
    }
    /// The answer to a question that the lists of names, tags and words can give.
    pub fn found(&self, q: &Quest, whole: &Ask, most: Option<usize>) -> Hits {
        let sorted = q.sort.is_some();
        let most = most.unwrap_or(if sorted || !whole.marks.is_empty() { MOST } else { 200 });
        let marked: Option<std::collections::HashSet<String>> = (!whole.marks.is_empty()).then(|| {
            let ok = |m: &marks::Mark| whole.marks.iter().all(|w| match w { Mark::Star => m.star, Mark::Tag(t) => m.has(t) });
            self.marks.hold().with(ok).into_iter().map(|p| p.to_string_lossy().to_lowercase()).collect()
        });
        let bare = whole.words.is_empty() && whole.like.is_empty() && whole.kind.is_none() && whole.since == 0 && whole.min == 0 && whole.max == u64::MAX && whole.group == Group::All;
        let (mut items, mut close) = (vec![], false);
        if let (Some(m), true) = (&marked, bare) {
            items = m.iter().filter_map(|p| Item::at(shell::spelled(Path::new(p)))).filter(|i| q.within.is_empty() || q.within.iter().any(|w| dir::inside(&i.path, w))).map(whereabouts).collect();
            if !sorted { dir::sort(&mut items, dir::Sort::Newest); }
        } else {
            self.vols(|v| {
                let asks: Vec<Ask> = if q.within.is_empty() { vec![whole.clone()] } else { q.within.iter().map(|w| Ask { within: Some(w.clone()), ..whole.clone() }).collect() };
                let h = index::find(v, &asks, most, now());
                close = !h.is_empty() && h.iter().all(|m| m.guess);
                items = h.into_iter().filter(|m| marked.as_ref().is_none_or(|s| s.contains(&v[m.vol].path(m.id).to_string_lossy().to_lowercase()))).map(|m| { let mut i = known(v[m.vol], m.id); if m.guess && !close { i.note = format!("close to what you typed, {}", i.note); } i }).collect();
            });
            if marked.is_none() && !whole.words.is_empty() {
                // Tags a person wrote are as good as names.
                let low: Vec<String> = whole.words.iter().map(|w| w.to_lowercase()).collect();
                let noted: Vec<(PathBuf, String)> = { let m = self.marks.hold(); m.with(|m| { let t = m.tags.join(" ").to_lowercase(); low.iter().all(|w| t.contains(w)) }).into_iter().map(|p| { let n = m.get(&p).map(|m| m.tags.join(", ")).unwrap_or_default(); (p, n) }).collect() };
                let noted: Vec<Item> = noted.into_iter().filter_map(|(p, n)| Item::at(p).map(|mut i| { i.note = format!("\u{201c}{n}\u{201d}"); i })).filter(|i| whole.group == Group::All || whole.group.has(i.kind)).collect();
                let said = if self.reads.load(Relaxed) && matches!(whole.group, Group::All | Group::Pictures) { self.words.find(&whole.words) } else { vec![] };
                // They sit right after the best names, or they would never be seen.
                let at = if close { 0 } else { items.len().min(12) };
                let low = |i: &Item| i.path.to_string_lossy().to_lowercase();
                let mut have: std::collections::HashSet<String> = items.iter().take(at).map(low).collect();
                let more: Vec<Item> = noted.into_iter().chain(said).filter(|i| (q.within.is_empty() || q.within.iter().any(|w| dir::inside(&i.path, w))) && have.insert(low(i))).collect();
                if close && !more.is_empty() { close = false; }
                items.retain({ let have: std::collections::HashSet<String> = more.iter().map(low).collect(); move |i| !have.contains(&low(i)) });
                items.splice(at.min(items.len())..at.min(items.len()), more);
            }
        }
        if let Some(s) = q.sort { dir::arrange(&mut items, s, false); items.truncate(2000); } else if most == 200 { items.truncate(200); }
        Hits { no: q.no, q: q.q.clone(), items, ms: 0.0, more: false, said: heard(&whole), close }
    }
    /// The slow part: words inside files. What is found is shown at once.
    fn hunt(self: Arc<Self>, id: isize, q: Quest, whole: Ask, stop: &AtomicBool) {
        unsafe { use windows::Win32::System::Threading::*; let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
        // While somebody still writes the word there is nothing to look for yet.
        for _ in 0..35 { std::thread::sleep(Duration::from_millis(10)); if stop.load(SeqCst) { return; } }
        let t = Instant::now();
        let mut first = self.found(&Quest { q: q.q.clone(), within: q.within.clone(), sort: None, ..q }, &whole, Some(MOST));
        if first.items.len() >= MOST { first.said = [first.said, tr("the newest 20,000 files").into_owned()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "); }
        let mut got: Vec<Item> = vec![];
        let mut told = Instant::now();
        let tell = |got: &[Item], more: bool| if !stop.load(SeqCst) { let mut v = got.to_vec(); if let Some(s) = q.sort { dir::arrange(&mut v, s, false); } self.tell(id, News::Hits(Hits { no: q.no, q: q.q.clone(), items: v, ms: t.elapsed().as_secs_f32() * 1000.0, more, said: first.said.clone(), close: first.close })); };
        tell(&[], true);
        if let Some(words) = whole.inside.as_ref().filter(|w| !w.trim_matches(['"', ' ']).is_empty()) {
            let by: HashMap<PathBuf, &Item> = first.items.iter().filter(|i| !i.dir).map(|i| (i.path.clone(), i)).collect();
            let files = first.items.iter().filter(|i| !i.dir && !dir::leads_out(&i.path) && !dir::online(&i.path)).map(|i| i.path.clone());
            tide_core::grep::grep(files, words, stop, &mut |h| {
                let Some(i) = by.get(&h.path) else { return };
                if got.len() >= 2000 { stop.store(true, SeqCst); return; }
                let more = if h.count > 1 { format!(", {} times", h.count) } else { String::new() };
                got.push(Item { note: format!("line {}{more}: {}", h.line, h.text.trim()), ..(*i).clone() });
                if told.elapsed().as_millis() > 150 { told = Instant::now(); tell(&got, true); }
            });
        }
        if got.len() >= 2000 { stop.store(false, SeqCst); }
        tell(&got, false);
    }
    /// How much folders hold with all that lies below them.
    pub fn fill(&self, v: &[PathBuf]) -> Vec<(PathBuf, Option<index::Total>)> {
        v.iter().map(|p| {
            let sum = self.drives().iter().find_map(|s| { let g = s.vol.look(); let v = g.as_ref()?; let at = v.folder(p)?; Some(v.totals().of(at)) });
            (p.clone(), sum)
        }).collect()
    }
    /// What agents wrote down about files of today. Only asked when that is allowed.
    fn made(&self) -> Vec<Item> {
        if !self.wants.look().makers { return vec![]; }
        if let Some((t, v)) = &*self.made.hold() { if t.elapsed().as_secs() < 60 { return v.iter().filter(|i| dir::here(&i.path)).cloned().collect(); } }
        let mid = midnight();
        let (files, homes) = self.slowly(|v| {
            let mut f: Vec<Item> = vec![];
            for v in v { for i in 0..v.len() as u32 { let fl = v.flags[i as usize]; if v.landed[i as usize] >= mid && fl & (index::DIR | index::HIDDEN | index::QUIET | index::DEAD) == 0 && f.len() < 60_000 && v.alive(i) { let k = known(v, i); if !matches!(k.kind, Kind::Log) { f.push(k) } } } }
            let homes: Vec<(String, String)> = projects::find(v).into_iter().flat_map(|p| std::iter::once(p.path.clone()).chain(p.copies).map(move |c| (c.to_string_lossy().to_lowercase() + "\\", p.name.clone())).collect::<Vec<_>>()).collect();
            (f, homes)
        });
        let by: HashMap<String, usize> = files.iter().enumerate().map(|(n, i)| (i.path.to_string_lossy().to_lowercase(), n)).collect();
        let who = crate::words::today(&by, mid, &|| self.stop.load(Relaxed));
        let mut v: Vec<Item> = who.into_iter().map(|(n, who)| {
            let i = files[n].clone();
            let low = i.path.to_string_lossy().to_lowercase();
            let home = homes.iter().filter(|h| low.starts_with(&h.0)).max_by_key(|h| h.0.len()).map(|h| h.1.clone()).or_else(|| i.path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
            Item { note: format!("{who} in {home}"), ..i }
        }).collect();
        v.order_by(&mut |i| std::cmp::Reverse(i.landed));
        *self.made.hold() = Some((Instant::now(), v.clone()));
        v
    }
    /// A drive is not there any more, so nothing on it is found. What is known of it is kept for when it comes back.
    pub fn part(&self, root: &str) {
        let Some(s) = self.drives().into_iter().find(|s| s.root == root) else { return };
        s.save();
        self.slots.change().retain(|x| !Arc::ptr_eq(x, &s));
        s.gone.store(true, SeqCst);
        // Wakes those who wait for something to do there.
        s.due.hold().insert(String::new(), 0);
        s.heard.notify_all();
        s.lose();
        self.all(|| News::Parted(root.into()));
        self.refresh_home();
    }
    /// Now and then: marks follow files that moved behind our back.
    fn keeper(self: Arc<Self>) {
        unsafe { use windows::Win32::System::Threading::*; let _ = windows::Win32::System::Ole::OleInitialize(None); let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
        let mut away: Vec<String> = vec![];
        for n in 0u64.. {
            std::thread::sleep(Duration::from_secs(10));
            if self.stop.load(Relaxed) { return; }
            self.write_marks();
            tide_core::store::again();
            if crate::app::UNREAD.load(Relaxed) { self.all(|| News::Stash); }
            // Twice in a row: some drives are away for a moment when the PC wakes up.
            let gone = walk::gone(&self.drives().iter().map(|s| s.root.clone()).collect::<Vec<_>>());
            for r in gone.iter().filter(|r| away.contains(r)) { self.part(r); }
            away = gone;
            // Plugged in or unlocked since: asking for the letters wakes no disk.
            for d in walk::others(&self.drives().iter().map(|s| s.root.clone()).collect::<Vec<_>>()) {
                let (s, w) = (Arc::new(Slot::new(d.root, d.spins)), self.clone());
                self.slots.change().push(s.clone());
                named("drive", move || w.keep(s, true));
            }
            if n % 180 == 1 && !self.marks.hold().is_empty() { let v = marks::heal(&self.marks, now(), &self.stop); self.write_marks(); if !v.is_empty() { self.all(|| News::Marks); } }
        }
    }
    /// Owns the index of one drive for as long as the program runs.
    fn keep(self: Arc<Self>, s: Arc<Slot>, live: bool) {
        // Read before anybody has to wait for it.
        let v = Volume::load(&s.file(), &s.root);
        *s.vol.change() = v;
        self.all(|| News::Index);
        if !live { return; }
        let (me, s2) = (self.clone(), s.clone());
        named("hears", move || walk::watch(Path::new(&s2.root), |c| {
            // Too much at once to follow comes as nothing. What is open is read again, and soon the whole drive.
            if let Some(c) = c {
                let root = s2.root.to_lowercase();
                let mut desks = me.desks.hold();
                if desks.values().any(|d| !d.open.is_empty()) {
                    let ups: std::collections::HashSet<String> = c.iter().map(|(p, _)| { let p = p.to_lowercase(); p.rfind('\\').map_or(String::new(), |i| p[..i].to_string()) }).collect();
                    for d in desks.values_mut() { d.touched |= d.open.iter().any(|w| w.strip_prefix(&root).is_some_and(|r| ups.contains(r.trim_end_matches('\\')))); }
                }
                drop(desks);
                let mut due = s2.due.hold();
                for (p, how) in c { if worth(&p) { *due.entry(p).or_default() |= how; } }
                if !due.is_empty() { s2.heard.notify_one(); }
            } else {
                s2.lose();
                for d in me.desks.hold().values_mut() { d.touched |= !d.open.is_empty() || !d.deep.is_empty(); }
            }
            me.desk_bell.notify_one();
            !me.stop.load(Relaxed) && !s2.gone.load(Relaxed)
        }));
        let (me, s2) = (self.clone(), s.clone());
        // Builds and agents write thousands of files a minute: take the changes in rounds.
        named("follows", move || {
            let s = &*s2;
            let mut told = Instant::now();
            while !me.stop.load(Relaxed) && !s.gone.load(Relaxed) {
                drop(wait(&s.heard, s.due.hold(), |d| d.is_empty()));
                std::thread::sleep(Duration::from_millis(800));
                let c = std::mem::take(&mut *s.due.hold());
                if s.scanning.load(SeqCst) { for (p, how) in &c { *s.missed.hold().entry(p.clone()).or_default() |= how; } }
                let low: Vec<String> = if me.desks.hold().values().any(|d| !d.deep.is_empty()) { c.keys().map(|p| p.to_lowercase()).collect() } else { vec![] };
                s.learn(walk::quietly(|| index::ask(&s.root, c)), false, None, &me.stop);
                me.stirs.fetch_add(1, Relaxed);
                // What is shown with all its depth comes from here, so it is told only now.
                if !low.is_empty() { let root = s.root.to_lowercase(); for d in me.desks.hold().values_mut() { d.touched |= d.deep.iter().filter_map(|w| w.strip_prefix(&root)).any(|w| { let w = w.trim_end_matches('\\'); low.iter().any(|p| w.is_empty() || p.strip_prefix(w).is_some_and(|r| r.starts_with('\\'))) }); } me.desk_bell.notify_one(); }
                if told.elapsed().as_secs() > 5 { told = Instant::now(); me.all(|| News::Index); }
            }
        });
        // When the drive was read last or tried to be, and when the list was stored.
        let (mut read, mut saved) = (Instant::now(), Instant::now());
        loop {
            s.scanning.store(true, SeqCst);
            let lost = std::mem::take(&mut *s.lost.hold());
            let round = Instant::now();
            // Windows is asked what changed since the last time, also in the places that are not followed. Only when it can't
            // say, everything is read again: at once when nobody listened, or else twice a day.
            let mut new = false;
            let n = match index::missed(&s.vol, &s.root, &self.stop) {
                Some((seen, mark)) => s.learn(seen, false, Some(mark), &self.stop),
                None if lost || s.vol.look().is_none() || read.elapsed().as_secs() > 43_200 => {
                    read = round;
                    let threads = match (s.spins, s.vol.look().is_some()) { (true, false) => 4, (_, false) => 12, (true, _) => 2, _ => 3 };
                    if let Some(v) = walk::scan(&s.root, threads, &self.seen, &self.stop) { let _pen = s.pen.hold(); *s.vol.change() = Some(v); s.dirty.store(true, Relaxed); new = true; }
                    new as usize
                }
                None => 0,
            };
            s.scanning.store(false, SeqCst);
            // Whatever changed while the drive was read.
            let late = std::mem::take(&mut *s.missed.hold());
            let n = n + s.learn(index::ask(&s.root, late), false, None, &self.stop);
            if n > 0 { self.stirs.fetch_add(1, Relaxed); self.all(|| News::Index); }
            // What is not stored costs a little more asking next time, and nothing else.
            if new || saved.elapsed().as_secs() > 21_600 { saved = Instant::now(); s.save(); }
            let half = Duration::from_secs(1800);
            let g = s.bell.wait_timeout_while(s.lost.hold(), half, |l| !*l).unwrap_or_else(PoisonError::into_inner).0;
            let flood = *g;
            drop(g);
            // Much at once goes on for a while.
            if s.gone.load(Relaxed) { return; }
            if flood { std::thread::sleep(Duration::from_secs(180).saturating_sub(round.elapsed())); }
            if self.stop.load(Relaxed) || s.gone.load(Relaxed) { return; }
        }
    }
    fn list(&self, p: &Place) -> Result<Vec<Item>, String> {
        match p {
            Place::Home => Ok(vec![]),
            Place::Dir(d) => dir::list(d).map_err(|e| shell::words(&e)),
            Place::Coll(id) => self.coll(id).map(|c| self.gather(&c)).ok_or_else(|| "This collection is not there any more".into()),
            Place::Clear(n) => {
                let mut v = self.tidy(*n);
                v.retain(|i| dir::here(&i.path));
                if *n < 4 { self.clear.hold()[*n as usize] = v.clone(); }
                Ok(v)
            }
            Place::Bin => Ok(crate::bin::list(&self.stop).into_iter().map(|b| Item { kind: if b.dir { Kind::Folder } else { tide_core::kind::of(&b.name) }, note: b.from.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(), name: b.name, path: b.id, dir: b.dir, hidden: false, size: b.size, time: b.gone, landed: b.gone }).collect()),
            Place::Starred => Ok(self.with_mark(|m| m.star)),
            Place::Tag(t) => Ok(self.with_mark(|m| m.has(t))),
            Place::Agents => Ok(self.made()),
            Place::Landed => Ok(self.slowly(|v| landed::find(v, 30, 400, now()))),
            Place::Projects => Ok(self.projects(500)),
            Place::Copies(p) => Ok(self.slowly(projects::find).into_iter().find(|x| &x.path == p).map(|x| std::iter::once(x.path).chain(x.copies).filter_map(Item::at).map(|mut i| { i.note = i.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(); i }).collect()).unwrap_or_default()),
        }
    }
    fn with_mark(&self, f: impl Fn(&marks::Mark) -> bool) -> Vec<Item> { let v = self.marks.hold().with(f); v.into_iter().filter_map(Item::at).map(whereabouts).collect() }
    pub fn coll(&self, id: &str) -> Option<Coll> { self.colls.look().iter().find(|c| c.id == id).cloned() }
    fn downloads(&self) -> Vec<PathBuf> { colls::downloads(&self.colls.look()).map(|c| c.paths()).unwrap_or_default() }
    /// Everything in a collection. A folder that is away for now, on a stick for instance, is just empty.
    fn gather(&self, c: &Coll) -> Vec<Item> {
        if !c.ask.is_empty() { let whole = Ask { group: c.only, skip: self.wants.look().skip.clone(), ..Ask::parse(&c.ask, midnight(), now()) }; return self.found(&Quest { no: 0, q: c.ask.clone(), within: c.paths(), group: c.only, sort: Some(dir::Sort::Newest) }, &whole, None).items; }
        let mut all = Vec::new();
        let mut had = std::collections::HashSet::new();
        for (n, s) in c.from.iter().enumerate() {
            let tag = if c.from.len() > 1 { c.label(n) } else { String::new() };
            let v = if c.deep {
                let known = self.vols(|v| v.iter().find_map(|v| v.folder(&s.path).map(|at| v.under(at, if c.only == Group::Pictures { Group::All } else { c.only }, usize::MAX).into_iter().filter(|&i| c.takes(tide_core::kind::of(&v.name(i)))).take(MOST).map(|i| { let name = v.name(i); Item { kind: tide_core::kind::of(&name), path: v.path(i), name, dir: false, hidden: false, size: v.size(i), time: v.landed[i as usize], landed: v.landed[i as usize], note: String::new() } }).collect::<Vec<_>>())));
                known.unwrap_or_else(|| { let mut v = vec![]; walk_in(&s.path, 6, MOST, &mut v); v })
            } else { dir::list(&s.path).unwrap_or_default() };
            for mut i in v {
                // One folder may lie inside another one: every file is shown once, as part of the inner one.
                if i.name.eq_ignore_ascii_case("desktop.ini") || !c.takes(i.kind) || c.source(&i.path) != Some(n) || !had.insert(i.path.clone()) { continue; }
                i.note = tag.clone();
                all.push(i);
            }
        }
        if all.len() > MOST { dir::sort(&mut all, dir::Sort::Newest); all.truncate(MOST); }
        all
    }
    fn projects(&self, n: usize) -> Vec<Item> {
        self.slowly(projects::find).into_iter().take(n).map(|p| Item { name: p.name, dir: true, hidden: false, size: 0, time: p.touched, landed: p.touched, kind: Kind::Folder, note: match p.copies.len() { 0 => String::new(), 1 => "1 more copy".into(), n => format!("{n} more copies") }, path: p.path }).collect()
    }
    fn tidy(&self, n: u8) -> Vec<Item> {
        match n {
            0 => clear::installers(&self.downloads(), now()),
            1 => clear::twins(&self.downloads()),
            3 => { let (large, months) = { let w = self.wants.look(); (w.large.max(1 << 20), w.months.max(1)) }; let mut v = self.vols(|v| v.iter().flat_map(|v| v.large_old(large, now().saturating_sub(months * 2_630_000), 300).into_iter().map(|i| known(v, i)).collect::<Vec<_>>()).collect::<Vec<_>>()); dir::sort(&mut v, dir::Sort::Largest); v.truncate(300); v }
            _ => { let mut p = self.downloads(); p.extend(self.drives().iter().map(|s| PathBuf::from(&s.root))); clear::logs(&p, now()) }
        }
    }
    /// Asked for often, done once: requests that arrive meanwhile are answered together.
    pub fn refresh_home(&self) { *self.home_due.hold() = true; self.home_bell.notify_one(); }
    fn homemaker(self: Arc<Self>) {
        unsafe { let _ = windows::Win32::System::Ole::OleInitialize(None); }
        loop {
            { let mut d = self.home_due.hold(); if !*d { d = wait(&self.home_bell, d, |d| !*d); } *d = false; }
            let me = self.clone();
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| me.home()));
            std::thread::sleep(Duration::from_millis(400));
        }
    }
    /// Reads the text in screenshots, newest first, when nothing else wants the PC.
    fn reader(self: Arc<Self>) {
        unsafe {
            use windows::Win32::System::Threading::*;
            let _ = windows::Win32::System::Ole::OleInitialize(None);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
        }
        std::thread::sleep(Duration::from_secs(20));
        let Some(e) = crate::words::engine() else { return };
        let mut rounds = 0u32;
        let mut last = None;
        loop {
            // Nothing new without a change, but not every drive tells of its changes.
            let at = (self.stirs.load(Relaxed), self.reads.load(Relaxed));
            if rounds % 20 != 0 && last == Some(at) { rounds += 1; std::thread::sleep(Duration::from_secs(30)); continue; }
            last = Some(at);
            let c = if self.reads.load(Relaxed) { colls::shots(&self.colls.look()).cloned() } else { None };
            let mut v = c.map(|c| self.gather(&c)).unwrap_or_default();
            v.retain(|i| i.kind == Kind::Picture && !self.words.known(i));
            dir::sort(&mut v, dir::Sort::Newest);
            v.retain(|i| !dir::online(&i.path));
            if rounds % 20 == 0 && at.1 { self.words.tidy(); }
            rounds += 1;
            for i in v { if self.stop.load(Relaxed) { return; } if !self.reads.load(Relaxed) { break; } self.words.read(&e, &i, &self.reads); std::thread::sleep(Duration::from_millis(120)); }
            std::thread::sleep(Duration::from_secs(30));
        }
    }
    fn home(self: Arc<Self>) {
        let top = |mut v: Vec<Item>, n| { dir::sort(&mut v, dir::Sort::Newest); v.truncate(n); v };
        let (dl, shots) = { let c = self.colls.look(); (colls::downloads(&c).cloned(), colls::shots(&c).cloned()) };
        let tile = |n, v: Vec<Item>| self.all(|| News::Tile(n, v.clone()));
        let show = |c: &Coll, n: usize| { let mut v = self.gather(c); if n == 2 { v.retain(|i| !i.hidden && i.kind != Kind::Log); } tile(n, top(v, 12)); };
        let mut far = vec![];
        for (n, c) in [(2, dl), (3, shots)] {
            let Some(c) = c else { tile(n, vec![]); continue };
            // A place on the network may keep one waiting, so what lies on this PC is shown first.
            let near = Coll { from: c.from.iter().filter(|s| self.knows(&s.path)).cloned().collect(), ..c.clone() };
            if near.from.len() == c.from.len() { show(&c, n) } else { if !near.from.is_empty() { show(&near, n) } far.push((c, n)); }
        }
        tile(0, self.slowly(|v| landed::find(v, 14, 12, now())));
        let b = self.wants.look().blocks.clone();
        let stars = crate::prefs::has(&b, "starred").then(|| self.marks.hold().with(|m| m.star));
        let starred = |far: bool| if let Some(v) = &stars { tile(5, top(v.iter().filter(|p| far || self.knows(p)).filter_map(|p| Item::at(p.clone())).map(whereabouts).collect(), 12)); };
        starred(false);
        for (c, n) in far { show(&c, n); }
        if stars.as_ref().is_some_and(|v| v.iter().any(|p| !self.knows(p))) { starred(true); }
        if crate::prefs::has(&b, "agents") { tile(4, top(self.made(), 12)); }
        let make = { let mut t = self.tidied.hold(); let due = !t.1 && t.0.is_none_or(|t| t.elapsed().as_secs() > 900); t.1 |= due; due };
        if !make { self.tell_tidy(); return; }
        // Comparing copies reads them whole, so it gets its own time and is not done over again each visit.
        named("tidy", move || {
            for n in [0u8, 2, 3, 1] {
                let v = self.tidy(n);
                self.clear.hold()[n as usize] = v;
                if n != 0 { self.tiles(); }
            }
            *self.tidied.hold() = (Some(Instant::now()), false);
        });
    }
    /// Again, when it is known already: in the language of now, and without what is gone.
    pub fn tell_tidy(&self) { let known = self.tidied.hold().0.is_some(); if known { self.tiles(); } }
    fn tiles(&self) {
        let mut c = self.clear.hold().clone();
        for v in &mut c { v.retain(|i| dir::here(&i.path)) }
        let names = [("old installer", "old installers"), ("exact copy", "exact copies"), ("leftover log or half download", "leftover logs and half downloads"), ("large old file", "large old files")];
        let v: Vec<Item> = c.iter().enumerate().filter(|(_, v)| !v.is_empty()).map(|(n, v)| Item { name: format!("{} {}", v.len(), tr(if v.len() == 1 { names[n].0 } else { names[n].1 })), path: format!("tide:clear/{n}").into(), dir: true, hidden: false, size: 0, time: 0, landed: 0, kind: Kind::Folder, note: dir::size_words(v.iter().map(|i| i.size).sum()) }).collect();
        self.all(|| News::Tile(1, v.clone()));
    }
    /// The drives are listened to as a whole already; listening to the folder itself would hold it,
    /// and nobody could rename or remove it.
    fn follow(self: &Arc<Self>, id: isize, places: &[&Place]) {
        let all: Vec<(PathBuf, bool)> = places.iter().flat_map(|p| match p { Place::Dir(d) => vec![(d.clone(), false)], Place::Coll(id) => self.coll(id).map(|c| c.paths().into_iter().map(|p| (p, c.deep)).collect()).unwrap_or_default(), _ => vec![] }).collect();
        let low = |deep: bool| -> Vec<String> { all.iter().filter(|d| d.1 == deep).map(|d| d.0.to_string_lossy().to_lowercase()).collect() };
        let (low, deep) = (low(false), low(true));
        let want: Vec<PathBuf> = all.into_iter().map(|d| d.0).collect();
        let no = self.watch_no.fetch_add(1, Relaxed) + 1;
        match self.desks.hold().get_mut(&id) { Some(d) if d.open != low || d.deep != deep => { d.open = low; d.deep = deep; d.no = no } _ => return }
        // A stick or a network place is asked now and then instead.
        for d in want.into_iter().filter(|d| !self.drives().iter().any(|s| d.to_string_lossy().to_lowercase().starts_with(&s.root.to_lowercase()))) {
            let w = self.clone();
            std::thread::spawn(move || {
                let when = || if w.away(&d) { None } else { std::fs::metadata(dir::exact(&d)).and_then(|m| m.modified()).ok() };
                let mut last = when();
                while !w.stop.load(Relaxed) && w.desks.hold().get(&id).is_some_and(|d| d.no == no) {
                    std::thread::sleep(Duration::from_secs(2));
                    let t = when();
                    if t != last { last = t; w.tell(id, News::Changed); }
                }
            });
        }
    }
}
/// A name from the list as an item, with where it lies as its note.
fn known(v: &Volume, i: u32) -> Item {
    let (path, name) = (v.path(i), v.name(i));
    let d = v.flags[i as usize] & index::DIR != 0;
    let note = path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    Item { kind: if d { Kind::Folder } else { tide_core::kind::of(&name) }, name, path, dir: d, hidden: false, size: v.size(i), time: v.landed[i as usize], landed: v.landed[i as usize], note }
}
fn whereabouts(mut i: Item) -> Item { i.note = i.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(); i }
/// Browsers and Windows write all day long in places nobody looks.
fn worth(p: &str) -> bool {
    let l = p.to_lowercase();
    let first = l.split('\\').next().unwrap_or("");
    !matches!(first, "windows" | "programdata" | "$recycle.bin" | "program files" | "program files (x86)") && !l.split('\\').any(|c| c == "appdata" || c == ".git" || tide_core::kind::pruned(c))
}
fn walk_in(d: &Path, depth: u32, most: usize, out: &mut Vec<Item>) {
    let mut subs = vec![];
    for i in dir::list(d).unwrap_or_default() { if out.len() >= most { return; } if i.hidden { continue; } if i.dir { subs.push(i.path) } else { out.push(i) } }
    if depth > 0 { for s in subs { if !dir::is_link(&s) { walk_in(&s, depth - 1, most, out); } } }
}
/// Adds up what a folder holds, for a few seconds at most. Links are not followed.
fn weigh(p: &Path, wanted: impl Fn() -> bool) -> (u64, u64, bool) {
    if dir::leads_out(p) { return (0, 0, false); }
    let t = Instant::now();
    let (mut bytes, mut files, mut all) = (0, 0, true);
    let mut todo = vec![p.to_path_buf()];
    while let Some(d) = todo.pop() {
        if t.elapsed().as_secs() >= 6 || !wanted() { return (bytes, files, false); }
        let mut next = vec![];
        let r = dir::each(&d, |r| if r.is_dir() { let p = d.join(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(r.name)); if walk::enters(r.attrs, || dir::is_link(&p)) { next.push(p) } else if r.attrs & 0x0044_1000 != 0 { all = false } } else { bytes += r.size; files += 1 });
        all &= r.is_ok();
        todo.append(&mut next);
    }
    (bytes, files, all)
}
/// When today began on this PC's clock.
pub fn midnight() -> u32 {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let t = unsafe { GetLocalTime() };
    now().saturating_sub(t.wHour as u32 * 3600 + t.wMinute as u32 * 60 + t.wSecond as u32)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn slot() -> Slot { let s = Slot::new("Z:\\".into(), false); *s.vol.change() = Some(Volume::new("Z:\\")); s }
    #[test]
    fn a_search_never_waits_behind_somebody_slow() {
        let s = slot();
        let (tx, rx) = mpsc::channel();
        std::thread::scope(|t| {
            t.spawn(|| { let _pen = s.pen.hold(); let _g = s.vol.look(); tx.send(()).unwrap(); std::thread::sleep(Duration::from_millis(600)); });
            rx.recv().unwrap();
            t.spawn(|| s.learn(vec![], false, None, &AtomicBool::new(false)));
            std::thread::sleep(Duration::from_millis(100));
            let at = Instant::now();
            drop(s.vol.look());
            assert!(at.elapsed().as_millis() < 200, "{:?}", at.elapsed());
        });
    }
    #[test]
    fn a_thread_that_fell_over_leaves_everything_usable() {
        let s = slot();
        std::thread::scope(|t| { let _ = t.spawn(|| { let _a = s.pen.hold(); let _b = s.vol.change(); let _c = s.due.hold(); let _d = s.lost.hold(); panic!("on purpose") }).join(); });
        assert!(s.vol.is_poisoned() && s.pen.is_poisoned());
        s.learn(vec![], false, None, &AtomicBool::new(false));
        s.lose();
        assert!(s.vol.look().is_some() && s.due.hold().is_empty() && *s.lost.hold());
    }
}
