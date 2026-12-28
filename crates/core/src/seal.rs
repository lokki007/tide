//! What a file was when Tide last did something with it, so that undoing never takes another one for it.
use crate::dir;
use crate::marks::{look, number, Id};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*};

/// What shows that a file was changed: its size, when it was written, and when Windows last saw something happen to it. A
/// program can give a file any day it likes, but hardly ever thinks of the last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct State { size: u64, written: u64, touched: u64 }
/// All that lies in a folder, at whatever depth, put into one number: names, sizes and days, without and with `touched`.
type Print = (u64, u64);
#[derive(Clone, Debug, PartialEq)]
pub struct Seal { id: Option<Id>, made: u64, state: State, /// Of a folder, unless that took too long.
    inside: Option<Print> }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Since { Nothing, Something, /// It was touched, but maybe only by something that keeps files in step. Or there is too much in it to tell.
    Perhaps }
/// Another name counts as something that happened to a file. When Tide itself gave it, nobody has to hear of that: what a
/// file was before leads to what it was before that.
static NAMED: std::sync::Mutex<std::collections::BTreeMap<(u64, u64, u64), u64>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
/// Asked before Tide moves or renames a file, and answered when it did.
pub struct Naming(Option<State>);
impl Naming {
    pub fn of(p: &Path) -> Naming { Naming(look(p).filter(|f| f.metadata().is_ok_and(|m| !m.is_dir())).and_then(|f| State::of(&f))) }
    pub fn now(self, p: &Path) {
        let (Some(a), Some(b)) = (self.0, look(p).and_then(|f| State::of(&f))) else { return };
        let a = a.settled();
        if (a.size, a.written) != (b.size, b.written) || a == b { return; }
        let mut n = NAMED.lock().unwrap_or_else(|e| e.into_inner());
        if n.len() >= 50_000 { n.clear() }
        n.insert((b.size, b.written, b.touched), a.touched);
    }
}
impl State {
    fn of(f: &std::fs::File) -> Option<State> {
        let m = f.metadata().ok()?;
        // SAFETY: Windows fills in the whole of it, or says that it didn't.
        let touched = unsafe { let mut i: FILE_BASIC_INFO = std::mem::zeroed(); if GetFileInformationByHandleEx(f.as_raw_handle(), FileBasicInfo, &mut i as *mut _ as *mut _, size_of::<FILE_BASIC_INFO>() as u32) == 0 { 0 } else { i.ChangeTime as u64 } };
        Some(State { size: m.file_size(), written: m.last_write_time(), touched })
    }
    fn settled(self) -> State { State { touched: NAMED.lock().unwrap_or_else(|e| e.into_inner()).get(&(self.size, self.written, self.touched)).copied().unwrap_or(self.touched), ..self } }
}
/// `None` when it can't be read, or not until then. A thousand folders take a few milliseconds. `see` hears of all of it, and of what each file is like.
fn print(p: &Path, until: Instant, mut see: impl FnMut(&Path, &std::ffi::OsStr, Option<State>)) -> Option<Print> {
    use std::hash::{Hash, Hasher};
    let of = |x: &dyn Fn(&mut std::collections::hash_map::DefaultHasher)| { let mut h = std::collections::hash_map::DefaultHasher::new(); x(&mut h); h.finish() };
    let mut sum = (0u64, 0u64);
    let mut todo = vec![(p.to_path_buf(), 0u64)];
    while let Some((d, over)) = todo.pop() {
        if Instant::now() > until { return None; }
        inside(&d, |name, attrs, s| {
            let folder = attrs & FILE_ATTRIBUTE_DIRECTORY != 0 && attrs & FILE_ATTRIBUTE_REPARSE_POINT == 0;
            let n = of(&|h| (over, name, folder).hash(h));
            let name = <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(name);
            see(&d, &name, (!folder).then_some(s));
            if folder { todo.push((d.join(name), n)); }
            // In no particular order, so they are added up. The days of a folder only say that its own name was changed.
            let s = if folder { State { size: 0, written: 0, touched: 0 } } else { s.settled() };
            sum = (sum.0.wrapping_add(of(&|h| (n, s.size, s.written).hash(h))), sum.1.wrapping_add(of(&|h| (n, s).hash(h))));
        }).ok()?;
    }
    Some(sum)
}
impl Seal {
    /// A worker's job. `None` when it is not there. How much time there is for looking into a folder, `until` says.
    pub fn of(p: &Path, until: Instant) -> Option<Seal> { Seal::with(p, until, |_, _, _| ()) }
    fn with(p: &Path, until: Instant, see: impl FnMut(&Path, &std::ffi::OsStr, Option<State>)) -> Option<Seal> {
        let f = look(p)?;
        let m = f.metadata().ok()?;
        Some(Seal { id: number(&f), made: m.creation_time(), state: State::of(&f)?, inside: if m.is_dir() && !m.file_type().is_symlink() { print(p, until, see) } else { None } })
    }
    /// Whether what has this name now is still that one. It may have been written in since, also by a program that saves
    /// by putting a new file in the old one's place: such a file keeps the day it was made, and the old one is no more.
    /// Drives without short names don't keep the day for programs that only rename. Then it can't be told from another file
    /// and is taken for one, so that nothing of anybody's is moved.
    pub fn same(&self, p: &Path) -> bool {
        let Some(f) = look(p) else { return false };
        match (self.id, number(&f)) {
            (Some(a), Some(b)) if a == b => true,
            (Some(a), Some(b)) => a.drive == b.drive && self.dated(&f) && !lives(&f, a.file),
            // This drive has no numbers for its files.
            _ => self.dated(&f),
        }
    }
    /// Whether something was done since with this file, or in this folder at whatever depth: written, added or taken away.
    pub fn since(&self, p: &Path, until: Instant) -> Since {
        let Some(f) = look(p) else { return if dir::here(p) { Since::Perhaps } else { Since::Nothing } };
        let (Some(now), Ok(m)) = (State::of(&f), f.metadata()) else { return Since::Perhaps };
        let (was, now) = if m.is_dir() && !m.file_type().is_symlink() {
            match (self.inside, print(p, until, |_, _, _| ())) { (Some(a), Some(b)) => (a, b), _ => return Since::Perhaps }
        } else {
            let (a, b) = (self.state.settled(), now.settled());
            if (a.size, a.written) != (b.size, b.written) { return Since::Something; }
            ((0, a.touched), (0, b.touched))
        };
        if was == now { Since::Nothing } else if was.0 != now.0 { Since::Something } else { Since::Perhaps }
    }
    /// Something else was put in its place: whatever is there is not that one, though Windows may give it the same number and day.
    pub fn retire(&mut self) { (self.id, self.made) = (None, 0); }
    fn dated(&self, f: &std::fs::File) -> bool { f.metadata().is_ok_and(|m| m.creation_time() == self.made) }
    /// Still that one, with nothing written in it since.
    pub fn untouched(&self, p: &Path) -> bool { look(p).and_then(|f| State::of(&f)).is_some_and(|s| (s.size, s.written) == (self.state.size, self.state.written)) && self.same(p) }
}
/// What each thing was the moment it arrived. Copying a lot takes long, and can be held, and a question of Windows can
/// stand there for an hour: somebody works on with what is there already. A copied folder arrives empty, and then what is in it.
pub struct Arrivals { seals: HashMap<PathBuf, Seal>, /// All that came into the folders, a folder without what it is like.
    inner: HashMap<String, Option<State>>, /// These were empty when they came, so nothing is in them that did not come later.
    bare: HashSet<PathBuf>, open: Option<PathBuf>, /// Not all of it could be looked at in time.
    blind: bool, began: Instant, used: Duration }
