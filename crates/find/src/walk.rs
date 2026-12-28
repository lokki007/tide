//! Reading a whole drive with several threads, and hearing about what changes afterwards.
use crate::index::*;
use crate::dir;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::sync::{Condvar, Mutex};

struct Pile { todo: Vec<(u32, PathBuf)>, busy: usize }

/// Whether to look into a folder: not where links lead, and not where a cloud service would have to be asked first. Its
/// other folders carry the same mark as links without being any, so only then is the disk asked: `link`.
pub fn enters(attrs: u32, link: impl FnOnce() -> bool) -> bool { attrs & 0x10 != 0 && attrs & 0x0044_1000 == 0 && (attrs & 0x400 == 0 || !link()) }
/// With everything else on the PC first, the disk as well: for work nobody waits for. Not while holding what others need.
pub fn quietly<R>(f: impl FnOnce() -> R) -> R {
    use windows_sys::Win32::System::Threading::*;
    struct Back;
    impl Drop for Back { fn drop(&mut self) { unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END); } } }
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN); }
    let _back = Back;
    f()
}
/// All names on a drive, or `None` when it could not be listed or was told to stop. `threads`: many for a solid-state
/// drive, four for a disk with a moving head, and fewer when nobody waits.
pub fn scan(root: &str, threads: usize, seen: &AtomicUsize, stop: &AtomicBool) -> Option<Volume> {
    // Taken first: what changes while the drive is read is asked for again.
    let mark = mark(root);
    let mut v = read(root, 0, threads, seen, stop)?;
    v.mark = mark;
    Some(v)
}
/// `within`: what the flags of a folder give to all that is in it.
pub(crate) fn read(root: &str, within: u8, threads: usize, seen: &AtomicUsize, stop: &AtomicBool) -> Option<Volume> {
    let mut v = Volume::new(root);
    v.within = within;
    v.begin();
    let away = AtomicBool::new(false);
    let vol = Mutex::new(v);
    let pile = Mutex::new(Pile { todo: vec![(NONE, PathBuf::from(root))], busy: 0 });
    let more = Condvar::new();
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            let work = || {
                let mut names = String::new();
                let mut got: Vec<(usize, usize, u8, u64, u32, bool)> = Vec::new();
                loop {
                    let (id, path) = {
                        let mut p = pile.lock().unwrap();
                        loop {
                            if stop.load(Relaxed) { more.notify_all(); return; }
                            if let Some(j) = p.todo.pop() { p.busy += 1; break j; }
                            if p.busy == 0 { more.notify_all(); return; }
                            p = more.wait(p).unwrap();
                        }
                    };
                    names.clear();
                    got.clear();
                    let r = dir::each(&path, |r| {
                        let from = names.len();
                        names.extend(char::decode_utf16(r.name.iter().copied()).map(|c| c.unwrap_or('\u{fffd}')));
                        let name = &names[from..];
                        let go = enters(r.attrs, || dir::is_link(&path.join(name)));
                        got.push((from, names.len(), flags_for(name, r.is_dir(), r.attrs), if r.is_dir() { 0 } else { r.size }, r.written.max(r.created), go));
                    });
                    if r.is_err() && id == NONE { away.store(true, Relaxed); }
                    // `Volume::child` counts on it.
                    got.sort_by_cached_key(|g| fold(&names[g.0..g.1]).0);
                    seen.fetch_add(got.len(), Relaxed);
                    let mut next = Vec::new();
                    {
                        let mut v = vol.lock().unwrap();
                        for &(a, b, flags, size, landed, go) in &got {
                            let n = v.add(id, New { name: &names[a..b], flags, size, landed });
                            if go && n != NONE && !v.shut(n) { next.push((n, path.join(&names[a..b]))); }
                        }
                        v.holds(id, got.len() as u32);
                    }
                    let mut p = pile.lock().unwrap();
                    p.busy -= 1;
                    p.todo.append(&mut next);
                    more.notify_all();
                }
            };
            s.spawn(move || if threads < 4 { quietly(work) } else { work() });
        }
    });
    // One that was pulled out meanwhile has nothing in its folders any more.
    if stop.load(Relaxed) || away.load(Relaxed) || dir::each(Path::new(root), |_| {}).is_err() { return None; }
    let mut v = vol.into_inner().unwrap();
    v.finish();
    Some(v)
}

