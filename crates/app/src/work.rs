//! Everything slow happens here, never on the thread that draws.
use crate::colls::{self, Coll};
use crate::gfx::Pixels;
use crate::lang::tr;
use crate::shell;
use tide_core::{ask::{Ask, Mark}, clear, dir, dir::Item, index::{self, Volume}, kind::{Group, Kind}, landed, marks::{self, Marks}, now, paths, pics, projects, rules, walk};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{mpsc, Arc, Condvar, Mutex, RwLock};

#[derive(Clone, PartialEq, Eq, Debug, Hash, Default)]
pub enum Place { #[default] Home, Dir(PathBuf), Coll(String), Projects, Landed, Copies(PathBuf), /// Old installers, exact copies, leftover logs, large old files, empty folders, pictures that look alike.
    Clear(u8), Bin, Starred, Tag(String), Agents }
impl Place {
    /// As it is written down, for the windows that open again after a restart.
    pub fn word(&self) -> String {
        match self { Place::Home => "home".into(), Place::Dir(d) => d.to_string_lossy().into_owned(), Place::Coll(c) => format!("coll:{c}"), Place::Projects => "projects".into(), Place::Landed => "landed".into(), Place::Copies(d) => format!("copies:{}", d.to_string_lossy()), Place::Clear(n) => format!("clear:{n}"), Place::Bin => "bin".into(), Place::Starred => "starred".into(), Place::Tag(t) => format!("tag:{t}"), Place::Agents => "agents".into() }
    }
    pub fn read(s: &str) -> Option<Place> {
        Some(match s { "home" => Place::Home, "projects" => Place::Projects, "landed" => Place::Landed, "bin" => Place::Bin, "starred" => Place::Starred, "agents" => Place::Agents, _ => match s.split_once(':')? { ("coll", c) => Place::Coll(c.into()), ("copies", d) => Place::Copies(d.into()), ("clear", n) => Place::Clear(n.parse().ok().filter(|n| *n < 6)?), ("tag", t) => Place::Tag(t.into()), _ => Place::Dir(Some(s.into()).filter(|p: &PathBuf| p.is_absolute())?) } })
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
    /// The newest files of each of these projects.
    Fresh(Vec<PathBuf>),
    Open(PathBuf),
}
pub use crate::look::Look;
/// What was found for one question.
pub struct Hits { pub q: String, pub items: Vec<Item>, pub ms: f32, /// More is still being looked for.
    pub more: bool, /// What was understood besides plain words.
    pub said: String, /// Nothing is called that; these are close.
    pub close: bool }
/// A search: the words, the folders it is about, the kind of thing, and in which order.
pub struct Quest { pub q: String, pub within: Vec<PathBuf>, pub group: Group, pub sort: Option<dir::Sort> }
/// What the settings say about work out of sight.
#[derive(Clone, Default, PartialEq)]
pub struct Wants { pub skip: Vec<PathBuf>, pub blocks: String, pub makers: bool, pub large: u64, pub months: u32, pub rules: Vec<rules::Rule>, /// GB.
    pub full: f32 }
pub enum News {
    List(Place, u64, Result<Vec<Item>, String>),
    Tile(usize, Vec<Item>),
    Icon(String, Option<Pixels>),
    /// Scrolled past before its turn came; ask again when it is back on screen.
    Skipped(String),
    Look(PathBuf, Look),
    Hits(Hits),
    Located(paths::Found, String, u64),
    Trail(PathBuf, Vec<Item>),
    Who(PathBuf, String),
    /// Bytes, files, and whether that is all of it.
    Weight(PathBuf, u64, u64, bool),
    Did(Result<(Option<shell::Done>, String), String>),
    Changed,
    /// Files that have another name or place now, or none.
    Moved(Vec<(PathBuf, Option<PathBuf>)>),
    Say(String),
    /// An undo that could not be done yet and may be tried again.
    Kept(shell::Done),
    /// Found, and whether to show it in its folder even when it is a folder itself.
    Go(paths::Found, bool, u64),
    /// The collections, or what is in them, changed.
    Colls,
    Fresh(Vec<(PathBuf, Vec<Item>)>),
    Index,
    /// Something a window wanted done with an answer, once there is one.
    Then(Box<dyn FnOnce(&mut crate::app::App) + Send>),
    /// Tags, stars, notes or colours changed.
    Marks,
    /// A drive with little left, and one that has room again.
    Full(String, Option<u64>),
}
/// One window: where its answers go, and which folders it shows.
struct Desk { out: mpsc::Sender<News>, wake: Box<dyn Fn() + Send + Sync>, open: Vec<String>, /// The same for folders that are shown with all that lies deeper in them.
    deep: Vec<String>, touched: bool, no: u64, busy: usize }
/// A window's own line to the work that all windows share.
pub struct Line { work: Arc<Work>, id: isize }
impl std::ops::Deref for Line { type Target = Work; fn deref(&self) -> &Work { &self.work } }
impl Line {
    pub fn push(&self, j: Job) { self.work.push(self.id, j) }
    pub fn mark(&self, f: impl FnOnce(&mut Marks)) { self.work.mark(f) }
    pub fn search(&self, q: Quest) { self.quiet(); let mut a = self.work.ask.lock().unwrap(); a.push_back((self.id, q)); self.work.ask_bell.notify_one(); }
    /// Nobody waits for the last search any more.
    pub fn quiet(&self) { self.work.ask.lock().unwrap().retain(|x| x.0 != self.id); if let Some(s) = self.work.hunts.lock().unwrap().remove(&self.id) { s.store(true, SeqCst) } }
    /// Works something out on a thread of its own, and hands it to the window that asked.
    pub fn later<R: Send + 'static>(&self, f: impl FnOnce(&Arc<Work>) -> R + Send + 'static, then: impl FnOnce(&mut crate::app::App, R) + Send + 'static) {
        let (w, id) = (self.work.clone(), self.id);
        std::thread::spawn(move || unsafe {
            let _ = windows::Win32::System::Ole::OleInitialize(None);
            let r = f(&w);
            w.tell(id, News::Then(Box::new(move |a| then(a, r))));
            windows::Win32::System::Ole::OleUninitialize()
        });
    }
    /// Keeps what is on screen right when something else changes it.
    pub fn follow(&self, p: &[&Place]) { self.work.follow(self.id, p) }
}
impl Drop for Line { fn drop(&mut self) { self.quiet(); self.work.desks.lock().unwrap().remove(&self.id); } }
struct Slot { root: String, spins: bool, vol: RwLock<Option<Volume>>, scanning: AtomicBool, /// More changed at once than could be followed.
    lost: AtomicBool }
