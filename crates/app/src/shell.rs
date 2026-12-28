//! What Windows itself does for files: icons, thumbnails, the right-click menu, copying, the bin.
use crate::{gfx::Pixels, work::Held};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::PropertiesSystem::{PDOPSTATUS, PDOPS_CANCELLED, PDOPS_RUNNING};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use tide_core::{rename::settled, seal::{laden, sweep, Arrivals, Naming, Seal, Since}};

pub fn wide(p: &Path) -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() }
/// Windows' shell can't be told this name: it drops a dot or a space at the end and would act on the neighbour that is
/// really called that, and half a sign it can't take at all.
pub fn slips(p: &Path) -> bool { p.to_str().is_none() || tide_core::dir::slippery(p) }
fn plain_names<'a>(v: impl IntoIterator<Item = &'a PathBuf>) -> std::result::Result<(), String> {
    match v.into_iter().find(|p| slips(p)) {
        None => Ok(()),
        Some(p) if p.to_str().is_none() => Err(format!("{} has a sign in its name that Windows can't read. Rename it first", file_name(p))),
        Some(p) => Err(format!("{} ends in a dot or a space, which Windows mixes up with other names. Rename it first", p.components().filter_map(|c| match c { std::path::Component::Normal(n) => Some(n.to_string_lossy()), _ => None }).find(|n| n.ends_with(['.', ' '])).unwrap_or_default())),
    }
}
/// The same for all that lies in these folders: Windows copies one that is called `a.` as if it were `a`, and doesn't say so.
/// Looked for only so long that nobody has to wait.
fn plain_inside(paths: &[PathBuf]) -> std::result::Result<(), String> {
    let t = Instant::now();
    let mut todo: Vec<PathBuf> = paths.iter().filter(|p| tide_core::dir::itself(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())).cloned().collect();
    while let Some(d) = todo.pop() {
        if t.elapsed().as_millis() > 400 { break; }
        for e in std::fs::read_dir(tide_core::dir::exact(&d)).into_iter().flatten().flatten() {
            let p = d.join(e.file_name());
            if e.file_name().to_string_lossy().ends_with(['.', ' ']) { return plain_names([&p]); }
            if e.file_type().is_ok_and(|t| t.is_dir()) { todo.push(p); }
        }
    }
    Ok(())
}
pub fn item(p: &Path) -> Result<IShellItem> {
    if slips(p) { return Err(E_INVALIDARG.into()); }
    // Windows itself accepts either slash, its shell only this one.
    let w = wide(Path::new(&p.to_string_lossy().replace('/', "\\")));
    unsafe { SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).or_else(|e| told(p, &w).ok_or(e)) }
}
/// Some folders show something else than what is in them: the one with the fonts has "Arial" and knows of no "arial.ttf".
/// Told that there is a file, and what kind, Windows doesn't ask the folder.
fn told(p: &Path, w: &[u16]) -> Option<IShellItem> {
    use std::os::windows::fs::MetadataExt;
    let m = tide_core::dir::itself(p).ok()?;
    let is = WIN32_FIND_DATAW { dwFileAttributes: m.file_attributes(), nFileSizeHigh: (m.len() >> 32) as u32, nFileSizeLow: m.len() as u32, ..Default::default() };
    unsafe {
        let c = CreateBindCtx(0).ok()?;
        c.RegisterObjectParam(w!("File System Bind Data"), &IFileSystemBindData::from(Told(is.into()))).ok()?;
        SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), &c).ok()
    }
}
#[implement(IFileSystemBindData)]
struct Told(std::cell::Cell<WIN32_FIND_DATAW>);
impl IFileSystemBindData_Impl for Told_Impl {
    fn SetFindData(&self, p: *const WIN32_FIND_DATAW) -> Result<()> { unsafe { self.0.set(p.read()) }; Ok(()) }
    fn GetFindData(&self, p: *mut WIN32_FIND_DATAW) -> Result<()> { unsafe { p.write(self.0.get()) }; Ok(()) }
}
/// The shell's own name for a thing, given back when nobody needs it.
struct PIDL(*mut ITEMIDLIST);
impl Drop for PIDL { fn drop(&mut self) { unsafe { CoTaskMemFree(Some(self.0 as _)) } } }
/// Files from any mix of folders, as one thing Windows can act on.
pub fn many(paths: &[PathBuf]) -> Result<IShellItemArray> {
    unsafe {
        let mut ids: Vec<*const ITEMIDLIST> = Vec::new();
        // The folder knows its files fifty times faster than Windows finds each of them by its whole path.
        let mut at: Option<(&Path, IShellFolder, PIDL)> = None;
        for p in paths {
            if let (Some(d), Some(n), false) = (p.parent(), p.file_name(), slips(p)) {
                if at.as_ref().is_none_or(|a| a.0 != d) { at = item(d).ok().and_then(|i| Some((d, i.BindToHandler(None, &BHID_SFObject).ok()?, PIDL(SHGetIDListFromObject(&i).ok()?)))); }
                if let Some((_, f, up)) = &at {
                    let mut id = PIDL(std::ptr::null_mut());
                    if f.ParseDisplayName(HWND::default(), None, PCWSTR(wide(Path::new(n)).as_ptr()), None, &mut id.0, std::ptr::null_mut()).is_ok() { ids.push(ILCombine(Some(up.0), Some(id.0))); continue; }
                }
            }
            if let Some(i) = item(p).ok().and_then(|i| SHGetIDListFromObject(&i).ok()) { ids.push(i); }
        }
        let r = if ids.is_empty() { Err(E_INVALIDARG.into()) } else { SHCreateShellItemArrayFromIDLists(&ids) };
        for i in ids { CoTaskMemFree(Some(i as _)); }
        r
    }
}
fn pixels(hb: HBITMAP) -> Option<Pixels> {
    unsafe {
        let mut b = BITMAP::default();
        let ok = GetObjectW(hb.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _)) != 0 && b.bmWidth > 0;
        let mut out = None;
        if ok {
            let (w, h) = (b.bmWidth, b.bmHeight.saturating_abs());
            // No picture on a screen is that large; a number like it is a mistake.
            if w as i64 * h as i64 > 100_000_000 { let _ = DeleteObject(hb.into()); return None; }
            let mut data = vec![0u8; w as usize * h as usize * 4];
            let mut i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let dc = GetDC(None);
            let n = GetDIBits(dc, hb, 0, h as u32, Some(data.as_mut_ptr() as _), &mut i, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            if n != 0 {
                // Old formats leave the see-through channel empty, which would make them invisible.
                if data.chunks_exact(4).all(|p| p[3] == 0) { data.chunks_exact_mut(4).for_each(|p| p[3] = 255); }
                out = Some(Pixels { w: w as u32, h: h as u32, data });
            }
        }
        let _ = DeleteObject(hb.into());
        out
    }
}
/// Whether drawing this file could make Windows ask another computer. A shortcut takes its picture from what
/// it points at, and that may be a stranger's server: only looking at a folder must never go there.
fn calls_out(p: &Path) -> bool {
    use tide_core::dir;
    if dir::leads_out(p) { return true; }
    // A stick says in a file of its own what its picture is, and that may be anywhere.
    if p.parent().is_none() { return dir::here(&p.join("autorun.inf")); }
    let read = || { use std::io::Read; let mut b = vec![]; std::fs::File::open(p).ok()?.take(1 << 20).read_to_end(&mut b).ok()?; (b.len() < 1 << 20).then_some(b) };
    match tide_core::kind::ext(&p.to_string_lossy()).to_lowercase().as_str() {
        "lnk" => read().is_none_or(|b| names_a_server(&b) || leads_on(&b)),
        "url" | "website" => read().is_none_or(|b| !plain_link(&b)),
        "library-ms" | "searchconnector-ms" | "search-ms" | "scf" | "appref-ms" | "theme" | "themepack" | "deskthemepack" | "pif" | "settingcontent-ms" | "diagcab" | "contact" | "group" => true,
        _ => false,
    }
}
/// Two separators in a row, of either kind and in either way of writing letters.
fn names_a_server(b: &[u8]) -> bool {
    let sep = |c: u8| c == b'\\' || c == b'/';
    b.windows(2).any(|w| sep(w[0]) && sep(w[1])) || b.windows(4).any(|w| sep(w[0]) && w[1] == 0 && sep(w[2]) && w[3] == 0)
}
/// The other way to write a server's name, or another file that may name one in its turn.
fn leads_on(b: &[u8]) -> bool {
    let low: Vec<u8> = b.iter().map(u8::to_ascii_lowercase).collect();
    [r"\unc\", ".lnk", ".url", ".website", ".library-ms", ".searchconnector-ms", ".search-ms", ".scf", ".appref-ms", ".theme"].iter().any(|t| {
        let wide: Vec<u8> = t.bytes().flat_map(|c| [c, 0]).collect();
        memchr::memmem::find(&low, t.as_bytes()).is_some() || memchr::memmem::find(&low, &wide).is_some()
    })
}
/// A web link with no picture of its own, or with one from a drive of this PC. Anything unusual is not plain.
fn plain_link(b: &[u8]) -> bool {
    let Ok(t) = std::str::from_utf8(b) else { return false };
    !t.contains('\0') && t.split(['\r', '\n']).filter_map(|l| l.split_once('=')).all(|(k, v)| match k.trim().to_ascii_lowercase().as_str() {
        "iconfile" => { let v = v.trim().as_bytes(); v.is_empty() || v.len() > 3 && v[0].is_ascii_alphabetic() && v[1] == b':' && (v[2] == b'\\' || v[2] == b'/') && !v.contains(&b'%') && !names_a_server(v) && !leads_on(v) && [&b".ico"[..], b".exe", b".dll", b".icl"].iter().any(|e| v.to_ascii_lowercase().ends_with(e)) && std::str::from_utf8(v).is_ok_and(|v| tide_core::dir::on_this_pc(Path::new(v))) }
        "url" | "baseurl" | "workingdirectory" => { let v = v.trim().to_ascii_lowercase(); v.starts_with("http://") || v.starts_with("https://") || k.trim().eq_ignore_ascii_case("workingdirectory") && !names_a_server(v.as_bytes()) && !v.contains('%') }
        _ => true,
    })
}
#[cfg(test)]
pub mod tests {
    use super::*;
    /// A folder of its own for a test, gone afterwards.
    pub struct Own(pub PathBuf);
    impl Own { pub fn new(n: &str) -> Own { Own::on(&std::env::temp_dir(), n) } pub fn on(at: &Path, n: &str) -> Own { let d = at.join(format!("tide-app-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); Own(unshort(d)) } pub fn put(&self, n: &str, b: &[u8]) -> PathBuf { let p = self.0.join(n); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(&p, b).unwrap(); p } }
    impl Drop for Own { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    /// The desktop nobody sees. Another program that is started for a check finds its name in TIDE_TEST_DESK.
    pub fn desk() -> String { std::env::var("TIDE_TEST_DESK").unwrap_or_else(|_| format!("tide-tests-{}", std::process::id())) }
    thread_local! { /// Called when something has just arrived.
        pub static BETWEEN: std::cell::RefCell<Option<Box<dyn Fn(&Path)>>> = const { std::cell::RefCell::new(None) }; }
    /// Runs the rest of this thread there, so that no question of Windows ever shows up on a screen.
    pub fn unseen() {
        use windows::Win32::System::{Ole::OleInitialize, StationsAndDesktops::*};
        // One for the whole program: it must not go away while a thread is on it.
        static DESK: OnceLock<usize> = OnceLock::new();
        unsafe {
            let d = *DESK.get_or_init(|| {
                let d = CreateDesktopW(&HSTRING::from(desk()), None, None, DESKTOP_CONTROL_FLAGS(0), 0x1000_0000, None).unwrap().0 as usize;
                std::thread::spawn(move || { let _ = SetThreadDesktop(HDESK(d as _)); loop { let _ = EnumWindows(Some(question), LPARAM(0)); std::thread::sleep(Duration::from_millis(100)); } });
                d
            });
            SetThreadDesktop(HDESK(d as _)).unwrap();
            let _ = OleInitialize(None);
        }
    }
    /// How often Windows has asked something here, which only one check at a time looks at. No check gives it a yes: the question is closed, and what it was about does not happen.
    static ASKED: AtomicU64 = AtomicU64::new(0);
    unsafe extern "system" fn question(h: HWND, _: LPARAM) -> BOOL {
        unsafe {
            let (mut c, mut p) = ([0u16; 32], 0);
            let n = GetClassNameW(h, &mut c) as usize;
            GetWindowThreadProcessId(h, Some(&mut p));
            if p == std::process::id() && IsWindowVisible(h).as_bool() && String::from_utf16_lossy(&c[..n]) == "#32770" { ASKED.fetch_add(1, Relaxed); let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); }
            true.into()
        }
    }
    // Says yes to every question of Windows, for a check that needs one answered.
    thread_local! { pub static YES: std::cell::Cell<FILEOPERATION_FLAGS> = const { std::cell::Cell::new(FILEOPERATION_FLAGS(0)) }; }
    /// Held by every check that uses the bin.
    pub fn quiet() -> std::sync::RwLockReadGuard<'static, ()> { ALONE.read().unwrap_or_else(|e| e.into_inner()) }
    /// For a check that changes what this whole program sees of Windows: its registry, or its drives.
    pub fn alone() -> std::sync::RwLockWriteGuard<'static, ()> { ALONE.write().unwrap_or_else(|e| e.into_inner()) }
    static ALONE: std::sync::RwLock<()> = std::sync::RwLock::new(());
    fn tree(d: &Path) -> Vec<String> {
        let (mut v, mut todo) = (vec![], vec![d.to_path_buf()]);
        while let Some(p) = todo.pop() { for e in std::fs::read_dir(&p).unwrap().flatten() { let p = e.path(); v.push(format!("{}{}", p.strip_prefix(d).unwrap().display(), if p.is_dir() { "\\" } else { "" })); if p.is_dir() { todo.push(p) } } }
        v.sort();
        v
    }
    /// Does it, takes it back, does it again and takes it back once more, and looks at the disk each time.
    fn round(d: &Path, op: Op, said: &str) -> Vec<String> {
        let before = tree(d);
        let (done, w) = run_op(0, op).unwrap();
        let after = tree(d);
        let done = done.unwrap_or_else(|| panic!("{said}: {w} {after:?}"));
        assert_eq!(done.said(), said);
        let (u, _) = run_op(0, Op::Undo(done)).unwrap();
        assert_eq!(tree(d), before, "{said}: undone");
        let u = u.unwrap();
        assert!(matches!(u, Done::Undone(..)) && u.said() == said);
        let (again, w) = run_op(0, Op::Undo(u)).unwrap();
        assert_eq!((tree(d), w), (after.clone(), format!("{said}, again")));
        let again = again.unwrap();
        assert!(!matches!(again, Done::Undone(..)) && again.said() == said, "{again:?}");
        run_op(0, Op::Undo(again)).unwrap();
        assert_eq!(tree(d), before, "{said}: undone twice");
        after
    }
    fn fakes() {
        fn unpack(p: &Path, at: &Path, tell: &dyn Fn(u64, u64), _: &AtomicBool) -> std::result::Result<PathBuf, String> { tell(1, 2); let to = tide_core::rename::free(at, "out", true, &tide_core::dir::here); std::fs::create_dir(&to).unwrap(); std::fs::copy(p, to.join("in.txt")).unwrap(); Ok(to) }
        fn pack(v: &[PathBuf], to: &Path, _: &dyn Fn(u64, u64), _: &AtomicBool) -> std::result::Result<(), String> { if to.exists() { return Err("there".into()); } std::fs::write(to, format!("{}", v.len())).unwrap(); Ok(()) }
        fn turn(p: &Path, right: bool) -> std::result::Result<(), String> { let n = std::fs::metadata(p).map_err(|e| words(&e))?.len(); std::fs::write(p, vec![0; if right { n + 1 } else { n - 1 } as usize]).unwrap(); Ok(()) }
        let _ = MAKERS.set(Makers { unpack, pack, turn });
    }
    #[test]
    fn everything_can_be_undone_and_done_again() {
        let _alone = quiet();
        unseen();
        fakes();
        let d = Own::new("round");
        let at = d.0.clone();
        let p = |n: &str| at.join(n);
        for n in ["a.txt", "b.png", r"sub\c.txt", r"sub\deep\a.txt", r"v1.2\x"] { d.put(n, n.as_bytes()); }
        let has = |v: &[String], n: &str| assert!(v.iter().any(|x| x == n), "{n} in {v:?}");
        let v = round(&at, Op::Copy2(vec![p("a.txt"), p("v1.2")]), "Made a copy of 2 files");
        for n in ["a (2).txt", r"v1.2 (2)\", r"v1.2 (2)\x"] { has(&v, n) }
        has(&round(&at, Op::Text(at.clone()), "Made New text file.txt"), "New text file.txt");
        has(&round(&at, Op::Folder(at.clone()), "Made New folder"), r"New folder\");
        has(&round(&at, Op::Gather(vec![p("a.txt"), p("sub")]), "Put 2 items into a new folder"), r"New folder\sub\deep\a.txt");
        // Two of one name from two folders, and one that lies in another one of them.
        let v = round(&at, Op::Gather(vec![p(r"sub\c.txt"), p("a.txt"), p(r"sub\deep\a.txt")]), "Put 3 files into a new folder");
        for n in [r"New folder\a.txt", r"New folder\a (2).txt", r"New folder\c.txt"] { has(&v, n) }
        has(&round(&at, Op::Gather(vec![p("sub"), p(r"sub\c.txt")]), "Put sub into a new folder"), r"New folder\sub\c.txt");
        let v = round(&at, Op::Sort(vec![(p("a.txt"), p(r"Text\Old\a.txt")), (p("b.png"), p(r"Pictures\b.png")), (p("gone.txt"), p(r"Text\g.txt"))]), "Sorted 2 files into 2 folders");
        for n in [r"Text\Old\a.txt", r"Pictures\b.png"] { has(&v, n) }
        has(&round(&at, Op::Unpack(p("a.txt")), "Unpacked a.txt"), r"out\in.txt");
        has(&round(&at, Op::Pack(vec![p("a.txt")], None), "Packed a.txt into a.zip"), "a.zip");
        has(&round(&at, Op::Pack(vec![p(r"sub\c.txt"), p(r"sub\deep")], None), "Packed 2 items into sub.zip"), r"sub\sub.zip");
        round(&at, Op::Turn(p("b.png"), true), "Turned b.png to the right");
        round(&at, Op::Turn(p("b.png"), false), "Turned b.png to the left");
        d.put("made.jpg", b"x");
        let (m, _) = run_op(0, Op::Made(vec![p("made.jpg"), p("not made.jpg")])).unwrap();
        run_op(0, Op::Undo(m.unwrap())).unwrap();
        assert!(!p("made.jpg").exists());
        round(&at, Op::Rename(p("a.txt"), "z.txt".into()), "Renamed a.txt to z.txt");
        // A folder and what lies in it: the order of the steps matters both ways.
        has(&round(&at, Op::Renames(vec![(p("sub"), "Sub 2".into()), (p(r"sub\c.txt"), "d.txt".into()), (p(r"sub\deep"), "deeper".into())]), "Renamed 3 items"), r"Sub 2\d.txt");
        round(&at, Op::Bin(vec![p("a.txt"), p("sub")]), "Moved 2 items to the Recycle Bin");
        round(&at, Op::Put(vec![p("a.txt")], p("sub"), true), "Moved a.txt to sub");
        round(&at, Op::Put(vec![p("a.txt"), p("b.png")], p("sub"), false), "Copied 2 files to sub");
        assert!(flows().iter().all(|f| !f.what.contains("sub")), "nothing is left in the list");
    }
    #[test]
    fn what_was_added_since_is_never_lost() {
        let _alone = quiet();
        unseen();
        let d = Own::new("since");
        let (a, b) = (d.put("a.txt", b"a"), d.put("b.txt", b"b"));
        // Written in since: to the bin, not away.
        let (t, _) = run_op(0, Op::Text(d.0.clone())).unwrap();
        let t = t.unwrap();
        let p = t.to_name().unwrap().clone();
        std::fs::write(&p, "words").unwrap();
        let (u, _) = run_op(0, Op::Undo(t)).unwrap();
        assert!(!p.exists());
        run_op(0, Op::Undo(u.unwrap())).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"words");
        std::fs::remove_file(&p).unwrap();
        // Something else in the new folder: that and the folder stay.
        let (g, _) = run_op(0, Op::Gather(vec![a.clone(), b.clone()])).unwrap();
        let g = g.unwrap();
        let new = g.to_name().unwrap().clone();
        assert_eq!(g.shows().as_ref(), Some(&new));
        std::fs::write(new.join("mine.txt"), "m").unwrap();
        let (u, _) = run_op(0, Op::Undo(g)).unwrap();
        assert!(a.exists() && b.exists() && new.join("mine.txt").exists());
        run_op(0, Op::Undo(u.unwrap())).unwrap();
        assert!(!a.exists() && new.join("a.txt").exists() && new.join("mine.txt").exists());
        // Something is in the way: nothing is half undone.
        std::fs::rename(new.join("a.txt"), &a).unwrap();
        let (s, _) = run_op(0, Op::Sort(vec![(a.clone(), d.0.join(r"x\a.txt"))])).unwrap();
        std::fs::write(&a, "other").unwrap();
        let s = s.unwrap();
        assert!(run_op(0, Op::Undo(s.clone())).is_err() && s.stays());
        assert_eq!((std::fs::read(&a).unwrap(), std::fs::read(d.0.join(r"x\a.txt")).unwrap()), (b"other".to_vec(), b"a".to_vec()));
    }
    #[test]
    fn undo_says_what_it_did() {
        let _alone = quiet();
        unseen();
        fakes();
        let d = Own::new("honest");
        let (a, b) = (d.put("a.txt", b"a"), d.put("b.txt", b"b"));
        // A folder that was unpacked and worked in since goes to the bin, and that is said.
        let (o, _) = run_op(0, Op::Unpack(a.clone())).unwrap();
        d.put(r"out\mine.txt", b"mine");
        let (u, w) = run_op(0, Op::Undo(o.unwrap())).unwrap();
        assert_eq!(w, "Undone. In the Recycle Bin now: out");
        run_op(0, Op::Undo(u.unwrap())).unwrap();
        assert!(d.0.join(r"out\mine.txt").exists());
        // Only one of two finds its place free.
        let (s, _) = run_op(0, Op::Sort(vec![(a.clone(), d.0.join(r"x\a.txt")), (b.clone(), d.0.join(r"x\b.txt"))])).unwrap();
        std::fs::write(&a, "other").unwrap();
        let (_, w) = run_op(0, Op::Undo(s.unwrap())).unwrap();
        assert_eq!(w, "1 of 2 undone. Something else has the other names now");
        assert!(b.exists() && std::fs::read(&a).unwrap() == b"other" && d.0.join(r"x\a.txt").exists());
    }
    #[test]
    fn undo_never_touches_another_file_of_that_name() {
        let _alone = quiet();
        unseen();
        fakes();
        let d = Own::new("another");
        let p = |n: &str| d.0.join(n);
        // Moved aside elsewhere, and something different put in its place.
        let swap = |n: &str| { let _ = std::fs::remove_file(p("aside")); std::fs::rename(p(n), p("aside")).unwrap(); std::fs::write(p(n), "other").unwrap(); };
        let kept = |n: &str, r: Out| { assert!(r.is_err(), "{r:?}"); assert_eq!(std::fs::read(p(n)).unwrap(), b"other"); std::fs::remove_file(p(n)).unwrap(); };
        for n in ["a.txt", "b.png", "c.txt", "e.txt"] { d.put(n, b"mine"); }
        d.put(r"sub\x", b"x");
        let go = |op| run_op(0, op).unwrap().0.unwrap();
        let u = go(Op::Rename(p("a.txt"), "z.txt".into())); swap("z.txt"); kept("z.txt", run_op(0, Op::Undo(u)));
        let u = go(Op::Turn(p("b.png"), true)); swap("b.png"); kept("b.png", run_op(0, Op::Undo(u)));
        let u = go(Op::Put(vec![p("c.txt")], p("sub"), false)); swap(r"sub\c.txt"); kept(r"sub\c.txt", run_op(0, Op::Undo(u)));
        let u = go(Op::Put(vec![p("c.txt")], p("sub"), true)); swap(r"sub\c.txt"); kept(r"sub\c.txt", run_op(0, Op::Undo(u)));
        let u = go(Op::Renames(vec![(p("sub"), "new".into()), (p(r"sub\x"), "y".into())])); swap(r"new\y"); kept(r"new\y", run_op(0, Op::Undo(u)));
        let u = go(Op::Text(d.0.clone())); swap("New text file.txt"); kept("New text file.txt", run_op(0, Op::Undo(u)));
        // The same for doing it again.
        let u = go(Op::Undo(go(Op::Rename(p("e.txt"), "f.txt".into())))); swap("e.txt"); kept("e.txt", run_op(0, Op::Undo(u)));
        // Written in since is still the same file. Only turning a picture back would undo more than was asked.
        d.put("g.png", b"mine");
        let u = go(Op::Turn(p("g.png"), true));
        std::fs::write(p("g.png"), "drawn on").unwrap();
        assert!(run_op(0, Op::Undo(u)).is_err() && std::fs::read(p("g.png")).unwrap() == b"drawn on");
        let u = go(Op::Rename(p("g.png"), "h.png".into()));
        std::fs::write(p("h.png"), "more").unwrap();
        run_op(0, Op::Undo(u)).unwrap();
        assert_eq!(std::fs::read(p("g.png")).unwrap(), b"more");
        // Deleted twice under one name: the first one comes back, not the latest.
        d.put("i.txt", b"first");
        let u = go(Op::Bin(vec![p("i.txt")]));
        d.put("i.txt", b"second");
        go(Op::Bin(vec![p("i.txt")]));
        let u = go(Op::Undo(u));
        assert_eq!(std::fs::read(p("i.txt")).unwrap(), b"first");
        // That one is no longer in the bin: nothing else is put back for it.
        let Done::Undone(was, _) = u else { panic!() };
        std::fs::remove_file(p("i.txt")).unwrap();
        assert!(run_op(0, Op::Undo(*was)).is_err() && !p("i.txt").exists());
    }
    #[test]
    fn what_lies_beside_the_contents_is_never_lost() {
        let _alone = quiet();
        unseen();
        let d = Own::new("beside");
        let note = |p: &Path| std::fs::write(format!("{}:note", p.display()), "kept").unwrap();
        let read = |p: &Path| std::fs::read(format!("{}:note", p.display())).unwrap_or_default();
        for op in [Op::Text(d.0.clone()), Op::Folder(d.0.clone())] {
            let made = run_op(0, op).unwrap().0.unwrap();
            let p = made.to_name().unwrap().clone();
            note(&p);
            let u = run_op(0, Op::Undo(made)).unwrap().0.unwrap();
            assert!(!p.exists());
            run_op(0, Op::Undo(u)).unwrap();
            assert_eq!(read(&p), b"kept");
        }
        // An empty folder that joins one of its name stays when it holds more than files.
        std::fs::create_dir_all(d.0.join(r"to\in")).unwrap();
        std::fs::create_dir_all(d.0.join("in")).unwrap();
        note(&d.0.join("in"));
        let _ = run_op(0, Op::Put(vec![d.0.join("in")], d.0.join("to"), true));
        assert_eq!(read(&d.0.join("in")), b"kept");
    }
    #[test]
    fn odd_spellings_and_broken_signs() {
        use std::os::windows::ffi::OsStringExt;
        let _alone = quiet();
        unseen();
        let d = Own::new("odd");
        let a = d.put("a.txt", b"a");
        std::fs::create_dir(d.0.join("to")).unwrap();
        let to = PathBuf::from(format!("{}/to/", d.0.display()).replace('\\', "/"));
        for moving in [false, true] {
            let (u, w) = run_op(0, Op::Put(vec![a.clone()], to.clone(), moving)).unwrap();
            assert!(w.ends_with("to to"), "{w}");
            run_op(0, Op::Undo(u.unwrap())).unwrap();
            assert!(a.exists() && !d.0.join(r"to\a.txt").exists());
        }
        // Half a sign, and a file that is called what such a name looks like.
        let half = d.0.join(std::ffi::OsString::from_wide(&[0xd800, 0x41]));
        let like = d.put("\u{fffd}A", b"other");
        std::fs::write(&half, "half").unwrap();
        for op in [Op::Bin(vec![half.clone()]), Op::Put(vec![half.clone()], d.0.join("to"), true), Op::Copy2(vec![half.clone()])] { assert!(run_op(0, op).is_err()); }
        let (u, _) = run_op(0, Op::Renames(vec![(half.clone(), "01".into()), (a.clone(), "02".into())])).unwrap();
        assert!(std::fs::read(d.0.join("01")).unwrap() == b"half" && std::fs::read(&like).unwrap() == b"other");
        run_op(0, Op::Undo(u.unwrap())).unwrap();
        assert!(half.exists() && a.exists());
        std::fs::remove_file(&half).unwrap();
        // The same where the name looks like a short one, which is asked for its whole name first.
        let half = d.0.join(std::ffi::OsString::from_wide(&[0xd800, 0x7e, 0x31]));
        let like = [d.put("\u{fffd}~1", b"other"), d.put("b~1", b"other")];
        let dot = d.0.join("b~1.");
        for p in [&half, &dot] {
            std::fs::write(tide_core::dir::exact(p), "odd").unwrap();
            assert_eq!(&unshort(p.clone()), p);
            for op in [Op::Bin(vec![p.clone()]), Op::Put(vec![p.clone()], d.0.join("to"), true), Op::Copy2(vec![p.clone()])] { assert!(run_op(0, op).is_err()); }
            assert!(tide_core::dir::here(p) && like.iter().all(|l| std::fs::read(l).unwrap() == b"other"));
            std::fs::remove_file(tide_core::dir::exact(p)).unwrap();
        }
    }
    #[test]
    fn a_part_that_was_done_again_is_said_to_be_a_part() {
        let _alone = quiet();
        unseen();
        let d = Own::new("part");
        let (a, b) = (d.put("a.txt", b"a"), d.put("b.txt", b"b"));
        std::fs::create_dir(d.0.join("to")).unwrap();
        let u = run_op(0, Op::Put(vec![a.clone(), b.clone()], d.0.join("to"), true)).unwrap().0.unwrap();
        let u = run_op(0, Op::Undo(u)).unwrap().0.unwrap();
        d.put(r"to\a.txt", b"other");
        assert_eq!(run_op(0, Op::Undo(u)).unwrap().1, "1 of 2 done again. Something else has the other names now");
        assert!(a.exists() && !b.exists());
    }
    fn short(p: &Path) -> bool {
        let mut b = [0u16; 1024];
        let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(&HSTRING::from(tide_core::dir::exact(p).as_os_str()), Some(&mut b)) } as usize;
        String::from_utf16_lossy(&b[..n]).contains('~')
    }
    #[test]
    fn the_longest_names_are_copied_and_undone_too() {
        let _alone = quiet();
        unseen();
        let d = Own::new("long");
        let p = d.0.join(format!("{}.txt", "n".repeat(245)));
        std::fs::write(tide_core::dir::exact(&p), "x").unwrap();
        std::fs::create_dir(d.0.join("to")).unwrap();
        // On a drive that gives no second, short names, and on a PC where long paths are switched on, so that nobody uses those,
        // Windows can't take such a name into the Recycle Bin. It asks, nobody here says yes, and nothing may be lost or called undone.
        windows::core::link!("ntdll.dll" "system" fn RtlAreLongPathsEnabled() -> u8);
        if !short(&p) || unsafe { RtlAreLongPathsEnabled() } != 0 {
            let done = run_op(0, Op::Copy2(vec![p.clone()])).unwrap().0.unwrap();
            let after = tree(&d.0);
            assert_eq!(run_op(0, Op::Undo(done)).unwrap_err(), "Nothing was deleted");
            assert_eq!((tree(&d.0), after.len()), (after.clone(), 3));
            round(&d.0, Op::Put(vec![p.clone()], d.0.join("to"), true), &format!("Moved {} to to", file_name(&p)));
            return;
        }
        round(&d.0, Op::Copy2(vec![p.clone()]), &format!("Made a copy of {}", file_name(&p)));
        round(&d.0, Op::Put(vec![p.clone()], d.0.join("to"), false), &format!("Copied {} to to", file_name(&p)));
        round(&d.0, Op::Put(vec![p.clone()], d.0.join("to"), true), &format!("Moved {} to to", file_name(&p)));
        round(&d.0, Op::Bin(vec![p.clone()]), &format!("Moved {} to the Recycle Bin", file_name(&p)));
    }
    #[test]
    fn sorting_never_writes_over_and_passes_what_is_in_use() {
        use std::os::windows::fs::OpenOptionsExt;
        let _alone = quiet();
        unseen();
        let d = Own::new("sorting");
        let (a, b, c) = (d.put("a.txt", b"new"), d.put("b.txt", b"b"), d.put("c.txt", b"c"));
        d.put(r"to\a.txt", b"old");
        let used = std::fs::OpenOptions::new().read(true).share_mode(1).open(&b).unwrap();
        let to = d.0.join("to");
        let (done, w) = run_op(0, Op::Sort(vec![(a.clone(), to.join("a.txt")), (b.clone(), d.0.join(r"none\b.txt")), (c.clone(), to.join("c.txt"))])).unwrap();
        assert_eq!(w, "2 of 3 sorted, the rest are in use");
        assert!(std::fs::read(to.join("a.txt")).unwrap() == b"old" && b.exists() && to.join("c.txt").exists() && !d.0.join("none").exists(), "{:?}", tree(&d.0));
        run_op(0, Op::Undo(done.unwrap())).unwrap();
        assert!(std::fs::read(&a).unwrap() == b"new" && c.exists());
        assert!(run_op(0, Op::Sort(vec![(b.clone(), d.0.join(r"none\b.txt"))])).is_err() && !d.0.join("none").exists());
        drop(used);
        for bad in [PathBuf::from(r"x\y.txt"), d.0.join(r"con\y.txt"), d.0.join("y ")] { assert!(run_op(0, Op::Sort(vec![(b.clone(), bad)])).is_err()); }
        assert_eq!(tree(&d.0), ["a.txt", "b.txt", "c.txt", r"to\", r"to\a.txt"]);
    }
    fn large(d: &Own, n: &str, mb: usize) -> PathBuf { use std::io::Write; let p = d.put(n, b""); let mut f = std::fs::File::create(&p).unwrap(); let b: Vec<u8> = (0..1u32 << 20).map(|i| (i.wrapping_mul(2_654_435_761) >> 21) as u8).collect(); for _ in 0..mb { f.write_all(&b).unwrap(); } p }
    /// A check that fails while something is held must not hang.
    struct Free(u64);
    impl Drop for Free { fn drop(&mut self) { hold(self.0, false); } }
    /// Runs it, and `then` as soon as so many bytes have arrived. Gives back what came of it.
    fn while_at(op: Op, what: &str, bytes: u64, then: impl FnOnce(&Flow) + Send) -> Out {
        std::thread::scope(|s| {
            let t = s.spawn(move || { unseen(); run_op(0, op) });
            let mut then = Some(then);
            while !t.is_finished() { if let Some(f) = flows().into_iter().find(|f| f.what == what && f.done >= bytes) { if let Some(t) = then.take() { let _free = Free(f.id); t(&f) } } std::thread::yield_now(); }
            assert!(then.is_none(), "it was over before it could be tried");
            t.join().unwrap()
        })
    }
    fn at_all(id: u64) -> bool { flows().iter().any(|f| f.id == id) }
    fn at(id: u64) -> Flow { flows().into_iter().find(|f| f.id == id).unwrap() }
    #[test]
    fn a_large_copy_is_held_and_stopped() {
        let _alone = quiet();
        unseen();
        let d = Own::new("held");
        large(&d, r"in\big.bin", 400);
        d.put(r"in\a.txt", b"a");
        d.put(r"in\z.txt", b"z");
        std::fs::create_dir(d.0.join("to")).unwrap();
        let op = || Op::Put(vec![d.0.join("in")], d.0.join("to"), false);
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        // Held in the middle of the file, and then it goes on to the end.
        let (done, _) = while_at(op(), "Copying in to to", 20 << 20, |f| {
            hold(f.id, true);
            wait(100);
            let a = at(f.id);
            wait(400);
            let b = at(f.id);
            assert!(a.paused && a.done == b.done && a.done < a.all && b.worked == a.worked, "{a:?} {b:?}");
            assert_eq!(a.all, (400 << 20) + 2);
            hold(f.id, false);
        }).unwrap();
        assert_eq!(std::fs::metadata(d.0.join(r"to\in\big.bin")).unwrap().len(), 400 << 20);
        run_op(0, Op::Undo(done.unwrap())).unwrap();
        // Stopped while held: no half file, and what was there can be undone.
        let (done, w) = while_at(op(), "Copying in to to", 20 << 20, |f| { hold(f.id, true); wait(50); assert!(cancel(f.id)); }).unwrap();
        assert_eq!((w.as_str(), tree(&d.0.join("to"))), ("Stopped. What was copied by then is in to", vec![r"in\".to_string(), r"in\a.txt".into()]));
        let (u, _) = run_op(0, Op::Undo(done.unwrap())).unwrap();
        assert!(tree(&d.0.join("to")).is_empty());
        run_op(0, Op::Undo(u.unwrap())).unwrap();
        assert_eq!(tree(&d.0.join("to")), [r"in\", r"in\a.txt"]);
        assert!(!cancel(u64::MAX));
        // An older file that is being written over: stopping waits for the end of it, or both would be lost.
        let old = d.put(r"over\big.bin", b"old");
        std::thread::scope(|s| {
            let l = going(0, "over".into(), true);
            let l2 = l.clone();
            s.spawn(move || { while l2.done.load(Relaxed) < 20 << 20 && at_all(l2.id) { std::thread::yield_now(); } assert!(cancel(l2.id)); });
            engine(0, &l, FOF_NOCONFIRMATION, None, |f| unsafe { f.CopyItem(&item(&d.0.join(r"in\big.bin"))?, &item(&d.0.join("over"))?, None, None)?; f.CopyItem(&item(&d.0.join(r"in\a.txt"))?, &item(&d.0.join("over"))?, None, None) }).unwrap();
        });
        assert_eq!((std::fs::metadata(&old).unwrap().len(), tree(&d.0.join("over"))), (400 << 20, vec!["big.bin".to_string()]), "the file is whole, the next one was not begun");
    }
    #[test]
    fn a_stopped_move_to_another_drive_can_be_undone() {
        let _alone = quiet();
        unseen();
        let d = Own::new("near");
        let far = Own::on(&Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\target").canonicalize().map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))).unwrap(), "far");
        if d.0.components().next() == far.0.components().next() { println!("only one drive here: not tried"); return; }
        for n in [r"in\a\one.txt", r"in\a\two.txt", r"in\b.txt", r"in\z\last.txt"] { d.put(n, n.as_bytes()); }
        large(&d, r"in\m.bin", 400);
        let before = tree(&d.0);
        // Folders come after the files beside them, so this stops with b.txt over there and all the rest still here.
        let (done, w) = while_at(Op::Put(vec![d.0.join("in")], far.0.clone(), true), &format!("Moving in to {}", file_name(&far.0)), 20 << 20, |f| assert!(cancel(f.id))).unwrap();
        assert!(w.starts_with("Stopped. What was moved by then"), "{w}");
        assert_eq!(tree(&far.0), [r"in\", r"in\b.txt"]);
        assert!(d.0.join(r"in\m.bin").exists() && !d.0.join(r"in\b.txt").exists());
        let (u, _) = run_op(0, Op::Undo(done.unwrap())).unwrap();
        assert!(tree(&far.0).is_empty() && tree(&d.0) == before, "{:?}", tree(&far.0));
        let (again, _) = run_op(0, Op::Undo(u.unwrap())).unwrap();
        assert_eq!(tree(&far.0), [r"in\", r"in\b.txt"]);
        run_op(0, Op::Undo(again.unwrap())).unwrap();
        assert!(tree(&d.0) == before);
        // The whole of it, there and back.
        round(&d.0, Op::Put(vec![d.0.join("in")], far.0.clone(), true), &format!("Moved in to {}", file_name(&far.0)));
    }
    #[test]
    fn where_there_is_no_bin_windows_asks_first() {
        use windows::Win32::Storage::FileSystem::*;
        // In a program of its own, with nothing else going on.
        if std::env::var_os("TIDE_TEST_NOBIN").is_none() {
            let _alone = alone();
            let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "shell::tests::where_there_is_no_bin_windows_asks_first", "--nocapture"]).env("TIDE_TEST_NOBIN", "1").output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            return;
        }
        unseen();
        let d = Own::new("nobin");
        let a = d.put("a.txt", b"a");
        // A letter for this folder: such a drive has no bin.
        let Some(l) = (b'H'..=b'Z').rev().map(|l| format!("{}:", l as char)).find(|l| !Path::new(&format!("{l}\\")).exists()) else { return };
        let (l16, d16) = (HSTRING::from(l.as_str()), HSTRING::from(d.0.as_os_str()));
        unsafe { DefineDosDeviceW(DEFINE_DOS_DEVICE_FLAGS(0), &l16, &d16).unwrap(); }
        let r = run_op(0, Op::Bin(vec![PathBuf::from(format!("{l}\\a.txt"))]));
        unsafe { let _ = DefineDosDeviceW(DDD_REMOVE_DEFINITION, &l16, &d16); }
        assert!(ASKED.load(Relaxed) > 0 && a.exists(), "{r:?}");
        assert_eq!(r.unwrap_err(), "Nothing was deleted");
    }
    #[test]
    fn what_somebody_else_took_was_not_deleted_here() {
        let d = Own::new("took");
        let (here, a, b, c) = (d.put("here.txt", b"x"), d.0.join("A.txt"), d.0.join("b.txt"), d.0.join("c.txt"));
        let low = |p: &Path| p.to_string_lossy().to_lowercase();
        let all = || vec![here.clone(), a.clone(), b.clone(), c.clone()];
        let log = std::collections::HashMap::from([(low(&a), PathBuf::from("bin"))]);
        let lost = std::collections::HashSet::from([low(&b)]);
        assert_eq!(went(all(), &log, &lost, true), (vec![(a.clone(), Some("bin".into())), (b.clone(), None)], 1), "nobody deleted c");
        assert_eq!(went(all(), &Default::default(), &Default::default(), false), (vec![], 1));
        assert_eq!(went(all(), &Default::default(), &Default::default(), true).0.len(), 3, "a drive that doesn't tell");
    }
    #[test]
    fn a_name_windows_mixes_up_stops_it_before_it_begins() {
        let _alone = quiet();
        unseen();
        let d = Own::new("dots");
        let p = |n: &str| d.0.join(n);
        d.put(r"from\sub\ok.txt", b"ok");
        d.put(r"to\sub\ok2.txt", b"ok");
        let odd = p(r"from\sub\same.");
        std::fs::write(tide_core::dir::exact(&odd), "odd").unwrap();
        d.put(r"from\sub\same", b"plain");
        let no = "same. ends in a dot or a space, which Windows mixes up with other names. Rename it first";
        // Joined with a folder of that name, copied as a whole, and doubled.
        for op in [Op::Put(vec![p(r"from\sub")], p("to"), true), Op::Put(vec![p("from")], p("to"), false), Op::Copy2(vec![p("from")])] { let r = run_op(0, op).unwrap_err(); assert_eq!(r, no); }
        assert_eq!(tree(&p("to")), [r"sub\", r"sub\ok2.txt"]);
        // On one drive a folder just goes elsewhere, and comes back.
        let (u, _) = run_op(0, Op::Put(vec![p("from")], p("to"), true)).unwrap();
        run_op(0, Op::Undo(u.unwrap())).unwrap();
        assert_eq!(std::fs::read(tide_core::dir::exact(&odd)).unwrap(), b"odd");
        for bad in ["x.", "x ", "a:b", ""] { assert!(run_op(0, Op::Renames(vec![(p(r"from\sub\ok.txt"), "fine".into()), (p(r"from\sub\same"), bad.into())])).is_err(), "{bad:?}"); }
        assert!(p(r"from\sub\ok.txt").exists() && p(r"from\sub\same").exists());
        std::fs::remove_file(tide_core::dir::exact(&odd)).unwrap();
    }
    #[test]
    fn undo_finds_a_way_back_or_says_why_not() {
        let _alone = quiet();
        unseen();
        let d = Own::new("wayback");
        let a = d.put("a.txt", b"mine");
        let (u, _) = run_op(0, Op::Bin(vec![a.clone()])).unwrap();
        std::fs::write(&a, "other").unwrap();
        let u = u.unwrap();
        assert_eq!(run_op(0, Op::Undo(u.clone())).unwrap_err(), "Something else has that name now. It is still in the Recycle Bin");
        std::fs::remove_file(&a).unwrap();
        run_op(0, Op::Undo(u)).unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), b"mine");
        // The folder it came from was deleted since.
        let b = d.put(r"old\b.txt", b"b");
        std::fs::create_dir(d.0.join("new")).unwrap();
        let (u, _) = run_op(0, Op::Put(vec![b.clone()], d.0.join("new"), true)).unwrap();
        std::fs::remove_dir(d.0.join("old")).unwrap();
        run_op(0, Op::Undo(u.unwrap())).unwrap();
        assert_eq!(std::fs::read(&b).unwrap(), b"b");
    }
    #[test]
    fn two_folders_of_one_name_from_two_places() {
        let _alone = quiet();
        unseen();
        let d = Own::new("rivals");
        let p = |n: &str| d.0.join(n);
        for n in [r"First\Sub\a.txt", r"First\Sub\In\x.txt", r"Second\sub\b.txt", r"Second\sub\In\y.txt"] { d.put(n, n.as_bytes()); }
        std::fs::create_dir(p("Out")).unwrap();
        for moving in [true, false] {
            let said = if moving { "Moved 2 items to Out" } else { "Copied 2 items to Out" };
            let v = round(&d.0, Op::Put(vec![p(r"First\Sub"), p(r"Second\sub")], p("Out"), moving), said);
            for n in ["a.txt", "b.txt", r"In\x.txt", r"In\y.txt"] { assert!(v.iter().any(|x| x.eq_ignore_ascii_case(&format!(r"Out\Sub\{n}"))), "{n} in {v:?}"); }
        }
        for n in [r"First\Sub\a.txt", r"Second\sub\In\y.txt"] { assert_eq!(std::fs::read(p(n)).unwrap(), n.as_bytes()); }
    }
    #[test]
    fn a_file_never_goes_back_to_somebody_elses_place() {
        let _alone = quiet();
        unseen();
        let d = Own::new("replaced");
        let p = |n: &str| d.0.join(n);
        std::fs::create_dir(p("Out")).unwrap();
        let two = |n: &str| vec![d.put(&format!(r"First\{n}"), b"first"), d.put(&format!(r"Second\{n}"), b"the second")];
        YES.with(|y| y.set(FOF_NOCONFIRMATION));
        let (u, w) = run_op(0, Op::Put(two("a.txt"), p("Out"), true)).unwrap();
        assert_eq!(w, "a.txt moved to Out. Something was replaced, so it can't be undone");
        assert!(matches!(u.as_ref().unwrap().bare(), Done::Fixed(..)) && run_op(0, Op::Undo(u.unwrap())).is_err());
        assert_eq!(tree(&d.0), [r"First\", r"Out\", r"Out\a.txt", r"Second\"]);
        // Whoever follows the one that is there still finds it, and nobody follows the one that is not.
        let (u, _) = run_op(0, Op::Put([two("d.txt"), vec![d.put(r"First\e.txt", b"e")]].concat(), p("Out"), true)).unwrap();
        assert_eq!(u.unwrap().went(), [(p(r"First\d.txt"), None), (p(r"Second\d.txt"), Some(p(r"Out\d.txt"))), (p(r"First\e.txt"), Some(p(r"Out\e.txt")))]);
        // What was replaced is no more, and nobody takes the new one for it, whether it was moved or copied there.
        for moving in [false, true] {
            let (u, w) = run_op(0, Op::Put(vec![d.put(r"New\e.txt", b"new"), d.put(r"New\f.txt", b"f")], p("Out"), moving)).unwrap();
            let u = u.unwrap();
            assert!(w.ends_with("can't be undone") && std::fs::read(p(r"Out\e.txt")).unwrap() == b"new", "{w}");
            assert_eq!((u.over(), u.went()[0].clone()), (&[p(r"Out\e.txt")][..], (p(r"Out\e.txt"), None)));
            assert!(u.trail()[0].1.as_ref().is_some_and(|b| b.starts_with(r"C:\$Recycle.Bin")) && u.trail().len() == if moving { 3 } else { 1 });
            std::fs::remove_file(p(r"Out\f.txt")).unwrap();
        }
        // And what was done before with the old one is not taken back with the new one, which can have the same number.
        for moving in [false, true] {
            let (u, _) = run_op(0, Op::Put(vec![d.put(r"Old\g.txt", b"old")], p("Out"), true)).unwrap();
            let mut u = u.unwrap();
            let (o, _) = run_op(0, Op::Put(vec![d.put(r"New\g.txt", b"new")], p("Out"), moving)).unwrap();
            u.retire(o.unwrap().over());
            assert!(u.grown().is_empty());
            let e = run_op(0, Op::Undo(u)).unwrap_err();
            assert!(e.contains("may be another file now") && !p(r"Old\g.txt").exists() && std::fs::read(p(r"Out\g.txt")).unwrap() == b"new", "{e}");
            std::fs::remove_file(p(r"Out\g.txt")).unwrap();
        }
        // Of two copies the first is only another copy: both files stay where they were, and one thing is taken back.
        let (u, w) = run_op(0, Op::Put(two("b.txt"), p("Out"), false)).unwrap();
        assert_eq!(w, "b.txt copied to Out");
        run_op(0, Op::Undo(u.unwrap())).unwrap();
        assert!(!p(r"Out\b.txt").exists() && std::fs::read(p(r"First\b.txt")).unwrap() == b"first" && std::fs::read(p(r"Second\b.txt")).unwrap() == b"the second");
        // The same inside two folders that become one.
        for n in ["First", "Second"] { std::fs::remove_dir_all(p(n)).unwrap(); }
        two(r"Sub\c.txt");
        let (u, w) = run_op(0, Op::Put(vec![p(r"First\Sub"), p(r"Second\Sub")], p("Out"), true)).unwrap();
        YES.with(|y| y.set(FILEOPERATION_FLAGS(0)));
        let u = u.unwrap();
        assert!(w.ends_with("can't be undone") && matches!(u.bare(), Done::Fixed(..)), "{w}");
        // The two folders are no more: whoever follows one must not find a later one of that name.
        for n in ["First", "Second"] { assert!(u.went().contains(&(p(n).join("Sub"), None)), "{:?}", u.went()); }
    }
    #[test]
    fn half_a_copy_is_called_that() {
        use std::os::windows::fs::OpenOptionsExt;
        let _alone = quiet();
        unseen();
        let d = Own::new("half");
        d.put(r"Book\a.txt", b"a");
        let b = d.put(r"Book\b.txt", b"b");
        // The question about the one in use is closed, which stops it.
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&b).unwrap();
        for op in [Op::Copy2(vec![d.0.join("Book")]), Op::Put(vec![d.0.join("Book")], { let o = d.0.join("Out"); std::fs::create_dir(&o).unwrap(); o }, false)] {
            let (u, w) = run_op(0, op).unwrap();
            let Some(u) = u else { panic!("{w}") };
            assert!(w.starts_with("Stopped") && u.said().starts_with("Copied a part of Book"), "{w} {}", u.said());
            assert_eq!(u.grown(), []);
            let (r, _) = run_op(0, Op::Undo(u)).unwrap();
            let (_, w) = run_op(0, Op::Undo(r.unwrap())).unwrap();
            assert!(w.starts_with("Copied a part of Book"), "{w}");
        }
        drop(held);
    }
    #[test]
    fn what_came_in_since_is_asked_about() {
        let _alone = quiet();
        unseen();
        let d = Own::new("grown");
        let p = |n: &str| d.0.join(n);
        for n in [r"from\Packet\Nest\slip.txt", r"from\Packet\a.txt", r"to\Packet\old.txt"] { d.put(n, b"x"); }
        let go = |op| run_op(0, op).unwrap().0.unwrap();
        for moving in [true, false] {
            let u = go(Op::Put(vec![p(r"from\Packet")], p("to"), moving));
            assert_eq!(u.grown(), []);
            // Beside it, in the folder that both had: that stays where it is, and nobody needs to ask.
            d.put(r"to\Packet\beside.txt", b"x");
            assert_eq!(u.grown(), []);
            d.put(r"to\Packet\Nest\later.txt", b"x");
            assert_eq!(u.grown(), [grown(p(r"to\Packet\Nest"), moving.then(|| p(r"from\Packet\Nest")))]);
            std::fs::remove_file(p(r"to\Packet\beside.txt")).unwrap();
            let back = go(Op::Sure(u, vec![]));
            assert_eq!(back.grown(), [], "and what undoing did is known as it is now");
            if moving { std::fs::remove_file(p(r"from\Packet\Nest\later.txt")).unwrap(); }
        }
        assert!(p(r"from\Packet\Nest\slip.txt").exists() && p(r"to\Packet\old.txt").exists());
        // Every one of them is named, and a day given to a file by hand hides nothing.
        for n in [r"from\Orders\In\1.txt", r"from\Receipts\2.txt", r"from\Still\3.txt", r"from\single.txt"] { d.put(n, b"x"); }
        let u = go(Op::Put(["Orders", "Receipts", "Still", "single.txt"].map(|n| p("from").join(n)).to_vec(), p("to"), false));
        std::thread::sleep(Duration::from_millis(50));
        let f = std::fs::File::options().write(true).open(p(r"to\Orders\In\1.txt")).unwrap();
        std::io::Write::write_all(&mut &f, b"other").unwrap();
        f.set_modified(std::time::SystemTime::now() - Duration::from_secs(9999)).unwrap();
        drop(f);
        d.put(r"to\Receipts\new.txt", b"x");
        std::fs::write(p(r"to\single.txt"), "longer").unwrap();
        assert_eq!(u.grown(), ["Orders", "Receipts", "single.txt"].map(|n| grown(p("to").join(n), None)));
        // Taken back and done again it is known as it is now. An older file with its own day, put in with Windows' own copying, is noticed.
        std::fs::create_dir(p("last")).unwrap();
        let old = d.put("old.txt", b"o");
        std::fs::File::options().write(true).open(&old).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(700_000)).unwrap();
        for moving in [false, true] {
            let u = go(Op::Put(vec![p(r"from\Orders")], p("last"), moving));
            assert_eq!(u.grown(), []);
            std::fs::copy(&old, p(r"last\Orders\In\1.txt")).unwrap();
            assert_eq!(u.grown(), [grown(p(r"last\Orders"), moving.then(|| p(r"from\Orders")))]);
            let r = go(Op::Sure(u, vec![]));
            assert_eq!(r.grown(), []);
        }
        // A new text file that somebody wrote in, also when it got another name first.
        let u = go(Op::Text(p("last")));
        assert_eq!(u.grown(), []);
        let new = p(r"last\New text file.txt");
        let n = go(Op::Rename(new.clone(), "Notes.txt".into()));
        std::fs::write(p(r"last\Notes.txt"), "work").unwrap();
        assert_eq!(n.grown(), [], "only its name goes back");
        run_op(0, Op::Undo(n)).unwrap();
        assert_eq!(u.grown(), [grown(new, None)]);
        // Names and places that Tide gave are not somebody's work.
        let (one, u) = (p(r"last\single.txt"), go(Op::Put(vec![p(r"from\single.txt")], p("last"), false)));
        for op in [Op::Rename(one.clone(), "other.txt".into()), Op::Put(vec![one.clone()], p("to").join("Receipts"), true), Op::Bin(vec![one])] { std::thread::sleep(Duration::from_millis(20)); let x = go(op); run_op(0, Op::Undo(x)).unwrap(); assert_eq!(u.grown(), []); }
    }
    fn grown(at: PathBuf, to: Option<PathBuf>) -> Grown { Grown { at, to, sure: true } }
    #[test]
    fn what_is_done_while_windows_asks_is_seen() {
        let _alone = quiet();
        unseen();
        let d = Own::new("between");
        let p = |n: &str| d.0.join(n);
        for moving in [false, true] {
            for n in [r"In\a.txt", r"In\b.txt", r"In\Box\c.txt", r"In\z.txt"] { d.put(n, b"mine"); }
            for n in ["Out", "Aside"] { std::fs::create_dir_all(p(n)).unwrap(); }
            // One gets a stranger in its place, and in two others somebody writes, right after they arrived.
            let (a, b, c, aside) = (p(r"Out\a.txt"), p(r"Out\b.txt"), p(r"Out\Box"), p(r"Aside\a.txt"));
            let (a2, b2, c2) = (a.clone(), b.clone(), c.clone());
            BETWEEN.set(Some(Box::new(move |n| if *n == a2 { std::fs::rename(n, &aside).unwrap(); std::fs::write(n, "stranger").unwrap() } else if *n == b2 { std::fs::write(n, "edit").unwrap() } else if n.join("c.txt").exists() || n.ends_with("c.txt") { std::fs::write(c2.join("c.txt"), "edit").unwrap() })));
            let (u, _) = run_op(0, Op::Put([r"In\a.txt", r"In\b.txt", r"In\Box", r"In\z.txt"].map(p).to_vec(), p("Out"), moving)).unwrap();
            BETWEEN.set(None);
            let u = u.unwrap();
            assert_eq!(u.grown().into_iter().map(|g| g.at).collect::<Vec<_>>(), [b, c]);
            let (r, w) = run_op(0, Op::Sure(u, vec![])).unwrap();
            assert!(w.starts_with("3 of 4 undone. a.txt may be another file now, so it was left alone"), "{w}");
            assert_eq!((std::fs::read(&a).unwrap(), std::fs::read(p(r"Aside\a.txt")).unwrap()), (b"stranger".to_vec(), b"mine".to_vec()));
            assert_eq!(p(r"In\a.txt").exists(), !moving);
            assert!(!r.unwrap().paths().contains(&a));
            std::fs::remove_file(&a).unwrap();
        }
    }
    #[test]
    fn what_is_put_into_a_half_copied_folder_is_asked_about() {
        let _alone = quiet();
        unseen();
        let d = Own::new("filling");
        let p = |n: &str| d.0.join(n);
        for i in 0..30 { d.put(&format!(r"In\Box\{i:02}.txt"), b"mine"); d.put(&format!(r"In\Box\Sub\{i:02}.txt"), b"mine"); }
        type Do = Box<dyn Fn(&Path)>;
        let what: [(&str, Do); 6] = [
            ("nothing", Box::new(|_| ())),
            ("a file", Box::new(|b| std::fs::write(b.join("mine.txt"), "new").unwrap())),
            ("a file deeper", Box::new(|b| std::fs::write(b.join(r"Sub\mine.txt"), "new").unwrap())),
            ("an empty folder", Box::new(|b| std::fs::create_dir(b.join("Mine")).unwrap())),
            ("a folder with a file", Box::new(|b| { std::fs::create_dir(b.join("Mine")).unwrap(); std::fs::write(b.join(r"Mine\mine.txt"), "new").unwrap() })),
            ("other words, as long and as old", Box::new(|b| { let f = std::fs::File::options().write(true).open(b.join(r"Sub\03.txt")).unwrap(); let t = f.metadata().unwrap().modified().unwrap(); std::io::Write::write_all(&mut &f, b"your").unwrap(); f.set_modified(t).unwrap(); })),
        ];
        for (i, (said, f)) in what.into_iter().enumerate() {
            let out = p(&format!("Out {i}"));
            std::fs::create_dir(&out).unwrap();
            let to = out.join("Box");
            let (b, n) = (to.clone(), std::rc::Rc::new(std::cell::Cell::new(0)));
            let all = n.clone();
            // In the middle of it: the files deeper come first or last, so both have begun by then.
            BETWEEN.set(Some(Box::new(move |_| { n.set(n.get() + 1); if n.get() == 45 { f(&b) } })));
            let (u, w) = run_op(0, Op::Put(vec![p(r"In\Box")], out, false)).unwrap();
            BETWEEN.set(None);
            let g = u.unwrap().grown();
            assert_eq!(g.iter().map(|g| (g.at.clone(), g.sure)).collect::<Vec<_>>(), if said == "nothing" { vec![] } else { vec![(to.clone(), !said.starts_with("other"))] }, "{said}: {w}, {} came, {:?}", all.get(), std::fs::read_dir(&to).map(|d| d.count()));
        }
    }
    #[test]
    fn a_new_one_under_the_old_name_hides_nothing() {
        let _alone = quiet();
        unseen();
        let d = Own::new("behind");
        let p = |n: &str| d.0.join(n);
        let fill = || { for n in [r"In\a.txt", r"In\Box\b.txt", r"In\z.txt"] { d.put(n, b"mine"); } std::fs::create_dir_all(p("Out")).unwrap(); };
        let all = || [r"In\a.txt", r"In\Box", r"In\z.txt"].map(p).to_vec();
        // While the last one goes, somebody makes new ones with the names of the first two.
        let (a, b, n) = (p(r"In\a.txt"), p(r"In\Box"), std::rc::Rc::new(std::cell::Cell::new(0)));
        let hook = |n: &std::rc::Rc<std::cell::Cell<i32>>| { let (a, b, n) = (a.clone(), b.clone(), n.clone()); Some(Box::new(move |_: &Path| { n.set(n.get() + 1); if n.get() == 3 { std::fs::write(&a, "stranger").unwrap(); std::fs::create_dir(&b).unwrap(); } }) as Box<dyn Fn(&Path)>) };
        let to: Vec<(PathBuf, PathBuf)> = all().into_iter().map(|x| { let t = p("Out").join(x.file_name().unwrap()); (x, t) }).collect();
        for (op, said) in [(Op::Bin(all()), "3 items moved to the Recycle Bin"), (Op::Put(all(), p("Out"), true), "3 items moved to Out"), (Op::Sort(to), "Sorted 3 items into one folder")] {
            fill();
            n.set(0);
            BETWEEN.set(hook(&n));
            let (u, w) = run_op(0, op).unwrap();
            BETWEEN.set(None);
            let u = u.unwrap();
            assert_eq!((n.get(), w.as_str(), u.trail().len()), (3, said, 3));
            assert!(u.trail().iter().all(|x| x.1.as_ref().is_some_and(|t| tide_core::dir::here(t))));
            let (_, w) = run_op(0, Op::Undo(u)).unwrap();
            assert!(w.contains("1 of 3") && w.ends_with(TAKEN), "{w}");
            assert_eq!((std::fs::read(&a).unwrap(), std::fs::read(p(r"In\z.txt")).unwrap()), (b"stranger".to_vec(), b"mine".to_vec()));
            assert_eq!(std::fs::read_dir(&b).unwrap().count(), 0);
            std::fs::remove_file(&a).unwrap(); std::fs::remove_dir(&b).unwrap(); std::fs::remove_dir_all(p("Out")).unwrap();
        }
    }
    #[test]
    fn stopped_half_way_an_empty_folder_is_still_somewhere() {
        use std::os::windows::fs::OpenOptionsExt;
        let _alone = quiet();
        unseen();
        let d = Own::new("stopped");
        let p = |n: &str| d.0.join(n);
        std::fs::create_dir(p("Out")).unwrap();
        for n in ["A", "B"] { for e in [r"Packet\Empty", r"Packet\One\Two", "Plan"] { std::fs::create_dir_all(p(n).join(e)).unwrap(); } d.put(&format!(r"{n}\Packet\{n}.txt"), n.as_bytes()); }
        let was = tree(&d.0);
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(p(r"B\Packet\B.txt")).unwrap();
        // The question about the one in use is closed, which stops it.
        let (u, w) = run_op(0, Op::Put(["A", "B"].into_iter().flat_map(|n| ["Packet", "Plan"].map(|e| p(n).join(e))).collect(), p("Out"), true)).unwrap();
        assert!(w.starts_with("Stopped"), "{w}");
        let v = tree(&d.0);
        for n in ["A", "B"] { for e in [r"Packet\Empty\", r"Packet\One\Two\", r"Plan\"] { assert!(v.contains(&format!(r"{n}\{e}")) || v.contains(&format!(r"Out\{e}")), "{n} {e} {v:?}"); } }
        assert!(!v.contains(&r"Out\Plan\".to_string()), "nothing that nobody needs: {v:?}");
        if let Some(u) = u {
            let (r, _) = run_op(0, Op::Undo(u)).unwrap();
            assert_eq!(tree(&d.0), was);
            run_op(0, Op::Undo(r.unwrap())).unwrap();
            assert_eq!(tree(&d.0), v);
        }
        drop(held);
    }
    #[test]
    fn empty_folders_are_wanted_too() {
        let _alone = quiet();
        unseen();
        let d = Own::new("empties");
        let p = |n: &str| d.0.join(n);
        for n in ["A", "B", "C"] { std::fs::create_dir_all(p(n).join(r"Packet\Empty")).unwrap(); }
        std::fs::create_dir(p("Out")).unwrap();
        let all = || ["A", "B", "C"].map(|n| p(n).join("Packet")).to_vec();
        for moving in [true, false] {
            let v = round(&d.0, Op::Put(all(), p("Out"), moving), &format!("{} 3 items to Out", if moving { "Moved" } else { "Copied" }));
            assert!(v.contains(&r"Out\Packet\Empty\".to_string()) && v.contains(&r"A\Packet\".to_string()) != moving, "{v:?}");
        }
        for n in ["A", "B", "C"] { d.put(&format!(r"{n}\Packet\{n}.txt"), b"x"); }
        for moving in [true, false] { let v = round(&d.0, Op::Put(all(), p("Out"), moving), &format!("{} 3 items to Out", if moving { "Moved" } else { "Copied" })); assert!([r"Empty\", "A.txt", "B.txt", "C.txt"].iter().all(|n| v.contains(&format!(r"Out\Packet\{n}"))), "{v:?}"); }
    }
    #[test]
    fn a_part_is_never_called_all_of_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let _alone = quiet();
        unseen();
        let d = Own::new("parts");
        let p = |n: &str| d.0.join(n);
        std::fs::create_dir(p("Out")).unwrap();
        for n in ["A", "B"] { d.put(&format!(r"{n}\Box\{n}.txt"), n.as_bytes()); }
        // Passed over without a question, as after "Skip".
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(p(r"B\Box\B.txt")).unwrap();
        YES.with(|y| y.set(FOF_NOERRORUI));
        for moving in [false, true] {
            let (u, w) = run_op(0, Op::Put(vec![p(r"A\Box"), p(r"B\Box")], p("Out"), moving)).unwrap();
            let u = u.unwrap();
            assert!(!w.starts_with("2 items") && u.said() == format!("{} a part of 2 items to Out", if moving { "Moved" } else { "Copied" }), "{w} {}", u.said());
            run_op(0, Op::Undo(u)).unwrap();
        }
        YES.with(|y| y.set(FILEOPERATION_FLAGS(0)));
        drop(held);
        // Only one of two finds its place free, so only that one is done again.
        for n in ["x.txt", "y.txt"] { d.put(n, n.as_bytes()); }
        let (u, _) = run_op(0, Op::Put(vec![p("x.txt"), p("y.txt")], p("Out"), true)).unwrap();
        d.put("x.txt", b"other");
        let (r, w) = run_op(0, Op::Undo(u.unwrap())).unwrap();
        assert_eq!((w.as_str(), r.as_ref().unwrap().said().as_str()), ("1 of 2 undone. Something else has the other names now", "Moved y.txt to Out"));
        assert_eq!(run_op(0, Op::Undo(r.unwrap())).unwrap().1, "Moved y.txt to Out, again");
        // The same for copies that are done again.
        for n in ["x.txt", "y.txt"] { std::fs::remove_file(p("Out").join(n)).unwrap(); }
        for n in ["x.txt", "y.txt", "z.txt"] { d.put(n, n.as_bytes()); }
        let (u, _) = run_op(0, Op::Put(["x.txt", "y.txt", "z.txt"].map(p).to_vec(), p("Out"), false)).unwrap();
        let (r, _) = run_op(0, Op::Undo(u.unwrap())).unwrap();
        d.put(r"Out\y.txt", b"other");
        let (u, w) = run_op(0, Op::Undo(r.unwrap())).unwrap();
        assert_eq!((w.as_str(), u.unwrap().paths()), ("2 of 3 done again. Something else has the other names now", ["x.txt", "z.txt"].map(|n| p("Out").join(n)).to_vec()));
        assert_eq!(std::fs::read(p(r"Out\y.txt")).unwrap(), b"other");
    }
    /// Old programs, and Windows itself for some temporary folders, say "PICTUR~1" for "Pictures of the sea".
    #[test]
    fn short_names_are_the_same_things() {
        let _alone = quiet();
        unseen();
        let d = Own::new("short names");
        let a = d.put(r"Pictures of the sea\one long name.txt", b"a");
        let to = d.0.join("Somewhere else entirely");
        std::fs::create_dir(&to).unwrap();
        let short = |p: &Path| { let mut b = vec![0u16; 999]; let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(PCWSTR(wide(p).as_ptr()), Some(&mut b)) } as usize; PathBuf::from(String::from_utf16_lossy(&b[..n])) };
        let (sa, sto) = (short(&a), short(&to));
        // A drive can be told to make no short names. Then there is nothing to mix up.
        if alike(&sa, &a) { return; }
        assert_eq!(spelled(&sa), a);
        assert_eq!(unshort(sto.join("not~there.txt")), to.join("not~there.txt"), "what is not there yet still has its folder");
        let there = to.join("one long name.txt");
        for op in [Op::Put(vec![sa.clone()], sto.clone(), false), Op::Put(vec![sa.clone()], sto.clone(), true), Op::Bin(vec![sa.clone()]), Op::Sort(vec![(sa.clone(), sto.join("one long name.txt"))])] {
            let (said, moved, came) = (format!("{op:?}"), !matches!(op, Op::Put(_, _, false)), !matches!(op, Op::Bin(_)));
            let (done, w) = run_op(0, op).unwrap();
            assert!(a.exists() != moved && there.exists() == came, "{said}: {w}");
            run_op(0, Op::Undo(done.expect(&said))).unwrap();
            assert!(a.exists() && !there.exists(), "{said}, undone");
        }
        let (r, _) = run_op(0, Op::Rename(sa, "other long name.txt".into())).unwrap();
        assert_eq!(r.unwrap().paths(), [a.clone(), a.with_file_name("other long name.txt")]);
    }
    #[test]
    fn a_long_list_names_the_same_things_as_one_by_one() {
        let _alone = quiet();
        unseen();
        let d = Own::new("list");
        let long = format!("{0}/{0}/{0}", "long".repeat(24));
        let mut v: Vec<PathBuf> = ["a/one.txt", "a/Two [2] & 'three'.txt", "b/\u{e4}\u{4e2d}\u{1f600}.txt", "b/.hidden", "a/README", "a/four.txt"].iter().map(|n| d.put(n, b"x")).collect();
        v.push(d.put(&format!("{long}/deep.txt"), b"x"));
        v.push(d.0.join("a"));
        v.extend(["notepad.exe", r"Fonts\arial.ttf", "System32", r"System32\drivers\etc\hosts"].map(|n| Path::new(r"C:\Windows").join(n)));
        // One that is not there, and one that Windows would mix up with "one.txt", are left out.
        let mut asked = v.clone();
        asked.insert(1, d.0.join("a/gone.txt"));
        asked.insert(3, d.0.join("a/one.txt."));
        let v: Vec<PathBuf> = v.iter().map(|p| clean(p)).collect();
        let m = many(&asked).unwrap();
        let got: Vec<_> = unsafe { (0..m.GetCount().unwrap()).map(|i| m.GetItemAt(i).unwrap()).collect() };
        assert_eq!(got.len(), v.len());
        for (g, p) in got.iter().zip(&v) { assert!(on_disk(g).is_some_and(|g| alike(&g, p)), "{:?} {p:?}", on_disk(g)); assert_eq!(unsafe { g.Compare(&item(p).unwrap(), SICHINT_CANONICAL.0 as u32) }, Ok(0), "{p:?}"); }
    }
    #[test]
    fn many_deletions_at_once_all_reach_the_bin() {
        let _alone = quiet();
        let d = Own::new("atonce");
        let bad: Vec<String> = std::thread::scope(|s| {
            let t: Vec<_> = (0..6).map(|n| { let d = &d; s.spawn(move || { unseen(); (0..4).filter_map(|i| { let p = d.put(&format!("{n}-{i}.txt"), b"x"); match run_op(0, Op::Bin(vec![p.clone()])) { Ok((Some(d), _)) if matches!(d.bare(), Done::Binned(v) if v[0].1.is_some()) => None, r => Some(format!("{r:?}")) } }).collect::<Vec<_>>() }) }).collect();
            t.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        assert!(bad.is_empty(), "{bad:?}");
    }
    #[test]
    fn folders_of_one_name_are_joined_without_a_question() {
        let _alone = alone();
        unseen();
        ASKED.store(0, Relaxed);
        let d = Own::new("join");
        for n in [r"a\in\one.txt", r"a\in\deep\two.txt", r"a\in\deep\new\x", r"b\in\old.txt", r"b\in\deep\old.txt"] { d.put(n, n.as_bytes()); }
        std::fs::create_dir_all(d.0.join(r"a\in\none")).unwrap();
        std::fs::create_dir_all(d.0.join(r"b\in\none")).unwrap();
        let all = [r"in\", r"in\deep\", r"in\deep\new\", r"in\deep\new\x", r"in\deep\old.txt", r"in\deep\two.txt", r"in\none\", r"in\old.txt", r"in\one.txt"];
        let from = d.0.join(r"a\in");
        let before = tree(&d.0.join("a"));
        let (done, w) = run_op(0, Op::Put(vec![from.clone()], d.0.join("b"), false)).unwrap();
        assert_eq!((w.as_str(), tree(&d.0.join("b")), tree(&d.0.join("a"))), ("in copied to b", all.map(String::from).to_vec(), before.clone()));
        // Taken back, what came is gone again and what was there stays, as often as somebody likes.
        let kept = [r"in\", r"in\deep\", r"in\deep\old.txt", r"in\none\", r"in\old.txt"].map(String::from).to_vec();
        run_op(0, Op::Undo(done.unwrap())).unwrap();
        assert_eq!((tree(&d.0.join("b")), tree(&d.0.join("a"))), (kept.clone(), before.clone()));
        let after = round(&d.0, Op::Put(vec![from.clone()], d.0.join("b"), true), "Moved in to b");
        assert!(after.contains(&r"b\in\deep\two.txt".into()) && !after.contains(&r"a\in\".into()), "{after:?}");
        // What somebody put there in the meantime is nobody's to take along, nor is a folder that is there again.
        let done = run_op(0, Op::Put(vec![from.clone()], d.0.join("b"), true)).unwrap().0.unwrap();
        d.put(r"b\in\later.txt", b"later");
        d.put(r"a\in\mine.txt", b"mine");
        let redo = run_op(0, Op::Undo(done)).unwrap().0.unwrap();
        assert!(tree(&d.0.join("b")).contains(&r"in\later.txt".into()) && tree(&d.0.join("a")).len() == before.len() + 1);
        std::fs::remove_file(d.0.join(r"a\in\mine.txt")).unwrap();
        std::fs::remove_file(d.0.join(r"b\in\later.txt")).unwrap();
        run_op(0, Op::Undo(redo)).unwrap();
        assert_eq!((tree(&d.0.join("b")), tree(&from)), (all.map(String::from).to_vec(), vec![]));
        std::fs::remove_dir(&from).unwrap();
        assert_eq!(ASKED.load(Relaxed), 0);
        // A file that clashes is asked about. Nobody says yes, so both stay as they are.
        d.put(r"a\in\old.txt", b"other");
        let (done, w) = run_op(0, Op::Put(vec![from.clone()], d.0.join("b"), true)).unwrap();
        assert!(done.is_none() && ASKED.swap(0, Relaxed) > 0, "{done:?} {w}");
        assert!(std::fs::read(from.join("old.txt")).unwrap() == b"other" && std::fs::read(d.0.join(r"b\in\old.txt")).unwrap() == br"b\in\old.txt");
        // Into itself: no window of Windows, a word is enough.
        assert_eq!(run_op(0, Op::Put(vec![d.0.join("b")], d.0.join(r"b\in"), true)).unwrap_err(), "A folder can't go into itself");
        // One of them is left to Windows, which says no.
        let j = joined(&[d.0.join("b")], &d.0.join(r"b\in"), &|| false).unwrap();
        assert!(j.out == [(d.0.join("b"), d.0.join(r"b\in"))] && j.empty.is_empty() && j.made.is_empty());
    }
    #[test]
    fn the_taskbar_can_be_told() {
        let _alone = quiet();
        unseen();
        let l = going(7, "x".into(), true);
        let f = flows().into_iter().find(|f| f.id == l.id).unwrap();
        for (done, all, worked) in [(0, 0, 0), (0, 0, 500), (5, 10, 1500), (u64::MAX, u64::MAX, 1500), (0, 10, 9000)] { taskbar(HWND(7 as _), &[Flow { done, all, worked: Duration::from_millis(worked), ..f.clone() }]); }
        assert_eq!(Flow { done: 5, all: 15, worked: Duration::from_secs(2), ..f.clone() }.left(), Some(Duration::from_secs(4)));
        assert_eq!(Flow { done: 5, all: 1, worked: Duration::from_secs(2), ..f.clone() }.left(), None);
        taskbar(HWND(7 as _), &[]);
        let id = l.id;
        drop(l);
        assert!(flows().iter().all(|f| f.id != id) && !cancel(id));
    }
    #[test]
    fn a_common_folder() {
        let f = |v: &[&str]| { let mut v: Vec<PathBuf> = v.iter().map(Into::into).collect(); together(&mut v).map(|d| (d.display().to_string(), v.len())) };
        assert_eq!(f(&[r"C:\a\b\x", r"C:\a\c\y"]), Ok((r"C:\a".into(), 2)));
        assert_eq!(f(&[r"C:\a\b", r"C:\a\b\x", r"C:\a\b"]), Ok((r"C:\a".into(), 1)));
        assert_eq!(f(&[r"C:\a\b", r"c:\A\B\x", r"C:\A\c"]), Ok((r"C:\a".into(), 2)));
        assert_eq!(f(&[r"C:\a\b", r"C:\ab"]), Ok(("C:\\".into(), 2)));
        assert!(f(&[r"C:\a", r"D:\a"]).is_err() && f(&["C:\\"]).is_err() && f(&[]).is_err());
    }
    #[test]
    fn a_shortcut_is_drawn_from_this_pc_or_not_at_all() {
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        let d = std::env::temp_dir().join(format!("tide-lnk-{}", std::process::id()));
        std::fs::create_dir_all(d.join("folder")).unwrap();
        std::fs::write(d.join("a.docx"), "x").unwrap();
        let make = |to: &Path, icon: &str| unsafe {
            let l: windows::Win32::UI::Shell::IShellLinkW = CoCreateInstance(&windows::Win32::UI::Shell::ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(&HSTRING::from(to.as_os_str())).unwrap();
            if !icon.is_empty() { l.SetIconLocation(&HSTRING::from(icon), 0).unwrap(); }
            let f = d.join("x.lnk");
            l.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(f.as_os_str()), true).unwrap();
            let _ = picture(&f, 48, false);
            drawn_from(&f)
        };
        let win = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        assert_eq!(make(&win.join("explorer.exe"), ""), Drawn::Itself);
        assert_eq!(make(&d.join("a.docx"), r"%SystemRoot%\System32\shell32.dll"), Drawn::Itself);
        assert_eq!(make(&d.join("folder"), ""), Drawn::Folder);
        assert_eq!(make(&d.join("a.docx"), ""), Drawn::Kind("docx".into()));
        assert_eq!(make(Path::new(r"\\no-such-pc-here\a\b.exe"), r"%SystemRoot%\System32\shell32.dll"), Drawn::Kind("lnk".into()));
        for bad in [r"\\no-such-pc-here\a.ico", r"C:\a\next.lnk", r"C:\not there.ico", r"\??\UNC\no-such-pc-here\a.dll"] { assert_eq!(make(&d.join("a.docx"), bad), Drawn::Kind("lnk".into()), "{bad}"); }
        std::fs::write(d.join("empty.lnk"), "").unwrap();
        assert!(make(&d.join("gone.exe"), "") == Drawn::Kind("lnk".into()) && drawn_from(&d.join("empty.lnk")) == Drawn::Kind("lnk".into()));
        let _ = picture(&d.join("empty.lnk"), 48, false);
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_link_to_another_computer_is_never_drawn_by_windows() {
        for t in ["[InternetShortcut]\r\nURL=https://example.com/a//b\r\n", "[InternetShortcut]\nURL=http://x\nIconIndex=0\nIconFile=C:\\a\\b.ico", "[InternetShortcut]\nURL=https://x\nIconFile="] { assert!(plain_link(t.as_bytes()), "{t}"); }
        for t in ["IconFile=\\\\evil\\a.ico", "iconfile = /\\evil/a.ico", "IconFile=\\/evil/a.ico", "IconFile=//evil/a", "IconFile=\"\\\\evil\\a\"", "IconFile=%X%\\a.ico", "IconFile=https://evil/a.ico", "URL=file://evil/a", "URL=\\\\evil\\a", "I\0c\0"] { assert!(!plain_link(format!("[InternetShortcut]\n{t}\n").as_bytes()), "{t}"); }
        for t in [&br"x\\evil\a"[..], b"/\\evil", b"\\/evil", b"//evil", b"\\\0\\\0e\0", b"/\0\\\0e\0"] { assert!(names_a_server(t)); }
        assert!(!names_a_server(br"C:\a\b.exe") && !leads_on(br"C:\a\b.exe"));
        for t in [&br"\??\UNC\evil\a"[..], br"C:\a\b.URL", br"C:\a\next.lnk", b"\\\0U\0n\0c\0\\\0", b".\0s\0c\0f\0"] { assert!(leads_on(t)); }
        for t in [r"C:\a\b.lnk", r"C:\a\b.url", r"C:\a\\b.ico"] { assert!(!plain_link(format!("[InternetShortcut]\nIconFile={t}\n").as_bytes()), "{t}"); }
    }
}
pub fn picture(p: &Path, px: i32, thumb: bool) -> Option<Pixels> {
    if calls_out(p) {
        if thumb { return None; }
        if p.parent().is_none() { return whole(&PathBuf::from(std::env::var_os("SystemRoot")?).ancestors().last().filter(|d| *d != p)?.to_path_buf(), px, false); }
        // The plain picture for its kind, taken from an empty file of our own.
        let own = blank(&tide_core::kind::ext(&p.to_string_lossy()).to_lowercase())?;
        return whole(&own, px, false);
    }
    if tide_core::kind::ext(&p.to_string_lossy()).eq_ignore_ascii_case("lnk") {
        return match drawn_from(p) {
            // For a thumbnail Windows would open what it points at.
            _ if thumb => None,
            Drawn::Itself => whole(p, px, false),
            // Every folder looks the same here: what a folder says about its own picture is not asked.
            Drawn::Folder => whole(&PathBuf::from(std::env::var_os("SystemRoot")?), px, false),
            // Drawn by Windows at once: it is empty and ours. Asking the same question about it again would never end.
            Drawn::Kind(e) => whole(&blank(&e)?, px, false),
        };
    }
    whole(p, px, thumb)
}
/// An empty file of our own with this ending.
fn blank(ext: &str) -> Option<PathBuf> {
    let d = crate::work::store().join("kinds");
    let f = d.join(format!("file.{ext}").trim_end_matches('.'));
    if !f.exists() { std::fs::create_dir_all(&d).ok()?; std::fs::File::create(&f).ok()?; }
    std::fs::metadata(&f).is_ok_and(|m| m.len() == 0).then_some(f)
}
#[derive(Debug, PartialEq)]
enum Drawn { Itself, Folder, Kind(String) }
/// Where a shortcut's picture may come from. Windows only gets to draw it when the picture lies in a program or
/// a picture file on this PC; the shortcut is read for that, and never followed.
fn drawn_from(p: &Path) -> Drawn {
    let plain = || Drawn::Kind("lnk".into());
    let Some((to, icon)) = shortcut(p) else { return plain() };
    let held = |f: &str| {
        let b = f.as_bytes();
        let here = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' && !f.contains('%') && !names_a_server(b);
        here && matches!(tide_core::kind::ext(f).to_ascii_lowercase().as_str(), "exe" | "dll" | "ico" | "icl" | "cpl") && on_this_pc(Path::new(f)) && std::fs::metadata(f).is_ok_and(|m| m.is_file())
    };
    // Where it leads has to be here as well, whatever its picture is.
    if !to.is_empty() && (names_a_server(to.as_bytes()) || !on_this_pc(Path::new(&to))) { return plain(); }
    if to.is_empty() { return plain(); }
    if !icon.is_empty() { return if held(&icon) { Drawn::Itself } else { plain() } }
    if held(&to) { return Drawn::Itself; }
    let e = tide_core::kind::ext(&file_name(Path::new(&to))).to_ascii_lowercase();
    if Path::new(&to).is_dir() { Drawn::Folder } else if e == "lnk" || e == "url" { plain() } else { Drawn::Kind(e) }
}
/// Whether something is there and no part of the way to it, drive included, leads to another computer.
fn on_this_pc(p: &Path) -> bool { tide_core::dir::on_this_pc(p) && tide_core::dir::here(p) }
/// What a shortcut points at and where its picture is, as written in it.
pub fn shortcut(p: &Path) -> Option<(String, String)> {
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH};
    let full = |b: &[u16]| {
        let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
        let raw = HSTRING::from_wide(&b[..n]);
        let mut out = vec![0u16; 4096];
        let k = unsafe { windows::Win32::System::Environment::ExpandEnvironmentStringsW(&raw, Some(&mut out)) } as usize;
        if k == 0 || k > out.len() { String::new() } else { String::from_utf16_lossy(&out[..k - 1]) }
    };
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(p.as_os_str()), STGM_READ).ok()?;
        let (mut to, mut icon, mut n) = ([0u16; 1024], [0u16; 1024], 0);
        let _ = l.GetPath(&mut to, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32);
        let _ = l.GetIconLocation(&mut icon, &mut n);
        Some((full(&to), full(&icon)))
    }
}
fn whole(p: &Path, px: i32, thumb: bool) -> Option<Pixels> {
    unsafe {
        let f: IShellItemImageFactory = item(p).ok()?.cast().ok()?;
        pixels(f.GetImage(SIZE { cx: px, cy: px }, if thumb { SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK } else { SIIGBF_ICONONLY }).ok()?)
    }
}
/// Opens this very file. Given only its name, Windows would try endings on it: for "README" it would run a
/// "README.exe" lying beside it.
pub fn open(p: &Path) -> bool {
    // Programs expect to be started from their own folder.
    let d = wide(p.parent().unwrap_or(p));
    unsafe {
        let Ok(id) = item(p).and_then(|i| SHGetIDListFromObject(&i)) else { return false };
        let mut e = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_IDLIST | SEE_MASK_NOASYNC, lpDirectory: PCWSTR(d.as_ptr()), lpIDList: id as _, nShow: SW_SHOWNORMAL.0, ..Default::default() };
        let r = ShellExecuteExW(&mut e);
        CoTaskMemFree(Some(id as _));
        // Somebody who answers "no" to Windows' own question has not met a mistake.
        r.is_ok() || GetLastError() == ERROR_CANCELLED
    }
}
/// A page in the browser. Only ever given addresses written in this program.
pub fn web(at: &'static str) { unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(at), None, None, SW_SHOWNORMAL); } }
#[derive(Clone, Debug, PartialEq)]
pub enum Done { Renamed(PathBuf, PathBuf), /// A new empty folder or file.
    Made(PathBuf), /// Where each was, and what the bin calls it.
    Binned(Vec<(PathBuf, Option<PathBuf>)>), /// Where each was, and where it is. One that was nowhere is a copy, or new.
    Put(Vec<(Option<PathBuf>, PathBuf)>),
    /// Something that happened but can't be taken back exactly. It stands in line so that undo never
    /// skips past it to an older action nobody is thinking of.
    /// Second: what went where all the same, for those who follow a file.
    Fixed(String, Vec<(PathBuf, Option<PathBuf>)>, /// What was replaced on the way.
        Vec<PathBuf>),
    /// Many names at once.
    Renames(Vec<(PathBuf, PathBuf)>),
    /// The same taken back: this is still the list of the way there, because the order of the steps depends on it.
    Unnamed(Vec<(PathBuf, PathBuf)>),
    /// An empty folder (true) or file that was taken away again, and a made-up place in the bin that its marks wait in.
    Gone(PathBuf, bool, PathBuf),
    /// A picture turned to the right (true) or to the left.
    Turned(PathBuf, bool),
    /// Several things that count as one, in the order they happened, and what to call them. `name`: something new that
    /// still waits for the name a person wants.
    Steps { said: String, steps: Vec<Done>, name: Option<PathBuf> },
    /// The first was taken back, and the second is what that did. Undoing this does the first again. It belongs in the
    /// line for "redo", never in the one for "undo".
    Undone(Box<Done>, Box<Done>),
    /// A collection that was removed, and where it stood. Nothing on the disk has to do with it.
    Coll(usize, crate::colls::Coll, Option<usize>),
    /// What was done, and what each file was right after it. Taking it back leaves alone what is another file by then.
    Sealed(Box<Done>, Seals) }
type Seals = std::collections::HashMap<PathBuf, Seal>;
/// Something that was changed since, with where it would go, or `None` for the bin. `sure`: it was, and not only maybe.
#[derive(Clone, Debug, PartialEq)]
pub struct Grown { pub at: PathBuf, pub to: Option<PathBuf>, pub sure: bool }
fn away(p: PathBuf, folder: bool) -> Done { Done::Gone(p, folder, nowhere()) }
/// A place in the bin that nothing has, for the marks of what is no more.
fn nowhere() -> PathBuf {
    static NO: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_micros();
    format!(r"C:\$Recycle.Bin\gone-{t}-{}", NO.fetch_add(1, Relaxed)).into()
}
thread_local! { static ARRIVED: std::cell::RefCell<Arrivals> = std::cell::RefCell::default(); }
fn arrived(p: &Path, known: bool) {
    ARRIVED.with_borrow_mut(|a| a.came(p, known));
}
impl Done {
    /// Every name something has now because of this.
    fn stands(&self) -> Vec<PathBuf> {
        match self {
            Done::Renamed(_, p) | Done::Made(p) | Done::Turned(p, _) => vec![p.clone()], Done::Put(v) => v.iter().map(|x| x.1.clone()).collect(),
            Done::Renames(v) => settled(v).into_iter().map(|x| x.1).collect(), Done::Unnamed(v) => v.iter().map(|x| x.0.clone()).collect(),
            Done::Binned(v) => v.iter().filter_map(|x| x.1.clone()).collect(), Done::Steps { steps, .. } => steps.iter().flat_map(Done::stands).collect(), _ => vec![],
        }
    }
    /// What was changed since, or has something new in it, and would go along with this.
    pub fn grown(&self) -> Vec<Grown> {
        fn all(d: &Done, v: &mut Vec<(PathBuf, Option<PathBuf>)>) {
            match d {
                Done::Put(p) => v.extend(p.iter().map(|x| (x.1.clone(), x.0.clone()))), Done::Steps { steps, .. } => for s in steps { all(s, v) },
                // A folder only goes when it is empty, and so does a file. One that was written in goes to the bin.
                Done::Made(p) => if tide_core::dir::itself(p).is_ok_and(|m| m.is_file() && m.len() > 0) || p.is_file() && laden(p) { v.push((p.clone(), None)) },
                _ => {}
            }
        }
        match self {
            Done::Undone(_, d) => d.grown(),
            Done::Sealed(d, s) => {
                let (mut v, until) = (vec![], Instant::now() + Duration::from_secs(3));
                all(d, &mut v);
                // Another file under that name stays where it is, so nobody has to be asked about it.
                v.into_iter().filter_map(|(at, to)| match s.get(&at).filter(|s| s.same(&at))?.since(&at, until) { Since::Nothing => None, x => Some(Grown { at, to, sure: x == Since::Something }) }).collect()
            }
            _ => vec![],
        }
    }
    /// The part of this that `by` took back, or this as it is when that was all of it.
    fn only(self, by: &Done) -> Done {
        fn all(d: &Done, there: &dyn Fn(&Path) -> bool, put: &mut Vec<(Option<PathBuf>, PathBuf)>, bin: &mut Vec<(PathBuf, Option<PathBuf>)>, n: &mut usize) {
            match d {
                Done::Put(v) => { *n += v.len(); put.extend(v.iter().filter(|x| there(&x.1)).cloned()) }
                Done::Binned(v) => { *n += v.len(); bin.extend(v.iter().filter(|x| there(&x.0)).cloned()) }
                Done::Steps { steps, .. } => for s in steps { all(s, there, put, bin, n) },
                Done::Sealed(d, _) => all(d, there, put, bin, n),
                _ => {}
            }
        }
        let low = |p: &Path| p.to_string_lossy().to_lowercase();
        let v: std::collections::HashSet<String> = by.paths().iter().map(|p| low(p)).collect();
        let (mut put, mut bin, mut n) = (vec![], vec![], 0);
        all(&self, &|p| v.contains(&low(p)), &mut put, &mut bin, &mut n);
        if put.len() + bin.len() == n { self } else if !put.is_empty() { Done::Put(put) } else if !bin.is_empty() { Done::Binned(bin) } else { self }
    }
    pub fn sealed(self) -> Done {
        let (mut had, left) = ARRIVED.with_borrow_mut(Arrivals::done);
        let until = Instant::now() + left;
        let s = self.stands().into_iter().filter_map(|p| { let s = had.remove(&p).or_else(|| Seal::of(&p, until))?; Some((p, s)) }).collect();
        Done::Sealed(Box::new(self), s)
    }
    /// These were replaced, so what was done with the ones before is not done with those that are there now.
    pub fn retire(&mut self, over: &[PathBuf]) {
        match self { Done::Sealed(d, s) => { for (_, s) in s.iter_mut().filter(|x| over.iter().any(|p| alike(p, x.0))) { s.retire() } d.retire(over) } Done::Undone(a, b) => { a.retire(over); b.retire(over) } _ => {} }
    }
    /// The thing itself, without what the files were.
    pub fn bare(&self) -> &Done { match self { Done::Sealed(d, _) => d.bare(), d => d } }
    /// What taking this back brings back: from its place in the bin, and to.
    pub fn returns(&self) -> Vec<(PathBuf, PathBuf)> {
        match self { Done::Binned(v) => v.iter().filter_map(|x| Some((x.1.clone()?, x.0.clone()))).collect(), Done::Gone(p, _, b) => vec![(b.clone(), p.clone())], Done::Steps { steps, .. } => steps.iter().flat_map(Done::returns).collect(), Done::Undone(_, d) | Done::Sealed(d, _) => d.returns(), _ => vec![] }
    }
    /// The same as `went`, but what was deleted went to its place in the bin. For the marks, which wait there.
    pub fn trail(&self) -> Vec<(PathBuf, Option<PathBuf>)> {
        match self { Done::Binned(v) => v.clone(), Done::Gone(p, _, b) => vec![(p.clone(), Some(b.clone()))], Done::Steps { steps, .. } => steps.iter().flat_map(Done::trail).collect(), Done::Undone(_, d) | Done::Sealed(d, _) => d.trail(),
            // Replaced, or deleted for good: whatever has that name now is another one.
            Done::Fixed(..) => self.went().into_iter().map(|(a, b)| (a, Some(b.unwrap_or_else(nowhere)))).collect(), d => d.went() }
    }
    /// What was replaced. Something is there still, but another one.
    pub fn over(&self) -> &[PathBuf] { if let Done::Fixed(_, _, v) = self.bare() { v } else { &[] }
    }
    /// Where everything went: from, and to, when it is still somewhere.
    pub fn went(&self) -> Vec<(PathBuf, Option<PathBuf>)> {
        match self {
            Done::Renamed(a, b) => vec![(a.clone(), Some(b.clone()))], Done::Renames(v) => settled(v).into_iter().map(|(a, b)| (a, Some(b))).collect(),
            Done::Unnamed(v) => settled(v).into_iter().map(|(a, b)| (b, Some(a))).collect(), Done::Gone(p, ..) => vec![(p.clone(), None)],
            Done::Fixed(_, v, over) => over.iter().map(|p| (p.clone(), None)).chain(v.iter().cloned()).collect(), Done::Steps { steps, .. } => steps.iter().flat_map(Done::went).collect(), Done::Undone(_, d) | Done::Sealed(d, _) => d.went(),
            Done::Binned(v) => v.iter().map(|x| (x.0.clone(), None)).collect(), Done::Put(v) => v.iter().filter_map(|(a, b)| Some((a.clone()?, Some(b.clone())))).collect(), _ => vec![],
        }
    }
    /// Every path that is something else than before.
    pub fn paths(&self) -> Vec<PathBuf> {
        match self {
            Done::Renamed(a, b) => vec![a.clone(), b.clone()], Done::Made(p) | Done::Gone(p, ..) | Done::Turned(p, _) => vec![p.clone()], Done::Binned(v) => v.iter().map(|x| x.0.clone()).collect(),
            Done::Steps { steps, .. } => steps.iter().flat_map(Done::paths).collect(), Done::Undone(_, d) | Done::Sealed(d, _) => d.paths(),
            Done::Put(v) => v.iter().flat_map(|(a, b)| a.iter().chain([b]).cloned()).collect(), Done::Renames(v) | Done::Unnamed(v) => settled(v).into_iter().flat_map(|(a, b)| [a, b]).collect(), Done::Fixed(_, v, over) => over.iter().cloned().chain(v.iter().flat_map(|(a, b)| [Some(a.clone()), b.clone()]).flatten()).collect(), Done::Coll(..) => vec![],
        }
    }
    /// What was done, in words for "Undo: ..." and "Redo: ...". Fast, no disk is asked.
    pub fn said(&self) -> String {
        let (mut from, mut to): (Vec<&PathBuf>, Vec<&PathBuf>) = (vec![], vec![]);
        match self {
            Done::Renamed(a, b) => format!("Renamed {} to {}", file_name(a), file_name(b)),
            Done::Renames(v) | Done::Unnamed(v) => format!("Renamed {}", so_many(v.iter().map(|x| &x.0))),
            Done::Made(p) => format!("Made {}", file_name(p)), Done::Gone(p, ..) => format!("Took away {}", file_name(p)),
            Done::Binned(v) if v.iter().all(|x| x.1.is_none()) => format!("Deleted {} for good", so_many(v.iter().map(|x| &x.0))),
            Done::Binned(v) => format!("Moved {} to the Recycle Bin", so_many(v.iter().map(|x| &x.0))),
            Done::Put(v) => {
                for (a, b) in v { if a.is_some() { from.push(b) } else { to.push(b) } }
                let (all, how) = if from.is_empty() { (to, "Copied") } else { (from, "Moved") };
                let one = all.first().and_then(|p| p.parent()).filter(|d| all.iter().all(|p| p.parent() == Some(d)));
                format!("{how} {}{}", so_many(all.iter().copied()), one.map(|d| format!(" to {}", place(d))).unwrap_or_default())
            }
            Done::Turned(p, right) => format!("Turned {} to the {}", file_name(p), if *right { "right" } else { "left" }),
            Done::Steps { said, .. } => said.clone(), Done::Undone(d, _) | Done::Sealed(d, _) => d.said(), Done::Fixed(t, ..) => t.clone(),
            Done::Coll(_, c, _) => format!("Changed the collection {}", c.name),
        }
    }
    /// What to show and select afterwards.
    pub fn shows(&self) -> Option<PathBuf> {
        match self {
            Done::Renamed(_, p) | Done::Made(p) | Done::Turned(p, _) => Some(p.clone()), Done::Put(v) => v.first().map(|v| v.1.clone()), Done::Renames(v) => settled(v).pop().map(|v| v.1), Done::Unnamed(v) => v.first().map(|v| v.0.clone()),
            Done::Steps { steps, name, .. } => name.clone().or_else(|| steps.iter().rev().find_map(|s| match s { Done::Made(_) | Done::Binned(_) => None, s => s.shows() })), Done::Undone(_, d) | Done::Sealed(d, _) => d.shows(), _ => None,
        }
    }
    /// What this left in the Recycle Bin.
    fn binned(&self) -> Vec<&PathBuf> {
        match self { Done::Binned(v) => v.iter().filter(|x| x.1.is_some()).map(|x| &x.0).collect(), Done::Steps { steps, .. } => steps.iter().flat_map(Done::binned).collect(), Done::Sealed(d, _) => d.binned(), _ => vec![] }
    }
    /// How many things this moved, copied or renamed. Folders made on the way don't count.
    fn count(&self) -> usize {
        match self { Done::Put(v) => v.len(), Done::Binned(v) => v.len(), Done::Renames(v) | Done::Unnamed(v) => v.len(), Done::Renamed(..) | Done::Turned(..) => 1, Done::Steps { steps, .. } => steps.iter().map(Done::count).sum(), Done::Sealed(d, _) => d.count(), _ => 0 }
    }
    /// Something new that a person will want to name now: open the field for it.
    pub fn to_name(&self) -> Option<&PathBuf> { match self { Done::Made(p) => Some(p), Done::Steps { name, .. } => name.as_ref(), Done::Sealed(d, _) => d.to_name(), _ => None } }
    /// Whether it may be tried again when taking it back did not work: everything that is still as it was then.
    pub fn stays(&self) -> bool { !matches!(self.bare(), Done::Fixed(..) | Done::Coll(..)) }
}
fn step(said: String, steps: Vec<Done>) -> Done { Done::Steps { said, steps, name: None } }
pub fn place(d: &Path) -> String { if d.parent().is_none() { d.to_string_lossy().into_owned() } else { file_name(d) } }
/// "photo.jpg", "3 files", or "3 items" when folders may be among them.
fn so_many<'a>(v: impl Iterator<Item = &'a PathBuf>) -> String {
    let (mut n, mut files, mut first) = (0, true, None);
    for p in v { n += 1; first = first.or(Some(p)); files &= !tide_core::kind::ext(&file_name(p)).is_empty(); }
    match (n, first) { (1, Some(p)) => file_name(p), _ => format!("{n} {}", if files { "files" } else { "items" }) }
}
#[derive(Clone, Debug)]
pub enum Op { Bin(Vec<PathBuf>), Rename(PathBuf, String), Renames(Vec<(PathBuf, String)>), /// A picture from the clipboard, already a PNG.
    Picture(PathBuf, Vec<u8>), Folder(PathBuf), Put(Vec<PathBuf>, PathBuf, bool), /// Also does it again, when given what undoing gave back.
    Undo(Done), /// The same, after a person said that what came in since into these may go along.
    Sure(Done, Vec<PathBuf>),
    /// A second one of each, beside it.
    Copy2(Vec<PathBuf>),
    /// An empty text file in this folder.
    Text(PathBuf),
    /// All of them into a new folder where they are.
    Gather(Vec<PathBuf>),
    /// Unpacks an archive beside it.
    Unpack(PathBuf),
    /// One zip of all of these, beside them.
    Pack(Vec<PathBuf>, Option<String>),
    /// Many moves as one step, each to its own new path. Folders that are missing are made.
    Sort(Vec<(PathBuf, PathBuf)>),
    /// Turns a picture to the right (true) or to the left.
    Turn(PathBuf, bool),
    /// Files that something else has just made, so that they can be undone.
    Made(Vec<PathBuf>) }
impl Op {
    /// With whole names: Windows tells what it did in those, and what is told in other names than were asked is taken for something else.
    fn whole(self) -> Op {
        let all = |v: Vec<PathBuf>| v.into_iter().map(unshort).collect::<Vec<_>>();
        match self {
            Op::Bin(v) => Op::Bin(all(v)),
            Op::Rename(p, n) => Op::Rename(unshort(p), n),
            Op::Renames(v) => Op::Renames(v.into_iter().map(|(p, n)| (unshort(p), n)).collect()),
            Op::Picture(p, b) => Op::Picture(unshort(p), b),
            Op::Folder(p) => Op::Folder(unshort(p)),
            Op::Put(v, to, moving) => Op::Put(all(v), unshort(to), moving),
            Op::Copy2(v) => Op::Copy2(all(v)),
            Op::Text(p) => Op::Text(unshort(p)),
            Op::Gather(v) => Op::Gather(all(v)),
            Op::Unpack(p) => Op::Unpack(unshort(p)),
            Op::Pack(v, n) => Op::Pack(all(v), n),
            Op::Sort(v) => Op::Sort(v.into_iter().map(|(a, b)| (unshort(a), unshort(b))).collect()),
            Op::Turn(p, right) => Op::Turn(unshort(p), right),
            Op::Made(v) => Op::Made(all(v)),
            // These come from what was done before.
            op @ (Op::Undo(_) | Op::Sure(..)) => op,
        }
    }
}

/// Work that other parts of Tide do. `main` sets them once, before the first window.
pub struct Makers {
    /// The archive, the folder to put it in, a call with (done, all) now and then, and when to stop. Gives back what to show.
    pub unpack: fn(&Path, &Path, &dyn Fn(u64, u64), &AtomicBool) -> std::result::Result<PathBuf, String>,
    /// The files, and the zip to make. It is not there yet.
    pub pack: fn(&[PathBuf], &Path, &dyn Fn(u64, u64), &AtomicBool) -> std::result::Result<(), String>,
    pub turn: fn(&Path, bool) -> std::result::Result<(), String>,
}
pub static MAKERS: OnceLock<Makers> = OnceLock::new();
fn makers() -> std::result::Result<&'static Makers, String> { MAKERS.get().ok_or_else(|| "This Tide can't do that".into()) }

/// Something under way, as it is this moment.
#[derive(Clone, Debug)]
#[allow(dead_code)] // The checks look at all of it.
pub struct Flow {
    pub id: u64, /// The window it was asked for in.
    pub owner: isize, /// "Moving 3 files to Photos"
    pub what: String, /// Bytes. `all` grows while it is still being counted, and is 0 before that and when nobody knows.
    pub done: u64, pub all: u64, pub since: Instant, /// How long it has been working, without the time it was held.
    pub worked: Duration, pub paused: bool, /// Asked to stop; it takes a moment.
    pub stop: bool, /// Windows is asking something and waits for the answer.
    pub asks: bool, /// Taking a move back can only be held, not stopped: half of it would then be here and half there.
    pub can_stop: bool }
impl Flow {
    /// How much longer, when it goes on like this. `None` in the first second and while nothing is known.
    pub fn left(&self) -> Option<Duration> { if self.worked.as_secs() < 1 || self.done == 0 || self.all < self.done { None } else { Some(self.worked.mul_f64((self.all - self.done) as f64 / self.done as f64)) } }
}
#[derive(Default)]
pub struct Rest { from: Option<Instant>, total: Duration }
pub struct Live { id: u64, owner: isize, what: String, since: Instant, can_stop: bool, done: AtomicU64, all: AtomicU64, held: Mutex<Rest>, bell: Condvar, stop: AtomicBool, asks: AtomicBool, /// It is writing over an older file, which would be lost if it stopped now.
    over: AtomicBool }
static FLOWS: Mutex<Vec<Arc<Live>>> = Mutex::new(vec![]);
/// Ends the program when what is to be written is written. Not the gentle way, where every part of Windows that was used is asked
/// to clean up after itself: one of them may wait for a thread that is no more, and then the program never ends.
/// Files that were copied can still be pasted afterwards, so Windows gets them now instead of when somebody asks.
pub fn leave(code: i32) -> ! { tide_core::store::rest(); unsafe { let _ = OleFlushClipboard(); let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), code as u32); } std::process::exit(code) }
/// A few at a time. A hundred pictures turned at once would each want their own memory and their own piece of the disk.
struct Turnstile;
static IN: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());
impl Turnstile { fn enter() -> Turnstile { let mut n = IN.1.wait_while(IN.0.hold(), |n| *n >= 4).unwrap_or_else(|e| e.into_inner()); *n += 1; Turnstile } }
impl std::ops::Drop for Turnstile { fn drop(&mut self) { *IN.0.hold() -= 1; IN.1.notify_one(); } }
/// Everything under way, oldest first. Fast, for the drawing thread. Short things are in it, too: show what has `worked` for half a second.
pub fn flows() -> Vec<Flow> {
    FLOWS.hold().iter().map(|l| {
        let (paused, worked) = { let h = l.held.hold(); (h.from.is_some(), h.from.unwrap_or_else(Instant::now).saturating_duration_since(l.since).saturating_sub(h.total)) };
        Flow { id: l.id, owner: l.owner, what: l.what.clone(), done: l.done.load(Relaxed), all: l.all.load(Relaxed), since: l.since, worked, paused, stop: l.stop.load(Relaxed), asks: l.asks.load(Relaxed), can_stop: l.can_stop }
    }).collect()
}
fn live(id: u64) -> Option<Arc<Live>> { FLOWS.hold().iter().find(|l| l.id == id).cloned() }
/// Holds it, also in the middle of a large file, or lets it go on. Fast. The files it is at stay open meanwhile.
pub fn hold(id: u64, on: bool) {
    let Some(l) = live(id) else { return };
    let mut h = l.held.hold();
    match (on, h.from) { (true, None) if !l.stop.load(Relaxed) => h.from = Some(Instant::now()), (false, Some(f)) => { h.total += f.elapsed(); h.from = None } _ => {} }
    l.bell.notify_all();
}
/// Stops it, also in the middle of a large file and while it is held. What is done by then stays and can be undone, and
/// no half file is left. A file that is just being written over another one is finished first. Fast; false when it can't be stopped.
pub fn cancel(id: u64) -> bool {
    let Some(l) = live(id).filter(|l| l.can_stop) else { return false };
    let mut h = l.held.hold();
    l.stop.store(true, Relaxed);
    if let Some(f) = h.from.take() { h.total += f.elapsed(); }
    l.bell.notify_all();
    true
}
impl Live {
    /// Waits here for as long as somebody holds it.
    pub fn wait(&self) { let mut h = self.held.hold(); while h.from.is_some() { h = self.bell.wait(h).unwrap_or_else(|e| e.into_inner()); } }
    pub fn at(&self, done: u64, all: u64) { self.done.store(done, Relaxed); self.all.store(all, Relaxed); self.wait(); }
    pub fn stopped(&self) -> bool { self.stop.load(Relaxed) }
}
/// In the list for as long as this lives, whatever happens.
pub struct Going(Arc<Live>);
impl std::ops::Deref for Going { type Target = Arc<Live>; fn deref(&self) -> &Arc<Live> { &self.0 } }
impl Drop for Going { fn drop(&mut self) { FLOWS.hold().retain(|l| l.id != self.0.id); } }
pub fn going(owner: isize, what: String, can_stop: bool) -> Going {
    static NO: AtomicU64 = AtomicU64::new(1);
    let l = Arc::new(Live { id: NO.fetch_add(1, Relaxed), owner, what, since: Instant::now(), can_stop, done: Default::default(), all: Default::default(), held: Default::default(), bell: Condvar::new(), stop: Default::default(), asks: Default::default(), over: Default::default() });
    FLOWS.hold().push(l.clone());
    Going(l)
}
/// Shows what the windows' own work is at on the button of `hwnd` in the taskbar. For the thread of that window; call it
/// whenever it looks at `flows`, only a change goes on to Windows.
pub fn taskbar(hwnd: HWND, v: &[Flow]) {
    thread_local! { static BAR: std::cell::RefCell<(Option<ITaskbarList3>, std::collections::HashMap<isize, (i32, u64)>)> = Default::default(); }
    let mine: Vec<&Flow> = v.iter().filter(|f| f.owner == hwnd.0 as isize && f.worked.as_millis() > 400).collect();
    let (done, all) = mine.iter().fold((0u64, 0u64), |s, f| (s.0.saturating_add(f.done.min(f.all)), s.1.saturating_add(f.all)));
    let state = if mine.is_empty() { TBPF_NOPROGRESS } else if mine.iter().all(|f| f.paused || f.asks) { TBPF_PAUSED } else if all == 0 { TBPF_INDETERMINATE } else { TBPF_NORMAL };
    let part = if all == 0 { 0 } else { (done as u128 * 1000 / all as u128) as u64 };
    BAR.with(|b| unsafe {
        let mut b = b.borrow_mut();
        let was = b.1.get(&(hwnd.0 as isize)).copied().unwrap_or((TBPF_NOPROGRESS.0, 0));
        if was == (state.0, part) { return; }
        if b.0.is_none() { b.0 = CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok().filter(|t| t.HrInit().is_ok()); }
        if let Some(t) = &b.0 {
            if was.0 != state.0 { let _ = t.SetProgressState(hwnd, state); }
            if state == TBPF_NORMAL || state == TBPF_PAUSED && all > 0 { let _ = t.SetProgressValue(hwnd, part, 1000); }
        }
        if state == TBPF_NOPROGRESS { b.1.remove(&(hwnd.0 as isize)); } else { b.1.insert(hwnd.0 as isize, (state.0, part)); }
    })
}

fn plain(e: Error) -> String { let m = e.message(); if m.is_empty() { "Windows would not do that".to_string() } else { m } }
/// Nobody wants to hear about a mistake after pressing "Cancel".
fn called_off(e: &Error) -> bool { matches!(e.code().0 as u32, 0x8007_04C7 | 0x8027_0000) }
/// What came of it: from where, and what it is called now.
#[derive(Default)]
struct Ran { log: Vec<(Option<PathBuf>, PathBuf)>, wrong: Option<Error>, /// What went for good.
    lost: Vec<PathBuf>, /// What still was where it had been when the new one arrived, asked at that moment: later another one can be there.
    stays: std::collections::HashSet<PathBuf> }
impl Ran { fn left(&self, p: &Path) -> bool { self.stays.contains(p) && tide_core::dir::here(p) } }
/// Lets Windows do it, and listens. `into`: only what ends up directly in one of these is noted down, which is enough for copies.
fn engine(owner: isize, live: &Arc<Live>, flags: FILEOPERATION_FLAGS, into: Option<Vec<PathBuf>>, add: impl FnOnce(&IFileOperation) -> Result<()>) -> Result<Ran> {
    #[cfg(test)]
    let flags = flags | tests::YES.with(|y| y.get());
    unsafe {
        let f: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        if owner != 0 { let _ = f.SetOwnerWindow(HWND(owner as _)); }
        // Windows' own window stays away because there is another one that it reports to. Its questions still come.
        // Exactly what was named: Windows would take the folder of a saved web page along, and undo would know nothing of it.
        f.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | FOF_NO_CONNECTED_ELEMENTS | FOFX_ADDUNDORECORD | flags)?;
        let d: IOperationsProgressDialog = Dial { live: live.clone() }.into();
        f.SetProgressDialog(&d)?;
        let log: std::rc::Rc<std::cell::RefCell<Vec<(Option<PathBuf>, PathBuf)>>> = Default::default();
        let lost: std::rc::Rc<std::cell::RefCell<Vec<PathBuf>>> = Default::default();
        let stays: std::rc::Rc<std::cell::RefCell<std::collections::HashSet<PathBuf>>> = Default::default();
        let sink: IFileOperationProgressSink = Sink { log: log.clone(), lost: lost.clone(), stays: stays.clone(), into, live: live.clone(), was: Default::default(), naming: Default::default() }.into();
        let c = f.Advise(&sink)?;
        let r = add(&f).and_then(|_| f.PerformOperations());
        let _ = f.Unadvise(c);
        Ok(Ran { log: log.take(), wrong: r.err(), lost: lost.take(), stays: stays.take() })
    }
}
/// What a move did, exactly, also when it was stopped or failed half way: whole things that are gone from where they were,
/// and folders that were made because only a part of what is in them has arrived.
fn moves(ran: &Ran) -> Vec<Done> {
    let (mut steps, mut put, mut whole) = (vec![], vec![], std::collections::HashSet::new());
    for (from, to) in &ran.log {
        let Some(from) = from else { continue };
        if to.ancestors().skip(1).any(|a| whole.contains(a)) { continue; }
        if !ran.left(from) { whole.insert(to.as_path()); put.push((Some(from.clone()), to.clone())); }
        else if tide_core::dir::itself(to).is_ok_and(|m| m.is_dir()) { steps.push(Done::Made(to.clone())); }
        // It arrived but could not be taken away from where it was: that makes it a copy.
        else if tide_core::dir::here(to) { put.push((None, to.clone())); }
    }
    if !put.is_empty() { steps.push(Done::Put(put)); }
    steps
}
/// One step as it is, several under one name.
fn as_one(said: String, mut steps: Vec<Done>) -> Option<Done> { match steps.len() { 0 => None, 1 => steps.pop(), _ => Some(step(said, steps)) } }
type Out = std::result::Result<(Option<Done>, String), String>;

/// Runs on a worker with its own apartment. `Err` carries words for a person.
/// Taking something back gives `Done::Undone`, and `Op::Undo` of that does it again.
pub fn run_op(owner: isize, op: Op) -> Out {
    ARRIVED.take();
    let op = op.whole();
    // What Tide itself has to say about it, once it is known which files came of it.
    act(owner, op).map(|(d, w)| (d.map(|d| match d { Done::Undone(was, by) => Done::Undone(was, Box::new(by.sealed())), d @ (Done::Fixed(..) | Done::Coll(..)) => d, d => d.sealed() }), w))
}
const TAKEN: &str = ". Something else has the other names now";
fn act(owner: isize, op: Op) -> Out {
    match op {
        Op::Undo(Done::Undone(was, by)) => {
            let n = by.count();
            let (d, w) = undo(owner, *by, &Seals::new())?;
            // Not all of it, because something else has some of the names now, or some of it is no more.
            let came = d.as_ref().map_or(0, Done::count);
            let w = if w.is_empty() { w } else if came < n { format!("{came} of {n} done again{}", if w.ends_with(TAKEN) { TAKEN } else { "" }) } else { format!("{}, again", was.said()) };
            Ok((d, w))
        }
        Op::Undo(d) => {
            let was = d.clone();
            let (by, w) = undo(owner, d, &Seals::new())?;
            // Something may have been written into it since, so nobody should have to guess where it went.
            let bin: Vec<&PathBuf> = by.iter().flat_map(Done::binned).collect();
            let w = if w.ends_with("ndone") && !bin.is_empty() { format!("{w}. In the Recycle Bin now: {}", so_many(bin.into_iter())) } else { w };
            Ok((by.map(|by| Done::Undone(Box::new(was.only(&by)), Box::new(by))), w))
        }
        Op::Sure(d, _) => act(owner, Op::Undo(d)),
        Op::Bin(paths) => bin(owner, paths),
        Op::Put(paths, to, moving) => put(owner, paths, to, moving),
        Op::Rename(from, name) => {
            let cut = name.trim_end().ends_with('.');
            let name = tide_core::rename::tidy(&name).to_string();
            if let Some(w) = tide_core::rename::wrong(&name) { return Err(w); }
            let to = from.with_file_name(&name);
            if to == from { return Ok((None, String::new())); }
            move_exact(&from, &to)?;
            Ok((Some(Done::Renamed(from, to)), if cut { format!("Renamed to {name}, because Windows can't keep a dot at the end") } else { format!("Renamed to {name}") }))
        }
        Op::Renames(v) => {
            for (p, n) in &v { if let Some(w) = tide_core::rename::wrong(n) { return Err(w); } plain_names([&p.with_file_name(n)])?; }
            let v: Vec<(PathBuf, PathBuf)> = v.into_iter().map(|(p, n)| { let t = p.with_file_name(n); (p, t) }).filter(|(a, b)| a != b).collect();
            if v.is_empty() { return Ok((None, String::new())); }
            many_names(&v, false)?;
            let n = v.len();
            Ok((Some(Done::Renames(v)), format!("{n} renamed")))
        }
        Op::Picture(at, png) => {
            let t = unsafe { GetLocalTime() };
            let p = new_file(&at, &format!("Picture {}-{:02}-{:02} {:02}.{:02}.png", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute), &png)?;
            let w = format!("{} made from the clipboard", file_name(&p));
            Ok((Some(step(format!("Made {}", file_name(&p)), vec![Done::Put(vec![(None, p)])])), w))
        }
        Op::Text(at) => { let p = new_file(&at, "New text file.txt", b"")?; Ok((Some(Done::Made(p)), "New text file made".into())) }
        Op::Folder(at) => Ok((Some(Done::Made(new_folder(&at)?)), "New folder made".into())),
        Op::Copy2(paths) => copy2(owner, paths),
        Op::Gather(paths) => gather(owner, paths),
        Op::Sort(v) => sort(owner, v),
        Op::Unpack(p) => {
            let _turn = Turnstile::enter();
            let m = makers()?;
            plain_names([&p])?;
            let at = p.parent().ok_or("There is no folder to unpack it in")?;
            let l = going(owner, format!("Unpacking {}", file_name(&p)), true);
            let new = (m.unpack)(&p, at, &|d, a| l.at(d, a), &l.stop)?;
            drop(l);
            let said = format!("Unpacked {}", file_name(&p));
            let words = format!("{} unpacked to {}", file_name(&p), file_name(&new));
            Ok((Some(step(said, vec![Done::Put(vec![(None, new)])])), words))
        }
        Op::Pack(mut paths, name) => {
            let m = makers()?;
            plain_names(&paths)?;
            paths.retain(|p| tide_core::dir::here(p));
            let at = together(&mut paths)?;
            // One gives its own name, several the name of the folder they lie in.
            let stem = match &paths[..] { [p] => { let n = file_name(p); if p.is_dir() { n } else { p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(n) } } _ => at.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or("Files".into()) };
            let stem = match name { Some(n) => { let n = tide_core::rename::tidy(&n).to_string(); if let Some(w) = tide_core::rename::wrong(&n) { return Err(w); } n } None => stem };
            let to = tide_core::rename::free(&at, &format!("{stem}.zip"), false, &tide_core::dir::here);
            let l = going(owner, format!("Packing {} into {}", so_many(paths.iter()), file_name(&to)), true);
            (m.pack)(&paths, &to, &|d, a| l.at(d, a), &l.stop)?;
            Ok((Some(step(format!("Packed {} into {}", so_many(paths.iter()), file_name(&to)), vec![Done::Put(vec![(None, to.clone())])])), format!("{} made", file_name(&to))))
        }
        Op::Turn(p, right) => { let _turn = Turnstile::enter(); (makers()?.turn)(&p, right)?; let d = Done::Turned(p, right); let w = d.said(); Ok((Some(d), w)) }
        Op::Made(v) => {
            let v: Vec<PathBuf> = v.into_iter().filter(|p| tide_core::dir::here(p)).collect();
            if v.is_empty() { return Ok((None, String::new())); }
            let said = format!("Made {}", so_many(v.iter()));
            Ok((Some(step(said.clone(), vec![Done::Put(v.into_iter().map(|p| (None, p)).collect())])), said))
        }
    }
}
/// What a deletion really took away, each with its place in the bin, and how many are still where they were.
fn went(paths: Vec<PathBuf>, log: &std::collections::HashMap<String, PathBuf>, lost: &std::collections::HashSet<String>, well: bool) -> (Vec<(PathBuf, Option<PathBuf>)>, usize) {
    // Some drives do the work and don't tell. Else, what Windows says nothing about was taken by somebody else meanwhile.
    let mute = well && log.is_empty() && lost.is_empty();
    let (mut gone, mut left) = (vec![], 0);
    for p in paths {
        let l = p.to_string_lossy().to_lowercase();
        let b = log.get(&l).cloned();
        // What Windows says is true also when another one has that name by now.
        if b.is_some() || lost.contains(&l) { gone.push((p, b)) } else if tide_core::dir::here(&p) { left += 1 } else if mute { gone.push((p, b)) }
    }
    (gone, left)
}
fn bin(owner: isize, mut paths: Vec<PathBuf>) -> Out {
    plain_names(&paths)?;
    paths.retain(|p| tide_core::dir::here(p));
    if paths.is_empty() { return Err("It is not there any more".into()); }
    let n = paths.len();
    let l = going(owner, format!("Deleting {}", so_many(paths.iter())), true);
    let a = many(&paths).map_err(plain)?;
    // Asks first when something is too big for the bin or lives where there is none. FOF_NOCONFIRMATION would silence
    // that question as well, and then it would be gone for good.
    let ran = engine(owner, &l, FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE, None, |f| unsafe { f.DeleteItems(&a) }).map_err(plain)?;
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    let log: std::collections::HashMap<String, PathBuf> = ran.log.into_iter().filter_map(|(f, b)| Some((low(&f?), b))).collect();
    let lost: std::collections::HashSet<String> = ran.lost.iter().map(|p| low(p)).collect();
    let (gone, left) = went(paths, &log, &lost, ran.wrong.is_none());
    if gone.is_empty() {
        // Folders that were being deleted for good and are not empty yet.
        if !lost.is_empty() { let t = format!("Stopped. {} {} already deleted for good", lost.len(), if lost.len() == 1 { "file was" } else { "files were" }); return Ok((Some(Done::Fixed(t.clone(), ran.lost.into_iter().map(|p| (p, None)).collect(), vec![])), t)); }
        return Err(ran.wrong.filter(|e| !called_off(e)).map(plain).unwrap_or_else(|| if left == 0 { "It is not there any more" } else { "Nothing was deleted" }.into()));
    }
    let words = if gone.len() < n { format!("{} of {n} moved to the Recycle Bin, {}", gone.len(), if l.stopped() { "then stopped" } else if left == 0 { "the rest are not there any more" } else { "the rest are in use" }) } else if n == 1 { format!("{} moved to the Recycle Bin", file_name(&gone[0].0)) } else { format!("{n} items moved to the Recycle Bin") };
    // Windows asks before it deletes something for good. Then it must not be said to lie in the bin.
    let lost = gone.iter().filter(|g| g.1.is_none()).count();
    let words = if lost == 0 { words } else if lost == gone.len() { if lost == 1 { format!("{} deleted for good", file_name(&gone[0].0)) } else { format!("{lost} items deleted for good") } } else { format!("{words}, {lost} of them deleted for good") };
    Ok((Some(Done::Binned(gone)), words))
}
/// What goes into which folder, so that a folder joins the one of the same name that is there already, without a question
/// about that. Files that clash are still asked about.
fn joined(paths: &[PathBuf], to: &Path, stop: &dyn Fn() -> bool) -> std::result::Result<Joined, String> {
    use tide_core::dir::{exact, itself};
    // A link counts as a thing of its own, never as the folder it leads to.
    let folder = |p: &Path| itself(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
    let mut j = Joined::default();
    let mut out: Vec<Option<(PathBuf, PathBuf)>> = vec![];
    let mut first: std::collections::HashMap<String, usize> = Default::default();
    let mut todo: Vec<(PathBuf, PathBuf)> = paths.iter().rev().map(|p| (p.clone(), to.to_path_buf())).collect();
    while let Some((p, d)) = todo.pop() {
        let t = d.join(p.file_name().unwrap_or_default());
        // Into itself: Windows says no to that in its own words.
        let same = alike(&p, &t) || tide_core::dir::inside(&d, &p);
        let goes = !stop() && !same && folder(&p);
        // Two folders of one name from two places: they get a common one first, and then both join it.
        if goes && !tide_core::dir::here(&t) {
            let low = t.to_string_lossy().to_lowercase();
            if let Some((q, d)) = first.get(&low).and_then(|&i| out[i].take_if(|x| folder(&x.0))) {
                if let Err(e) = std::fs::create_dir(exact(&t)) { j.undo(); return Err(words(&e)); }
                j.made.push(t.clone());
                todo.push((p, d.clone()));
                todo.push((q, d));
                continue;
            }
            first.entry(low).or_insert(out.len());
        }
        match if goes && folder(&t) { std::fs::read_dir(exact(&p)).ok() } else { None } {
            Some(v) => { let n = todo.len(); todo.extend(v.flatten().map(|e| (p.join(e.file_name()), t.clone()))); j.empty.push(Left { bare: todo.len() == n, at: p, to: t }); }
            None => out.push(Some((p, d))),
        }
    }
    j.empty.reverse();
    j.out = out.into_iter().flatten().collect();
    Ok(j)
}
/// What goes into which folder, the folders that a move leaves empty, those inside first, and the ones made for it, the outermost first.
#[derive(Default)]
struct Joined { out: Vec<(PathBuf, PathBuf)>, empty: Vec<Left>, made: Vec<PathBuf> }
/// A folder that joins another one. `bare`: there was nothing in it.
struct Left { at: PathBuf, to: PathBuf, bare: bool }
impl Joined { fn undo(&mut self) { while let Some(d) = self.made.pop() { sweep(&d); } } }
fn put(owner: isize, paths: Vec<PathBuf>, to: PathBuf, moving: bool) -> Out {
    let (to, paths) = (spelled(&to), paths.iter().map(|p| clean(p)).collect::<Vec<_>>());
    plain_names(paths.iter().chain([&to]))?;
    // A copy into its own folder gets a new name; anything else that clashes is asked about.
    let same = paths.iter().all(|p| p.parent().is_some_and(|d| alike(d, &to)));
    if moving && same { return Ok((None, String::new())); }
    if paths.iter().any(|p| tide_core::dir::inside(&to, p) || alike(&to, p)) { return Err("A folder can't go into itself".into()); }
    let l = going(owner, format!("{} {} to {}", if moving { "Moving" } else { "Copying" }, so_many(paths.iter()), place(&to)), true);
    // On its own drive a folder only gets another place, with whatever is in it.
    if !moving || paths.iter().any(|p| p.components().next() != to.components().next()) { plain_inside(&paths)?; }
    let mut j = joined(&paths, &to, &|| l.stopped())?;
    if let Err(e) = plain_names(j.out.iter().map(|x| &x.0)) { j.undo(); return Err(e); }
    let (v, empty) = (std::mem::take(&mut j.out), std::mem::take(&mut j.empty));
    let mut by: std::collections::BTreeMap<PathBuf, Vec<PathBuf>> = Default::default();
    for (p, d) in v { by.entry(d).or_default().push(p); }
    let into: Vec<PathBuf> = by.keys().cloned().collect();
    let asked: usize = by.values().map(Vec::len).sum();
    // A common folder that nothing goes into was empty in every place, and is wanted all the same.
    let bare: Vec<PathBuf> = j.made.iter().filter(|m| !into.iter().any(|d| tide_core::dir::inside(d, m) || alike(d, m))).cloned().collect();
    // Whatever is here already belongs to somebody. What takes such a place replaces it, and undo can't bring that back.
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    let there: std::collections::HashSet<String> = if same { Default::default() } else { by.iter().flat_map(|(d, v)| v.iter().map(|p| d.join(p.file_name().unwrap_or_default()))).filter(|t| tide_core::dir::here(t)).map(|t| low(&t)).collect() };
    // Several files that all want one name in there: when one of them took another's place, no way leads back.
    let mut rivals: std::collections::HashMap<String, Vec<PathBuf>> = Default::default();
    for (d, p) in by.iter().flat_map(|(d, v)| v.iter().map(move |p| (d, p))) { rivals.entry(low(&d.join(p.file_name().unwrap_or_default()))).or_default().push(p.clone()); }
    rivals.retain(|_, v| v.len() > 1);
    let mut ran = if by.is_empty() { Ran::default() } else {
        engine(owner, &l, if same { FOF_RENAMEONCOLLISION } else { FILEOPERATION_FLAGS(0) }, (!moving).then(|| into.clone()), |f| unsafe {
            for (d, a) in &by {
                let a = many(a)?;
                let d = item(d)?;
                if moving { f.MoveItems(&a, &d) } else { f.CopyItems(&a, &d) }?;
            }
            Ok(())
        }).map_err(|e| { j.undo(); plain(e) })?
    };
    // Some drives do the work and don't tell. What was asked for and is there now was done.
    if ran.log.is_empty() && !same {
        for (d, p) in by.iter().flat_map(|(d, v)| v.iter().map(move |p| (d, p))) {
            let t = d.join(p.file_name().unwrap_or_default());
            if !there.contains(&low(&t)) && tide_core::dir::here(&t) && (!moving || !tide_core::dir::here(p)) { ran.log.push((moving.then(|| p.clone()), t)); }
        }
    }
    let halfway = ran.wrong.is_some() || l.stopped();
    // The ones made for it go again when nothing came, those inside first.
    let mut made = std::mem::take(&mut j.made);
    made.reverse();
    made.retain(|d| !halfway && bare.contains(d) || !sweep(d));
    made.reverse();
    // A folder that still holds something, because that was passed over, stays. So does one that has no counterpart in the
    // other place, and when it was stopped, one that was empty: there is always one of the two.
    let there_too = |d: &Path| tide_core::dir::itself(d).is_ok_and(|m| m.is_dir() && (!halfway || std::fs::read_dir(tide_core::dir::exact(d)).is_ok_and(|mut v| v.next().is_some())));
    let swept: Vec<PathBuf> = if moving { empty.iter().filter(|d| !(halfway && d.bare) && there_too(&d.to) && sweep(&d.at)).map(|d| d.at.clone()).collect() } else { vec![] };
    // Only the things that were asked for, not every file inside them.
    let ours: std::collections::HashSet<String> = into.iter().map(|p| low(p)).collect();
    let came = ran.log.iter().filter(|(_, t)| t.parent().is_some_and(|d| ours.contains(&low(d)))).count();
    let mut once = std::collections::HashSet::new();
    let top: Vec<&(Option<PathBuf>, PathBuf)> = ran.log.iter().filter(|(_, t)| t.parent().is_some_and(|d| ours.contains(&low(d))) && once.insert(low(t))).collect();
    let mixed = moving && rivals.values().any(|v| {
        let came = v.iter().filter(|p| ran.log.iter().any(|x| x.0.as_ref().is_some_and(|f| alike(f, p) || tide_core::dir::inside(f, p)))).count();
        let names: std::collections::HashSet<String> = ran.log.iter().filter(|x| x.0.as_ref().is_some_and(|f| v.iter().any(|p| alike(f, p)))).map(|x| low(&x.1)).collect();
        came > names.len()
    });
    if top.is_empty() && swept.is_empty() && made.is_empty() { return match ran.wrong { Some(e) if !called_off(&e) => Err(plain(e)), _ => Ok((None, if empty.is_empty() { "Stopped, nothing changed" } else { "Nothing new to put there" }.into())) }; }
    // In folders that were joined, some of it may have been passed over.
    let less = halfway || !empty.is_empty() && came < asked;
    let what = if !empty.is_empty() { so_many(paths.iter()) } else if top.len() == 1 { file_name(&top[0].1) } else { format!("{} items", top.len()) };
    let how = if moving { "moved" } else { "copied" };
    let part = |how: &str| format!("{how} a part of {what} to {}", place(&to));
    let words = if halfway { format!("Stopped. What was {how} by then is in {}", place(&to)) } else if less { part(if moving { "Moved" } else { "Copied" }) } else { format!("{what} {how} to {}", place(&to)) };
    if mixed || top.iter().any(|(_, t)| there.contains(&low(t))) { let words = format!("{words}. Something was replaced, so it can't be undone");
        // Of several that took one name only the last one is there.
        let mut last = std::collections::HashSet::new();
        let mut went: Vec<(PathBuf, Option<PathBuf>)> = ran.log.iter().rev().filter_map(|(f, t)| { let f = f.as_ref()?; let new = last.insert(low(t)); (!ran.left(f)).then(|| (f.clone(), new.then(|| t.clone()))) }).collect();
        went.reverse();
        // And the folders that are no more, or whoever follows one of them would take a new one of that name for it.
        went.extend(swept.into_iter().map(|d| (d, None)));
        return Ok((Some(Done::Fixed(words.clone(), went, top.iter().filter(|x| there.contains(&low(&x.1))).map(|x| x.1.clone()).collect())), words)); }
    let new = made.iter().cloned().map(Done::Made);
    let done = if !moving {
        let d = Done::Put(top.into_iter().cloned().collect());
        if matches!(&d, Done::Put(v) if v.is_empty()) { Some(step(format!("Copied {what} to {}", place(&to)), new.collect())) } else { Some(if less { step(part("Copied"), new.chain([d]).collect()) } else if made.is_empty() { d } else { step(format!("Copied {what} to {}", place(&to)), new.chain([d]).collect()) }) }
    } else if empty.is_empty() {
        let v = moves(&ran);
        if less && !v.is_empty() { Some(step(part("Moved"), v)) } else { as_one(part("Moved"), v) }
    } else {
        // Two folders became one. Only what came goes back, into folders that are made again first, the outermost before the others.
        let steps = new.chain(moves(&ran)).chain(swept.into_iter().map(|d| away(d, true))).collect();
        Some(step(if less { part("Moved") } else { format!("Moved {what} to {}", place(&to)) }, steps))
    };
    Ok((done, words))
}
/// The folder all of them lie in, at whatever depth. What lies in another one of them goes along with that one, so it is taken off the list.
fn together(paths: &mut Vec<PathBuf>) -> std::result::Result<PathBuf, String> {
    if paths.is_empty() { return Err("It is not there any more".into()); }
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    let all: std::collections::HashSet<String> = paths.iter().map(|p| low(p)).collect();
    let mut seen = std::collections::HashSet::new();
    paths.retain(|p| seen.insert(low(p)) && !p.ancestors().skip(1).any(|a| all.contains(&low(a))));
    let mut at = paths[0].parent().ok_or("A whole drive can't be used for this")?.to_path_buf();
    for p in &paths[1..] { while !p.parent().is_some_and(|d| tide_core::dir::inside(d, &at)) { if !at.pop() { return Err("These are on different drives".into()); } } }
    Ok(at)
}
fn new_file(at: &Path, name: &str, b: &[u8]) -> std::result::Result<PathBuf, String> {
    for _ in 0..100 {
        let p = tide_core::rename::free(at, name, false, &tide_core::dir::here);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(tide_core::dir::exact(&p)) {
            Ok(mut f) => { use std::io::Write; if let Err(e) = f.write_all(b) { drop(f); let _ = std::fs::remove_file(tide_core::dir::exact(&p)); return Err(words(&e)); } return Ok(p) }
            // Somebody was quicker.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(words(&e)),
        }
    }
    Err("Could not find a free name".into())
}
fn new_folder(at: &Path) -> std::result::Result<PathBuf, String> {
    for i in 1..1000 {
        let p = at.join(if i == 1 { "New folder".to_string() } else { format!("New folder {i}") });
        match std::fs::create_dir(tide_core::dir::exact(&p)) { Ok(()) => return Ok(p), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue, Err(e) => return Err(words(&e)) }
    }
    Err("Could not find a free name".into())
}
fn copy2(owner: isize, mut paths: Vec<PathBuf>) -> Out {
    plain_names(&paths)?;
    paths.retain(|p| tide_core::dir::here(p) && p.parent().is_some());
    if paths.is_empty() { return Err("It is not there any more".into()); }
    plain_inside(&paths)?;
    let mut taken = std::collections::HashSet::new();
    let v: Vec<(PathBuf, PathBuf)> = paths.into_iter().filter_map(|p| {
        let to = tide_core::rename::free(p.parent()?, &file_name(&p), tide_core::dir::itself(&p).is_ok_and(|m| m.is_dir()), &|t| tide_core::dir::here(t) || taken.contains(&t.to_string_lossy().to_lowercase()));
        taken.insert(to.to_string_lossy().to_lowercase());
        Some((p, to))
    }).collect();
    let l = going(owner, format!("Copying {}", so_many(v.iter().map(|x| &x.0))), true);
    let mut into: Vec<PathBuf> = v.iter().filter_map(|x| x.1.parent().map(Into::into)).collect();
    into.sort();
    into.dedup();
    // Should a name be taken in the meantime, it gets another one: nothing is written over.
    let ran = engine(owner, &l, FOF_RENAMEONCOLLISION, Some(into), |f| unsafe {
        for (p, to) in &v { f.CopyItem(&item(p)?, &item(to.parent().unwrap_or(to))?, &HSTRING::from(to.file_name().unwrap_or_default()), None)?; }
        Ok(())
    }).map_err(plain)?;
    if ran.log.is_empty() { return match ran.wrong { Some(e) if !called_off(&e) => Err(plain(e)), _ => Ok((None, "Stopped, nothing changed".into())) }; }
    let said = format!("Made a copy of {}", so_many(v.iter().map(|x| &x.0)));
    let halfway = ran.wrong.is_some() || l.stopped();
    let words = if halfway { "Stopped. Undo takes away what was copied by then".into() } else if ran.log.len() < v.len() { format!("{} of {} copied", ran.log.len(), v.len()) } else { said.clone() };
    // In the list and when it is done again it is what it was: not all of it.
    let said = if halfway { format!("Copied a part of {}", so_many(v.iter().map(|x| &x.0))) } else if ran.log.len() < v.len() { words.clone() } else { said };
    Ok((Some(step(said, vec![Done::Put(ran.log)])), words))
}
fn gather(owner: isize, mut paths: Vec<PathBuf>) -> Out {
    plain_names(&paths)?;
    paths.retain(|p| tide_core::dir::here(p));
    let at = together(&mut paths)?;
    let new = new_folder(&at)?;
    let l = going(owner, format!("Moving {} into a new folder", so_many(paths.iter())), true);
    // Two of the same name, from two folders, both find room.
    let mut taken = std::collections::HashSet::new();
    let ran = item(&new).and_then(|d| engine(owner, &l, FOF_RENAMEONCOLLISION, None, |f| unsafe {
        for p in &paths {
            let to = tide_core::rename::free(&new, &file_name(p), tide_core::dir::itself(p).is_ok_and(|m| m.is_dir()), &|t| taken.contains(&t.to_string_lossy().to_lowercase()));
            taken.insert(to.to_string_lossy().to_lowercase());
            f.MoveItem(&item(p)?, &d, &HSTRING::from(to.file_name().unwrap_or_default()), None)?;
        }
        Ok(())
    }));
    let ran = ran.unwrap_or_else(|e| Ran { wrong: Some(e), ..Default::default() });
    let mut steps = moves(&ran);
    if steps.is_empty() { sweep(&new); return match ran.wrong { Some(e) if !called_off(&e) => Err(plain(e)), _ => Ok((None, "Stopped, nothing changed".into())) }; }
    let n = ran.log.iter().filter(|x| x.1.parent() == Some(&new)).count();
    steps.insert(0, Done::Made(new.clone()));
    let said = if n < paths.len() { format!("{n} of {} are in the new folder", paths.len()) } else { format!("Put {} into a new folder", so_many(paths.iter())) };
    Ok((Some(Done::Steps { said: said.clone(), steps, name: Some(new) }), said))
}
/// Makes a folder and those above it that are missing, and notes down which.
pub fn make_way(d: &Path, made: &mut Vec<PathBuf>) -> std::result::Result<(), String> {
    let missing: Vec<&Path> = d.ancestors().take_while(|a| !tide_core::dir::here(a)).collect();
    for a in missing.into_iter().rev() {
        if let Some(w) = a.file_name().and_then(|n| tide_core::rename::wrong(&n.to_string_lossy())) { return Err(w); }
        std::fs::create_dir(tide_core::dir::exact(a)).map_err(|e| words(&e))?;
        made.push(a.into());
    }
    Ok(())
}
fn sort(owner: isize, mut v: Vec<(PathBuf, PathBuf)>) -> Out {
    v.retain(|(a, b)| a != b && tide_core::dir::here(a));
    if v.is_empty() { return Ok((None, "Nothing to move".into())); }
    plain_names(v.iter().flat_map(|x| [&x.0, &x.1]))?;
    if let Some(w) = v.iter().find_map(|(_, b)| if !b.is_absolute() { Some("That is not a whole path".into()) } else { tide_core::rename::wrong(&file_name(b)) }) { return Err(w); }
    let n = v.len();
    let folders: std::collections::BTreeSet<PathBuf> = v.iter().filter_map(|x| Some(x.1.parent()?.to_path_buf())).collect();
    if folders.iter().any(|d| tide_core::dir::strays(d)) { return Err("That folder is a link to another computer".into()); }
    let mut made = vec![];
    let away = |made: &[PathBuf]| for d in made.iter().rev() { sweep(d); };
    for d in &folders { if let Err(e) = make_way(d, &mut made) { away(&made); return Err(e); } }
    let l = going(owner, format!("Sorting {}", so_many(v.iter().map(|x| &x.0))), true);
    // One that is in use stays where it is, without a question for each; a name that is taken gets a number.
    let ran = engine(owner, &l, FOF_RENAMEONCOLLISION | FOF_NOERRORUI, None, |f| unsafe {
        for (a, b) in &v { if let Ok(i) = item(a) { f.MoveItem(&i, &item(b.parent().unwrap_or(b))?, &HSTRING::from(b.file_name().unwrap_or_default()), None)?; } }
        Ok(())
    });
    let ran = ran.unwrap_or_else(|e| Ran { wrong: Some(e), ..Default::default() });
    let steps = moves(&ran);
    if steps.is_empty() { away(&made); return Err(if l.stopped() { "Stopped, nothing changed".into() } else { ran.wrong.filter(|e| !called_off(e)).map(plain).unwrap_or_else(|| "Nothing could be moved, all of it is in use".into()) }); }
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    let out: std::collections::HashSet<String> = ran.log.iter().filter_map(|x| x.0.as_deref()).filter(|p| !ran.left(p)).map(low).collect();
    v.retain(|x| out.contains(&low(&x.0)));
    let went = v.len();
    let folders = ran.log.iter().filter_map(|x| x.1.parent()).collect::<std::collections::HashSet<_>>().len();
    let said = format!("Sorted {} into {}", so_many(v.iter().map(|x| &x.0)), if folders == 1 { "one folder".into() } else { format!("{folders} folders") });
    // Folders that nothing came into are taken away again.
    made.retain(|d| !sweep(d));
    let steps = made.into_iter().map(Done::Made).chain(steps).collect();
    Ok((Some(step(said.clone(), steps)), if went == n { said } else { format!("{went} of {n} sorted, {}", if l.stopped() { "then stopped" } else { "the rest are in use" }) }))
}
/// Takes it back, and says what that did: undoing that again does the first thing once more.
fn undo(owner: isize, d: Done, seals: &Seals) -> Out {
    use tide_core::dir::{exact, here};
    // A path says where something was, not what is there now.
    let ours = |p: &Path| seals.get(p).is_none_or(|s| s.same(p));
    let sure = |p: &Path| if ours(p) || !here(p) { Ok(()) } else { Err(format!("{} may be another file now, so it was left alone", file_name(p))) };
    match d {
        Done::Sealed(d, s) => undo(owner, *d, &s),
        Done::Fixed(t, ..) => Err(t),
        Done::Coll(..) => Ok((None, String::new())),
        Done::Undone(_, by) => undo(owner, *by, seals),
        Done::Put(v) => {
            let n = v.len();
            let l = going(owner, format!("Putting back {}", so_many(v.iter().map(|x| &x.1))), false);
            let (mut put, mut away, mut no, mut taken) = (vec![], vec![], None, 0);
            for (from, to) in v {
                if let Err(e) = sure(&to) { no = Some(e); continue; }
                match from {
                    Some(f) if !here(&f) && here(&to) => {
                        // The folder it came from may be gone as well.
                        if let Some(Err(w)) = f.parent().map(|d| make_way(d, &mut vec![])) { no = Some(w); continue; }
                        if move_exact(&to, &f).is_ok() || move_far(owner, &l, &to, &f) { arrived(&f, true); put.push((Some(to), f)) }
                    }
                    Some(_) => if here(&to) { taken += 1 } else { no = Some("It is not there any more".into()) },
                    // A copy goes to the bin, never straight away: it may have been changed since.
                    None => away.push(to),
                }
            }
            drop(l);
            let mut back = put.len();
            let mut steps = if put.is_empty() { vec![] } else { vec![Done::Put(put)] };
            if !away.is_empty() { match bin(owner, away) { Ok((Some(d), _)) => { if let Done::Binned(b) = &d { back += b.len() } steps.push(d) } Ok((None, w)) | Err(w) => no = Some(w) } }
            if back == 0 { Err(no.unwrap_or("Could not put it back, something is in the way".into())) } else { Ok((as_one("Put back".into(), steps), if back == n { "Undone".into() } else if let Some(e) = no { format!("{back} of {n} undone. {e}") } else { format!("{back} of {n} undone{}", if back + taken == n { TAKEN } else { "" }) })) }
        }
        Done::Renamed(from, to) => { sure(&to)?; move_exact(&to, &from)?; let w = format!("{} has its old name back", file_name(&from)); Ok((Some(Done::Renamed(to, from)), w)) }
        Done::Renames(v) => { for (_, p) in settled(&v) { sure(&p)?; } let n = v.len(); many_names(&v.iter().map(|(a, b)| (b.clone(), a.clone())).collect::<Vec<_>>(), true)?; Ok((Some(Done::Unnamed(v)), format!("{n} have their old names back"))) }
        Done::Unnamed(v) => { for (p, _) in &v { sure(p)?; } let n = v.len(); many_names(&v, false)?; Ok((Some(Done::Renames(v)), format!("{n} renamed"))) }
        // Only an empty folder goes, so nothing put in it since can be lost. A file somebody wrote in goes to the bin.
        Done::Made(p) => {
            let m = tide_core::dir::itself(&p).map_err(|e| words(&e))?;
            sure(&p)?;
            if m.is_dir() && !laden(&p) { std::fs::remove_dir(exact(&p)).map_err(|e| words(&e))?; return Ok((Some(away(p, true)), "New folder removed".into())); }
            if m.len() > 0 || !m.is_file() || laden(&p) { return bin(owner, vec![p]); }
            std::fs::remove_file(exact(&p)).map_err(|e| words(&e))?;
            Ok((Some(away(p, false)), "New file removed".into()))
        }
        Done::Gone(p, folder, _) => {
            if folder { std::fs::create_dir(exact(&p)).map_err(|e| words(&e))?; } else { std::fs::OpenOptions::new().write(true).create_new(true).open(exact(&p)).map_err(|e| words(&e))?; }
            let w = format!("{} is back", file_name(&p));
            Ok((Some(Done::Made(p)), w))
        }
        Done::Turned(p, right) => { if seals.get(&p).is_some_and(|s| here(&p) && !s.untouched(&p)) { return Err(format!("{} was changed since, so it was left alone", file_name(&p))); } (makers()?.turn)(&p, !right)?; let d = Done::Turned(p, !right); let w = d.said(); Ok((Some(d), w)) }
        Done::Binned(v) => {
            let n = v.len();
            let (mut left, mut back, mut other) = (vec![], vec![], 0);
            // What was deleted for good has no name in the bin, and what lies there under its old place is another one.
            for (p, b) in v.iter().filter_map(|(p, b)| Some((p, b.as_ref()?))) {
                if here(p) && here(b) { other += 1; }
                if here(p) || !here(b) || sure(b).is_err() { continue; }
                match b.file_name().and_then(|n| n.to_str()?.strip_prefix("$R")) {
                    Some(id) if move_exact(b, p).is_ok() => {
                        // The bin keeps a small note beside each thing it holds; without the thing it means nothing.
                        let _ = std::fs::remove_file(b.with_file_name(format!("$I{id}")));
                        arrived(p, true);
                        back.push(p.clone());
                    }
                    _ => left.push((p.clone(), b.clone())),
                }
            }
            if !left.is_empty() { restore(&left).map_err(plain)?; back.extend(left.into_iter().map(|x| x.0).filter(|p| here(p))); }
            if back.is_empty() && other > 0 { return Err("Something else has that name now. It is still in the Recycle Bin".into()); }
            if back.is_empty() { return Err("Not found in the Recycle Bin any more".into()); }
            let w = if back.len() == n { format!("Put back {}", if n == 1 { file_name(&v[0].0) } else { format!("{n} items") }) } else { format!("Put back {} of {n}{}", back.len(), if back.len() + other == n { TAKEN } else { "" }) };
            Ok((Some(Done::Put(back.into_iter().map(|p| (None, p)).collect())), w))
        }
        Done::Steps { said, steps, .. } => {
            let (mut by, mut n, mut back, mut why) = (vec![], 0, 0, None);
            for s in steps.into_iter().rev() {
                // Somebody put something else into a folder that was made for this: then it stays.
                if let Done::Made(p) = &s { if std::fs::read_dir(exact(p)).is_ok_and(|mut d| d.next().is_some()) { continue; } }
                // And one that is there again already needs no making.
                if let Done::Gone(p, true, _) = &s { if tide_core::dir::itself(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) { continue; } }
                let all = s.count();
                match undo(owner, s, seals) {
                    Ok((d, w)) => { why = why.or(w.split_once(" undone. ").map(|w| w.1.to_string())); n += all; if all > 0 { back += d.as_ref().map_or(0, Done::count).min(all) } by.extend(d) }
                    // All of it or nothing: what was taken back already is done again.
                    Err(e) => { for d in by.into_iter().rev() { let _ = undo(owner, d, &Seals::new()); } return Err(e); }
                }
            }
            if by.is_empty() { return Err("Could not put it back".into()); }
            Ok((Some(step(said, by)), if back < n { format!("{back} of {n} undone{}", why.map_or_else(String::new, |w| format!(". {w}"))) } else { "Undone".into() }))
        }
    }
}
fn alike(a: &Path, b: &Path) -> bool { a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) || a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() }
/// Without steps back, which are taken out the way Windows does it, and with every slash in the same direction.
fn clean(p: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for c in p.components() { match c { std::path::Component::ParentDir => { if clean.parent().is_some() { clean.pop(); } } std::path::Component::CurDir => {} c => clean.push(c) } }
    clean
}
/// The same place, written the way it is on disk, and with its whole name where somebody gave the short one of old programs.
pub fn spelled(p: &Path) -> PathBuf {
    let p = &unshort(clean(p));
    let n = item(p).ok().and_then(|i| unsafe { let s = i.GetDisplayName(SIGDN_FILESYSPATH).ok()?; let t = s.to_string().ok(); CoTaskMemFree(Some(s.0 as _)); t }).map(PathBuf::from);
    n.filter(|n| alike(n, p)).unwrap_or_else(|| p.to_path_buf())
}
fn file_name(p: &Path) -> String { p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned() }
pub fn words(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(5) => "Windows does not allow access here".into(),
        Some(2 | 3) => "It is not there any more".into(),
        Some(32) => "Another program is using it".into(),
        Some(21) => "The drive is not ready".into(),
        Some(53 | 64 | 67 | 1231) => "The network place can't be reached".into(),
        Some(123 | 161) => "That is not a name Windows can use".into(),
        Some(206) => "That path is too long for Windows".into(),
        Some(1920 | 1921 | 4390..=4394) => "That link leads nowhere".into(),
        // Without the number behind it.
        _ => { let t = e.to_string(); t.split(" (os error").next().unwrap_or(&t).trim_end_matches('.').to_string() }
    }
}
/// Never replaces anything, unlike the standard library's rename.
pub fn move_exact(from: &Path, to: &Path) -> std::result::Result<(), String> {
    use windows::Win32::Storage::FileSystem::*;
    let (a, b, n) = (tide_core::dir::wide(from, ""), tide_core::dir::wide(to, ""), Naming::of(from));
    unsafe { MoveFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), MOVE_FILE_FLAGS(0)) }.map_err(|_| {
        let e = std::io::Error::last_os_error();
        if matches!(e.raw_os_error(), Some(80 | 183)) { "Something with that name is already there".into() } else { words(&e) }
    })?;
    n.now(to);
    Ok(())
}
/// All of them or none: when one can't be done, the ones before it are put back. What lies inside a folder
/// goes before the folder itself, and after it on the way back.
fn many_names(v: &[(PathBuf, PathBuf)], back: bool) -> std::result::Result<(), String> {
    let mut deep: std::collections::BTreeMap<usize, Vec<(PathBuf, PathBuf)>> = Default::default();
    for m in v { deep.entry(m.0.components().count()).or_default().push(m.clone()); }
    let mut levels: Vec<_> = deep.into_values().collect();
    if !back { levels.reverse(); }
    let mut did: Vec<(PathBuf, PathBuf)> = vec![];
    for (a, b) in levels.iter().flat_map(|l| tide_core::rename::steps(l)) {
        if let Err(e) = move_exact(&a, &b) {
            let stuck: Vec<String> = did.iter().rev().filter(|(a, b)| move_exact(b, a).is_err()).map(|(a, b)| format!("{} is now {}", file_name(a), file_name(b))).collect();
            return Err(if stuck.is_empty() { format!("Nothing was renamed. {}: {e}", file_name(&a)) } else { format!("Stopped at {}: {e}. {}", file_name(&a), stuck.join(", ")) });
        }
        did.push((a, b));
    }
    Ok(())
}
/// To another drive, which a plain rename cannot do.
fn move_far(owner: isize, live: &Arc<Live>, from: &Path, to: &Path) -> bool {
    let Some(d) = to.parent() else { return false };
    let r = engine(owner, live, FILEOPERATION_FLAGS(0), Some(vec![]), |f| unsafe { f.MoveItem(&item(from)?, &item(d)?, &HSTRING::from(to.file_name().unwrap_or_default()), None) });
    r.is_ok_and(|r| r.wrong.is_none()) && tide_core::dir::here(to) && !tide_core::dir::here(from)
}
fn called(i: &IShellItem) -> Option<PathBuf> { unsafe { let s = i.GetDisplayName(SIGDN_FILESYSPATH).ok()?; let t = s.to_string().ok(); CoTaskMemFree(Some(s.0 as _)); t.map(|t| bare(&t)) } }
/// Without the sign in front that Windows puts before a long path.
fn bare(t: &str) -> PathBuf { match t.strip_prefix(r"\\?\UNC\") { Some(r) => format!(r"\\{r}").into(), None => t.strip_prefix(r"\\?\").unwrap_or(t).into() } }
fn on_disk(i: &IShellItem) -> Option<PathBuf> { called(i).map(unshort) }
/// Windows shortens a long path to names like "PICTUR~1". This is the name a person gave it, while it is there to be asked.
fn unshort(p: PathBuf) -> PathBuf {
    if !p.as_os_str().to_string_lossy().contains('~') { return p; }
    let w = tide_core::dir::wide(&p, "");
    let mut b = vec![0u16; 33_000];
    let n = unsafe { windows::Win32::Storage::FileSystem::GetLongPathNameW(PCWSTR(w.as_ptr()), Some(&mut b)) } as usize;
    // What is not there any more, or not yet, still lies in a folder that has a name.
    if n == 0 || n >= b.len() { return match (p.parent(), p.file_name()) { (Some(d), Some(n)) => unshort(d.to_path_buf()).join(n), _ => p }; }
    // Half a sign stays as it is: a name made up for it could be the one of another file.
    String::from_utf16(&b[..n]).map(|t| bare(&t)).unwrap_or(p)
}
/// Hears from Windows what every file ended up being called.
#[implement(IFileOperationProgressSink)]
struct Sink { stays: std::rc::Rc<std::cell::RefCell<std::collections::HashSet<PathBuf>>>, log: std::rc::Rc<std::cell::RefCell<Vec<(Option<PathBuf>, PathBuf)>>>, lost: std::rc::Rc<std::cell::RefCell<Vec<PathBuf>>>, into: Option<Vec<PathBuf>>, live: Arc<Live>, /// Shortened names, and the real ones, asked while the thing was still there.
    was: std::cell::RefCell<std::collections::HashMap<PathBuf, PathBuf>>, naming: std::cell::Cell<Option<Naming>> }
impl Sink {
    /// `meant`: where it was to go. Windows gives no answer for a path that is longer than it likes, though the file is there.
    fn add(&self, from: Option<&IShellItem>, hr: HRESULT, new: Option<&IShellItem>, meant: Option<PathBuf>) {
        let over = self.live.over.swap(false, Relaxed);
        if hr.is_err() { return; }
        let Some(n) = new.and_then(on_disk).or_else(|| meant.filter(|p| !over && tide_core::dir::here(p))) else { return };
        if let Some(x) = self.naming.take() { x.now(&n) }
        let known = self.into.as_ref().is_none_or(|v| v.iter().any(|d| n.parent().is_some_and(|p| alike(p, d))));
        arrived(&n, known);
        if !known {
            #[cfg(test)]
            tests::BETWEEN.with_borrow(|f| if let Some(f) = f { f(&n) });
            return;
        }
        let from = from.and_then(called).map(|p| self.was.borrow_mut().remove(&p).unwrap_or(p));
        if let Some(p) = from.as_ref().filter(|p| tide_core::dir::here(p)) { self.stays.borrow_mut().insert(p.clone()); }
        self.log.borrow_mut().push((from, n));
        #[cfg(test)]
        tests::BETWEEN.with_borrow(|f| if let Some(f) = f { f(&self.log.borrow().last().unwrap().1) });
    }
    fn meant(i: Option<&IShellItem>, d: Option<&IShellItem>, name: &PCWSTR) -> Option<PathBuf> {
        let n = if name.is_null() { String::new() } else { unsafe { name.to_string() }.ok()? };
        let n = if n.is_empty() { PathBuf::from(on_disk(i?)?.file_name()?) } else { n.into() };
        Some(on_disk(d?)?.join(n))
    }
    fn note(&self, i: Option<&IShellItem>) { self.naming.set(None); if let Some(p) = i.and_then(called) { let q = unshort(p.clone()); if q != p { self.was.borrow_mut().insert(p, q); } } }
    /// Notes whether a file of that name is there, which will be written over if the person says so.
    fn before(&self, i: Option<&IShellItem>, d: Option<&IShellItem>, name: &PCWSTR) {
        self.note(i);
        let to = Self::meant(i, d, name);
        if let Some(p) = &to { ARRIVED.with_borrow_mut(|a| a.next(p)) }
        self.live.over.store(to.is_some_and(|p| tide_core::dir::itself(&p).is_ok_and(|m| !m.is_dir())), Relaxed);
    }
}
/// Stands where Windows would show its own window for this, and is asked by it, for every megabyte, whether to go on.
/// That happens inside the copying itself: as long as the answer is held back, so is the file.
#[implement(IOperationsProgressDialog)]
struct Dial { live: Arc<Live> }
#[allow(non_snake_case)]
impl IOperationsProgressDialog_Impl for Dial_Impl {
    fn StartProgressDialog(&self, _: HWND, _: u32) -> Result<()> { Ok(()) }
    fn StopProgressDialog(&self) -> Result<()> { Ok(()) }
    fn SetOperation(&self, _: SPACTION) -> Result<()> { Ok(()) }
    fn SetMode(&self, _: u32) -> Result<()> { Ok(()) }
    fn UpdateProgress(&self, _: u64, _: u64, size: u64, of: u64, _: u64, _: u64) -> Result<()> { self.live.at(size, of); Ok(()) }
    fn UpdateLocations(&self, _: Ref<IShellItem>, _: Ref<IShellItem>, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn ResetTimer(&self) -> Result<()> { Ok(()) }
    // The clock stands still while Windows waits for an answer.
    fn PauseTimer(&self) -> Result<()> { self.live.asks.store(true, Relaxed); Ok(()) }
    fn ResumeTimer(&self) -> Result<()> { self.live.asks.store(false, Relaxed); Ok(()) }
    fn GetMilliseconds(&self, gone: *mut u64, left: *mut u64) -> Result<()> { unsafe { if !gone.is_null() { *gone = self.live.since.elapsed().as_millis() as u64 } if !left.is_null() { *left = 0 } } Ok(()) }
    fn GetOperationStatus(&self) -> Result<PDOPSTATUS> { self.live.wait(); Ok(if self.live.stopped() && !self.live.over.load(Relaxed) { PDOPS_CANCELLED } else { PDOPS_RUNNING }) }
}
#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> { Ok(()) }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PreMoveItem(&self, _: u32, i: Ref<IShellItem>, d: Ref<IShellItem>, n: &PCWSTR) -> Result<()> { self.before(i.as_ref(), d.as_ref(), n); self.naming.set(i.as_ref().and_then(called).map(|p| Naming::of(&p))); Ok(()) }
    fn PostMoveItem(&self, _: u32, i: Ref<IShellItem>, d: Ref<IShellItem>, w: &PCWSTR, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> { self.add(i.as_ref(), hr, n.as_ref(), Sink::meant(i.as_ref(), d.as_ref(), w)); Ok(()) }
    fn PreCopyItem(&self, _: u32, i: Ref<IShellItem>, d: Ref<IShellItem>, n: &PCWSTR) -> Result<()> { self.before(i.as_ref(), d.as_ref(), n); Ok(()) }
    fn PostCopyItem(&self, _: u32, i: Ref<IShellItem>, d: Ref<IShellItem>, w: &PCWSTR, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> { self.add(None, hr, n.as_ref(), Sink::meant(i.as_ref(), d.as_ref(), w)); Ok(()) }
    fn PreDeleteItem(&self, _: u32, i: Ref<IShellItem>) -> Result<()> { self.note(i.as_ref()); self.naming.set(i.as_ref().and_then(called).map(|p| Naming::of(&p))); Ok(()) }
    fn PostDeleteItem(&self, _: u32, i: Ref<IShellItem>, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> {
        // "I will ask about this one" counts as a success, too. Gone is what was deleted (0), or a folder with all in it (270008).
        if matches!(hr.0 as u32, 0 | 0x0027_0008) && n.is_none() { if let Some(p) = i.as_ref().and_then(called).filter(|p| !tide_core::dir::here(p)) { let p = self.was.borrow().get(&p).cloned().unwrap_or(p); self.lost.borrow_mut().push(p) } }
        self.add(i.as_ref(), hr, n.as_ref(), None);
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> { Ok(()) }
    fn ResetTimer(&self) -> Result<()> { Ok(()) }
    fn PauseTimer(&self) -> Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> Result<()> { Ok(()) }
}
/// Where a list of files says whether they are to be moved.
fn effect() -> FORMATETC { FORMATETC { cfFormat: unsafe { windows::Win32::System::DataExchange::RegisterClipboardFormatW(w!("Preferred DropEffect")) } as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 } }
/// Files on the clipboard, and whether they were cut.
pub fn clip_files() -> (Vec<PathBuf>, bool) {
    unsafe {
        let Ok(d) = OleGetClipboard() else { return (vec![], false) };
        let mut cut = false;
        if let Ok(mut m) = d.GetData(&effect()) {
            let p = if m.tymed == TYMED_HGLOBAL.0 as u32 { GlobalLock(m.u.hGlobal) as *const u32 } else { std::ptr::null() };
            if !p.is_null() { cut = GlobalSize(m.u.hGlobal) >= 4 && p.read_unaligned() & DROPEFFECT_MOVE.0 != 0; let _ = GlobalUnlock(m.u.hGlobal); }
            ReleaseStgMedium(&mut m);
        }
        (dropped(&d), cut)
    }
}
pub fn clip_clear() { unsafe { let _ = OleSetClipboard(None); } }
/// The desktop picture, small: only its colours matter.
pub fn wallpaper() -> Option<Pixels> {
    unsafe {
        let d: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok()?;
        let s = d.GetWallpaper(None).ok()?;
        let p = PathBuf::from(s.to_string().unwrap_or_default());
        CoTaskMemFree(Some(s.0 as _));
        if let Some(px) = p.is_file().then(|| picture(&p, 96, true)).flatten() { return Some(px); }
    }
    // Windows keeps its own copy, without an ending, which thumbnails need.
    let c = PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    let t = crate::work::store().join("wallpaper.jpg");
    std::fs::copy(c, &t).ok()?;
    picture(&t, 96, true)
}
/// Asks Windows to put back exactly these: where each was, and what the bin calls it.
fn restore(want: &[(PathBuf, PathBuf)]) -> Result<()> {
    unsafe {
        let bin: IShellItem = SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        let list: IEnumShellItems = bin.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut one = [None];
            let mut n = 0;
            if list.Next(&mut one, Some(&mut n)).is_err() || n == 0 { return Ok(()); }
            let Some(it) = one[0].take() else { return Ok(()) };
            let Some(name) = called(&it) else { continue };
            if want.iter().any(|(p, b)| alike(b, &name) && !tide_core::dir::here(p)) { let m: IContextMenu = it.BindToHandler(None, &BHID_SFUIObject)?; let _ = verb(&m, s!("undelete")); }
        }
    }
}
fn verb(m: &IContextMenu, v: PCSTR) -> Result<()> {
    unsafe {
        let h = CreatePopupMenu()?;
        let _ = m.QueryContextMenu(h, 0, 1, 0x6fff, CMF_NORMAL);
        let i = CMINVOKECOMMANDINFO { cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32, fMask: 0x0000_0400 | 0x0000_0100, lpVerb: v, nShow: SW_SHOWNORMAL.0, ..Default::default() };
        let r = m.InvokeCommand(&i);
        let _ = DestroyMenu(h);
        r
    }
}
/// Same clipboard Explorer uses, so files can be pasted there and the other way round.
pub fn copy(paths: &[PathBuf], cut: bool) -> Result<()> {
    unsafe {
        // Not by way of the menu: it would ask every program that has something to say about files first.
        let d: IDataObject = many(paths)?.BindToHandler(None, &BHID_DataObject)?;
        let g = GlobalAlloc(GMEM_MOVEABLE, 4)?;
        let to = GlobalLock(g) as *mut u32;
        if !to.is_null() { to.write_unaligned(if cut { DROPEFFECT_MOVE } else { DROPEFFECT_COPY | DROPEFFECT_LINK }.0); let _ = GlobalUnlock(g); }
        let m = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, pUnkForRelease: Default::default() };
        if let Err(e) = d.SetData(&effect(), &m, true) { let _ = GlobalFree(Some(g)); return Err(e); }
        // Somebody else may be looking at it just now.
        for _ in 0..20 { if OleSetClipboard(&d).is_ok() { return Ok(()); } std::thread::sleep(Duration::from_millis(10)); }
        OleSetClipboard(&d)
    }
}
pub fn drag(paths: &[PathBuf], hwnd: HWND) -> Result<()> {
    unsafe {
        let d: IDataObject = many(paths)?.BindToHandler(None, &BHID_DataObject)?;
        SHDoDragDrop(Some(hwnd), &d, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK).map(|_| ())
    }
}
/// A folder's own way of receiving files, so moving, copying and asking work as everywhere else.
pub fn receiver(dir: &Path) -> Result<IDropTarget> {
    unsafe { item(dir)?.BindToHandler(None, &BHID_SFUIObject) }
}
/// Whether it lies among the temporary files, however that folder is written.
pub fn passing(p: &Path) -> bool {
    static TEMP: OnceLock<Vec<PathBuf>> = OnceLock::new();
    TEMP.get_or_init(|| { let t = std::env::temp_dir(); let long = std::fs::canonicalize(&t).ok().and_then(|p| Some(PathBuf::from(p.to_str()?.strip_prefix(r"\\?\")?))); [Some(t), long].into_iter().flatten().collect() }).iter().any(|t| tide_core::dir::inside(p, t))
}
pub fn dropped(d: &IDataObject) -> Vec<PathBuf> {
    unsafe {
        let Ok(a) = SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(d) else { return vec![] };
        (0..a.GetCount().unwrap_or(0)).filter_map(|i| {
            let s = a.GetItemAt(i).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let t = s.to_string().ok();
            CoTaskMemFree(Some(s.0 as _));
            t.map(PathBuf::from)
        }).collect()
    }
}

thread_local! { static MENU: std::cell::RefCell<Option<IContextMenu3>> = const { std::cell::RefCell::new(None) }; }
/// "Open with" and "Send to" draw themselves while the menu is open and need these messages.
pub fn menu_message(msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if !matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) { return None; }
    let m = MENU.with(|m| m.borrow().clone())?;
    let mut r = LRESULT(0);
    unsafe { m.HandleMenuMsg2(msg, w, l, Some(&mut r)).ok()? };
    Some(r)
}
#[derive(Debug, PartialEq)]
pub enum Chosen { Nothing, Copy, Cut, Paste, Delete, Rename, Theirs }
/// The full menu of Windows, with what other programs put into it. What Tide does itself, so that it can be undone,
/// comes back to it; the rest is carried out here.
pub fn menu(paths: &[PathBuf], background: Option<&Path>, hwnd: HWND, at: POINT) -> Result<Chosen> {
    unsafe {
        let m: IContextMenu = match background {
            Some(d) => { let f: IShellFolder = item(d)?.BindToHandler(None, &BHID_SFObject)?; f.CreateViewObject(hwnd)? }
            None => many(paths)?.BindToHandler(None, &BHID_SFUIObject)?,
        };
        let h = CreatePopupMenu()?;
        if let Err(e) = m.QueryContextMenu(h, 0, 1, 0x7fff, CMF_NORMAL | if windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) < 0 { CMF_EXTENDEDVERBS } else { 0 }).ok() { let _ = DestroyMenu(h); return Err(e); }
        MENU.with(|c| *c.borrow_mut() = m.cast().ok());
        let id = TrackPopupMenuEx(h, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, hwnd, None).0 as usize;
        MENU.with(|c| *c.borrow_mut() = None);
        let mut chosen = Chosen::Nothing;
        if id > 0 {
            let mut b = [0u16; 64];
            let named = m.GetCommandString(id - 1, GCS_VERBW, None, PSTR(b.as_mut_ptr() as _), 64).is_ok();
            let v = if named { String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(0)]).to_lowercase() } else { String::new() };
            chosen = match v.as_str() { "copy" => Chosen::Copy, "cut" => Chosen::Cut, "paste" => Chosen::Paste, "delete" => Chosen::Delete, "rename" => Chosen::Rename, _ => Chosen::Theirs };
            if chosen == Chosen::Theirs {
                let i = CMINVOKECOMMANDINFO { cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd, lpVerb: PCSTR((id - 1) as *const u8), nShow: SW_SHOWNORMAL.0, ..Default::default() };
                let _ = m.InvokeCommand(&i);
            }
        }
        let _ = DestroyMenu(h);
        Ok(chosen)
    }
}
/// The window of Windows that asks which program shall open it.
pub fn open_with(p: &Path, hwnd: HWND) {
    let f = HSTRING::from(p);
    let _ = unsafe { SHOpenWithDialog(Some(hwnd), &OPENASINFO { pcszFile: PCWSTR(f.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC }) };
}
/// The window with everything Windows knows about them.
pub fn properties(v: &[PathBuf]) -> Result<()> { unsafe { let d: windows::Win32::System::Com::IDataObject = many(v)?.BindToHandler(None, &BHID_DataObject)?; SHMultiFileProperties(&d, 0) } }
pub fn clip_text(set: Option<&str>) -> Option<String> {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        OpenClipboard(None).ok()?;
        let r = (|| {
            if let Some(t) = set {
                let u: Vec<u16> = t.encode_utf16().chain([0]).collect();
                let g = GlobalAlloc(GMEM_MOVEABLE, u.len() * 2).ok()?;
                let at = GlobalLock(g) as *mut u16;
                let done = !at.is_null() && {
                    std::ptr::copy_nonoverlapping(u.as_ptr(), at, u.len());
                    let _ = GlobalUnlock(g);
                    EmptyClipboard().is_ok() && SetClipboardData(13, Some(HANDLE(g.0))).is_ok()
                };
                // It belongs to Windows only once Windows took it.
                if !done { let _ = GlobalFree(Some(g)); }
                return done.then(String::new);
            }
            let g = HGLOBAL(GetClipboardData(13).ok()?.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() { return None; }
            // Another program put it there and may have left out the end.
            let most = GlobalSize(g) / 2;
            let s = std::slice::from_raw_parts(p, most.min(2_000_000));
            let t = String::from_utf16(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]).ok();
            let _ = GlobalUnlock(g);
            t
        })();
        let _ = CloseClipboard();
        r
    }
}
pub fn clip_has_files() -> bool {
    unsafe { windows::Win32::System::DataExchange::IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() }
}

thread_local! {
    /// What was cut last, and the state of the clipboard then: when anything else is copied it counts no more.
    static CUT: std::cell::RefCell<(u32, Vec<PathBuf>)> = Default::default();
}
/// Remembers what was just put on the clipboard to be moved.
pub fn cut_these(v: Vec<PathBuf>) { let n = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }; CUT.with(|c| *c.borrow_mut() = (n, v)); }
/// What waits to be moved. It is drawn paler until it is pasted.
pub fn cut_now() -> Vec<PathBuf> {
    let n = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    CUT.with(|c| { let mut c = c.borrow_mut(); if c.0 != n { c.1.clear(); } c.1.clone() })
}
/// Whether a person asked Windows for strong contrast. That goes before every look of ours.
pub fn high_contrast() -> bool {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    if let Some(v) = std::env::var_os("TIDE_CONTRAST") { return v == "1"; }
    unsafe {
        let mut h = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, h.cbSize, Some(&mut h as *mut _ as _), Default::default()).is_ok() && h.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0
    }
}
/// Whether Windows lets things move. Asked again every two seconds at most, for this is wanted in every frame.
pub fn lively() -> bool {
    thread_local! { static WAS: std::cell::Cell<Option<(Instant, bool)>> = const { std::cell::Cell::new(None) }; }
    if let Some((t, on)) = WAS.get() { if t.elapsed().as_secs() < 2 { return on; } }
    let on = std::env::var_os("TIDE_CALM").is_none() && unsafe { let mut b = BOOL(1); SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut b as *mut _ as _), Default::default()).is_err() || b.as_bool() };
    WAS.set(Some((Instant::now(), on)));
    on
}
/// What the contrast theme in use calls window, text, chosen and link.
pub fn contrast_colours() -> Option<[u32; 4]> {
    if std::env::var_os("TIDE_CONTRAST").is_some() { return None; }
    let c = |n| { let c = unsafe { GetSysColor(n) }; (c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff };
    Some([c(COLOR_WINDOW), c(COLOR_WINDOWTEXT), c(COLOR_HIGHLIGHT), c(COLOR_HOTLIGHT)])
}
/// Whether Windows shows programs light now. People switch that by hand or by the time of day.
pub fn light_apps() -> bool {
    use windows::Win32::System::Registry::*;
    if let Some(v) = std::env::var_os("TIDE_LIGHT") { return v == "1"; }
    unsafe {
        let (mut v, mut n) = (1u32, 4u32);
        let ok = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n));
        ok.is_err() || v != 0
    }
}
/// Opens a web page in the browser, and nothing that is something else: what a file calls a link may be a program.
pub fn page(at: &str) -> bool {
    let low = at.to_ascii_lowercase();
    if !(low.starts_with("https://") || low.starts_with("http://")) || at.len() > 4000 || at.chars().any(|c| c.is_control() || c.is_whitespace() || c == '"' || tide_core::kind::turns(c)) { return false; }
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(at), None, None, SW_SHOWNORMAL).0 as isize > 32 }
}
/// Asks for one file, to write or to read.
pub fn choose_file(hwnd: HWND, save: bool, name: &str, what: &str, ending: &str) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    (|| -> Result<PathBuf> { unsafe {
        let d: IFileDialog = if save { CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_ALL)?.cast()? } else { CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_ALL)?.cast()? };
        let (w, p) = (HSTRING::from(what), HSTRING::from(format!("*.{ending}")));
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(w.as_ptr()), pszSpec: PCWSTR(p.as_ptr()) }])?;
        d.SetDefaultExtension(&HSTRING::from(ending))?;
        d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT | if save { FOS_OVERWRITEPROMPT } else { FOS_FILEMUSTEXIST })?;
        if save { d.SetFileName(&HSTRING::from(name))?; }
        d.Show(Some(hwnd))?;
        let s = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let t = s.to_string();
        CoTaskMemFree(Some(s.0 as _));
        Ok(PathBuf::from(t.map_err(|_| Error::empty())?))
    } })().ok()
}
/// Lets a person choose folders, more than one if they like.
pub fn choose(hwnd: HWND) -> Vec<PathBuf> {
    (|| -> Result<Vec<PathBuf>> { unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_DONTADDTORECENT)?;
        d.SetTitle(w!("Choose one or more folders"))?;
        d.SetOkButtonLabel(w!("Add"))?;
        d.Show(Some(hwnd))?;
        let a = d.GetResults()?;
        Ok((0..a.GetCount()?).filter_map(|i| { let s = a.GetItemAt(i).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?; let t = s.to_string().ok(); CoTaskMemFree(Some(s.0 as _)); t.map(PathBuf::from) }).collect())
    } })().unwrap_or_default()
}
/// A picture on the clipboard, as a PNG file would hold it.
pub fn clip_picture() -> Option<Vec<u8>> {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        let png = RegisterClipboardFormatW(w!("PNG"));
        if IsClipboardFormatAvailable(png).is_err() && IsClipboardFormatAvailable(CF_DIB.0 as u32).is_err() { return None; }
        OpenClipboard(None).ok()?;
        let get = |f: u32| -> Option<Vec<u8>> {
            let g = HGLOBAL(GetClipboardData(f).ok()?.0);
            let n = GlobalSize(g);
            if n > 256 << 20 { return None; }
            let p = GlobalLock(g) as *const u8;
            if p.is_null() { return None; }
            let v = std::slice::from_raw_parts(p, n).to_vec();
            let _ = GlobalUnlock(g);
            Some(v)
        };
        let r = get(png).filter(|v| v.starts_with(b"\x89PNG\r\n\x1a\n")).map(Ok).or_else(|| get(CF_DIB.0 as u32).map(Err));
        let _ = CloseClipboard();
        match r? { Ok(v) => Some(v), Err(dib) => crate::pics_win::to_png(&dib) }
    }
}