#[derive(Clone)]
pub struct Drive { pub root: String, pub label: String, pub free: u64, pub total: u64, pub spins: bool, pub fixed: bool }
/// Checks and pictures can be made in a small world of their own. Only `--still` ever sets this.
pub static WORLD: std::sync::OnceLock<Vec<Drive>> = std::sync::OnceLock::new();
/// The letters in use, and whether the drive stays in the PC. No disk is asked for that.
fn letters() -> impl Iterator<Item = (String, bool)> {
    use windows_sys::Win32::Storage::FileSystem::*;
    let mask = unsafe { GetLogicalDrives() };
    (0..26u32).filter(move |i| mask >> i & 1 == 1).map(|i| (format!("{}:\\", (b'A' + i as u8) as char), unsafe { GetDriveTypeW([65 + i as u16, 58, 92, 0].as_ptr()) } == 3))
}
pub fn drives() -> Vec<Drive> { WORLD.get().cloned().unwrap_or_else(|| letters().filter_map(|(root, fixed)| drive(root, fixed)).collect()) }
/// Which of these are not there any more. No disk is asked for that either.
pub fn gone(had: &[String]) -> Vec<String> { if WORLD.get().is_some() { return vec![]; } let now: Vec<String> = letters().map(|l| l.0).collect(); had.iter().filter(|r| !now.contains(r)).cloned().collect() }
/// Those that stay in the PC, came later or were locked before, and are not among `had`.
pub fn others(had: &[String]) -> Vec<Drive> { if WORLD.get().is_some() { return vec![]; } letters().filter(|l| l.1 && !had.contains(&l.0)).filter_map(|(root, fixed)| drive(root, fixed)).collect() }
fn drive(root: String, fixed: bool) -> Option<Drive> {
    use windows_sys::Win32::Storage::FileSystem::*;
    let w: Vec<u16> = root.encode_utf16().chain([0]).collect();
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    // Card readers without a card answer with an error and are left out.
    if unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, &mut total, &mut free) } == 0 { return None; }
    Some(Drive { spins: spins(&root), label: about(&root).0, root, free: avail, total, fixed })
}
/// The name of a disk, and the number it got when it was formatted. Nothing for what is no drive.
fn about(root: &str) -> (String, u32) {
    let w: Vec<u16> = root.encode_utf16().chain([0]).collect();
    let (mut label, mut no) = ([0u16; 64], 0);
    unsafe { windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW(w.as_ptr(), label.as_mut_ptr(), 64, &mut no, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0); }
    (String::from_utf16_lossy(&label[..label.iter().position(|&c| c == 0).unwrap_or(0)]), no)
}
pub fn serial(root: &str) -> u32 { about(root).1 }
fn spins(root: &str) -> bool {
    use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{Ioctl::*, IO::DeviceIoControl}};
    unsafe {
        let w: Vec<u16> = format!(r"\\.\{}", root.trim_end_matches('\\')).encode_utf16().chain([0]).collect();
        let h = CreateFileW(w.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE { return false; }
        let q = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceSeekPenaltyProperty, QueryType: PropertyStandardQuery, AdditionalParameters: [0] };
        let mut d: DEVICE_SEEK_PENALTY_DESCRIPTOR = std::mem::zeroed();
        let mut n = 0;
        let ok = DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, &q as *const _ as _, size_of_val(&q) as u32, &mut d as *mut _ as _, size_of_val(&d) as u32, &mut n, std::ptr::null_mut());
        CloseHandle(h);
        ok != 0 && d.IncursSeekPenalty
    }
}

