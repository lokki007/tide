//! Tide among the programs of this PC: its own folder, the Start menu and the list of installed apps, where it can be
//! removed again. All of it belongs to one person, needs no administrator, and goes without a rest.
use crate::lang::tr;
use crate::takeover::{drop_key, drop_value, get, put};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

type Said<T> = std::result::Result<T, String>;
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Tide";

/// Checks of this very program keep to a corner of the registry and to folders of their own.
fn corner() -> Option<String> { std::env::var("TIDE_CORNER").ok().filter(|c| c.starts_with(r"Software\TideCheck")) }
pub fn keep_to_the_corner() {
    let Some(c) = corner() else { return };
    unsafe { let mut k = HKEY::default(); if RegCreateKeyW(HKEY_CURRENT_USER, &HSTRING::from(c), &mut k).is_ok() { let _ = RegOverridePredefKey(HKEY_CURRENT_USER, Some(k)); } }
}
pub fn place() -> PathBuf { PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\Tide\tide.exe") }
/// Whether it stands among the installed apps.
pub fn is_in() -> bool { place().exists() && get(ENTRY, "UninstallString").is_some() }
/// Whether this is a Tide that was only opened, out of a download folder for instance. A build with a store of its own is neither.
pub fn passing_by() -> bool { std::env::var_os("TIDE_STORE").is_none() && !is_in() }

/// The copy that folders are pointed at, made if it is missing. Never a build that may be gone tomorrow.
pub fn installed() -> Said<PathBuf> {
    let to = place();
    if !to.exists() { copy_to(&to)?; }
    enter(&to);
    Ok(to)
}
fn copy_to(to: &Path) -> Said<()> {
    let me = std::env::current_exe().map_err(|e| crate::shell::words(&e))?;
    std::fs::create_dir_all(to.parent().unwrap_or(to)).and_then(|_| settle(&me, to)).map_err(|e| crate::shell::words(&e))
}
/// Puts a whole new program in place of the old one. Folders open with this file, so there is never half of it.
fn settle(me: &Path, to: &Path) -> std::io::Result<()> {
    let new = to.with_extension("new");
    // Read and written, not copied by Windows, which would bring along the mark that it was downloaded.
    std::fs::File::open(me).and_then(|mut from| { let mut to = std::fs::File::create(&new)?; std::io::copy(&mut from, &mut to)?; to.sync_all() }).inspect_err(|_| { let _ = std::fs::remove_file(&new); })?;
    let mut n = 0;
    while let Err(e) = std::fs::rename(&new, to) {
        n += 1;
        // Windows keeps a running program from being replaced, but not from being called something else.
        if n > 15 { let old = to.with_extension(format!("old{}", n - 15)); let _ = std::fs::remove_file(&old); if std::fs::rename(to, &old).is_ok() { return std::fs::rename(&new, to).inspect_err(|_| { let _ = std::fs::rename(&old, to); }); } }
        if n > 24 { let _ = std::fs::remove_file(&new); return Err(e); }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}
/// What the last update had to leave behind.
pub fn sweep_old() { for f in parts(&place()).skip(2) { if f.exists() { let _ = std::fs::remove_file(f); } } }
/// The program, one that was being put in its place, and older ones that were still running then.
fn parts(exe: &Path) -> impl Iterator<Item = PathBuf> + use<> { let p = exe.to_path_buf(); [p.clone(), p.with_extension("new")].into_iter().chain((1..10).map(move |n| p.with_extension(format!("old{n}")))) }
/// Whether all of these can be deleted. Whoever looks for viruses may have one open for a moment.
fn free(v: &[PathBuf]) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    let held = |p: &PathBuf| std::fs::OpenOptions::new().access_mode(0x0001_0000).share_mode(7).custom_flags(0x0220_0000).open(p).is_err_and(|e| e.raw_os_error() == Some(32));
    (0..20).any(|n| { if n > 0 { std::thread::sleep(Duration::from_millis(150)) } !v.iter().any(held) })
}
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
/// Whether this is a newer Tide than the installed one. Opening it is then the update.
pub fn update() -> bool {
    let (Ok(me), to) = (std::env::current_exe(), place()) else { return false };
    // Builds and checks with a store of their own leave the one in use alone.
    std::env::var_os("TIDE_STORE").is_none() && me != to && matches!((version(&me), version(&to)), (Some(a), Some(b)) if a > b)
}
/// Whether a Tide that is no older is installed. Then this file, opened out of a download folder, only leads to it: settings
/// written by an older one would lose what it doesn't know.
pub fn elsewhere() -> bool {
    let (Ok(me), to) = (std::env::current_exe(), place()) else { return false };
    std::env::var_os("TIDE_STORE").is_none() && !tide_core::dir::same(&me, &to) && is_in() && matches!((version(&me), version(&to)), (Some(a), Some(b)) if a <= b)
}
/// The Tide that runs finishes its copying and stops. False when it does not within that time. `back`: its windows are
/// wanted again in a moment.
fn stop_the_other(wait: Duration, back: bool) -> bool {
    let t = std::time::Instant::now();
    if let (true, Ok(w)) = (back, unsafe { FindWindowW(w!("TideWindow"), None) }) { unsafe { let _ = PostMessageW(Some(w), WM_CLOSE, WPARAM(8), LPARAM(0)); } std::thread::sleep(Duration::from_millis(600)); }
    loop {
        let Ok(w) = (unsafe { FindWindowW(w!("TideWindow"), None) }) else { return true };
        if t.elapsed() > wait { return false; }
        unsafe { let _ = PostMessageW(Some(w), WM_CLOSE, WPARAM(7), LPARAM(0)); }
        std::thread::sleep(Duration::from_millis(200));
    }
}
/// Copies this program to its own place, over an older one, and enters it with Windows.
pub fn install() -> Said<PathBuf> {
    let to = place();
    if std::env::current_exe().is_ok_and(|me| me != to) { stop_the_other(Duration::from_secs(20), true); copy_to(&to)?; }
    enter(&to);
    Ok(to)
}
/// The entry among the installed apps, and the one in the Start menu. That one is only made the first time: who threw it out meant it.
pub fn enter(exe: &Path) {
    let first = get(ENTRY, "UninstallString").is_none();
    if !first && get(ENTRY, "DisplayVersion").as_deref() == Some(env!("CARGO_PKG_VERSION")) { return; }
    let e = exe.display();
    let number = |n: &str, v: u32| unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(ENTRY), &HSTRING::from(n), REG_DWORD.0, Some(&v as *const u32 as _), 4) };
    for (n, v) in [("DisplayName", "Tide".to_string()), ("DisplayVersion", env!("CARGO_PKG_VERSION").into()), ("Publisher", "Tide open source project".into()), ("DisplayIcon", format!("{e},0")), ("InstallLocation", exe.parent().unwrap_or(exe).display().to_string()),
        ("URLInfoAbout", "https://github.com/lokki007/tide".into()), ("QuietUninstallString", format!("\"{e}\" --uninstall --quiet")), ("UninstallString", format!("\"{e}\" --uninstall"))] { let _ = put(ENTRY, n, &v); }
    let _ = (number("NoModify", 1), number("NoRepair", 1), number("EstimatedSize", std::fs::metadata(exe).map_or(0, |m| m.len() / 1024) as u32));
    if first { if let Some(l) = link().filter(|l| !l.exists()) { let _ = shortcut(exe, &l); } }
}
/// Where the entry in the Start menu lies, wherever that folder was moved to.
fn link() -> Option<PathBuf> {
    if corner().is_some() { return Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Menu\Tide.lnk")); }
    unsafe { let s = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None).ok()?; let p = s.to_string().ok().map(|s| PathBuf::from(s).join("Tide.lnk")); CoTaskMemFree(Some(s.0 as _)); p }
}
fn shortcut(exe: &Path, at: &Path) -> Result<()> {
    unsafe {
        let _ = std::fs::create_dir_all(at.parent().unwrap_or(at));
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(exe.as_os_str()))?;
        l.SetDescription(w!("A file explorer"))?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)
    }
}

