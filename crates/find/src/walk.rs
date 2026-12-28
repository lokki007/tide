//! Reading a whole drive with several threads, and hearing about what changes afterwards.
use crate::index::*;
use crate::dir;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::sync::{Condvar, Mutex};

struct Pile { todo: Vec<(u32, PathBuf)>, busy: usize }

/// `threads`: many for a solid-state drive, few for a disk with a moving head.
pub fn scan(root: &str, threads: usize, seen: &AtomicUsize, stop: &AtomicBool) -> Option<Volume> {
    let mut v = Volume::new(root);
    v.begin();
    let vol = Mutex::new(v);
    let pile = Mutex::new(Pile { todo: vec![(NONE, PathBuf::from(root))], busy: 0 });
    let more = Condvar::new();
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                // Few threads mean that nobody is waiting: then everything else on the PC comes first.
                if threads <= 4 { unsafe { use windows_sys::Win32::System::Threading::*; SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); } }
                let mut names = String::new();
                let mut got: Vec<(usize, u8, u64, u32, bool)> = Vec::new();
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
                    let _ = dir::each(&path, |r| {
                        let from = names.len();
                        names.extend(char::decode_utf16(r.name.iter().copied()).map(|c| c.unwrap_or('\u{fffd}')));
                        let name = &names[from..];
                        let go = r.is_dir() && !r.is_link();
                        got.push((names.len(), flags_for(name, r.is_dir(), r.attrs), if r.is_dir() { 0 } else { r.size }, r.written.max(r.created), go));
                    });
                    seen.fetch_add(got.len(), Relaxed);
                    let mut next = Vec::new();
                    {
                        let mut v = vol.lock().unwrap();
                        let mut a = 0;
                        for &(b, flags, size, landed, go) in &got {
                            let n = v.add(id, New { name: &names[a..b], flags, size, landed });
                            if go && n != NONE && !v.shut(n) { next.push((n, path.join(&names[a..b]))); }
                            a = b;
                        }
                        v.holds(id, got.len() as u32);
                    }
                    let mut p = pile.lock().unwrap();
                    p.busy -= 1;
                    p.todo.append(&mut next);
                    more.notify_all();
                }
            });
        }
    });
    if stop.load(Relaxed) { return None; }
    let mut v = vol.into_inner().unwrap();
    v.finish();
    Some(v)
}

#[derive(Clone)]
pub struct Drive { pub root: String, pub label: String, pub free: u64, pub total: u64, pub spins: bool, pub fixed: bool }
/// Checks and pictures can be made in a small world of their own. Only `--still` ever sets this.
pub static WORLD: std::sync::OnceLock<Vec<Drive>> = std::sync::OnceLock::new();
pub fn drives() -> Vec<Drive> {
    if let Some(w) = WORLD.get() { return w.clone(); }
    use windows_sys::Win32::Storage::FileSystem::*;
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask >> i & 1 == 0 { continue; }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let w: Vec<u16> = root.encode_utf16().chain([0]).collect();
        unsafe {
            let kind = GetDriveTypeW(w.as_ptr());
            let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
            // Card readers without a card answer with an error and are left out.
            if GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, &mut total, &mut free) == 0 { continue; }
            let mut label = [0u16; 64];
            GetVolumeInformationW(w.as_ptr(), label.as_mut_ptr(), 64, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0);
            let n = label.iter().position(|&c| c == 0).unwrap_or(0);
            out.push(Drive { spins: spins(&root), root, label: String::from_utf16_lossy(&label[..n]), free: avail, total, fixed: kind == 3 });
        }
    }
    out
}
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

/// Calls `f` with the paths that changed below `root`, or `None` when Windows lost count.
/// Returns when the drive goes away.
pub fn watch(root: &Path, deep: bool, mut f: impl FnMut(Option<Vec<String>>) -> bool) {
    use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*};
    unsafe {
        let w = dir::wide(root, "");
        let h = CreateFileW(w.as_ptr(), FILE_LIST_DIRECTORY, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE { return; }
        let mut buf = vec![0u32; 1 << 18];
        loop {
            let mut n = 0u32;
            let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
            if ReadDirectoryChangesW(h, buf.as_mut_ptr() as _, (buf.len() * 4) as u32, deep as i32, what, &mut n, std::ptr::null_mut(), None) == 0 { break; }
            if n == 0 { if !f(None) { break; } continue; }
            let mut out: Vec<String> = Vec::new();
            let base = buf.as_ptr() as *const u8;
            let mut at = 0usize;
            loop {
                let r = &*(base.add(at) as *const FILE_NOTIFY_INFORMATION);
                let name = std::slice::from_raw_parts(std::ptr::addr_of!(r.FileName) as *const u16, r.FileNameLength as usize / 2);
                let s = String::from_utf16_lossy(name);
                if out.last() != Some(&s) { out.push(s); }
                if r.NextEntryOffset == 0 { break; }
                at += r.NextEntryOffset as usize;
            }
            out.sort_unstable();
            out.dedup();
            if !f(Some(out)) { break; }
        }
        CloseHandle(h);
    }
}
