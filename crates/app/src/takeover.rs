//! Standing in for Explorer, and handing everything back. All of it is per user and reversible.
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WIN_E: &str = r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn put(key: &str, name: &str, v: &str) -> Result<()> {
    let u: Vec<u16> = v.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_SZ.0, Some(u.as_ptr() as _), (u.len() * 2) as u32).ok() }
}
fn get(key: &str, name: &str) -> Option<String> {
    let (kind, b) = raw(key, name)?;
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    (kind == REG_SZ || kind == REG_EXPAND_SZ).then(|| String::from_utf16_lossy(&w))
}
/// A value exactly as it is, whatever its kind and length.
fn raw(key: &str, name: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    for _ in 0..4 {
        let (mut kind, mut n) = (REG_VALUE_TYPE(0), 0u32);
        unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_ANY | RRF_NOEXPAND, Some(&mut kind), None, Some(&mut n)).ok().ok()? };
        // Room for the end that Windows adds when it was left out.
        n += 4;
        let mut b = vec![0u8; n as usize];
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_ANY | RRF_NOEXPAND, Some(&mut kind), Some(b.as_mut_ptr() as _), Some(&mut n)) };
        if r.is_ok() { b.truncate(n as usize); return Some((kind, b)); }
        if r != ERROR_MORE_DATA { return None; }
    }
    None
}
/// Puts a copy of one value under another name, or does nothing when there is none.
fn copy(key: &str, name: &str, to: &str, as_: &str) -> Result<bool> {
    let Some((kind, b)) = raw(key, name) else { return Ok(false) };
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(to), &HSTRING::from(as_), kind.0, Some(b.as_ptr() as _), b.len() as u32).ok()?; }
    Ok(true)
}
/// Whether a command is the one Tide writes for Win+E.
fn ours(v: &str) -> bool {
    v.strip_prefix('"').and_then(|v| v.strip_suffix("\" --home")).and_then(|p| Path::new(p).file_name()).is_some_and(|n| n.eq_ignore_ascii_case("tide.exe"))
}
fn drop_key(key: &str) { unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)); } }
fn drop_value(key: &str, name: &str) { unsafe { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)); } }
/// Removes a key that holds nothing at all.
fn sweep(key: &str) {
    unsafe {
        let (mut k, mut subs, mut vals) = (HKEY::default(), 1, 1);
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, KEY_READ, &mut k).is_err() { return; }
        let empty = RegQueryInfoKeyW(k, None, None, None, Some(&mut subs), None, None, Some(&mut vals), None, None, None, None).is_ok() && subs == 0 && vals == 0;
        let _ = RegCloseKey(k);
        if empty { let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(key)); }
    }
}
fn shells() -> [String; 2] { ["Directory", "Drive"].map(|c| format!(r"Software\Classes\{c}\shell")) }

pub fn on() -> bool { get(&shells()[0], "").as_deref() == Some("tide") }
pub fn take(exe: &Path) -> Result<()> {
    let exe = exe.display();
    for s in shells() {
        // What was there before is kept beside our own entry, so it can be put back.
        if get(&s, "").as_deref() != Some("tide") { copy(&s, "", &format!(r"{s}\tide"), "Before")?; }
        put(&format!(r"{s}\tide"), "", "Open in Tide")?;
        put(&format!(r"{s}\tide"), "Icon", &format!("\"{exe}\",0"))?;
        put(&format!(r"{s}\tide\command"), "", &format!("\"{exe}\" \"%1\""))?;
        put(&s, "", "tide")?;
    }
    let e = format!(r"{WIN_E}\shell\opennewwindow\command");
    if !get(&e, "").is_some_and(|v| ours(&v)) {
        // Either of the two may be there without the other.
        for (name, kept) in [("", "TideBefore"), ("DelegateExecute", "TideBeforeExecute")] { if !copy(&e, name, &e, kept)? { drop_value(&e, kept) } }
    }
    put(&e, "", &format!("\"{exe}\" --home"))?;
    put(&e, "DelegateExecute", "")?;
    changed();
    Ok(())
}
pub fn give_back() {
    for s in shells() {
        if get(&s, "").as_deref() == Some("tide") {
            if !copy(&format!(r"{s}\tide"), "Before", &s, "").unwrap_or(false) { drop_value(&s, "") }
        }
        drop_key(&format!(r"{s}\tide"));
        // Nor an empty key where there was none.
        sweep(&s);
        sweep(s.trim_end_matches(r"\shell"));
    }
    // Only what Tide made: another program may have had this key before, and gets it back.
    let e = format!(r"{WIN_E}\shell\opennewwindow\command");
    if get(&e, "").is_some_and(|v| ours(&v)) {
        for (name, kept) in [("", "TideBefore"), ("DelegateExecute", "TideBeforeExecute")] { if !copy(&e, kept, &e, name).unwrap_or(false) { drop_value(&e, name) } drop_value(&e, kept); }
        let mut k = e.as_str();
        while k.len() >= WIN_E.len() { sweep(k); k = &k[..k.rfind('\\').unwrap_or(0)]; }
    }
    changed();
}
/// Ready from the moment Windows starts.
pub fn starts() -> bool { get(RUN, "Tide").is_some() }
pub fn start_with(exe: &Path) { let _ = put(RUN, "Tide", &format!("\"{}\" --quiet", exe.display())); }
pub fn forget_start() { drop_value(RUN, "Tide"); }
fn changed() { unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) } }