/// Asked for in Windows' list of installed apps, or in the settings. Gives back what the program ends with: 0 when Tide is gone.
pub fn remove(quiet: bool, all: bool) -> i32 {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    crate::lang::set(&crate::prefs::Prefs::load().lang);
    let to = place();
    let Some(all) = (if quiet { Some(all) } else { sure() }) else { return 1602 };
    let no = |t: &str| { if !quiet { unsafe { MessageBoxW(None, &HSTRING::from(&*tr(t)), w!("Tide"), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND); } } 1 };
    if !stop_the_other(Duration::from_secs(30), false) { return no("Tide is still busy with your files. Let it finish, then remove it"); }
    // Whoever holds a part of the program would leave it behind for good, so all of it has to be free before anything goes.
    let busy = "Another program has some of Tide's own files open. Close it and remove Tide again";
    // Where the entry in the Start menu leads can't be read either while somebody holds it.
    if !free(&parts(&to).chain(link()).collect::<Vec<_>>()) { return no(busy); }
    let mine = link().filter(|l| crate::shell::shortcut(l).is_some_and(|(t, _)| tide_core::dir::same(Path::new(&t), &to)));
    // First Windows gets its folders back. Without that the program has to stay, or folders would open with nothing.
    if crate::takeover::give_back().is_err() { return no("Windows did not allow to give the folders back, so Tide stays"); }
    // As long as something of it stays, the program does as well, so that it can be tried again.
    if all && !forget(&crate::work::store()) { return no(busy); }
    crate::takeover::forget_start();
    if mine.is_some_and(|l| (0..20).all(|n| { if n > 0 { std::thread::sleep(Duration::from_millis(150)) } std::fs::remove_file(&l).is_err() && l.exists() })) { return no(busy); }
    if std::env::current_exe().is_ok_and(|me| tide_core::dir::same(&me, &to)) { if hand_over(&to).is_err() { return no("The program itself could not be removed. It can be deleted by hand"); } } else { sweep(&to); }
    drop_key(ENTRY);
    // What Windows wrote down about this very file.
    let (me, notes) = (to.display().to_string(), r"Control Panel\NotifyIconSettings");
    for k in crate::takeover::below(notes) { let k = format!(r"{notes}\{k}"); if get(&k, "ExecutablePath").is_some_and(|p| tide_core::dir::same(Path::new(&p), &to)) { drop_key(&k) } }
    for e in ["FriendlyAppName", "ApplicationCompany"] { drop_value(r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache", &format!("{me}.{e}")) }
    for k in [r"Compatibility Assistant\Store", "Layers"] { drop_value(&format!(r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\{k}"), &me) }
    0
}
/// Everything Tide writes for itself, and nothing somebody else put there. Whether all of it is gone.
fn forget(d: &Path) -> bool {
    for t in 0.. {
        let mut left = false;
        for (d, kinds) in [(d.join("kinds"), true), (d.to_path_buf(), false)] {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                let ours = if kinds { (n == "file" || n.starts_with("file.")) && e.metadata().is_ok_and(|m| m.len() == 0) } else { tide_core::store::ours(&n) && e.file_type().is_ok_and(|t| !t.is_dir()) };
                if ours && std::fs::remove_file(e.path()).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound) { left = true; }
            }
            let _ = std::fs::remove_dir(&d);
        }
        // Whoever looks for viruses may have one open for a moment.
        if !left { return true; }
        if t == 20 { return false; }
        std::thread::sleep(Duration::from_millis(150));
    }
    false
}
/// The program and what updates left beside it. The folder goes when it is empty then.
fn sweep(exe: &Path) {
    for _ in 0..100 { match std::fs::remove_file(exe) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => std::thread::sleep(Duration::from_millis(100)), _ => break } }
    sweep_old();
    let _ = std::fs::remove_file(exe.with_extension("new"));
    if let Some(d) = exe.parent() { let _ = std::fs::remove_dir(d); }
}
/// A program can't delete itself while it runs. So a copy among the temporary files does it, and Windows deletes that one
/// as soon as nobody holds it any more.
fn hand_over(exe: &Path) -> std::io::Result<()> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt};
    let t = std::env::temp_dir().join(format!("tide-remove-{}.exe", std::process::id()));
    std::fs::copy(exe, &t)?;
    // Read and delete for everybody, or it could not be started. The mark goes along to what is started with it.
    let f = std::fs::OpenOptions::new().access_mode(0x8000_0000 | 0x0001_0000).share_mode(1 | 4).custom_flags(0x0400_0000).open(&t).inspect_err(|_| { let _ = std::fs::remove_file(&t); })?;
    unsafe { let _ = SetHandleInformation(HANDLE(f.as_raw_handle()), 1, HANDLE_FLAG_INHERIT); }
    std::process::Command::new(&t).arg("--swept").current_dir(crate::tools::system()).creation_flags(0x0800_0000).spawn()?;
    Ok(())
}
/// What that copy does.
pub fn swept() {
    use std::os::windows::process::CommandExt;
    sweep(&place());
    // It holds on to this file a moment longer than this program runs, which is what lets it go.
    let _ = std::process::Command::new(crate::tools::system().join(r"System32\waitfor.exe")).args(["/t", "2", "TideIsGone"]).current_dir(crate::tools::system()).creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
}
/// Whether to go on, and whether the settings go as well.
fn sure() -> Option<bool> {
    use windows::Win32::UI::Controls::*;
    type Ask = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> HRESULT;
    let t = |s: &str| HSTRING::from(&*tr(s));
    let (title, head, body, go, too) = (t("Tide"), t("Remove Tide from this PC?"), t("Folders open in Windows Explorer again, and nothing of Tide stays behind. Your own files stay exactly as they are."), t("Remove"), t("Also delete my settings, tags and collections"));
    unsafe {
        let ask = windows::Win32::System::LibraryLoader::LoadLibraryW(w!("comctl32.dll")).ok().and_then(|m| windows::Win32::System::LibraryLoader::GetProcAddress(m, s!("TaskDialogIndirect")));
        if let Some(f) = ask {
            let f: Ask = std::mem::transmute(f);
            let b = [TASKDIALOG_BUTTON { nButtonID: 100, pszButtonText: PCWSTR(go.as_ptr()) }];
            let mut c = TASKDIALOGCONFIG { cbSize: size_of::<TASKDIALOGCONFIG>() as u32, dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT, dwCommonButtons: TDCBF_CANCEL_BUTTON, pszWindowTitle: PCWSTR(title.as_ptr()), pszMainInstruction: PCWSTR(head.as_ptr()), pszContent: PCWSTR(body.as_ptr()), cButtons: 1, pButtons: b.as_ptr(), nDefaultButton: 100, pszVerificationText: PCWSTR(too.as_ptr()), ..Default::default() };
            if let Ok(i) = LoadIconW(windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok().map(|m| m.into()), PCWSTR(1 as *const u16)) { let f = c.dwFlags; c.dwFlags = f | TDF_USE_HICON_MAIN; c.Anonymous1 = TASKDIALOGCONFIG_0 { hMainIcon: i }; }
            let (mut n, mut all) = (0, BOOL(0));
            if f(&c, &mut n, std::ptr::null_mut(), &mut all).is_ok() { return (n == 100).then_some(all.as_bool()); }
        }
        (MessageBoxW(None, &body, &head, MB_OKCANCEL | MB_ICONQUESTION | MB_SETFOREGROUND) == IDOK).then_some(false)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
