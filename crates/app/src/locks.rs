//! Which programs use a file, so that a person can be told, and asking such a program to close. Windows' own Restart
//! Manager knows. Nothing here ever ends a program by force.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tide_core::dir;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::RestartManager::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// So many files of a folder are looked at, no deeper than this.
const FILES: usize = 2000;
const DEEP: usize = 12;
/// A program that uses the file. `can_ask`: it has a window and may be asked to close. `system`: a part of Windows,
/// which is left alone. `started` makes sure that it is still the same one: Windows gives numbers out again.
#[derive(Clone, Debug, PartialEq)]
pub struct Holder { pub name: String, pub pid: u32, pub can_ask: bool, pub system: bool, pub started: u64 }

/// Who uses these files, or something in these folders. For a worker: some 10 ms for a file, up to a second or two for a large folder.
/// A program that only stands in a folder, such as a terminal, is not found this way.
pub fn who(paths: &[PathBuf]) -> Vec<Holder> {
    let mut files: Vec<PathBuf> = vec![];
    let mut todo: std::collections::VecDeque<(PathBuf, usize)> = paths.iter().map(|p| (p.clone(), 0)).collect();
    while let Some((p, deep)) = todo.pop_front() {
        if files.len() >= FILES { break; }
        // Never through a link, and never on another computer or into what only lies online.
        if p.to_string_lossy().starts_with(r"\\") || dir::leads_out(&p) || dir::is_link(&p) || dir::online(&p) { continue; }
        if !dir::itself(&p).is_ok_and(|m| m.is_dir()) { files.push(p); continue; }
        if deep < DEEP { let _ = dir::each(&p, |r| if !r.is_link() && todo.len() < FILES * 4 { todo.push_back((p.join(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(r.name)), deep + 1)) }); }
    }
    let mut out: Vec<Holder> = vec![];
    // In parts, because one that Windows can't look at spoils the answer for all that are asked about together.
    for part in files.chunks(500) { match ask(part) { Some(v) => for h in v { if !out.iter().any(|o| o.pid == h.pid) { out.push(h) } }, None => for f in part { for h in ask(std::slice::from_ref(f)).unwrap_or_default() { if !out.iter().any(|o| o.pid == h.pid) { out.push(h) } } } } }
    out
}
fn ask(files: &[PathBuf]) -> Option<Vec<Holder>> {
    if files.is_empty() { return Some(vec![]); }
    unsafe {
        let (mut s, mut key) = (0, [0u16; CCH_RM_SESSION_KEY as usize + 1]);
        if RmStartSession(&mut s, None, PWSTR(key.as_mut_ptr())) != ERROR_SUCCESS { return None; }
        let out = (|| {
            // Without the sign for long paths, which it does not know.
            let w: Vec<HSTRING> = files.iter().map(|f| HSTRING::from(f.as_os_str())).collect();
            let v: Vec<PCWSTR> = w.iter().map(|w| PCWSTR(w.as_ptr())).collect();
            if RmRegisterResources(s, Some(&v), None, None) != ERROR_SUCCESS { return None; }
            let mut have = 16u32;
            for _ in 0..5 {
                let mut v = vec![RM_PROCESS_INFO::default(); have as usize];
                let (mut need, mut why) = (0, 0);
                match RmGetList(s, &mut need, &mut have, Some(v.as_mut_ptr()), &mut why) {
                    ERROR_SUCCESS => { v.truncate(have as usize); return Some(v.iter().map(holder).collect()); }
                    ERROR_MORE_DATA => have = (need + 8).min(4096),
                    _ => return None,
                }
            }
            None
        })();
        let _ = RmEndSession(s);
        out
    }
}
fn holder(i: &RM_PROCESS_INFO) -> Holder {
    let t = i.Process.ProcessStartTime;
    let (pid, started) = (i.Process.dwProcessId, ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64);
    let n = i.strAppName.iter().position(|c| *c == 0).unwrap_or(256);
    let exe = exe_of(pid, started);
    let win = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_default();
    // Notepad and the like come with Windows too, but a person opened them: only what has no window of its own is a part.
    let below = exe.as_ref().is_some_and(|e| low(e).starts_with(&format!("{}\\", low(&win))));
    let window = i.ApplicationType == RmMainWindow;
    let explorer = exe.as_ref().and_then(|e| e.file_name()).is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe"));
    let system = pid <= 4 || explorer || [RmService, RmExplorer, RmCritical].contains(&i.ApplicationType) || below && !window;
    let name = String::from_utf16_lossy(&i.strAppName[..n]);
    let name = if name.trim().is_empty() { exe.as_ref().and_then(|e| e.file_stem()).map(|n| n.to_string_lossy().into_owned()).unwrap_or("A program".into()) } else { name };
    Holder { name, pid, can_ask: window && !system && exe.is_some() && !ours(pid, exe.as_deref()), system, started }
}
fn low(p: &Path) -> String { p.to_string_lossy().to_lowercase() }
#[cfg(test)]
thread_local! { /// The check has only its own program file to start as "another program".
    static OTHERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// Tide itself, this one or another one that runs.
fn ours(pid: u32, exe: Option<&Path>) -> bool {
    #[cfg(test)]
    if OTHERS.with(|o| o.get()) { return pid == std::process::id(); }
    pid == std::process::id() || exe.is_some_and(|e| std::env::current_exe().is_ok_and(|me| low(&me) == low(e))) || exe.and_then(|e| e.file_name()).is_some_and(|n| n.eq_ignore_ascii_case("tide.exe"))
}
struct Open(HANDLE);
impl Drop for Open { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }
/// The process, if it runs and is still the one that was started then.
fn same(pid: u32, started: u64) -> Option<Open> {
    unsafe {
        let h = Open(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid).ok()?);
        // One that has ended keeps its number for as long as somebody still looks at it.
        if WaitForSingleObject(h.0, 0) == WAIT_OBJECT_0 { return None; }
        let (mut a, mut b, mut c, mut d) = Default::default();
        GetProcessTimes(h.0, &mut a, &mut b, &mut c, &mut d).ok()?;
        (((a.dwHighDateTime as u64) << 32 | a.dwLowDateTime as u64) == started).then_some(h)
    }
}
/// There is one, but it belongs to somebody else or has more rights: not even a look at it is allowed.
fn hidden(pid: u32) -> bool { unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid) }.map(Open).is_err_and(|e| e.code() == ERROR_ACCESS_DENIED.to_hresult()) }
fn exe_of(pid: u32, started: u64) -> Option<PathBuf> {
    let h = same(pid, started)?;
    let (mut b, mut n) = ([0u16; 4096], 4096);
    unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).ok()? };
    Some(String::from_utf16_lossy(&b[..n as usize]).into())
}
/// The windows a person would close: they can be seen and belong to no other window.
fn windows_of(pid: u32) -> Vec<HWND> {
    unsafe extern "system" fn one(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let v = &mut *(l.0 as *mut (u32, Vec<HWND>));
            let mut p = 0;
            GetWindowThreadProcessId(h, Some(&mut p));
            if p == v.0 && IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_err() { v.1.push(h); }
            true.into()
        }
    }
    let mut v = (pid, vec![]);
    unsafe { let _ = EnumWindows(Some(one), LPARAM(&mut v as *mut _ as isize)); }
    v.1
}
/// Asks these to close, as if a person had pressed the X, and waits up to `wait` for them. One with something unsaved asks
/// its question, and may stay. `Err` says who is still there. For a worker. Never ends anything by force, and leaves out Tide,
/// Explorer and parts of Windows, whatever is handed in.
pub fn ask_to_close(v: &[Holder], wait: Duration) -> std::result::Result<(), String> {
    let mut left: Vec<(&Holder, Open)> = vec![];
    let mut no: Vec<String> = vec![];
    for h in v {
        // Gone already.
        let Some(p) = same(h.pid, h.started) else { if hidden(h.pid) { no.push(h.name.clone()) } continue };
        let exe = exe_of(h.pid, h.started);
        let apart = h.system || !h.can_ask || ours(h.pid, exe.as_deref()) || exe.as_ref().and_then(|e| e.file_name()).is_none_or(|n| n.eq_ignore_ascii_case("explorer.exe"));
        let w = if apart { vec![] } else { windows_of(h.pid) };
        // A program that runs with more rights than Tide does not hear it.
        if w.is_empty() || !w.iter().fold(false, |ok, &w| unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok() || ok) { no.push(h.name.clone()); } else { left.push((h, p)); }
    }
    let t = Instant::now();
    left.retain(|(_, p)| unsafe { WaitForSingleObject(p.0, wait.saturating_sub(t.elapsed()).as_millis().min(600_000) as u32) } != WAIT_OBJECT_0);
    let names = |v: Vec<String>| v.join(", ");
    if !no.is_empty() { return Err(format!("{} can't be closed from here. Close it yourself, then try again", names(no))); }
    if left.is_empty() { Ok(()) } else { Err(format!("{} is still open. Maybe it is asking something", names(left.into_iter().map(|x| x.0.name.clone()).collect()))) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::tests::{desk, unseen, Own};
    /// Not a check of its own: the other one starts it as a second program with a window, on the desktop nobody sees.
    #[test]
    fn child() {
        let Some(f) = std::env::var_os("TIDE_TEST_HOLDS") else { return };
        unseen();
        let stays = std::env::var_os("TIDE_TEST_STAYS").is_some();
        let _file = std::fs::File::open(f).unwrap();
        unsafe extern "system" fn stay(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { if m == WM_CLOSE { LRESULT(0) } else { DefWindowProcW(h, m, w, l) } } }
        unsafe {
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Test Writer"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 100, None, None, None, None).unwrap();
            if stays { SetWindowLongPtrW(h, GWLP_WNDPROC, stay as *const () as isize); }
            let mut m = MSG::default();
            let t = Instant::now();
            while t.elapsed().as_secs() < 30 && IsWindow(Some(h)).as_bool() { while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); } std::thread::sleep(Duration::from_millis(5)); }
        }
    }
    #[test]
    fn finds_who_holds_a_file_and_asks_only_whom_it_may() {
        unseen();
        let d = Own::new("locks");
        let f = d.put(r"deep\er\held.txt", b"x");
        d.put("free.txt", b"x");
        assert!(who(&[d.0.clone(), d.0.join("not there"), PathBuf::from(r"\\no-such-pc-here\x\y")]).is_empty());
        let start = |stays: bool| {
            let mut c = std::process::Command::new(std::env::current_exe().unwrap());
            c.args(["--exact", "locks::tests::child"]).env("TIDE_TEST_HOLDS", &f).env("TIDE_TEST_DESK", desk()).stdout(std::process::Stdio::null());
            if stays { c.env("TIDE_TEST_STAYS", "1"); }
            let c = c.spawn().unwrap();
            let t = Instant::now();
            while windows_of(c.id()).is_empty() && t.elapsed().as_secs() < 10 { std::thread::sleep(Duration::from_millis(20)); }
            c
        };
        // Held by this program: that is found, and never asked.
        { let _mine = std::fs::File::open(&f).unwrap(); let v = who(&[f.clone()]); assert!(v.len() == 1 && v[0].pid == std::process::id() && !v[0].can_ask); assert!(ask_to_close(&v, Duration::ZERO).is_err()); }
        // One that closes. It is the same program file as this one, so it counts as Tide itself until told otherwise.
        let mut c = start(false);
        let t = Instant::now();
        let v = who(&[d.0.clone()]);
        println!("a folder in {:?}: {v:?}", t.elapsed());
        assert!(v.len() == 1 && v[0].pid == c.id() && !v[0].system && !v[0].can_ask, "{v:?}");
        assert!(ask_to_close(&v, Duration::from_millis(200)).is_err() && c.try_wait().unwrap().is_none(), "Tide itself is never asked");
        OTHERS.with(|o| o.set(true));
        let v = who(&[f.clone()]);
        assert!(v[0].can_ask);
        // Another program that got the number since is not the one that was meant.
        assert!(ask_to_close(&[Holder { started: v[0].started + 1, ..v[0].clone() }], Duration::from_millis(200)).is_ok() && c.try_wait().unwrap().is_none());
        assert_eq!(ask_to_close(&v, Duration::from_secs(5)), Ok(()));
        assert!(c.wait().unwrap().success() && who(&[f.clone()]).is_empty());
        // One that stays is still there afterwards: nothing was ended by force.
        let mut c = start(true);
        let v = who(&[f.clone()]);
        assert!(ask_to_close(&v, Duration::from_millis(400)).unwrap_err().contains("is still open") && c.try_wait().unwrap().is_none());
        c.kill().unwrap();
        let _ = c.wait();
        // Parts of Windows: whatever is claimed about them, they are not asked.
        assert!(ask_to_close(&[Holder { system: true, can_ask: true, ..v[0].clone() }], Duration::ZERO).is_ok());
    }
}