/// Windows keeps a record of all that changes on a drive. Everybody may ask it which folders something happened in, though
/// not what: names are left out for those who are no administrators.
mod record {
    pub use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{Ioctl::*, IO::DeviceIoControl}};
    pub struct Open(pub HANDLE);
    impl Drop for Open { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }
    impl Open {
        pub fn new(path: &str, access: u32) -> Option<Open> {
            let w: Vec<u16> = path.encode_utf16().chain([0]).collect();
            let h = unsafe { CreateFileW(w.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, std::ptr::null_mut()) };
            (h != INVALID_HANDLE_VALUE).then_some(Open(h))
        }
        /// How many bytes came back.
        pub fn tell<Q, A>(&self, code: u32, q: &[Q], a: &mut [A]) -> Option<usize> {
            let mut n = 0;
            (unsafe { DeviceIoControl(self.0, code, q.as_ptr() as _, size_of_val(q) as u32, a.as_mut_ptr() as _, size_of_val(a) as u32, &mut n, std::ptr::null_mut()) } != 0).then_some(n as usize)
        }
    }
    pub fn of(root: &str) -> Option<(Open, USN_JOURNAL_DATA_V0)> {
        let h = Open::new(&format!(r"\\.\{}", root.get(..2).filter(|r| r.ends_with(':'))?), FILE_TRAVERSE | SYNCHRONIZE)?;
        let mut j = [unsafe { std::mem::zeroed::<USN_JOURNAL_DATA_V0>() }];
        h.tell::<u8, _>(FSCTL_QUERY_USN_JOURNAL, &[], &mut j)?;
        Some((h, j[0]))
    }
}
/// Which record this drive has, and how far it goes now. Zeros for a drive without one.
pub fn mark(root: &str) -> (u64, u64) { record::of(root).map_or((0, 0), |(_, j)| (j.UsnJournalID, j.NextUsn as u64)) }
/// How far the record goes now, the folders below `root` in which something changed after `old`, and those that were
/// somewhere else before. `None` when it does not go back that far, or so much changed that reading everything is as quick.
#[allow(clippy::type_complexity)]
pub fn since(root: &str, old: (u64, u64)) -> Option<((u64, u64), Vec<String>, HashSet<String>)> {
    use record::*;
    let (h, j) = of(root)?;
    let mut from = old.1 as i64;
    if j.UsnJournalID != old.0 || !(j.FirstUsn..=j.NextUsn).contains(&from) { return None; }
    let what = USN_REASON_DATA_OVERWRITE | USN_REASON_DATA_EXTEND | USN_REASON_DATA_TRUNCATION | USN_REASON_FILE_CREATE | USN_REASON_FILE_DELETE | USN_REASON_RENAME_OLD_NAME | USN_REASON_RENAME_NEW_NAME | USN_REASON_BASIC_INFO_CHANGE | USN_REASON_REPARSE_POINT_CHANGE | USN_REASON_HARD_LINK_CHANGE;
    // By their numbers, and whether they came from elsewhere.
    let mut dirs: HashMap<u64, bool> = HashMap::new();
    let mut buf = vec![0u64; 1 << 16];
    while from < j.NextUsn {
        let q = READ_USN_JOURNAL_DATA_V0 { StartUsn: from, ReasonMask: what, ReturnOnlyOnClose: 0, Timeout: 0, BytesToWaitFor: 0, UsnJournalID: old.0 };
        let n = h.tell(FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, &[q], &mut buf)?;
        let next = buf[0] as i64;
        if n < 8 || next <= from { break; }
        from = next;
        let mut at = 8;
        while at + size_of::<USN_RECORD_V2>() <= n {
            let r = unsafe { &*((buf.as_ptr() as *const u8).add(at) as *const USN_RECORD_V2) };
            if r.MajorVersion != 2 || r.RecordLength == 0 { return None; }
            dirs.entry(r.ParentFileReferenceNumber).or_default();
            if r.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
                if r.Reason & USN_REASON_RENAME_NEW_NAME != 0 { dirs.insert(r.FileReferenceNumber, true); } else if r.Reason & USN_REASON_FILE_CREATE != 0 { dirs.entry(r.FileReferenceNumber).or_default(); }
            }
            at += r.RecordLength as usize;
        }
        if dirs.len() > 20_000 { return None; }
    }
    // One that can't be opened is gone, which is noted for the folder it was in.
    let hint = Open::new(root, 0)?;
    let (mut folders, mut came, mut buf) = (vec![], HashSet::new(), vec![0u16; 1 << 15]);
    // The way to it, without the drive. A letter may also stand for a folder of another drive (`subst`), so `root` is asked as well.
    let mut way = |h| { let n = unsafe { GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, VOLUME_NAME_NONE) } as usize; String::from_utf16_lossy(buf.get(..n).unwrap_or(&[])) };
    let below = way(hint.0);
    let below = below.trim_end_matches('\\');
    for (id, new) in dirs {
        let mut d: FILE_ID_DESCRIPTOR = unsafe { std::mem::zeroed() };
        (d.dwSize, d.Type, d.Anonymous.FileId) = (size_of_val(&d) as u32, FileIdType, id as i64);
        let f = Open(unsafe { OpenFileById(hint.0, &d, 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, std::ptr::null(), FILE_FLAG_BACKUP_SEMANTICS) });
        if f.0 == INVALID_HANDLE_VALUE { continue; }
        let p = way(f.0);
        let Some(rel) = p.get(below.len()..).filter(|r| (r.is_empty() || r.starts_with('\\')) && p[..below.len()].eq_ignore_ascii_case(below)) else { continue };
        let rel = rel.trim_start_matches('\\').to_string();
        if new { came.insert(rel.clone()); }
        folders.push(rel);
    }
    Some(((old.0, j.NextUsn as u64), folders, came))
}
/// A drive that is listened to can't be taken out, so Windows tells the window `HOST` before, and that listener lets go.
struct Ear { root: PathBuf, on: isize, note: isize }
static EARS: Mutex<Vec<Ear>> = Mutex::new(Vec::new());
static SHUT: Mutex<Vec<(PathBuf, std::time::Instant)>> = Mutex::new(Vec::new());
static HOST: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
fn held<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn note(on: isize) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let host = HOST.load(SeqCst);
    if host == 0 { return 0; }
    unsafe {
        let d = DEV_BROADCAST_HANDLE { dbch_size: size_of::<DEV_BROADCAST_HANDLE>() as u32, dbch_devicetype: DBT_DEVTYP_HANDLE, dbch_handle: on as _, ..std::mem::zeroed() };
        RegisterDeviceNotificationW(host as _, &d as *const _ as _, DEVICE_NOTIFY_WINDOW_HANDLE) as isize
    }
}
/// From now on this window hears when a drive is to be taken out.
pub fn hear_of_ejects(host: isize) { HOST.store(host, SeqCst); for e in held(&EARS).iter_mut().filter(|e| e.note == 0) { e.note = note(e.on); } }
/// What listens to this folder now.
pub fn ears(root: &Path) -> Vec<isize> { held(&EARS).iter().filter(|e| e.root == root).map(|e| e.on).collect() }
fn shut(root: &Path) -> bool { let mut s = held(&SHUT); s.retain(|x| x.1 > std::time::Instant::now()); s.iter().any(|x| x.0 == root) }
/// Windows wants to take out the drive this handle is on. It is closed when this returns, and not opened again for a while.
pub fn let_go(on: isize) {
    let Some(root) = held(&EARS).iter().find(|e| e.on == on).map(|e| e.root.clone()) else { return };
    held(&SHUT).push((root, std::time::Instant::now() + std::time::Duration::from_secs(30)));
    for _ in 0..200 {
        // Held meanwhile, so that the number still means that handle.
        { let e = held(&EARS); if !e.iter().any(|e| e.on == on) { return; } unsafe { windows_sys::Win32::System::IO::CancelIoEx(on as _, std::ptr::null()); } }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
/// Calls `f` with the paths that changed anywhere below `root` and what happened to each, or with `None` when that can't be
/// said: too much at once, or the drive was away for a while. Goes on until `f` says no.
pub fn watch(root: &Path, mut f: impl FnMut(Option<Vec<(String, u8)>>) -> bool) {
    use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*};
    let w = dir::wide(root, "");
    let mut buf = vec![0u32; 1 << 18];
    for round in 0u32.. {
        while shut(root) { std::thread::sleep(std::time::Duration::from_secs(1)); }
        let h = unsafe { CreateFileW(w.as_ptr(), FILE_LIST_DIRECTORY, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, std::ptr::null_mut()) };
        if h == INVALID_HANDLE_VALUE {
            if !f(Some(vec![])) { return; }
            std::thread::sleep(std::time::Duration::from_secs(5));
            continue;
        }
        held(&EARS).push(Ear { root: root.into(), on: h as isize, note: note(h as isize) });
        let mut go = round == 0 || f(None);
        while go && !shut(root) {
            let mut n = 0u32;
            let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
            if unsafe { ReadDirectoryChangesW(h, buf.as_mut_ptr() as _, (buf.len() * 4) as u32, 1, what, &mut n, std::ptr::null_mut(), None) } == 0 { break; }
            if n == 0 { go = f(None); continue; }
            let mut out: HashMap<String, u8> = HashMap::new();
            let mut at = 0usize;
            loop {
                let (r, name) = unsafe {
                    let r = &*((buf.as_ptr() as *const u8).add(at) as *const FILE_NOTIFY_INFORMATION);
                    (r, std::slice::from_raw_parts(std::ptr::addr_of!(r.FileName) as *const u16, r.FileNameLength as usize / 2))
                };
                *out.entry(String::from_utf16_lossy(name)).or_default() |= match r.Action { FILE_ACTION_ADDED | FILE_ACTION_RENAMED_NEW_NAME => CAME, FILE_ACTION_REMOVED | FILE_ACTION_RENAMED_OLD_NAME => WENT, _ => 0 };
                if r.NextEntryOffset == 0 { break; }
                at += r.NextEntryOffset as usize;
            }
            go = f(Some(out.into_iter().collect()));
        }
        // Out of the list first: once it is closed, Windows may give its number to another.
        { let mut e = held(&EARS); if let Some(i) = e.iter().position(|e| e.on == h as isize) { let e = e.swap_remove(i); unsafe { if e.note != 0 { windows_sys::Win32::UI::WindowsAndMessaging::UnregisterDeviceNotification(e.note as _); } CloseHandle(h); } } }
        if !go { return; }
        // The drive went away. Perhaps it comes back.
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