/// Hands text to the running Tide. False when it is not answering.
pub fn tell(w: HWND, text: &str) -> bool {
    let u: Vec<u16> = text.encode_utf16().collect();
    let c = windows::Win32::System::DataExchange::COPYDATASTRUCT { dwData: 1, cbData: (u.len() * 2) as u32, lpData: u.as_ptr() as _ };
    unsafe { SendMessageTimeoutW(w, WM_COPYDATA, WPARAM(0), LPARAM(&c as *const _ as isize), SMTO_ABORTIFHUNG, 3000, None).0 != 0 }
}
pub use crate::tools::explorer;

use std::sync::atomic::AtomicIsize;
static HOME: AtomicIsize = AtomicIsize::new(0);
/// Until when new Explorer windows are left alone, because Explorer was asked for by name.
pub static LEAVE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn leave_be() { LEAVE.store(unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } + 6000, std::sync::atomic::Ordering::Relaxed); }

/// An Explorer window that is out of sight for the moment it takes to ask it for its folder.
static CAUGHT: AtomicIsize = AtomicIsize::new(0);
/// Nobody may be left with a window they can't see, whatever ends this program.
pub fn let_go() { let h = CAUGHT.swap(0, std::sync::atomic::Ordering::SeqCst); if h != 0 { unsafe { let _ = ShowWindowAsync(HWND(h as _), SW_SHOW); } } }
thread_local! { static SEEN: std::cell::RefCell<std::collections::HashSet<isize>> = Default::default(); }
/// "Show in folder" and Win+E in other programs start Explorer directly. Its new windows are
/// caught before they are seen, and their folder and selection are shown here instead.
pub fn watch(hwnd: isize) {
    HOME.store(hwnd, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = EnumWindows(Some(note), LPARAM(0));
        let _h = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shown), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
    });
}
fn cabinet(h: HWND) -> bool {
    let mut b = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut b) } as usize;
    String::from_utf16_lossy(&b[..n]) == "CabinetWClass"
}
extern "system" fn note(h: HWND, _: LPARAM) -> BOOL {
    if cabinet(h) { SEEN.with(|s| s.borrow_mut().insert(h.0 as isize)); }
    true.into()
}
extern "system" fn shown(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != 0 || child != 0 || h.is_invalid() || !cabinet(h) { return; }
    // Handles are used again after a window closes, so forget the dead ones.
    if !SEEN.with(|s| { let mut s = s.borrow_mut(); s.retain(|&w| unsafe { IsWindow(Some(HWND(w as _))) }.as_bool()); s.insert(h.0 as isize) }) { return; }
    unsafe {
        let left = LEAVE.load(std::sync::atomic::Ordering::Relaxed) > windows::Win32::System::SystemInformation::GetTickCount64();
        // With a mouse button down, either one for those who swapped them, it is a tab being pulled out of a window that is in use.
        if left || !on() || GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 || GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 { return; }
        CAUGHT.store(h.0 as isize, std::sync::atomic::Ordering::SeqCst);
        let _ = ShowWindow(h, SW_HIDE);
        let what = where_is(h);
        let home = HWND(HOME.load(std::sync::atomic::Ordering::Relaxed) as _);
        if what.as_ref().is_some_and(|w| tell(home, w)) {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        } else {
            // The Recycle Bin, Control Panel, a zip, or Tide not answering: Explorer keeps it.
            let _ = ShowWindow(h, SW_SHOW);
            let _ = SetForegroundWindow(h);
        }
        CAUGHT.store(0, std::sync::atomic::Ordering::SeqCst);
    }
}
fn text(p: PWSTR) -> String { unsafe { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s } }
/// What to show instead: `--home`, a folder, or `select:` and a file.
fn where_is(h: HWND) -> Option<String> {
    let t = std::time::Instant::now();
    let mut last: Option<String> = None;
    while t.elapsed().as_millis() < 1500 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        let Some((view, folder)) = view_of(h) else { continue };
        let f = folder.to_lowercase();
        if f.contains("f874310e-b6b7-47dc-bc84-b9e6b38f5903") || f.contains("20d04fe0-3aea-1069-a2d8-08002b30309d") { return Some("--home".into()); }
        if !PathBuf::from(&folder).is_dir() { return None; }
        if let Ok(sel) = unsafe { view.Items::<IShellItemArray>(SVGIO_SELECTION) } {
            if let Ok(p) = unsafe { sel.GetItemAt(0).and_then(|i| i.GetDisplayName(SIGDN_FILESYSPATH)) } { return Some(format!("select:{}", text(p))); }
        }
        // The file to point at is selected a moment after the window appears.
        let first = last.replace(folder);
        if first.is_some() && t.elapsed().as_millis() > 350 { return last; }
    }
    last
}
fn view_of(h: HWND) -> Option<(IFolderView, String)> {
    unsafe {
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        for i in 0..all.Count().ok()? {
            let Ok(d) = all.Item(&i.into()) else { continue };
            let Ok(b) = d.cast::<IWebBrowserApp>() else { continue };
            if b.HWND().map(|x| x.0 as isize) != Ok(h.0 as isize) { continue; }
            let s: IServiceProvider = b.cast().ok()?;
            let sb: IShellBrowser = s.QueryService(&SID_STopLevelBrowser).ok()?;
            let v: IFolderView = sb.QueryActiveShellView().ok()?.cast().ok()?;
            let f: IPersistFolder2 = v.GetFolder().ok()?;
            let id = f.GetCurFolder().ok()?;
            let n = SHGetNameFromIDList(id, SIGDN_DESKTOPABSOLUTEPARSING);
            CoTaskMemFree(Some(id as _));
            return Some((v, text(n.ok()?)));
        }
        None
    }
}