impl Default for Arrivals { fn default() -> Self { Arrivals { seals: HashMap::new(), inner: HashMap::new(), bare: HashSet::new(), open: None, blind: false, began: Instant::now(), used: Duration::ZERO } } }
impl Arrivals {
    /// The time for looking: a tenth of what all of it takes, and never less than two seconds.
    fn left(&self) -> Duration { (Duration::from_secs(2) + self.began.elapsed() / 10).saturating_sub(self.used) }
    /// `known`: whether anybody will ask for it by its own name.
    pub fn came(&mut self, p: &Path, known: bool) {
        self.next(p);
        if self.open.is_none() { self.open = p.ancestors().skip(1).find(|d| self.seals.contains_key(*d)).map(Path::to_path_buf); }
        let t = Instant::now();
        let folder = |p: &Path| dir::itself(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
        if self.open.is_some() || !known {
            if self.left().is_zero() { self.blind = true } else if let Some(s) = look(p).and_then(|f| State::of(&f)) { self.inner.insert(low(p), (!folder(p)).then_some(s)); }
        } else if folder(p) && !std::fs::read_dir(dir::exact(p)).is_ok_and(|mut d| d.next().is_some()) {
            self.bare.insert(p.into());
            self.open = Some(p.into());
        } else { self.seal(p.into()); }
        self.used += t.elapsed();
    }
    /// Said before something goes to `p`. When that is somewhere else, the folder before it is complete.
    pub fn next(&mut self, p: &Path) {
        if self.open.as_ref().is_some_and(|o| !dir::inside(p, o)) { let t = Instant::now(); if let Some(o) = self.open.take() { self.seal(o) } self.used += t.elapsed(); }
    }
    fn seal(&mut self, p: PathBuf) {
        let bare = self.bare.contains(&p);
        // What is in it and did not come, or is not what it was when it came: from now on that counts as something that happened since.
        let (mut other, mut touched) = (false, false);
        let Some(mut s) = Seal::with(&p, Instant::now() + self.left(), |d, name, s| if !self.inner.is_empty() || bare { match (self.inner.get(&low(&d.join(name))), s) {
            (None, _) => other |= bare,
            (Some(Some(a)), Some(b)) => { let a = a.settled(); other |= (a.size, a.written) != (b.size, b.written); touched |= a.touched != b.touched }
            (Some(a), b) => other |= a.is_some() != b.is_some(),
        } }) else { return };
        s.inside = if bare && self.blind { None } else { s.inside.map(|x| (if other { !x.0 } else { x.0 }, if touched { !x.1 } else { x.1 })) };
        self.seals.insert(p, s);
    }
    /// All of it, and the time that is left.
    pub fn done(&mut self) -> (HashMap<PathBuf, Seal>, Duration) { if let Some(o) = self.open.take() { self.seal(o) } let a = std::mem::take(self); let left = a.left(); (a.seals, left) }
}
fn low(p: &Path) -> String { p.to_string_lossy().to_lowercase() }
/// What lies in a folder: each name, its attributes, and what its file is like.
fn inside(d: &Path, mut f: impl FnMut(&[u16], u32, State)) -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let h = std::fs::OpenOptions::new().access_mode(FILE_LIST_DIRECTORY).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(dir::exact(d))?;
    let mut b = vec![0u64; 8 << 10];
    loop {
        if unsafe { GetFileInformationByHandleEx(h.as_raw_handle(), FileFullDirectoryInfo, b.as_mut_ptr() as *mut _, (b.len() * 8) as u32) } == 0 {
            let e = std::io::Error::last_os_error();
            return if e.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) { Ok(()) } else { Err(e) };
        }
        let mut at = 0usize;
        loop {
            // SAFETY: Windows filled the buffer with entries of this kind, each at the distance the one before it says.
            let (i, name) = unsafe { let i = &*((b.as_ptr() as *const u8).add(at) as *const FILE_FULL_DIR_INFO); (i, std::slice::from_raw_parts(std::ptr::addr_of!(i.FileName) as *const u16, i.FileNameLength as usize / 2)) };
            if !matches!(name, [46] | [46, 46]) { f(name, i.FileAttributes, State { size: i.EndOfFile as u64, written: i.LastWriteTime as u64, touched: i.ChangeTime as u64 }); }
            if i.NextEntryOffset == 0 { break; }
            at += i.NextEntryOffset as usize;
        }
    }
}
/// Whether the file with this number is still somewhere on the drive that `near` is on.
fn lives(near: &std::fs::File, file: u128) -> bool {
    unsafe {
        let mut d: FILE_ID_DESCRIPTOR = std::mem::zeroed();
        d.dwSize = size_of::<FILE_ID_DESCRIPTOR>() as u32;
        d.Type = ExtendedFileIdType;
        d.Anonymous.ExtendedFileId = FILE_ID_128 { Identifier: file.to_le_bytes() };
        let h = OpenFileById(near.as_raw_handle(), &d, FILE_READ_ATTRIBUTES, 7, std::ptr::null(), FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
        // In use or not ours to read means that it is there.
        if h == INVALID_HANDLE_VALUE { return matches!(GetLastError(), ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION); }
        let f = std::fs::File::from_raw_handle(h);
        // Deleted, and only kept by a program that still has it open: gone, for everybody else.
        let mut i: FILE_STANDARD_INFO = std::mem::zeroed();
        GetFileInformationByHandleEx(f.as_raw_handle(), FileStandardInfo, &mut i as *mut _ as *mut _, size_of::<FILE_STANDARD_INFO>() as u32) == 0 || !i.DeletePending && i.NumberOfLinks > 0
    }
}
/// Whether it carries more than its name and what is in it: data under a name of its own, which neither a size nor an empty
/// folder shows. Where a download came from does not count. When that can't be found out, the answer is yes.
pub fn laden(p: &Path) -> bool {
    unsafe {
        let mut d: WIN32_FIND_STREAM_DATA = std::mem::zeroed();
        let h = FindFirstStreamW(dir::wide(p, "").as_ptr(), FindStreamInfoStandard, &mut d as *mut _ as *mut _, 0);
        // None at all, or a drive that knows no such thing.
        if h == INVALID_HANDLE_VALUE { return !matches!(GetLastError(), ERROR_HANDLE_EOF | ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION); }
        let mut more = false;
        loop {
            let n = d.cStreamName.iter().position(|&c| c == 0).unwrap_or(d.cStreamName.len());
            more |= !matches!(String::from_utf16_lossy(&d.cStreamName[..n]).as_str(), "::$DATA" | ":Zone.Identifier:$DATA");
            if more || FindNextStreamW(h, &mut d as *mut _ as *mut _) == 0 { break; }
        }
        FindClose(h);
        more
    }
}
/// Takes a folder away, but only one that holds nothing at all.
pub fn sweep(d: &Path) -> bool { !dir::is_link(d) && !laden(d) && std::fs::remove_dir(dir::exact(d)).is_ok() }

#[cfg(test)]
mod tests {
    use super::*;
    fn soon() -> Instant { Instant::now() + std::time::Duration::from_secs(9) }
    fn seal(p: &Path) -> Seal { Seal::of(p, soon()).unwrap() }
    fn put_back(p: &Path, b: &str, m: &std::fs::Metadata) { let f = std::fs::File::options().write(true).truncate(true).open(p).unwrap(); std::io::Write::write_all(&mut &f, b.as_bytes()).unwrap(); f.set_modified(m.modified().unwrap()).unwrap(); }
    #[test]
    fn whatever_was_done_since_is_noticed() {
        let d = std::env::temp_dir().join(format!("tide-since-{}", std::process::id()));
        std::fs::create_dir_all(d.join(r"in\deep")).unwrap();
        let (a, b, i) = (d.join("a.txt"), d.join("b.txt"), d.join("in"));
        for p in [&a, &i.join("x.txt"), &i.join(r"deep\y.txt")] { std::fs::write(p, "first").unwrap(); }
        let now = |s: &Seal, p: &Path| s.since(p, soon());
        let (one, all) = (seal(&a), seal(&i));
        std::fs::read(&a).unwrap();
        assert_eq!((now(&one, &a), now(&all, &i)), (Since::Nothing, Since::Nothing));
        // At once, however fast: added, taken away, written with another size.
        std::fs::write(i.join(r"deep\new.txt"), "").unwrap();
        assert_eq!(now(&all, &i), Since::Something);
        std::fs::remove_file(i.join(r"deep\new.txt")).unwrap();
        assert_eq!(now(&all, &i), Since::Nothing);
        std::fs::create_dir(i.join("empty")).unwrap();
        assert_eq!(now(&all, &i), Since::Something);
        std::fs::remove_dir(i.join("empty")).unwrap();
        // An older one put in its place, with the day that one had.
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(9999);
        std::fs::write(d.join("old.txt"), "older").unwrap();
        std::fs::File::options().write(true).open(d.join("old.txt")).unwrap().set_modified(old).unwrap();
        std::fs::copy(d.join("old.txt"), i.join(r"deep\y.txt")).unwrap();
        assert_eq!(now(&all, &i), Since::Something);
        // The same size and the same day: only Windows knows, and that may have been anybody.
        std::thread::sleep(std::time::Duration::from_millis(30));
        let all = seal(&i);
        for p in [&a, &i.join("x.txt")] { put_back(p, "other", &std::fs::metadata(p).unwrap()); }
        assert_eq!((now(&one, &a), now(&all, &i)), (Since::Perhaps, Since::Perhaps));
        // Names that Tide gave and took back again are nothing, wherever the file lies.
        let (one, all) = (seal(&a), seal(&i));
        for (p, q) in [(a.clone(), b.clone()), (i.join("x.txt"), i.join("z.txt"))] {
            for (p, q) in [(&p, &q), (&q, &p)] { std::thread::sleep(std::time::Duration::from_millis(30)); let n = Naming::of(p); std::fs::rename(p, q).unwrap(); n.now(q); }
        }
        assert_eq!((now(&one, &a), now(&all, &i)), (Since::Nothing, Since::Nothing));
        // Nor does that hide what somebody did in between.
        let n = Naming::of(&a);
        std::fs::rename(&a, &b).unwrap();
        n.now(&b);
        std::thread::sleep(std::time::Duration::from_millis(30));
        put_back(&b, "third", &std::fs::metadata(&b).unwrap());
        let n = Naming::of(&b);
        std::fs::rename(&b, &a).unwrap();
        n.now(&a);
        assert_eq!(now(&one, &a), Since::Perhaps);
        assert_eq!((all.since(&i, Instant::now()), Seal::of(&i, Instant::now()).unwrap().since(&i, soon())), (Since::Perhaps, Since::Perhaps), "no time to look");
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn another_file_of_that_name_is_not_the_same() {
        let d = std::env::temp_dir().join(format!("tide-seal-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.txt"), d.join("b.txt"));
        std::fs::write(&a, "one").unwrap();
        let s = seal(&a);
        assert!(s.same(&a) && s.untouched(&a));
        std::fs::write(&a, "one more").unwrap();
        assert!(s.same(&a) && !s.untouched(&a), "written in");
        std::fs::rename(&a, &b).unwrap();
        assert!(!s.same(&a) && s.same(&b), "moved aside");
        // Windows gives a new file of an old name the old one's day for a few seconds.
        std::fs::write(&a, "other").unwrap();
        assert!(!s.same(&a), "another one in its place");
        // The way a word processor saves: a new file, the old name, the old one gone.
        std::fs::remove_file(&a).unwrap();
        std::fs::rename(&b, &a).unwrap();
        let s = seal(&a);
        let new = d.join("new.tmp");
        std::fs::write(&new, "saved").unwrap();
        std::fs::rename(&a, d.join("old.tmp")).unwrap();
        std::fs::rename(&new, &a).unwrap();
        // Another program, such as one that looks for viruses, may still have the old one open.
        let held = std::fs::File::open(d.join("old.tmp")).unwrap();
        std::fs::remove_file(d.join("old.tmp")).unwrap();
        let kept = seal(&a).made == s.made;
        assert_eq!(s.same(&a), kept, "saved by a program");
        drop(held);
        assert_eq!(s.same(&a), kept);
        // Saved the way Windows offers for it, the day is kept on every drive.
        let s = seal(&a);
        std::fs::write(&new, "again").unwrap();
        let w = |p: &Path| dir::wide(p, "");
        assert!(unsafe { ReplaceFileW(w(&a).as_ptr(), w(&new).as_ptr(), std::ptr::null(), 0, std::ptr::null(), std::ptr::null()) } != 0);
        assert!(s.same(&a) && std::fs::read(&a).unwrap() == b"again");
        assert!(!laden(&a) && !laden(&d));
        std::fs::write(format!("{}:note", a.display()), "x").unwrap();
        std::fs::write(d.join("z.txt"), "").unwrap();
        std::fs::write(format!("{}:Zone.Identifier", d.join("z.txt").display()), "x").unwrap();
        assert!(laden(&a) && !laden(&d.join("z.txt")));
        let e = d.join("empty");
        std::fs::create_dir(&e).unwrap();
        std::fs::write(format!("{}:note", e.display()), "x").unwrap();
        assert!(laden(&e) && !sweep(&e) && e.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