/// The most files a collection shows at once: the newest ones.
pub const MOST: usize = 20_000;
pub struct Work {
    /// Lane 0 answers clicks, lane 1 fetches pictures, so neither waits for the other.
    jobs: [Mutex<VecDeque<(isize, Job)>>; 2],
    bell: [Condvar; 2],
    home_due: Mutex<bool>,
    home_bell: Condvar,
    words: crate::words::Words,
    clear: Mutex<[Vec<Item>; 5]>,
    pub marks: Mutex<Marks>,
    wants: RwLock<Wants>,
    /// The slow part of a search, one for each window, and how to stop it.
    hunts: Mutex<HashMap<isize, Arc<AtomicBool>>>,
    /// What each picture looks like, by its place and time.
    prints: Mutex<HashMap<PathBuf, (u32, pics::Print, u32, u32)>>,
    /// How much every folder of a drive holds, and when that was added up.
    sums: Mutex<HashMap<usize, (std::time::Instant, Arc<index::Totals>)>>,
    made: Mutex<Option<(std::time::Instant, Vec<Item>)>>,
    /// When the clearing-out lists were last made, and whether that is going on now.
    tidied: Mutex<(Option<std::time::Instant>, bool)>,
    pub busy: AtomicUsize,
    ask: Mutex<VecDeque<(isize, Quest)>>,
    ask_bell: Condvar,
    slots: Vec<Slot>,
    pub seen: AtomicUsize,
    colls: RwLock<Vec<Coll>>,
    /// Whether the text in screenshots may be read.
    pub reads: AtomicBool,
    desks: Mutex<HashMap<isize, Desk>>,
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
        let mut slots: Vec<Slot> = drives.into_iter().filter(|d| d.fixed).map(|d| Slot { root: d.root, spins: d.spins, vol: RwLock::new(None), scanning: AtomicBool::new(false), lost: AtomicBool::new(false) }).collect();
        slots.sort_by_key(|s| s.spins);
        let w = Arc::new(Work { jobs: Default::default(), bell: Default::default(), home_due: Mutex::new(false), home_bell: Condvar::new(), words: crate::words::Words::load(), clear: Default::default(), marks: Mutex::new(Marks::load(&store().join("marks.txt"))), wants: Default::default(), hunts: Default::default(), prints: Default::default(), sums: Default::default(), made: Default::default(), tidied: Default::default(), busy: AtomicUsize::new(0), ask: Default::default(), ask_bell: Condvar::new(), slots, seen: AtomicUsize::new(0), colls: Default::default(), reads: AtomicBool::new(false), desks: Default::default(), watch_no: AtomicU64::new(0), stop: AtomicBool::new(false) });
        for lane in [0, 0, 0, 1, 1, 1, 1] { let w = w.clone(); named(if lane == 0 { "lists" } else { "pictures" }, move || w.labour(lane)); }
        { let w = w.clone(); named("home", move || w.homemaker()); }
        if live { let w = w.clone(); named("words", move || w.reader()); }
        if live { let w = w.clone(); named("open folder", move || loop { std::thread::sleep(std::time::Duration::from_millis(150)); for d in w.desks.lock().unwrap().values_mut() { if std::mem::take(&mut d.touched) { let _ = d.out.send(News::Changed); (d.wake)(); } } }); }
        { let w = w.clone(); named("search", move || w.searcher()); }
        if live { let w = w.clone(); named("keeper", move || w.keeper()); }
        for i in 0..w.slots.len() { let w = w.clone(); named("drive", move || w.keep(i, live)); }
        w
    }
    pub fn desk(self: &Arc<Self>, id: isize, wake: impl Fn() + Send + Sync + 'static) -> (Line, mpsc::Receiver<News>) {
        let (out, rx) = mpsc::channel();
        self.desks.lock().unwrap().insert(id, Desk { out, wake: Box::new(wake), open: vec![], deep: vec![], touched: false, no: 0, busy: 0 });
        (Line { work: self.clone(), id }, rx)
    }
    /// What the collections are now. Every window that shows one is told.
    pub fn collect(&self, v: &[Coll]) {
        { let mut c = self.colls.write().unwrap(); if *c == v { return; } *c = v.to_vec(); }
        self.tidied.lock().unwrap().0 = None;
        self.all(|| News::Colls);
        self.refresh_home();
    }
    pub fn want(&self, n: Wants) { { let mut w = self.wants.write().unwrap(); if *w == n { return; } let old = std::mem::replace(&mut *w, n); if (old.large, old.months) != (w.large, w.months) { self.tidied.lock().unwrap().0 = None; } } self.refresh_home(); }
    /// Changes tags, stars, notes or colours. Seen at once in every window, and written down.
    pub fn mark(self: &Arc<Self>, f: impl FnOnce(&mut Marks)) {
        f(&mut self.marks.lock().unwrap());
        self.all(|| News::Marks);
        let w = self.clone();
        std::thread::spawn(move || if let Err(e) = marks::save(&w.marks) { w.all(|| News::Say(format!("The marks could not be saved: {e}"))) });
    }
    pub fn forget_words(&self) { self.words.forget() }
    /// Whether Windows is still doing something this window asked for.
    pub fn working(&self, id: isize) -> bool { self.desks.lock().unwrap().get(&id).is_some_and(|d| d.busy > 0) }
    /// Whether files on this drive are known by name.
    pub fn knows(&self, p: &Path) -> bool { let p = p.to_string_lossy().to_lowercase(); self.slots.iter().any(|s| p.starts_with(&s.root.to_lowercase())) }
    fn tell(&self, id: isize, n: News) { if let Some(d) = self.desks.lock().unwrap().get(&id) { let _ = d.out.send(n); (d.wake)(); } }
    fn all(&self, n: impl Fn() -> News) { for d in self.desks.lock().unwrap().values() { let _ = d.out.send(n()); (d.wake)(); } }
    /// Newest first: what is on screen now matters more than what was scrolled past.
    fn push(self: &Arc<Self>, id: isize, j: Job) {
        // Copying can take an hour and opening can hang, so neither may use up the threads that list folders.
        // A place on the network can keep one waiting for minutes, too.
        let far = |p: &Path| !self.knows(p);
        let slow = match &j { Job::List(Place::Dir(p), _) | Job::Trail(p) | Job::Locate(_, _, p, _) => far(p),
            Job::List(Place::Coll(id), _) => self.coll(id).is_some_and(|c| c.from.iter().any(|s| far(&s.path))),
            // Counting a large folder takes a while, and so does looking at every picture, or into an archive.
            Job::Weigh(_) | Job::List(Place::Bin | Place::Agents | Place::Clear(_), _) => true, Job::Look(p, k, _) => far(p) || matches!(k, Kind::Archive | Kind::Pdf | Kind::Sheet), Job::Reach(t, _) => far(Path::new(t.strip_prefix("select:").unwrap_or(t))), _ => false };
        if slow { let w = self.clone(); std::thread::spawn(move || { unsafe { let _ = windows::Win32::System::Ole::OleInitialize(None); } w.clone().doing(id, j); unsafe { windows::Win32::System::Ole::OleUninitialize() } }); return; }
        if matches!(j, Job::Op(_) | Job::Open(_)) {
            let w = self.clone();
            let op = matches!(j, Job::Op(_)) as usize;
            self.busy.fetch_add(op, SeqCst);
            if let Some(d) = self.desks.lock().unwrap().get_mut(&id) { d.busy += op }
            std::thread::spawn(move || {
                unsafe { let _ = windows::Win32::System::Ole::OleInitialize(None); }
                match j {
                    Job::Op(o) => { let again = match &o { shell::Op::Undo(d) if d.stays() => Some(d.clone()), _ => None };
                        let back = if let shell::Op::Undo(d) = &o { (d.back(), d.paths()) } else { Default::default() };
                        let r = shell::run_op(id, o);
                        // Known by name at once, not a second later: the list is read again right after this.
                        let (moved, paths) = match &r { Ok((Some(d), _)) => (d.went(), d.paths()), Ok((None, _)) => back, Err(_) => Default::default() };
                        w.notice(&paths);
                        if !moved.is_empty() || !paths.is_empty() {
                            { let mut m = w.marks.lock().unwrap(); m.moved(&moved, now()); let there: Vec<PathBuf> = if m.is_empty() { vec![] } else { paths.iter().filter(|p| dir::here(p)).cloned().collect() }; m.came(&there); }
                            let _ = marks::save(&w.marks);
                        }
                        if !moved.is_empty() { w.all(|| News::Moved(moved.clone())); }
                        if let (Err(_), Some(d)) = (&r, again) { w.tell(id, News::Kept(d)) } w.tell(id, News::Did(r));
                        // Only now, or the window that has to hear of it could be taken away first.
                        if let Some(d) = w.desks.lock().unwrap().get_mut(&id) { d.busy -= 1 } w.busy.fetch_sub(1, SeqCst); }
                    Job::Open(p) => if !shell::open(&p) { w.tell(id, News::Say("Nothing on this PC opens that kind of file".into())) },
                    _ => {}
                }
                unsafe { windows::Win32::System::Ole::OleUninitialize() }
            });
            return;
        }
        let lane = matches!(j, Job::Icon(..) | Job::Look(..) | Job::Who(..)) as usize;
        let mut q = self.jobs[lane].lock().unwrap();
        // A file action must never wait behind pictures, and is never dropped.
        q.push_front((id, j));
        if q.len() > 600 { if let Some(i) = q.iter().rposition(|j| matches!(j, (_, Job::Icon(_, _, _, true)))) { if let Some((id, Job::Icon(k, ..))) = q.remove(i) { drop(q); self.tell(id, News::Skipped(k)); self.bell[lane].notify_one(); return; } } }
        drop(q);
        self.bell[lane].notify_one();
    }
    /// Brings what is known by name up to date for these.
    fn notice(&self, v: &[PathBuf]) {
        for s in &self.slots {
            let n = s.root.len();
            let rel: Vec<String> = v.iter().map(|p| p.to_string_lossy()).filter(|p| p.len() > n && p.get(..n).is_some_and(|r| r.eq_ignore_ascii_case(&s.root))).map(|p| p[n..].to_string()).filter(|p| worth(p)).collect();
            if rel.is_empty() { continue; }
            let seen = tide_core::index::seen(&s.root, rel);
            if let Some(v) = s.vol.write().unwrap().as_mut() { v.refresh_all(seen); }
        }
    }
    pub fn close(&self) { self.stop.store(true, Relaxed); }
    /// (names known, still reading)
    pub fn status(&self) -> (usize, bool) {
        let mut n = 0;
        let mut busy = false;
        for s in &self.slots { match s.vol.try_read() { Ok(v) => match &*v { Some(v) => n += v.len(), None => busy = true }, _ => busy = true } }
        (n, busy)
    }
    fn vols<T>(&self, f: impl FnOnce(&[&Volume]) -> T) -> T {
        let g: Vec<_> = self.slots.iter().map(|s| s.vol.read().unwrap()).collect();
        f(&g.iter().filter_map(|g| g.as_ref()).collect::<Vec<_>>())
    }
    fn labour(self: Arc<Self>, lane: usize) {
        unsafe { let _ = windows::Win32::System::Ole::OleInitialize(None); }
        loop {
            let (id, j) = { let mut q = self.jobs[lane].lock().unwrap(); loop { if let Some(j) = q.pop_front() { break j; } q = self.bell[lane].wait(q).unwrap(); } };
            self.clone().doing(id, j);
        }
    }
    fn doing(self: Arc<Self>, id: isize, j: Job) {
        {
            match j {
                Job::List(p, n) => {
                    let r = self.list(&p);
                    self.tell(id, News::List(p, n, r));
                }
                Job::Trail(p) => { let mut v = dir::list(&p).unwrap_or_default(); v.retain(|i| i.dir && !i.hidden); dir::sort(&mut v, dir::Sort::Name); self.tell(id, News::Trail(p, v)) }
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
                    for n in 1..6 { if i.is_some() || thumb || !from.exists() { break; } std::thread::sleep(std::time::Duration::from_millis(60 * n)); i = shell::picture(from, px, thumb); } self.tell(id, News::Icon(k, i)) }
                Job::Look(p, k, px) => { let l = crate::look::fetch(&p, k, px); self.tell(id, News::Look(p, l)) }
                Job::Locate(q, asis, p, n) => {
                    // A folder may really be called "100%TEMP%" or end in a comma: as it was written comes first.
                    let f = if asis.is_absolute() && asis.exists() { spelled(paths::Found::Here(asis)) } else { spelled(self.vols(|v| paths::locate(&p, v))) };
                    self.tell(id, News::Located(f, q, n)) }
                Job::Weigh(p) => { let (b, n, all) = weigh(&p, || self.desks.lock().unwrap().contains_key(&id)); self.tell(id, News::Weight(p, b, n, all)) }
                Job::Fresh(v) => {
                    let f = self.vols(|vols| {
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
                    let f = if p.is_absolute() && p.exists() { paths::Found::Here(p) } else { match paths::read(&t) { Some(p) => self.vols(|v| paths::locate(&p, v)), None => paths::Found::Gone } };
                    self.tell(id, News::Go(spelled(f), point, n))
                }
                Job::Op(_) | Job::Open(_) => {}
            }
        }
    }
    fn searcher(self: Arc<Self>) {
        loop {
            let (id, q) = { let mut a = self.ask.lock().unwrap(); loop { if let Some(q) = a.pop_front() { break q; } a = self.ask_bell.wait(a).unwrap(); } };
            let whole = Ask { group: q.group, skip: self.wants.read().unwrap().skip.clone(), ..Ask::parse(&q.q, midnight(), now()) };
            // What has to be looked for in the files themselves gets a thread of its own, or the next letter would wait for it.
            if whole.inside.is_some() || whole.dims.is_some() || whole.also.iter().any(|a| a.dims.is_some()) {
                let stop = Arc::new(AtomicBool::new(false));
                if let Some(old) = self.hunts.lock().unwrap().insert(id, stop.clone()) { old.store(true, SeqCst) }
                let w = self.clone();
                named("hunt", move || w.hunt(id, q, whole, &stop));
                continue;
            }
            let t = std::time::Instant::now();
            let h = self.found(&q, &whole, None);
            self.tell(id, News::Hits(Hits { ms: t.elapsed().as_secs_f32() * 1000.0, ..h }));
        }
    }
    /// The answer to a question that the lists of names, tags and words can give.
    pub fn found(&self, q: &Quest, whole: &Ask, most: Option<usize>) -> Hits {
        let sorted = q.sort.is_some();
        let most = most.unwrap_or(if sorted || !whole.marks.is_empty() { MOST } else { 200 });
        let marked: Option<std::collections::HashSet<String>> = (!whole.marks.is_empty()).then(|| {
            let ok = |m: &marks::Mark| whole.marks.iter().all(|w| match w { Mark::Star => m.star, Mark::Tag(t) => m.has(t), Mark::Note(n) => m.note.to_lowercase().contains(&n.to_lowercase()) && !m.note.is_empty() });
            self.marks.lock().unwrap().with(ok).into_iter().map(|p| p.to_string_lossy().to_lowercase()).collect()
        });
        let bare = whole.words.is_empty() && whole.like.is_empty() && whole.kind.is_none() && whole.since == 0 && whole.min == 0 && whole.max == u64::MAX && whole.group == Group::All;
        let (mut items, mut close) = (vec![], false);
        if let (Some(m), true) = (&marked, bare) {
            items = m.iter().filter_map(|p| Item::at(shell::spelled(Path::new(p)))).filter(|i| q.within.is_empty() || q.within.iter().any(|w| i.path.starts_with(w))).map(whereabouts).collect();
            if !sorted { dir::sort(&mut items, dir::Sort::Newest); }
        } else {
            self.vols(|v| {
                let asks: Vec<Ask> = if q.within.is_empty() { vec![whole.clone()] } else { q.within.iter().map(|w| Ask { within: Some(w.clone()), ..whole.clone() }).collect() };
                let h = index::find(v, &asks, most, now());
                close = !h.is_empty() && h.iter().all(|m| m.guess);
                items = h.into_iter().filter(|m| marked.as_ref().is_none_or(|s| s.contains(&v[m.vol].path(m.id).to_string_lossy().to_lowercase()))).map(|m| { let mut i = known(v[m.vol], m.id); if m.guess && !close { i.note = format!("close to what you typed, {}", i.note); } i }).collect();
            });
            if marked.is_none() && !whole.words.is_empty() {
                // Notes and tags a person wrote are as good as names.
                let low: Vec<String> = whole.words.iter().map(|w| w.to_lowercase()).collect();
                let noted: Vec<(PathBuf, String)> = { let m = self.marks.lock().unwrap(); m.with(|m| { let t = format!("{} {}", m.note, m.tags.join(" ")).to_lowercase(); low.iter().all(|w| t.contains(w)) }).into_iter().map(|p| { let n = m.get(&p).map(|m| if m.note.is_empty() { m.tags.join(", ") } else { m.note.clone() }).unwrap_or_default(); (p, n) }).collect() };
                let noted: Vec<Item> = noted.into_iter().filter_map(|(p, n)| Item::at(p).map(|mut i| { i.note = format!("\u{201c}{n}\u{201d}"); i })).filter(|i| whole.group == Group::All || whole.group.has(i.kind)).collect();
                let said = if self.reads.load(Relaxed) && matches!(whole.group, Group::All | Group::Pictures) { self.words.find(&whole.words) } else { vec![] };
                // They sit right after the best names, or they would never be seen.
                let at = if close { 0 } else { items.len().min(12) };
                let mut have: std::collections::HashSet<PathBuf> = items.iter().take(at).map(|i| i.path.clone()).collect();
                let more: Vec<Item> = noted.into_iter().chain(said).filter(|i| (q.within.is_empty() || q.within.iter().any(|w| i.path.starts_with(w))) && have.insert(i.path.clone())).collect();
                if close && !more.is_empty() { close = false; }
                items.retain({ let have: std::collections::HashSet<PathBuf> = more.iter().map(|i| i.path.clone()).collect(); move |i| !have.contains(&i.path) });
                items.splice(at.min(items.len())..at.min(items.len()), more);
            }
        }
        if let Some(s) = q.sort { dir::arrange(&mut items, s, false); items.truncate(2000); } else if most == 200 { items.truncate(200); }
        Hits { q: q.q.clone(), items, ms: 0.0, more: false, said: heard(&whole), close }
    }
    /// The slow part: words inside files, and the size of pictures. What is found is shown at once.
    fn hunt(self: Arc<Self>, id: isize, q: Quest, whole: Ask, stop: &AtomicBool) {
        unsafe { use windows::Win32::System::Threading::*; let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
        // While somebody still writes the word there is nothing to look for yet.
        for _ in 0..if whole.inside.is_some() { 35 } else { 12 } { std::thread::sleep(std::time::Duration::from_millis(10)); if stop.load(SeqCst) { return; } }
        let t = std::time::Instant::now();
        let first = self.found(&Quest { q: q.q.clone(), within: q.within.clone(), group: q.group, sort: None }, &whole, Some(if whole.inside.is_some() { MOST } else { 6000 }));
        let mut got: Vec<Item> = vec![];
        let mut told = std::time::Instant::now();
        let tell = |got: &[Item], more: bool| if !stop.load(SeqCst) { let mut v = got.to_vec(); if let Some(s) = q.sort { dir::arrange(&mut v, s, false); } self.tell(id, News::Hits(Hits { q: q.q.clone(), items: v, ms: t.elapsed().as_secs_f32() * 1000.0, more, said: first.said.clone(), close: first.close })); };
        tell(&[], true);
        if let Some(words) = &whole.inside {
            let by: HashMap<PathBuf, &Item> = first.items.iter().filter(|i| !i.dir).map(|i| (i.path.clone(), i)).collect();
            let files = first.items.iter().filter(|i| !i.dir && !dir::leads_out(&i.path) && !dir::online(&i.path)).map(|i| i.path.clone());
            tide_core::grep::grep(files, words, stop, &mut |h| {
                let Some(i) = by.get(&h.path) else { return };
                if got.len() >= 2000 { stop.store(true, SeqCst); return; }
                let more = if h.count > 1 { format!(", {} times", h.count) } else { String::new() };
                got.push(Item { note: format!("line {}{more}: {}", h.line, h.text.trim()), ..(*i).clone() });
                if told.elapsed().as_millis() > 150 { told = std::time::Instant::now(); tell(&got, true); }
            });
        } else {
            for i in &first.items {
                if stop.load(SeqCst) { return; }
                if i.dir || dir::online(&i.path) || dir::leads_out(&i.path) { continue; }
                if let Some(f) = pics::facts(&i.path).filter(|f| whole.dims.is_some_and(|_| whole.dims_ok(f.w, f.h)) || whole.also.iter().any(|a| a.dims.is_some() && a.dims_ok(f.w, f.h))) { got.push(Item { note: format!("{} \u{d7} {}, {}", f.w, f.h, i.note), ..i.clone() }); }
                if told.elapsed().as_millis() > 150 { told = std::time::Instant::now(); tell(&got, true); }
            }
        }
        if got.len() >= 2000 { stop.store(false, SeqCst); }
        tell(&got, false);
    }
    /// How much folders hold with all that lies below them, and how many things lie right in them.
    pub fn fill(&self, v: &[PathBuf], sums: bool, counts: bool) -> Vec<(PathBuf, Option<index::Total>, Option<u32>)> {
        v.iter().map(|p| {
            let sum = if !sums { None } else { self.slots.iter().enumerate().find_map(|(n, s)| {
                let g = s.vol.read().unwrap();
                let vol = g.as_ref()?;
                let at = vol.folder(p)?;
                let mut all = self.sums.lock().unwrap();
                let t = match all.get(&n) { Some((when, t)) if when.elapsed().as_secs() < 40 => t.clone(), _ => { let t = Arc::new(vol.totals()); all.insert(n, (std::time::Instant::now(), t.clone())); t } };
                Some(t.of(at))
            }) };
            let count = if counts && self.knows(p) { let mut n = 0; dir::each(p, |r| if !r.hidden() { n += 1 }).ok().map(|_| n) } else { None };
            (p.clone(), sum, count)
        }).collect()
    }
    /// What agents wrote down about files of today. Only asked when that is allowed.
    fn made(&self) -> Vec<Item> {
        if !self.wants.read().unwrap().makers { return vec![]; }
        if let Some((t, v)) = &*self.made.lock().unwrap() { if t.elapsed().as_secs() < 60 { return v.iter().filter(|i| dir::here(&i.path)).cloned().collect(); } }
        let mid = midnight();
        let (files, homes) = self.vols(|v| {
            let mut f: Vec<Item> = vec![];
            for v in v { for i in 0..v.len() as u32 { let fl = v.flags[i as usize]; if v.landed[i as usize] >= mid && fl & (index::DIR | index::HIDDEN | index::QUIET | index::DEAD) == 0 && f.len() < 60_000 { let k = known(v, i); if !matches!(k.kind, Kind::Log) { f.push(k) } } } }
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
        v.sort_by(|a, b| b.landed.cmp(&a.landed));
        *self.made.lock().unwrap() = Some((std::time::Instant::now(), v.clone()));
        v
    }
    /// Pictures that look the same, best one of each group first. Each group begins with one that says "Keep".
    fn twins(&self) -> Vec<Item> {
        let cs: Vec<Coll> = self.colls.read().unwrap().iter().filter(|c| c.only == Group::Pictures).cloned().collect();
        let mut v: Vec<Item> = vec![];
        for c in cs { v.extend(self.gather(&c)) }
        v.retain(|i| i.kind == Kind::Picture && !i.hidden);
        dir::sort(&mut v, dir::Sort::Newest);
        let mut had = std::collections::HashSet::new();
        v.retain(|i| had.insert(i.path.clone()));
        v.truncate(6000);
        let next = AtomicUsize::new(0);
        std::thread::scope(|s| for _ in 0..4 { s.spawn(|| unsafe {
            use windows::Win32::System::Threading::*;
            let _ = windows::Win32::System::Ole::OleInitialize(None);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            while let Some(i) = v.get(next.fetch_add(1, Relaxed)) {
                if self.stop.load(Relaxed) { break; }
                if self.prints.lock().unwrap().get(&i.path).is_some_and(|p| p.0 == i.time) || dir::online(&i.path) { continue; }
                if let (Some(g), Some(f)) = (crate::pics_win::gray32(&i.path), pics::facts(&i.path)) { self.prints.lock().unwrap().insert(i.path.clone(), (i.time, pics::print(&g), f.w, f.h)); }
            }
            windows::Win32::System::Ole::OleUninitialize();
        }); });
        let p = self.prints.lock().unwrap();
        let (mut seen, mut from) = (vec![], vec![]);
        for i in &v { if let Some(x) = p.get(&i.path) { seen.push((x.1, x.2, x.3, i.size, i.time)); from.push(i); } }
        pics::groups(&seen, pics::ALIKE).into_iter().flat_map(|g| g.into_iter().enumerate().map(|(n, k)| { let mut i = whereabouts(from[k].clone()); i.note = format!("{}{} \u{d7} {}, {}", if n == 0 { "Keep: " } else { "" }, seen[k].1, seen[k].2, i.note); i }).collect::<Vec<_>>()).collect()
    }
    /// Now and then: files that moved behind our back, rules, and drives that fill up. Each only when it is wanted.
    fn keeper(self: Arc<Self>) {
        unsafe { use windows::Win32::System::Threading::*; let _ = windows::Win32::System::Ole::OleInitialize(None); let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
        let mut done: std::collections::HashSet<(PathBuf, u32)> = Default::default();
        for n in 0u64.. {
            std::thread::sleep(std::time::Duration::from_secs(10));
            if self.stop.load(Relaxed) { return; }
            if n % 180 == 1 && !self.marks.lock().unwrap().is_empty() { let v = marks::heal(&self.marks, now(), &self.stop); if !v.is_empty() { let _ = marks::save(&self.marks); self.all(|| News::Marks); } }
            let w = self.wants.read().unwrap().clone();
            if w.full > 0.0 && n % 6 == 1 { for d in walk::drives().into_iter().filter(|d| d.fixed && d.total > 0) { let low = (d.free as f64) < w.full as f64 * 1e9; self.all(|| News::Full(d.root.clone(), low.then_some(d.free))); } }
            if !w.rules.iter().any(|r| r.on) { continue; }
            let mut items = vec![];
            let mut dirs: Vec<&PathBuf> = w.rules.iter().filter(|r| r.on).map(|r| &r.folder).collect();
            dirs.sort();
            dirs.dedup();
            // Still coming in, or put back by a person after a rule took it: left alone.
            for d in dirs { items.extend(dir::list(d).unwrap_or_default().into_iter().filter(|i| !i.dir && !i.hidden && i.time + 60 < now() && i.landed + 60 < now() && !matches!(tide_core::kind::ext(&i.name).to_lowercase().as_str(), "crdownload" | "part" | "tmp" | "download") && !done.contains(&(i.path.clone(), i.time)))); }
            let plan = rules::plan(&w.rules, &items);
            if plan.is_empty() { continue; }
            for (from, ..) in &plan { if let Some(i) = items.iter().find(|i| &i.path == from) { done.insert((from.clone(), i.time)); } }
            let id = self.desks.lock().unwrap().keys().next().copied().unwrap_or(0);
            let r = shell::run_op(id, shell::Op::Sort(plan.iter().map(|p| (p.0.clone(), p.1.clone())).collect()));
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(store().join("rules-log.txt")) { for p in &plan { let _ = writeln!(f, "{}  {}  ->  {}{}", crate::view::day_words(now()), p.0.display(), p.1.display(), r.as_ref().err().map(|e| format!("  ({e})")).unwrap_or_default()); } }
            if let Ok((Some(d), _)) = &r { self.notice(&d.paths()); let mv = d.went(); self.marks.lock().unwrap().moved(&mv, now()); let _ = marks::save(&self.marks); self.all(|| News::Moved(mv.clone())); }
            self.tell(id, News::Did(r.map(|(d, t)| (d, format!("Your rules: {t}")))));
        }
    }
    /// Owns the index of one drive for as long as the program runs.
    fn keep(self: Arc<Self>, i: usize, live: bool) {
        let s = &self.slots[i];
        let file = store().join(format!("{}.idx", &s.root[..1]));
        *s.vol.write().unwrap() = Volume::load(&file);
        self.all(|| News::Index);
        if !live { return; }
        let missed: Arc<Mutex<Vec<String>>> = Default::default();
        let due: Arc<Mutex<std::collections::HashSet<String>>> = Default::default();
        let (me, d2) = (self.clone(), due.clone());
        named("hears", move || walk::watch(Path::new(&me.slots[i].root), true, |c| {
            // Too much at once to follow comes as nothing. What is open is read again, and soon the whole drive.
            if let Some(c) = c {
                let root = me.slots[i].root.to_lowercase();
                let mut desks = me.desks.lock().unwrap();
                if desks.values().any(|d| !d.open.is_empty()) {
                    let ups: std::collections::HashSet<String> = c.iter().map(|p| { let p = p.to_lowercase(); p.rfind('\\').map_or(String::new(), |i| p[..i].to_string()) }).collect();
                    for d in desks.values_mut() { d.touched |= d.open.iter().any(|w| w.strip_prefix(&root).is_some_and(|r| ups.contains(r.trim_end_matches('\\')))); }
                }
                drop(desks);
                d2.lock().unwrap().extend(c.into_iter().filter(|p| worth(p)));
            } else {
                me.slots[i].lost.store(true, Relaxed);
                for d in me.desks.lock().unwrap().values_mut() { d.touched |= !d.open.is_empty() || !d.deep.is_empty(); }
            }
            !me.stop.load(Relaxed)
        }));
        let (me, m2) = (self.clone(), missed.clone());
        // Builds and agents write thousands of files a minute: take the changes in rounds.
        named("follows", move || {
            let s = &me.slots[i];
            let mut told = std::time::Instant::now();
            while !me.stop.load(Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(800));
                let c: Vec<String> = std::mem::take(&mut *due.lock().unwrap()).into_iter().collect();
                if c.is_empty() { continue; }
                if s.scanning.load(Relaxed) { m2.lock().unwrap().extend(c.iter().cloned()); }
                let low: Vec<String> = if me.desks.lock().unwrap().values().any(|d| !d.deep.is_empty()) { c.iter().map(|p| p.to_lowercase()).collect() } else { vec![] };
                let seen = tide_core::index::seen(&s.root, c);
                if let Some(v) = s.vol.write().unwrap().as_mut() { v.refresh_all(seen); }
                // What is shown with all its depth comes from here, so it is told only now.
                if !low.is_empty() { let root = s.root.to_lowercase(); for d in me.desks.lock().unwrap().values_mut() { d.touched |= d.deep.iter().filter_map(|w| w.strip_prefix(&root)).any(|w| { let w = w.trim_end_matches('\\'); low.iter().any(|p| w.is_empty() || p.strip_prefix(w).is_some_and(|r| r.starts_with('\\'))) }); } }
                if told.elapsed().as_secs() > 5 { told = std::time::Instant::now(); me.all(|| News::Index); }
            }
        });
        let mut fresh = true;
        loop {
            let old = s.vol.read().unwrap().as_ref().map(|v| v.scanned);
            // Half a day between full reads is plenty while changes are being followed, but nobody followed
            // them while Tide was closed, so it always begins with one.
            let lost = s.lost.swap(false, Relaxed);
            if lost || fresh || old.is_none_or(|t| now().saturating_sub(t) > 43_200) {
                unsafe { use windows::Win32::System::Threading::*; let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
                s.scanning.store(true, Relaxed);
                let threads = match (s.spins, old) { (true, _) => 3, (_, None) => 12, _ => 4 };
                if let Some(mut v) = walk::scan(&s.root, threads, &self.seen, &self.stop) {
                    let late = std::mem::take(&mut *missed.lock().unwrap());
                    v.refresh_all(tide_core::index::seen(&s.root, late));
                    let _ = std::fs::create_dir_all(store());
                    let _ = v.save(&file);
                    *s.vol.write().unwrap() = Some(v);
                }
                s.scanning.store(false, Relaxed);
                // Whatever changed while the new one was being put in place.
                let late = tide_core::index::seen(&s.root, std::mem::take(&mut *missed.lock().unwrap()));
                if let Some(v) = s.vol.write().unwrap().as_mut() { v.refresh_all(late); }
                self.all(|| News::Index);
            }
            fresh = false;
            for n in 0..360 { std::thread::sleep(std::time::Duration::from_secs(5)); if self.stop.load(Relaxed) { return; } if n > 36 && s.lost.load(Relaxed) { break; } }
            if let Some(v) = &*s.vol.read().unwrap() { let _ = v.save(&file); }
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
                if *n < 5 { self.clear.lock().unwrap()[*n as usize] = v.clone(); }
                Ok(v)
            }
            Place::Bin => Ok(crate::bin::list(&self.stop).into_iter().map(|b| Item { kind: if b.dir { Kind::Folder } else { tide_core::kind::of(&b.name) }, note: b.from.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(), name: b.name, path: b.id, dir: b.dir, hidden: false, size: b.size, time: b.gone, landed: b.gone }).collect()),
            Place::Starred => Ok(self.marked(|m| m.star)),
            Place::Tag(t) => Ok(self.marked(|m| m.has(t))),
            Place::Agents => Ok(self.made()),
            Place::Landed => Ok(self.vols(|v| landed::find(v, 30, 400, now()))),
            Place::Projects => Ok(self.projects(500)),
            Place::Copies(p) => Ok(self.vols(projects::find).into_iter().find(|x| &x.path == p).map(|x| std::iter::once(x.path).chain(x.copies).filter_map(Item::at).map(|mut i| { i.note = i.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(); i }).collect()).unwrap_or_default()),
        }
    }
    fn marked(&self, f: impl Fn(&marks::Mark) -> bool) -> Vec<Item> { let v = self.marks.lock().unwrap().with(f); v.into_iter().filter_map(Item::at).map(whereabouts).collect() }
    pub fn coll(&self, id: &str) -> Option<Coll> { self.colls.read().unwrap().iter().find(|c| c.id == id).cloned() }
    fn downloads(&self) -> Vec<PathBuf> { colls::downloads(&self.colls.read().unwrap()).map(|c| c.paths()).unwrap_or_default() }
    /// Everything in a collection. A folder that is away for now, on a stick for instance, is just empty.
    fn gather(&self, c: &Coll) -> Vec<Item> {
        if !c.ask.is_empty() { let whole = Ask { group: c.only, skip: self.wants.read().unwrap().skip.clone(), ..Ask::parse(&c.ask, midnight(), now()) }; return self.found(&Quest { q: c.ask.clone(), within: c.paths(), group: c.only, sort: Some(dir::Sort::Newest) }, &whole, None).items; }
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
        self.vols(projects::find).into_iter().take(n).map(|p| Item { name: p.name, dir: true, hidden: false, size: 0, time: p.touched, landed: p.touched, kind: Kind::Folder, note: match p.copies.len() { 0 => String::new(), 1 => "1 more copy".into(), n => format!("{n} more copies") }, path: p.path }).collect()
    }
    fn tidy(&self, n: u8) -> Vec<Item> {
        match n {
            0 => clear::installers(&self.downloads(), now()),
            1 => clear::twins(&self.downloads()),
            3 => { let (large, months) = { let w = self.wants.read().unwrap(); (w.large.max(1 << 20), w.months.max(1)) }; let mut v = self.vols(|v| v.iter().flat_map(|v| v.large_old(large, now().saturating_sub(months * 2_630_000), 300).into_iter().map(|i| known(v, i)).collect::<Vec<_>>()).collect::<Vec<_>>()); dir::sort(&mut v, dir::Sort::Largest); v.truncate(300); v }
            4 => { let v = self.vols(|v| v.iter().flat_map(|v| v.empty_dirs(500).into_iter().map(|i| known(v, i)).collect::<Vec<_>>()).collect::<Vec<_>>()); let t = std::time::Instant::now(); v.into_iter().filter(|i| t.elapsed().as_secs() < 20 && index::still_empty(&i.path, &self.stop)).take(500).collect() }
            5 => self.twins(),
            _ => { let mut p = self.downloads(); p.extend(self.slots.iter().map(|s| PathBuf::from(&s.root))); clear::logs(&p, now()) }
        }
    }
    /// Asked for often, done once: requests that arrive meanwhile are answered together.
    pub fn refresh_home(&self) { *self.home_due.lock().unwrap() = true; self.home_bell.notify_one(); }
    fn homemaker(self: Arc<Self>) {
        unsafe { let _ = windows::Win32::System::Ole::OleInitialize(None); }
        loop {
            { let mut d = self.home_due.lock().unwrap(); while !*d { d = self.home_bell.wait(d).unwrap(); } *d = false; }
            self.clone().home();
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
    }
    /// Reads the text in screenshots, newest first, when nothing else wants the PC.
    fn reader(self: Arc<Self>) {
        unsafe {
            use windows::Win32::System::Threading::*;
            let _ = windows::Win32::System::Ole::OleInitialize(None);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
        }
        std::thread::sleep(std::time::Duration::from_secs(20));
        let Some(e) = crate::words::engine() else { return };
        let mut rounds = 0u32;
        loop {
            let c = if self.reads.load(Relaxed) { colls::shots(&self.colls.read().unwrap()).cloned() } else { None };
            let mut v = c.map(|c| self.gather(&c)).unwrap_or_default();
            v.retain(|i| i.kind == Kind::Picture && !self.words.known(i));
            dir::sort(&mut v, dir::Sort::Newest);
            v.retain(|i| !dir::online(&i.path));
            if rounds % 20 == 0 { self.words.tidy(); }
            rounds += 1;
            for i in v { if self.stop.load(Relaxed) { return; } if !self.reads.load(Relaxed) { break; } self.words.read(&e, &i, &self.reads); std::thread::sleep(std::time::Duration::from_millis(120)); }
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
    }
    fn home(self: Arc<Self>) {
        let top = |mut v: Vec<Item>, n| { dir::sort(&mut v, dir::Sort::Newest); v.truncate(n); v };
        let (dl, shots) = { let c = self.colls.read().unwrap(); (colls::downloads(&c).cloned(), colls::shots(&c).cloned()) };
        let tile = |n, v: Vec<Item>| self.all(|| News::Tile(n, v.clone()));
        let show = |c: &Coll, n: usize| { let mut v = self.gather(c); if n == 2 { v.retain(|i| !i.hidden && i.kind != Kind::Log); } tile(n, top(v, 12)); };
        let mut far = vec![];
        for (n, c) in [(2, dl), (3, shots)] {
            let Some(c) = c else { tile(n, vec![]); continue };
            // A place on the network may keep one waiting, so what lies on this PC is shown first.
            let near = Coll { from: c.from.iter().filter(|s| self.knows(&s.path)).cloned().collect(), ..c.clone() };
            if near.from.len() == c.from.len() { show(&c, n) } else { if !near.from.is_empty() { show(&near, n) } far.push((c, n)); }
        }
        tile(0, self.vols(|v| landed::find(v, 14, 12, now())));
        let b = self.wants.read().unwrap().blocks.clone();
        if crate::prefs::has(&b, "starred") { tile(5, top(self.marked(|m| m.star), 12)); }
        for (c, n) in far { show(&c, n); }
        if crate::prefs::has(&b, "agents") { tile(4, top(self.made(), 12)); }
        let make = { let mut t = self.tidied.lock().unwrap(); let due = !t.1 && t.0.is_none_or(|t| t.elapsed().as_secs() > 900); t.1 |= due; due };
        if !make { if self.tidied.lock().unwrap().0.is_some() { self.tell_tidy(); } return; }
        // Comparing copies reads them whole, so it gets its own time and is not done over again each visit.
        named("tidy", move || {
            for n in [0u8, 2, 3, 4, 1] {
                let v = self.tidy(n);
                self.clear.lock().unwrap()[n as usize] = v;
                if n != 0 { self.tell_tidy(); }
            }
            *self.tidied.lock().unwrap() = (Some(std::time::Instant::now()), false);
        });
    }
    fn tell_tidy(&self) {
        let mut c = self.clear.lock().unwrap().clone();
        for v in &mut c { v.retain(|i| dir::here(&i.path)) }
        let names = [("old installer", "old installers"), ("exact copy", "exact copies"), ("leftover log or half download", "leftover logs and half downloads"), ("large old file", "large old files"), ("empty folder", "empty folders")];
        let v: Vec<Item> = c.iter().enumerate().filter(|(_, v)| !v.is_empty()).map(|(n, v)| Item { name: format!("{} {}", v.len(), tr(if v.len() == 1 { names[n].0 } else { names[n].1 })), path: format!("tide:clear/{n}").into(), dir: true, hidden: false, size: 0, time: 0, landed: 0, kind: Kind::Folder, note: if n == 4 { String::new() } else { dir::size_words(v.iter().map(|i| i.size).sum()) } }).collect();
        let mut v = v;
        if self.colls.read().unwrap().iter().any(|c| c.only == Group::Pictures && !c.from.is_empty()) { v.push(Item { name: tr("Pictures that look alike").into_owned(), path: "tide:clear/5".into(), dir: true, hidden: false, size: 0, time: 0, landed: 0, kind: Kind::Folder, note: "compare".into() }); }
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
        match self.desks.lock().unwrap().get_mut(&id) { Some(d) if d.open != low || d.deep != deep => { d.open = low; d.deep = deep; d.no = no } _ => return }
        // A stick or a network place is asked now and then instead.
        for d in want.into_iter().filter(|d| !self.slots.iter().any(|s| d.to_string_lossy().to_lowercase().starts_with(&s.root.to_lowercase()))) {
            let w = self.clone();
            std::thread::spawn(move || {
                let when = || std::fs::metadata(dir::exact(&d)).and_then(|m| m.modified()).ok();
                let mut last = when();
                while !w.stop.load(Relaxed) && w.desks.lock().unwrap().get(&id).is_some_and(|d| d.no == no) {
                    std::thread::sleep(std::time::Duration::from_secs(2));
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
    let t = std::time::Instant::now();
    let (mut bytes, mut files, mut all) = (0, 0, true);
    let mut todo = vec![p.to_path_buf()];
    while let Some(d) = todo.pop() {
        if t.elapsed().as_secs() >= 6 || !wanted() { return (bytes, files, false); }
        let mut next = vec![];
        let r = dir::each(&d, |r| if r.is_dir() { if !r.is_link() { next.push(d.join(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(r.name))) } } else { bytes += r.size; files += 1 });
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