/// The copy that folders are pointed at, made if it is missing. Never a build that may be gone tomorrow.
pub fn installed() -> std::io::Result<PathBuf> {
    let to = place();
    if !to.exists() { std::fs::create_dir_all(to.parent().unwrap())?; settle(&std::env::current_exe()?, &to)?; }
    Ok(to)
}
/// Puts a whole new program in place of the old one. Folders open with this file, so there is never half of it.
fn settle(me: &Path, to: &Path) -> std::io::Result<()> {
    let new = to.with_extension("new");
    std::fs::copy(me, &new)?;
    let mut n = 0;
    while let Err(e) = std::fs::rename(&new, to) {
        n += 1;
        // Windows keeps a running program from being replaced, but not from being called something else.
        if n > 15 { let old = to.with_extension(format!("old{}", n - 15)); let _ = std::fs::remove_file(&old); if std::fs::rename(to, &old).is_ok() { return std::fs::rename(&new, to).inspect_err(|_| { let _ = std::fs::rename(&old, to); }); } }
        if n > 24 { let _ = std::fs::remove_file(&new); return Err(e); }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(())
}
/// What the last update had to leave behind.
pub fn sweep_old() { for n in 1..10 { let f = place().with_extension(format!("old{n}")); if f.exists() { let _ = std::fs::remove_file(f); } } }
fn place() -> PathBuf { PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\Tide\tide.exe") }
/// The number a program carries in its file.
fn version(p: &Path) -> Option<(u32, u32)> {
    use windows::Win32::Storage::FileSystem::*;
    let p = HSTRING::from(p.as_os_str());
    unsafe {
        let n = GetFileVersionInfoSizeW(&p, None);
        if n == 0 { return None; }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(&p, None, n, b.as_mut_ptr() as _).ok()?;
        let (mut at, mut len) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(b.as_ptr() as _, w!("\\"), &mut at, &mut len).as_bool() || (len as usize) < size_of::<VS_FIXEDFILEINFO>() { return None; }
        let v = std::ptr::read_unaligned(at as *const VS_FIXEDFILEINFO);
        Some((v.dwFileVersionMS, v.dwFileVersionLS))
    }
}
/// Whether this is a newer Tide than the one folders are pointed at. Opening it is then the update.
pub fn update() -> bool {
    let (Ok(me), to) = (std::env::current_exe(), place()) else { return false };
    // Builds and checks with a store of their own leave the one in use alone.
    std::env::var_os("TIDE_STORE").is_none() && me != to && matches!((version(&me), version(&to)), (Some(a), Some(b)) if a > b)
}
/// Copies the program to its own place, so rebuilding or moving the source never breaks folders.
pub fn install() -> std::io::Result<PathBuf> {
    let to = place();
    std::fs::create_dir_all(to.parent().unwrap())?;
    let me = std::env::current_exe()?;
    if me != to {
        // A running program can't be replaced, so ask it to stop. It finishes any copying first.
        for _ in 0..100 {
            let Ok(w) = (unsafe { FindWindowW(w!("TideWindow"), None) }) else { break };
            unsafe { let _ = PostMessageW(Some(w), WM_CLOSE, WPARAM(7), LPARAM(0)); }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        settle(&me, &to)?;
    }
    Ok(to)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// All of it in a corner of the registry that is made for this and removed again.
    #[test]
    fn everything_is_handed_back_as_it_was() {
        let _alone = crate::shell::tests::alone();
        const CORNER: &str = r"Software\TideCheck";
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(CORNER));
            let mut k = HKEY::default();
            RegCreateKeyW(HKEY_CURRENT_USER, &HSTRING::from(CORNER), &mut k).ok().unwrap();
            RegOverridePredefKey(HKEY_CURRENT_USER, Some(k)).ok().unwrap();
        }
        let e = format!(r"{WIN_E}\shell\opennewwindow\command");
        let exe = Path::new(r"C:\Some Where\tide.exe");
        // Nothing was there: nothing stays.
        take(exe).unwrap();
        take(exe).unwrap();
        let (was_on, key) = (on(), get(&e, ""));
        give_back();
        let clean = get(&shells()[0], "").is_none() && get(&e, "").is_none() && get(&e, "DelegateExecute").is_none();
        // Other programs were there.
        put(&shells()[0], "", "other").unwrap();
        put(&e, "", r"C:\other.exe").unwrap();
        put(&e, "DelegateExecute", "{1}").unwrap();
        take(exe).unwrap();
        take(exe).unwrap();
        give_back();
        let kept = (get(&shells()[0], ""), get(&e, ""), get(&e, "DelegateExecute"), get(&e, "TideBefore"));
        // And when Tide was never chosen, handing back touches nothing.
        give_back();
        let still = get(&e, "");
        // Only half of it was there, in its own kind and very long; and somebody whose name only ends like ours.
        drop_value(&e, "");
        let long = format!(r"%SystemRoot%\{}", "x".repeat(3000));
        let wide: Vec<u8> = long.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(&e), w!("DelegateExecute"), REG_EXPAND_SZ.0, Some(wide.as_ptr() as _), wide.len() as u32).ok().unwrap(); }
        take(exe).unwrap();
        take(exe).unwrap();
        give_back();
        let half = (raw(&e, ""), raw(&e, "DelegateExecute"));
        put(&e, "", "\"C:\\riptide.exe\" --home").unwrap();
        take(exe).unwrap();
        give_back();
        let name_like = get(&e, "");
        unsafe { let _ = RegOverridePredefKey(HKEY_CURRENT_USER, None); let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(CORNER)); }
        assert!(was_on && key.unwrap().contains("tide.exe") && clean);
        assert_eq!(kept, (Some("other".into()), Some(r"C:\other.exe".into()), Some("{1}".into()), None));
        assert_eq!(still.as_deref(), Some(r"C:\other.exe"));
        assert!(half == (None, Some((REG_EXPAND_SZ, wide))), "half of it: {:?}", half.1.map(|h| (h.0, h.1.len())));
        assert_eq!(name_like.as_deref(), Some("\"C:\\riptide.exe\" --home"));
    }
    #[test]
    fn a_new_program_takes_the_place_of_the_old_one() {
        let _alone = crate::shell::tests::alone();
        let d = std::env::temp_dir().join(format!("tide-settle-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (me, to) = (d.join("me.exe"), d.join("tide.exe"));
        std::fs::write(&me, "new").unwrap();
        std::fs::write(&to, "old").unwrap();
        settle(&me, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        // One that is running: Windows lets it be renamed, not replaced.
        std::fs::copy(r"C:\Windows\System32\ping.exe", &to).unwrap();
        let mut run = std::process::Command::new(&to).args(["-n", "9", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        settle(&me, &to).unwrap();
        let got = std::fs::read(&to).unwrap();
        let _ = run.kill();
        let _ = run.wait();
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(got, b"new");
        assert!(!d.exists());
    }
}
