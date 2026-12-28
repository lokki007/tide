//! Tide: a file explorer.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod bin;
mod cmds;
mod colls;
mod faces;
mod fun;
mod gfx;
mod install;
mod keep;
mod lang;
mod locks;
mod look;
mod menu;
mod panel;
mod pdf;
mod pics_win;
mod play;
mod prefs;
mod reader;
mod set;
mod shell;
mod still;
mod takeover;
mod tools;
mod view;
mod words;
mod work;
use app::*;
use gfx::*;
use std::cell::RefCell;
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! { static NEW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; static CLOSED: RefCell<Vec<work::Place>> = const { RefCell::new(vec![]) }; }
static HOLDS: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Whether Tide or Windows is still copying something.
fn busy() -> bool {
    use std::sync::atomic::Ordering::*;
    let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
    let since = match ASKED.compare_exchange(0, now, SeqCst, SeqCst) { Ok(_) => now, Err(t) => t };
    // Some add-ons never let go, so that alone does not keep Tide for ever.
    let ours = WORK.with(|w| w.borrow().as_ref().is_some_and(|w| w.busy.load(SeqCst) > 0));
    ours || HOLDS.load(SeqCst) > 1 && now - since < 3_600_000
}
/// Hands the parts that read and write archives and pictures to the one that keeps what can be undone.
fn makers() {
    let _ = shell::MAKERS.set(shell::Makers { unpack: |a, into, tell, stop| tide_core::pack::unpack(a, into, None, tell, stop), pack: tide_core::pack::pack, turn: pics_win::turn });
}
type Shared = std::rc::Rc<RefCell<App>>;
thread_local! {
    /// Every window, the one used last at the end. One of them may be out of sight, ready for the next folder.
    static APPS: RefCell<Vec<(isize, Shared)>> = const { RefCell::new(vec![]) };
    static WORK: RefCell<Option<std::sync::Arc<work::Work>>> = const { RefCell::new(None) };
    /// The windows that have to be drawn again.
    static DIRTY: RefCell<std::collections::HashSet<isize>> = Default::default();
    /// Never seen: owns the icon by the clock and the key, and takes folders from other programs.
    static HOST: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    /// The mouse went down on the button that makes the window large.
    static ON_MAX: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Tide is on its way out: which windows were open is written down already.
    static ENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What was read out last in each window.
    static TOLD: RefCell<std::collections::HashMap<isize, reader::Last>> = Default::default();
}
const WAKE: u32 = WM_APP + 1;
/// What is on screen in that window, for somebody who has it read out. `None` while it is busy.
fn reading(h: isize) -> Option<reader::Snap> {
    let a = APPS.with(|v| v.try_borrow().ok()?.iter().find(|x| x.0 == h).map(|x| x.1.clone()))?;
    let a = a.try_borrow().ok()?;
    Some(reader::Snap::of(&a))
}
/// `None` while that window is in the middle of something further up the stack.
fn with<T>(hwnd: HWND, f: impl FnOnce(&mut App) -> T) -> Option<T> {
    let a = APPS.with(|v| v.try_borrow().ok()?.iter().find(|x| x.0 == hwnd.0 as isize).map(|x| x.1.clone()))?;
    let mut a = a.try_borrow_mut().ok()?;
    a.sync();
    Some(f(&mut a))
}
fn windows() -> Vec<HWND> { APPS.with(|v| v.borrow().iter().map(|x| HWND(x.0 as _)).collect()) }
fn seen(h: HWND) -> bool { (unsafe { IsWindowVisible(h).as_bool() }) && with(h, |a| !a.leaving).unwrap_or(true) }
fn dirty(h: HWND) { DIRTY.with(|d| { d.borrow_mut().insert(h.0 as isize); }) }
fn used(h: HWND) { APPS.with(|v| if let Ok(mut v) = v.try_borrow_mut() { if let Some(i) = v.iter().position(|x| x.0 == h.0 as isize) { let x = v.remove(i); v.push(x) } }) }
fn down(k: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(k.0 as i32) < 0 } }

/// How many of the screen's dots one of ours is, the person's own larger or smaller included.
fn dpi(h: HWND) -> f32 { (unsafe { GetDpiForWindow(h) }) as f32 / 96.0 }
/// The windows that are only the bar now.
static BARS: std::sync::Mutex<Vec<isize>> = std::sync::Mutex::new(vec![]);
fn scale(h: HWND) -> f32 {
    let mut r = RECT::default();
    unsafe { let _ = GetClientRect(h, &mut r); }
    prefs::scale_in(dpi(h), r.right as f32, r.bottom as f32, BARS.lock().is_ok_and(|b| b.contains(&(h.0 as isize))))
}

fn main() -> Result<()> {
    // Never load a part of Windows from the folder this was started in: a download folder may hold anything.
    // Extensions of the file menu and for thumbnails are loaded by their full path and still find what lies beside them.
    unsafe { let _ = SetDllDirectoryW(w!("")); let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32); }
    let args: Vec<String> = std::env::args().skip(1).collect();
    makers();
    if args.first().is_some_and(|a| a == "--still") { return still::run(&args[1..]); }
    match args.first().map(|a| a.as_str()) {
        // Its own folder, the Start menu and the list of installed apps. Folders stay with Explorer until somebody says so,
        // here with --folders: then they open with Tide, and it starts with Windows.
        Some("--install") => { unsafe { let _ = OleInitialize(None); } install::keep_to_the_corner(); let mut r = install::install(); if let (true, Ok(to)) = (args.iter().any(|a| a == "--folders"), r.clone()) { r = takeover::take(&to).and_then(|_| takeover::start_with(&to)).map_err(|e| e.message()).and_then(|_| std::process::Command::new(&to).arg("--quiet").spawn().map(|_| to).map_err(|e| shell::words(&e))); } if let Err(e) = &r { eprintln!("{e}"); } shell::leave(r.is_err() as i32); }
        Some("--uninstall") => { install::keep_to_the_corner(); let has = |n: &str| args.iter().any(|a| a == n); shell::leave(install::remove(has("--quiet"), has("--all"))); }
        Some("--swept") => { install::swept(); return Ok(()); }
        Some("--give-back") => { install::keep_to_the_corner(); takeover::forget_start(); return takeover::give_back(); }
        _ => {}
    }
    let path = args.first().cloned().unwrap_or_default();
    if install::elsewhere() && std::process::Command::new(install::place()).args(&args).spawn().is_ok() { return Ok(()); }
    if install::update() { unsafe { let _ = OleInitialize(None); } if let Ok(to) = install::install() { if std::process::Command::new(to).args(&args).spawn().is_ok() { return Ok(()); } } }
    // A mistake in a window ends the program. After more than a moment of work a new one takes its place.
    let (here, since) = (std::thread::current().id(), std::time::Instant::now());
    std::panic::set_hook(Box::new(move |p| {
        if std::thread::current().id() == here && since.elapsed().as_secs() > 60 { if let Ok(me) = std::env::current_exe() { let _ = std::process::Command::new(me).arg("--again").current_dir(tools::system()).spawn(); } }
        takeover::let_go(); let _ = std::fs::write(work::store().join("last-crash.txt"), format!("Tide {}\n{p}\n", env!("CARGO_PKG_VERSION")));
    }));
    // The folder a program was started from can't be renamed or removed while it runs.
    if let Some(d) = std::env::var_os("SystemRoot") { let _ = std::env::set_current_dir(d); }
    let r = std::panic::catch_unwind(|| start(&path)).unwrap_or_else(|_| Err(E_FAIL.into()));
    // Folders come here from all of Windows, so they must open even when Tide can't.
    if r.is_err() { let p = PathBuf::from(&path); if path != "--quiet" { takeover::explorer(p.is_dir().then_some(p.as_path())); } }
    r
}
/// Whether this is the first Tide for this person. The mark stays until the program ends. It closes the gap between
/// looking for another one and having a window of its own that others can find.
fn first() -> bool {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    work::store().to_string_lossy().to_lowercase().hash(&mut h);
    unsafe { let m = windows::Win32::System::Threading::CreateMutexW(None, false, &HSTRING::from(format!("Local\\Tide-{:x}", h.finish()))); let e = GetLastError(); std::mem::forget(m); e != ERROR_ALREADY_EXISTS }
}
/// Stops this Tide once its copying is done, as a person does from the icon by the clock.
pub fn leave() { unsafe { let _ = PostMessageW(Some(host()), WM_CLOSE, WPARAM(8), LPARAM(0)); } }
/// Says that the windows of the last Tide are wanted again, whatever the settings say about that.
fn resume() -> PathBuf { work::store().join("resume.txt") }
fn start(path: &str) -> Result<()> {
    unsafe {
        // The one that was only opened makes room for the installed one.
        let again = path == "--again";
        let path = if again || path == "--after" {
            for _ in 0..6000 { if FindWindowW(w!("TideWindow"), None).is_err() { break; } std::thread::sleep(std::time::Duration::from_millis(100)); }
            "--home"
        } else { path };
        // Another one that began a moment ago has no window yet.
        if !first() { for _ in 0..40 { if FindWindowW(w!("TideWindow"), None).is_ok() { break; } std::thread::sleep(std::time::Duration::from_millis(100)); } }
        // One Tide is enough: a second start brings the first forward, with the folder it was given.
        if let Ok(w) = FindWindowW(w!("TideWindow"), None) {
            let mut id = 0;
            GetWindowThreadProcessId(w, Some(&mut id));
            let _ = AllowSetForegroundWindow(id);
            // A folder must always open somewhere, even if Tide is stuck.
            if !takeover::tell(w, if path.is_empty() { "--home" } else { path }) { let p = PathBuf::from(path); takeover::explorer(p.is_dir().then_some(p.as_path())); }
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None)?;
        // Windows holds on to this while it copies something on our behalf.
        let mut held = None;
        if SHCreateThreadRef(HOLDS.as_ptr(), &mut held).is_ok() { SHSetInstanceExplorer(held.as_ref()); std::mem::forget(held); }
        let _q = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE })?;
        dark_menus();
        let inst = GetModuleHandleW(None)?;
        let icon = LoadIconW(Some(inst.into()), PCWSTR(1 as *const u16)).unwrap_or_default();
        RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(wndproc), hInstance: inst.into(), hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: w!("TideFolder"), hIcon: icon, ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hostproc), hInstance: inst.into(), lpszClassName: w!("TideWindow"), hIcon: icon, ..Default::default() });
        install::sweep_old();
        if std::env::current_exe().is_ok_and(|me| tide_core::dir::same(&me, &install::place())) { install::enter(&install::place()); }
        let work = work::Work::start(true);
        WORK.with(|w| *w.borrow_mut() = Some(work));
        let host = CreateWindowExW(WS_EX_TOOLWINDOW, w!("TideWindow"), w!("Tide"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)?;
        HOST.set(host.0 as isize);
        create(spot(None))?;
        tray(host, NIM_ADD);
        TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        takeover::watch(host.0 as isize);
        tide_core::walk::hear_of_ejects(host.0 as isize);
        // A folder somebody asked for comes alone. Otherwise what was open before the restart comes back, if that was chosen.
        let quiet = path == "--quiet";
        let back = std::fs::remove_file(resume()).is_ok();
        if !(quiet || path.is_empty() || back) || !reopen(back) && !quiet { come(if path.is_empty() { "--home" } else { path }); }
        if back && !matches!(path, "" | "--home" | "--quiet") { come(path); }
        if again { if let Some(&h) = windows().last() { with(h, |a| a.say("Tide stopped by a mistake of its own, and is back")); } }
        // The switch still stands, but the program was deleted by hand: folders would open with nothing.
        if std::env::var_os("TIDE_STORE").is_none() && takeover::on() && !install::place().exists() { let _ = install::installed(); }
        let mut msg = MSG::default();
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT { tide_core::store::rest(); return Ok(()); }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            hotkey(host);
            let all = prefs::NUDGE.take();
            let now = DIRTY.with(|d| std::mem::take(&mut *d.borrow_mut()));
            for h in windows() { if (all || now.contains(&(h.0 as isize))) && frame(h) { dirty(h); } }
            if DIRTY.with(|d| d.borrow().is_empty()) && !prefs::NUDGE.get() { let _ = WaitMessage(); }
        }
    }
}
/// Opens the windows that were open when Tide stopped. Folders that are gone are skipped.
fn reopen(back: bool) -> bool {
    let Some(v) = windows().first().and_then(|&h| with(h, |a| { let all = a.prefs.start == "all"; let v = if all || back { a.prefs.shown.clone() } else { vec![] }; if !all && !a.prefs.shown.is_empty() { a.prefs.shown.clear(); a.prefs.save(); } v })) else { return false };
    let mut any = false;
    for s in v.into_iter().take(20) {
        let Some(p) = work::Place::read(&s.path) else { continue };
        // A drive that is always there answers at once; any other is left to the window itself.
        if let work::Place::Dir(d) = &p { if windows().first().and_then(|&h| with(h, |a| a.work.knows(d) && tide_core::dir::abroad(d).is_none() && !d.is_dir())).unwrap_or(false) { continue; } }
        if let work::Place::Coll(id) = &p { if !windows().first().and_then(|&h| with(h, |a| a.prefs.coll(id).is_some())).unwrap_or(false) { continue; } }
        let Some(h) = fresh(None, |a| { a.go(p, None); a.back.clear(); a.view_to(s.view); }) else { continue };
        any = true;
        let [x, y, w, t] = s.at;
        unsafe {
            if s.view != prefs::View::Pill && w >= 300 && t >= 200 && !MonitorFromRect(&RECT { left: x, top: y, right: x + w, bottom: y + t }, MONITOR_DEFAULTTONULL).is_invalid() { let _ = SetWindowPos(h, None, x, y, w, t, SWP_NOZORDER | SWP_NOACTIVATE); }
            if s.max { let _ = ShowWindow(h, SW_MAXIMIZE); }
        }
    }
    any
}
/// Writes down which windows are open, for the next start.
fn remember(but: Option<HWND>) {
    if ENDING.get() { return; }
    let Some((true, stay)) = windows().first().and_then(|&h| with(h, |a| (resume().exists() || a.prefs.start == "all" && a.prefs.remember, a.prefs.stay))) else { return };
    let one = |h: HWND| -> Option<prefs::Shown> { unsafe {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(h, &mut p).ok()?;
        let r = p.rcNormalPosition;
        // Those numbers leave out a taskbar at the top or the left; the ones of a plain window are exact.
        let mut r2 = r;
        if !IsZoomed(h).as_bool() && !IsIconic(h).as_bool() { GetWindowRect(h, &mut r2).ok()?; }
        with(h, |a| prefs::Shown { at: a.full.unwrap_or([r2.left, r2.top, r2.right - r2.left, r2.bottom - r2.top]), view: a.view(), max: IsZoomed(h).as_bool(), path: a.place.word() })
    } };
    let open: Vec<HWND> = windows().into_iter().filter(|&h| seen(h) && !with(h, |a| a.dropped).unwrap_or(false)).collect();
    let mut v: Vec<prefs::Shown> = open.iter().filter(|&&h| Some(h) != but).filter_map(|&h| one(h)).collect();
    // When Tide ends with its last window, that window is what was open.
    if v.is_empty() && !stay { v = open.into_iter().filter_map(one).collect(); ENDING.set(true); }
    if let Some(&h) = windows().first() { with(h, |a| if a.prefs.shown != v { a.prefs.shown = v; a.prefs.save(); }); }
}
/// Listens for the key that was chosen, and for no other.
fn hotkey(host: HWND) {
    thread_local! { static NOW: RefCell<String> = const { RefCell::new(String::new()) }; }
    let Some(want) = windows().first().and_then(|&h| with(h, |a| a.prefs.hotkey.clone())) else { return };
    if NOW.with(|n| *n.borrow() == want) { return; }
    unsafe {
        let _ = UnregisterHotKey(Some(host), 1);
        let ok = match want.as_str() { "alt" => RegisterHotKey(Some(host), 1, MOD_ALT | MOD_NOREPEAT, VK_OEM_3.0 as u32), "ctrl" => RegisterHotKey(Some(host), 1, MOD_CONTROL | MOD_NOREPEAT, VK_OEM_3.0 as u32), "ctrlalt" => RegisterHotKey(Some(host), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_E.0 as u32), _ => Ok(()) };
        if ok.is_err() { if let Some(&h) = windows().last() { with(h, |a| a.say("Another program uses that key already")); } }
    }
    NOW.with(|n| *n.borrow_mut() = want);
}
/// A window that is not shown yet. Later ones share the graphics card and all that was read already.
fn create(p: [i32; 4]) -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let hwnd = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW, w!("TideFolder"), w!("Tide"), WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU, p[0], p[1], p[2], p[3], None, None, Some(inst.into()), None)?;
        let set = |a: DWMWINDOWATTRIBUTE, v: u32| { let _ = DwmSetWindowAttribute(hwnd, a, &v as *const _ as _, 4); };
        set(DWMWA_USE_HOSTBACKDROPBRUSH, 1);
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0 as u32);
        set(DWMWA_BORDER_COLOR, 0xFFFFFFFE);
        set(DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED.0 as u32);
        let scale = scale(hwnd);
        let h = hwnd.0 as isize;
        let wake = move || { let _ = PostMessageW(Some(HWND(h as _)), WAKE, WPARAM(0), LPARAM(0)); };
        let made = (|| -> Result<App> {
            let (line, rx) = WORK.with(|w| w.borrow().as_ref().map(|w| w.desk(h, wake))).ok_or_else(Error::empty)?;
            let like = windows().into_iter().rev().find_map(|o| with(o, |a| a.g.as_ref().and_then(|g| g.sibling(scale).ok())).flatten().map(|g| (o, g)));
            let attach = |mut g: Gfx| -> Result<Gfx> { g.attach(hwnd, p[2] as u32, p[3] as u32)?; Ok(g) };
            // A card that was lost since then can't take another window, so that one starts from nothing.
            match like.and_then(|(o, g)| Some((o, attach(g).ok()?))) {
                Some((o, g)) => { let mut g = Some(g); let mut l = Some((line, rx)); with(o, |a| { let (line, rx) = l.take().unwrap(); a.another(h, g.take().unwrap(), line, rx) }).ok_or_else(Error::empty) }
                None => { let mut prefs = prefs::Prefs::load(); if prefs.fresh { prefs.pins = pinned(); prefs.pins.retain(|p| !prefs.colls.iter().any(|c| c.from.iter().any(|s| colls::same(&s.path, p)))); prefs.save(); } let new = std::mem::take(&mut prefs.fresh);
                    let mut a = App::new(h, attach(Gfx::new(scale)?)?, line, rx, prefs);
                    if new { NEW.set(true); }
                    a.sync();
                    Ok(a) }
            }
        })();
        let mut a = match made { Ok(a) => a, Err(e) => { let _ = DestroyWindow(hwnd); return Err(e) } };
        a.open = Spring::at(0.0);
        APPS.with(|v| v.borrow_mut().insert(0, (h, std::rc::Rc::new(RefCell::new(a)))));
        let target: IDropTarget = Drop { hwnd, inner: RefCell::new(None), right: Default::default(), joins: Default::default() }.into();
        let _ = RegisterDragDrop(hwnd, &target);
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        Ok(hwnd)
    }
}
/// The one kept ready out of sight.
fn spare() -> Option<HWND> { windows().into_iter().find(|&h| unsafe { !IsWindowVisible(h).as_bool() } && with(h, |a| !a.dropped && !a.held && !a.work.working(a.hwnd)).unwrap_or(false)) }
/// Opens a window: the spare one if there is one, else a new one, beside the one it was asked from.
fn fresh(from: Option<HWND>, set: impl FnOnce(&mut App)) -> Option<HWND> {
    unsafe {
        let first = !windows().into_iter().any(|h| seen(h) && !with(h, |a| a.dropped).unwrap_or(false));
        let p = spot(from);
        let hwnd = spare().or_else(|| create(p).ok())?;
        with(hwnd, |a| { a.open = Spring::at(0.0); a.leaving = false; a.renew(first); a.full = None; set(a); if NEW.take() { a.tour(); } })?;
        // A window that was put away while it filled the screen still does.
        if IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() { frame(hwnd); let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); let _ = ShowWindow(hwnd, SW_HIDE); }
        let _ = SetWindowPos(hwnd, None, p[0], p[1], p[2], p[3], SWP_NOZORDER | SWP_NOACTIVATE);
        show(hwnd);
        Some(hwnd)
    }
}
/// Where the next window goes: the usual place if that is free, else next to the others, else a step down and right.
fn spot(from: Option<HWND>) -> [i32; 4] {
    unsafe {
        let place = |h: HWND| {
            if let Some(p) = with(h, |a| a.full).flatten() { return Some(p); }
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let mut r = RECT::default();
            if IsZoomed(h).as_bool() || IsIconic(h).as_bool() { GetWindowPlacement(h, &mut p).ok()?; r = p.rcNormalPosition; } else { GetWindowRect(h, &mut r).ok()?; }
            Some([r.left, r.top, r.right - r.left, r.bottom - r.top])
        };
        let others: Vec<HWND> = windows().into_iter().filter(|&h| seen(h) && !IsIconic(h).as_bool() && !with(h, |a| a.dropped).unwrap_or(false)).collect();
        let last = from.filter(|h| others.contains(h)).or_else(|| others.last().copied());
        // Before the first window there is nobody to ask but the file.
        let usual = windows().first().and_then(|&h| with(h, |a| a.prefs.window)).unwrap_or_else(|| prefs::Prefs::load().window);
        // A place on a screen that is no longer there would open out of sight.
        let usual = usual.filter(|p| p[2] >= 300 && p[3] >= 200 && !MonitorFromRect(&RECT { left: p[0], top: p[1], right: p[0] + p[2], bottom: p[1] + p[3] }, MONITOR_DEFAULTTONULL).is_invalid());
        let base = match (from.is_some(), usual) { (false, Some(p)) => p, _ => match last.and_then(place).or(usual) { Some(p) => p, None => {
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let m = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let _ = GetMonitorInfoW(m, &mut mi);
            let mut d = 96;
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut d, &mut 0);
            let (sw, sh) = (mi.rcWork.right - mi.rcWork.left, mi.rcWork.bottom - mi.rcWork.top);
            let (w, h) = ((1680 * d as i32 / 96).min(sw * 9 / 10), (980 * d as i32 / 96).min(sh * 9 / 10));
            [mi.rcWork.left + (sw - w) / 2, mi.rcWork.top + (sh - h) / 2, w, h]
        } } };
        let taken: Vec<[i32; 4]> = others.iter().filter_map(|&h| if IsZoomed(h).as_bool() { let mut r = RECT::default(); GetWindowRect(h, &mut r).ok()?; Some([r.left, r.top, r.right - r.left, r.bottom - r.top]) } else { place(h) }).collect();
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromRect(&RECT { left: base[0], top: base[1], right: base[0] + base[2], bottom: base[1] + base[3] }, MONITOR_DEFAULTTONEAREST), &mut mi);
        beside(base, &taken, [mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom])
    }
}
/// `base` if it is free, else a free place of the same size on the same line, else a little off the others.
fn beside(base: [i32; 4], taken: &[[i32; 4]], work: [i32; 4]) -> [i32; 4] {
    let [x, y, w, h] = base;
    let free = |x: i32| !taken.iter().any(|t| x < t[0] + t[2] - 8 && x + w > t[0] + 8 && y < t[1] + t[3] - 8 && y + h > t[1] + 8);
    if free(x) { return base; }
    let mut at: Vec<i32> = taken.iter().flat_map(|t| [t[0] + t[2], t[0] - w]).filter(|&x| x >= work[0] - 8 && x + w <= work[2] + 8 && free(x)).collect();
    // The nearest one, and to the right rather than to the left.
    at.sort_by_key(|&a| ((a - x).abs(), a < x));
    if let Some(&x) = at.first() { return [x, y, w, h]; }
    for n in 1..24 {
        let (nx, ny) = (x + n * 44, y + n * 44);
        if nx + w > work[2] || ny + h > work[3] { break; }
        if !taken.iter().any(|t| (t[0] - nx).abs() < 24 && (t[1] - ny).abs() < 24) { return [nx, ny, w, h]; }
    }
    [work[0] + 44 * (taken.len() as i32 % 6), work[1] + 44 * (taken.len() as i32 % 6), w.min(work[2] - work[0] - 264), h.min(work[3] - work[1] - 264).max(380)]
}
/// A folder from another program, a second start, or Win+E. What is open already comes forward; the rest gets a window.
fn come(t: &str) -> bool {
    use work::Place;
    // Somebody still wants it, so it doesn't stop after its last copy.
    if ENDING.replace(false) { unsafe { let _ = KillTimer(Some(host()), 3); } }
    let home = t.is_empty() || t == "--home";
    let want = PathBuf::from(t.strip_prefix("select:").unwrap_or(t));
    let dir = if t.starts_with("select:") { want.parent().map(|p| p.to_path_buf()).unwrap_or(want) } else { want };
    let low = |p: &std::path::Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    let there = windows().into_iter().rev().find(|&h| seen(h) && with(h, |a| a.hits.is_none() && match &a.place { Place::Home => home, Place::Dir(d) => !home && low(d) == low(&dir), _ => false }).unwrap_or(false));
    if let Some(h) = there { if t.starts_with("select:") { with(h, |a| a.told(t)); } show(h); return true; }
    fresh(None, |a| if !home { a.expect(t) }).is_some()
}
/// Takes a window away for good.
fn gone(h: HWND) {
    let a = APPS.with(|v| { let mut v = v.borrow_mut(); v.iter().position(|x| x.0 == h.0 as isize).map(|i| v.remove(i)) });
    unsafe { let _ = RevokeDragDrop(h); }
    if let Ok(mut b) = BARS.lock() { b.retain(|x| *x != h.0 as isize); }
    if a.as_ref().is_some_and(|a| a.1.try_borrow().is_ok_and(|a| a.listens)) { reader::over(h); TOLD.with(|t| t.borrow_mut().remove(&(h.0 as isize))); }
    drop(a);
    unsafe { let _ = DestroyWindow(h); }
}
/// One window out of sight is enough. While Windows still works for one of them, all stay.
fn thin() {
    if busy_now() { return; }
    let mut had = false;
    for h in windows().into_iter().rev() { if unsafe { !IsWindowVisible(h).as_bool() } && with(h, |a| !a.dropped && !a.held && !a.work.working(a.hwnd)).unwrap_or(false) { if had { gone(h) } had = true; } }
}
fn busy_now() -> bool {
    use std::sync::atomic::Ordering::*;
    HOLDS.load(SeqCst) > 1 || WORK.with(|w| w.borrow().as_ref().is_some_and(|w| w.busy.load(SeqCst) > 0))
}
/// Shrinks the window to the bar and what was found, and gives it its old place back afterwards.
fn shape(hwnd: HWND) {
    unsafe {
        let s = scale(hwnd);
        let Some((bar, full)) = with(hwnd, |a| { a.news(); ((a.shape == prefs::View::Pill).then(|| view::bar_height(a)), a.full) }) else { return };
        { let mut b = BARS.lock().unwrap(); b.retain(|x| *x != hwnd.0 as isize); if bar.is_some() { b.push(hwnd.0 as isize) } }
        if bar.is_none() && full.is_none() { return; }
        let mut r = RECT::default();
        // Leaving the full screen draws the window at once, which comes through here and settles it.
        if IsZoomed(hwnd).as_bool() { let _ = ShowWindow(hwnd, SW_RESTORE); if bar.is_some() { return; } }
        let _ = GetWindowRect(hwnd, &mut r);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
        let (x, y, w, h) = match (bar, full) {
            (Some(b), had) => {
                let (w, x) = if had.is_some() { (r.right - r.left, r.left) } else { let w = (900.0 * s) as i32; (w, r.left + (r.right - r.left - w) / 2) };
                if had.is_none() { with(hwnd, |a| a.full = Some([r.left, r.top, r.right - r.left, r.bottom - r.top])); }
                let h = ((b * s) as i32).min(mi.rcWork.bottom - mi.rcWork.top).max((62.0 * s) as i32);
                // Low on the screen it moves up, so that what was found has room.
                (x, r.top.min(mi.rcWork.bottom - h), w, h)
            }
            (None, Some(f)) => { with(hwnd, |a| a.full = None); (f[0], f[1], f[2], f[3]) }
            _ => return,
        };
        if (x, y, w, h) != (r.left, r.top, r.right - r.left, r.bottom - r.top) { let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE); }
    }
}
/// Draws when something changed. Returns true while anything is still moving.
fn frame(hwnd: HWND) -> bool {
    shape(hwnd);
    let (mut put_away, mut name, mut wait) = (false, None, None);
    let moving = with(hwnd, |a| {
        a.news();
        if a.titled.as_ref() != Some(&a.place) { a.titled = Some(a.place.clone()); name = Some(a.called()); }
        let moving = a.tick();
        let mut r = RECT::default();
        unsafe { let _ = GetClientRect(hwnd, &mut r); if IsIconic(hwnd).as_bool() || !(IsWindowVisible(hwnd).as_bool() || a.open.to > 0.0) { return false; } }
        let (w, h) = (r.right as u32, r.bottom as u32);
        // Drawing takes the graphics out of the state, so lend it a second handle to the frame.
        let mut g = a.g.take().expect("graphics");
        let s = scale(hwnd);
        if (g.scale - s).abs() > 0.001 { g.set_scale(s); }
        let (fade, shift) = if a.dropped { (1.0, -(1.0 - a.open.x) * h as f32) } else { (a.open.x, (1.0 - a.open.x) * 26.0 * g.scale) };
        if a.leaving && !moving { a.leaving = false; a.big = false; unsafe { let _ = ShowWindow(hwnd, SW_HIDE); } put_away = true; g.trim(); a.g = Some(g); return false; }
        let ok = g.frame(w, h, fade, shift, |g| view_in(a, g, w, h));
        a.g = Some(g);
        if let Err(e) = ok {
            // The driver restarted or the PC slept: make everything on the card anew.
            if matches!(e.code().0 as u32, 0x887A0005 | 0x887A0007 | 0x8899000C) {
                if let Ok(mut n) = Gfx::new(a.g.as_ref().unwrap().scale) { if n.attach(hwnd, w, h).is_ok() { a.g = Some(n); a.no_icons(); a.read.anew(); a.look = None; a.paint(false); a.see(); } }
                // Not ready yet: once more in a moment.
                a.again = Some(250);
            }
        }
        // A film, a message or a hint wants to be drawn again a little later although nothing moves.
        wait = [a.again.take(), a.toast.is_some().then_some(500)].into_iter().flatten().min();
        moving
    }).unwrap_or(false);
    if let (Some(ms), false) = (wait, moving) { unsafe { SetTimer(Some(hwnd), 2, ms.max(8), None); } }
    if unsafe { IsWindowVisible(hwnd).as_bool() } { shell::taskbar(hwnd, &shell::flows()); }
    // The name tells the windows apart in the taskbar and under Alt+Tab.
    if let Some(n) = name { unsafe { let _ = SetWindowTextW(hwnd, &HSTRING::from(if n == lang::tr("Home") { "Tide".into() } else { n })); } }
    // Nothing of the window is lent out by now: whoever hears of a change asks back at once.
    if let (Some(place), true) = (with(hwnd, |a| a.listens.then(|| a.called())).flatten(), reader::heard()) {
        let was = TOLD.with(|t| t.borrow_mut().remove(&(hwnd.0 as isize))).unwrap_or_default();
        let now = reader::tell(hwnd, &was, place);
        TOLD.with(|t| t.borrow_mut().insert(hwnd.0 as isize, now));
    }
    if put_away { thin(); }
    moving
}
fn view_in(a: &mut App, g: &Gfx, w: u32, h: u32) -> Vec<(Rect, f32)> { view::draw(a, g, w as f32 / g.scale, h as f32 / g.scale) }

fn after(hwnd: HWND, x: After) {
    unsafe {
        let modal = |f: &mut dyn FnMut()| { with(hwnd, |a| a.held = true); SetTimer(Some(hwnd), 1, 10, None); f(); let _ = KillTimer(Some(hwnd), 1); with(hwnd, |a| a.held = false); };
        match x {
            After::None => {}
            After::Close => { let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)); }
            After::Min => { let _ = ShowWindow(hwnd, SW_MINIMIZE); }
            After::Max => { let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
            After::New(p, at) => { fresh(Some(hwnd), |a| { if p != a.place || at.is_some() { a.go(p, at); } a.back.clear(); }); }
            After::Again => match CLOSED.with(|c| c.borrow_mut().pop()) { Some(p) => { fresh(Some(hwnd), |a| { a.go(p, None); a.back.clear(); }); } None => { with(hwnd, |a| a.say("No closed window to bring back")); } },
            After::Folders(id, new) => { frame(hwnd); let mut v = vec![]; modal(&mut || v = shell::choose(hwnd)); with(hwnd, |a| a.add_folders(&id, std::mem::take(&mut v), new)); }
            After::Clip(v, cut) => match shell::copy(&v, cut, hwnd) { Ok(()) => if cut { shell::cut_these(v) }, Err(e) => { with(hwnd, |a| a.say(&e.message())); } },
            After::SaveSettings | After::SaveLook => {
                let set = x == After::SaveSettings;
                let Some((name, text)) = with(hwnd, |a| if set { ("Tide settings".to_string(), keep::backup(&a.prefs)) } else { let n = a.look_name().unwrap_or("My look".into()); let t = keep::look_file(&n, &a.prefs.own); (n.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect(), t) }) else { return };
                let mut to = None;
                modal(&mut || to = shell::choose_file(hwnd, true, &name, &lang::tr(if set { "Settings of Tide" } else { "A look for Tide" }), if set { "tidesettings" } else { "tidelook" }));
                if let Some(p) = to { let r = tide_core::store::save(&p, text.as_bytes()); with(hwnd, |a| match r { Ok(()) => a.say("Saved"), Err(e) => a.say(&shell::words(&e)) }); }
            }
            After::LoadSettings | After::LoadLook => {
                let set = x == After::LoadSettings;
                let mut from = None;
                modal(&mut || from = shell::choose_file(hwnd, false, "", &lang::tr(if set { "Settings of Tide" } else { "A look for Tide" }), if set { "tidesettings" } else { "tidelook" }));
                if let Some(p) = from { let t = keep::text(&p); with(hwnd, |a| match t { Ok(t) if set => a.take_settings(&t), Ok(t) => a.take_look(&t), Err(e) => a.say(&e) }); }
            }
            After::Paste(d) => { let (v, cut) = shell::clip_files(); if !v.is_empty() { if cut { shell::clip_clear(); } with(hwnd, |a| a.work.push(work::Job::Op(shell::Op::Put(v, d, cut)))); } }
            After::Drag(v) => { modal(&mut || { let _ = ReleaseCapture(); let _ = shell::drag(&v, hwnd); }); with(hwnd, |a| { a.press = None; a.band = None; a.drop = None; a.stash.borrow_mut().retain(|p| tide_core::dir::here(p)); a.reload_all() }); }
            After::Windows(s) => { takeover::leave_be(); takeover::explorer(Some(std::path::Path::new(&s))) }
            After::With(p) => modal(&mut || shell::open_with(&p, hwnd)),
            After::Props(v) => modal(&mut || if shell::properties(&v).is_err() { with(hwnd, |a| a.say("Windows can't show the properties of this")); }),
            After::Menu(v, bg) => {
                // Where our own menu was, or at the pointer.
                let s = scale(hwnd);
                let mut p = with(hwnd, |a| a.mouse).map_or(POINT::default(), |m| POINT { x: (m.0 * s) as i32, y: (m.1 * s) as i32 });
                let _ = ClientToScreen(hwnd, &mut p);
                let mut got = Ok(shell::Chosen::Nothing);
                modal(&mut || got = shell::menu(&v, bg.as_deref(), hwnd, p));
                use shell::Chosen;
                // Everything here is about what was clicked, which need not be what is selected. What Tide can do itself it does, so that it can be undone.
                match got.unwrap_or(Chosen::Nothing) {
                    Chosen::Nothing => {}
                    Chosen::Copy => return after(hwnd, After::Clip(v, false)),
                    Chosen::Cut => return after(hwnd, After::Clip(v, true)),
                    Chosen::Paste => if let Some(d) = v.first().cloned().or(bg) { return after(hwnd, After::Paste(d)) },
                    Chosen::Delete => { with(hwnd, |a| a.work.push(work::Job::Op(shell::Op::Bin(v)))); }
                    Chosen::Rename => { with(hwnd, |a| a.rename_these(&v)); }
                    Chosen::Theirs => { with(hwnd, |a| a.outside()); }
                }
                with(hwnd, |a| a.reload_all());
            }
        }
    }
}
extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if let Some(r) = shell::menu_message(msg, w, l) { return r; }
        let pt = || (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
        let dip = |(x, y): (i32, i32)| { let s = scale(hwnd); (x as f32 / s, y as f32 / s) };
        dirty(hwnd);
        match msg {
            // Another picture on the desktop, light or dark, or a contrast theme.
            // A drive came or went.
            WM_DEVICECHANGE if matches!(w.0, 0x8000 | 0x8004) => { with(hwnd, |a| a.look_drives()); return LRESULT(1); }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => { let wall = msg == WM_SETTINGCHANGE && w.0 == 0x14; with(hwnd, |a| a.paint(wall)); return LRESULT(0); }
            WM_NCCALCSIZE if w.0 != 0 => return LRESULT(0),
            WM_NCACTIVATE => return LRESULT(1),
            WM_NCPAINT | WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => { let _ = ValidateRect(Some(hwnd), None); return LRESULT(0); }
            WAKE => return LRESULT(0),
            WM_GETOBJECT => if let Some(r) = reader::answer(hwnd, w, l) { with(hwnd, |a| a.listens = true); return r },
            reader::DO => { for x in reader::wishes(hwnd.0 as isize) { let r = with(hwnd, |a| a.wish(x)).unwrap_or(After::None); after(hwnd, r); } return LRESULT(0); }
            WM_TIMER => { if w.0 == 1 { for h in windows() { if h == hwnd || IsWindowVisible(h).as_bool() { frame(h); } } } else { let _ = KillTimer(Some(hwnd), 2); } return LRESULT(0); }
            WM_SIZE => { frame(hwnd); return LRESULT(0); }
            WM_ACTIVATE => { let on = w.0 & 0xffff != 0; with(hwnd, |a| { a.active = on; a.woke = std::time::Instant::now(); a.slow = None }); if on { used(hwnd); } return LRESULT(0); }
            WM_GETMINMAXINFO if l.0 != 0 => {
                let m = &mut *(l.0 as *mut MINMAXINFO);
                let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
                m.ptMaxPosition = POINT { x: mi.rcWork.left - mi.rcMonitor.left, y: mi.rcWork.top - mi.rcMonitor.top };
                m.ptMaxSize = POINT { x: mi.rcWork.right - mi.rcWork.left, y: mi.rcWork.bottom - mi.rcWork.top };
                // A taskbar that hides itself comes up when the pointer touches its edge, so one line of dots is left to it.
                for (edge, dx, dy, side) in [(0, 1, 0, true), (1, 0, 1, true), (2, 1, 0, false), (3, 0, 1, false)] {
                    let mut b = windows::Win32::UI::Shell::APPBARDATA { cbSize: size_of::<windows::Win32::UI::Shell::APPBARDATA>() as u32, uEdge: edge, rc: mi.rcMonitor, ..Default::default() };
                    if windows::Win32::UI::Shell::SHAppBarMessage(windows::Win32::UI::Shell::ABM_GETAUTOHIDEBAREX, &mut b) != 0 { m.ptMaxSize.x -= dx; m.ptMaxSize.y -= dy; if side { m.ptMaxPosition.x += dx; m.ptMaxPosition.y += dy; } }
                }
                // Small, but never so small that the buttons lie on each other, and never larger than the screen.
                let s = dpi(hwnd) * prefs::zoom().min(1.0);
                let (w, h) = if with(hwnd, |a| a.shape == prefs::View::Pill).unwrap_or(true) { (520.0, 40.0) } else { (520.0, 340.0) };
                m.ptMinTrackSize = POINT { x: ((w * s) as i32).min(m.ptMaxSize.x), y: ((h * s) as i32).min(m.ptMaxSize.y) };
                return LRESULT(0);
            }
            WM_DPICHANGED if l.0 != 0 => {
                let r = &*(l.0 as *const RECT);
                with(hwnd, |a| if let Some(g) = &mut a.g { g.set_scale(scale(hwnd)) });
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                return LRESULT(0);
            }
            WM_NCHITTEST => {
                let mut p = POINT { x: pt().0, y: pt().1 };
                let mut r = RECT::default();
                let _ = ScreenToClient(hwnd, &mut p);
                let _ = GetClientRect(hwnd, &mut r);
                let (x, y) = dip((p.x, p.y));
                let (cw, ch) = dip((r.right, r.bottom));
                let e = 8.0;
                if !IsZoomed(hwnd).as_bool() {
                    let (lf, rt, tp, bt) = (x < e, x > cw - e, y < e, y > ch - e);
                    let h = match (lf, rt, tp, bt) { (true, _, true, _) => HTTOPLEFT, (_, true, true, _) => HTTOPRIGHT, (true, _, _, true) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT, (true, ..) => HTLEFT, (_, true, ..) => HTRIGHT, (_, _, true, _) => HTTOP, (_, _, _, true) => HTBOTTOM, _ => 0 };
                    if h != 0 { return LRESULT(h as isize); }
                }
                // Windows shows its ways to lay out windows over a button it knows to be this one.
                if with(hwnd, |a| a.hit(x, y) == Some(Act::Max)).unwrap_or(false) { return LRESULT(HTMAXBUTTON as isize); }
                // The top strip and the edges of the bar move the window; so does any gap between the pieces.
                let grab = with(hwnd, |a| match a.hit(x, y) { Some(Act::Drag) => y < a.widths.bar, Some(_) => false, None => y < a.widths.bar || !a.glass.iter().any(|g| g.has(x, y)) }).unwrap_or(false);
                return LRESULT(if grab { HTCAPTION } else { HTCLIENT } as isize);
            }
            // For Windows that button is part of the frame, so the mouse on it is told in another way.
            WM_NCMOUSEMOVE if w.0 as u32 == HTMAXBUTTON => {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                let mut p = POINT { x: pt().0, y: pt().1 };
                let _ = ScreenToClient(hwnd, &mut p);
                let (x, y) = dip((p.x, p.y));
                with(hwnd, |a| a.moved(x, y));
                return LRESULT(0);
            }
            WM_NCMOUSELEAVE => { ON_MAX.set(false); with(hwnd, |a| a.mouse = (-1.0, -1.0)); }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if w.0 as u32 == HTMAXBUTTON => { ON_MAX.set(true); return LRESULT(0); }
            WM_NCLBUTTONUP if w.0 as u32 == HTMAXBUTTON => { if ON_MAX.take() { after(hwnd, After::Max); } return LRESULT(0); }
            WM_SETCURSOR if l.0 as u32 & 0xffff == HTCLIENT => {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let _ = ScreenToClient(hwnd, &mut p);
                let (x, y) = dip((p.x, p.y));
                let c = with(hwnd, |a| match (&a.press, a.hit(x, y)) { (Some((_, _, Act::Grip(_), _)), _) | (None, Some(Act::Grip(_))) => IDC_SIZEWE, (_, Some(Act::Pan)) => IDC_SIZEALL, (_, Some(Act::Peek(look::Peek::Text))) if !a.hand => IDC_IBEAM, _ if a.hand => IDC_HAND, (_, Some(Act::Coll(_) | Act::Set(..) | Act::Do(_) | Act::Slide(..) | Act::Only(_))) => IDC_HAND, _ => IDC_ARROW }).unwrap_or(IDC_ARROW);
                if let Ok(c) = LoadCursorW(None, c) { SetCursor(Some(c)); }
                return LRESULT(1);
            }
            WM_ENTERSIZEMOVE => { SetTimer(Some(hwnd), 1, 10, None); return LRESULT(0); }
            WM_EXITSIZEMOVE => { let _ = KillTimer(Some(hwnd), 1);
                // One that slid down and was then put somewhere by hand is a window like any other.
                with(hwnd, |a| a.dropped = false); keep(hwnd); remember(None); return LRESULT(0); }
            WM_MOUSEMOVE => {
                let (x, y) = dip(pt());
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                let x = with(hwnd, |a| if w.0 & 2 != 0 && a.right.is_some() { a.moved_right(x, y) } else { a.right = None; a.moved(x, y) }).unwrap_or(After::None);
                after(hwnd, x);
                return LRESULT(0);
            }
            WM_MOUSELEAVE => { with(hwnd, |a| a.mouse = (-1.0, -1.0)); return LRESULT(0); }
            WM_LBUTTONDOWN => { SetCapture(hwnd); let (x, y) = dip(pt()); with(hwnd, |a| a.pressed(x, y, down(VK_CONTROL), down(VK_SHIFT))); return LRESULT(0); }
            // Letting go of the mouse counts as an interrupted press, so the press is dealt with first.
            WM_LBUTTONUP => { let (x, y) = dip(pt()); let r = with(hwnd, |a| a.released(x, y, down(VK_CONTROL), down(VK_SHIFT))).unwrap_or(After::None); let _ = ReleaseCapture(); after(hwnd, r); return LRESULT(0); }
            WM_LBUTTONDBLCLK => { let (x, y) = dip(pt()); let hit = with(hwnd, |a| a.hit(x, y)).flatten(); if let Some(Act::Grip(g)) = hit { with(hwnd, |a| a.loose(g)); } else if hit == Some(Act::Pan) { with(hwnd, |a| a.near = (1.0, 0.5, 0.5)); } else if with(hwnd, |a| a.caret(x, y, true)).unwrap_or(false) {} else if matches!(hit, Some(Act::Item(_) | Act::Peek(look::Peek::Text | look::Peek::Row(_)))) { let r = with(hwnd, |a| if down(VK_MENU) { a.run("props") } else { a.double(x, y) }).unwrap_or(After::None); after(hwnd, r); } else { return wndproc(hwnd, WM_LBUTTONDOWN, w, l); } return LRESULT(0); }
            WM_RBUTTONDOWN => { let p = dip(pt()); with(hwnd, |a| a.right = Some(p)); return LRESULT(0); }
            WM_RBUTTONUP => { let (x, y) = dip(pt()); with(hwnd, |a| a.right = None); let more = GetKeyState(0x10) < 0; let r = with(hwnd, |a| { let r = a.context(x, y); if more { a.natively().unwrap_or(r) } else { r } }).unwrap_or(After::None); frame(hwnd); after(hwnd, r); return LRESULT(0); }
            WM_XBUTTONUP => { let b = (w.0 >> 16) & 3; let r = with(hwnd, |a| a.act(if b == 1 { Act::Back } else { Act::Forward }, false, false)).unwrap_or(After::None); after(hwnd, r); return LRESULT(1); }
            WM_MOUSEWHEEL => { with(hwnd, |a| a.wheel((w.0 >> 16) as i16 as f32 / 120.0, w.0 & 8 != 0, w.0 & 4 != 0)); return LRESULT(0); }
            WM_MOUSEHWHEEL => { with(hwnd, |a| a.wheel(-((w.0 >> 16) as i16 as f32 / 120.0), false, true)); return LRESULT(0); }
            WM_MBUTTONUP => { let (x, y) = dip(pt()); let r = with(hwnd, |a| a.middle(x, y)).unwrap_or(After::None); after(hwnd, r); return LRESULT(0); }
            WM_CAPTURECHANGED => { with(hwnd, |a| { if matches!(a.press, Some((_, _, Act::Grip(_) | Act::Slide(..), _))) { a.prefs.save(); } a.press = None; a.band = None }); return LRESULT(0); }
            // Enter held down is one Enter: the second one, which starts a program, has to be meant.
            WM_KEYDOWN if w.0 == 0x0D && l.0 >> 30 & 1 == 1 => return LRESULT(0),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                // The right Alt key of many keyboards writes signs such as @, and Windows says so by pressing Ctrl along with it.
                let signs = down(VK_RMENU) && down(VK_LCONTROL);
                let (ctrl, shift, alt) = (down(VK_CONTROL) && !signs, down(VK_SHIFT), down(VK_MENU) && !signs);
                // With Alt alone only keys that mean something here; the rest is for Windows.
                let mine = msg == WM_KEYDOWN || with(hwnd, |a| w.0 == 0x79 && shift || a.binding.is_some() && w.0 != VK_F4.0 as usize || cmds::chord(w.0 as u16, ctrl, shift, alt).is_some_and(|c| cmds::by_key(&a.prefs, &c).is_some())).unwrap_or(false);
                if mine { let r = with(hwnd, |a| a.key(w.0 as u16, ctrl, shift, alt)).unwrap_or(After::None); after(hwnd, r); return LRESULT(0); }
            }
            // Windows would sound a warning for a letter with Alt that opens no menu.
            WM_SYSCHAR if w.0 != 0x20 => return LRESULT(0),
            WM_CHAR => { if !down(VK_CONTROL) || down(VK_MENU) { if let Some(c) = with(hwnd, |a| a.surrogate(w.0 as u16)).flatten() { with(hwnd, |a| a.char(c)); } } return LRESULT(0); }
            WM_CLOSE => {
                keep(hwnd);
                remember(Some(hwnd));
                // Nobody could see that it still waits.
                for f in shell::flows() { if f.owner == hwnd.0 as isize && f.paused { shell::hold(f.id, false) } }
                if let Some(p) = with(hwnd, |a| a.place.clone()) { if seen(hwnd) { CLOSED.with(|c| { let mut c = c.borrow_mut(); c.push(p); if c.len() > 20 { c.remove(0); } }) } }
                hide(hwnd);
                if !with(hwnd, |a| a.prefs.stay).unwrap_or(true) && !windows().into_iter().any(seen) { let _ = PostMessageW(Some(host()), WM_CLOSE, WPARAM(7), LPARAM(0)); }
                return LRESULT(0);
            }
            WM_QUERYENDSESSION => return LRESULT(may_end(hwnd) as isize),
            WM_ENDSESSION => { if w.0 != 0 { keep(hwnd); remember(None); ENDING.set(l.0 & 1 == 0); tide_core::store::rest(); } ending(hwnd, w.0 != 0); return LRESULT(0); }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}
/// Windows wants to stop. While files are being copied it shows why that should wait, and the person decides.
fn may_end(h: HWND) -> bool {
    let busy = busy_now();
    if busy { unsafe { let _ = windows::Win32::System::Shutdown::ShutdownBlockReasonCreate(h, &HSTRING::from(&*lang::tr("Tide is still copying files"))); } }
    !busy
}
/// The last things are written.
fn closing() { for h in windows() { with(h, |a| a.stash_rest()); } WORK.with(|w| if let Some(w) = &*w.borrow() { w.close() }); }
/// The person did not wait: whatever is on its way ends at the last whole file, and nothing half stays behind.
fn ending(h: HWND, yes: bool) {
    unsafe { let _ = windows::Win32::System::Shutdown::ShutdownBlockReasonDestroy(h); }
    if !yes { return; }
    for f in shell::flows() { shell::cancel(f.id); }
    for _ in 0..40 { if !WORK.with(|w| w.borrow().as_ref().is_some_and(|w| w.busy.load(std::sync::atomic::Ordering::SeqCst) > 0)) { break; } let mut m = MSG::default(); unsafe { let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); } std::thread::sleep(std::time::Duration::from_millis(100)); }
    closing();
}
fn host() -> HWND { HWND(HOST.get() as _) }
extern "system" fn hostproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg != 0 && msg == TASKBAR.get() { tray(hwnd, NIM_ADD); return LRESULT(0); }
        match msg {
            WM_HOTKEY => { toggle(); LRESULT(0) }
            WM_QUERYENDSESSION => LRESULT(may_end(hwnd) as isize),
            WM_ENDSESSION => { ending(hwnd, w.0 != 0); if w.0 != 0 && l.0 & 1 != 0 { let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(8), LPARAM(0)); } LRESULT(0) }
            // A drive is to be taken out, and something of ours still listens to it.
            WM_DEVICECHANGE if w.0 == 0x8001 && l.0 != 0 => { let d = &*(l.0 as *const DEV_BROADCAST_HANDLE); if d.dbch_devicetype == DBT_DEVTYP_HANDLE.0 { tide_core::walk::let_go(d.dbch_handle.0 as isize) } LRESULT(1) }
            TRAY => { match l.0 as u32 & 0xffff { WM_LBUTTONUP => all_forward(), WM_RBUTTONUP => tray_menu(hwnd), _ => {} } LRESULT(0) }
            WM_COPYDATA => {
                if l.0 == 0 { return LRESULT(0); }
                let c = &*(l.0 as *const COPYDATASTRUCT);
                if c.dwData == 1 && !c.lpData.is_null() && c.cbData > 1 && c.cbData < 65_536 { let t = String::from_utf16_lossy(std::slice::from_raw_parts(c.lpData as *const u16, c.cbData as usize / 2)); return LRESULT(come(&t) as isize); }
                LRESULT(1)
            }
            WM_TIMER if w.0 == 3 => { let _ = KillTimer(Some(hwnd), 3); let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(7), LPARAM(0)); LRESULT(0) }
            WM_CLOSE if w.0 == 8 => { let _ = tide_core::store::save(&resume(), b""); hostproc(hwnd, msg, WPARAM(7), l) }
            WM_CLOSE if w.0 != 7 => LRESULT(0),
            // Quitting in the middle of a copy would cut a file in half: go out of sight, finish, then stop.
            WM_CLOSE if busy() => { for f in shell::flows() { if f.paused { shell::hold(f.id, false) } } remember(None); ENDING.set(true); for h in windows() { if seen(h) { keep(h); hide(h); } } SetTimer(Some(hwnd), 3, 500, None); LRESULT(0) }
            WM_CLOSE => { remember(None); takeover::let_go(); tray(hwnd, NIM_DELETE); for h in windows() { if seen(h) { keep(h); } } closing(); shell::leave(0) }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}
/// A click on the icon by the clock: everything that is open, or the one that was open last.
fn all_forward() {
    let v: Vec<HWND> = windows().into_iter().filter(|&h| seen(h)).collect();
    match v.last() { Some(&last) => { for &h in &v { if h != last { unsafe { if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); } let _ = SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } } } show(last) } None => match spare() { Some(h) => show(h), None => { fresh(None, |_| {}); } } }
}
const TRAY: u32 = WM_APP + 2;
thread_local! { static TASKBAR: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
fn tray(hwnd: HWND, what: NOTIFY_ICON_MESSAGE) {
    unsafe {
        let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: TRAY, ..Default::default() };
        d.hIcon = GetModuleHandleW(None).ok().and_then(|m| LoadIconW(Some(m.into()), PCWSTR(1 as *const u16)).ok()).unwrap_or_default();
        for (a, b) in d.szTip.iter_mut().zip("Tide".encode_utf16()) { *a = b }
        let _ = Shell_NotifyIconW(what, &d);
    }
}
fn tray_menu(hwnd: HWND) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let on = takeover::on();
        for (i, t) in ["Open Tide", "New window", "Open Windows Explorer", if on { "Give folders back to Explorer" } else { "Open every folder in Tide" }, "Settings", "Quit Tide"].iter().enumerate() { let _ = AppendMenuW(m, MF_STRING, i + 1, &HSTRING::from(&*lang::tr(t))); }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Opened with the keyboard it belongs to the icon, wherever the pointer is.
        if let Ok(r) = Shell_NotifyIconGetRect(&NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }) { if !PtInRect(&r, p).as_bool() { p = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }; } }
        // Without this the menu stays open when clicking elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let n = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, p.x, p.y, hwnd, None).0;
        let _ = DestroyMenu(m);
        match n {
            1 => all_forward(),
            2 => { fresh(None, |_| {}); }
            3 => { takeover::leave_be(); takeover::explorer(None) }
            4 => { all_forward(); if let Some(&h) = windows().last() { with(h, |a| a.stand_in(!on)); dirty(h); } }
            5 => { all_forward(); if let Some(&h) = windows().last() { with(h, |a| { a.setting = None; a.setup(Some(set::Sec::Look)) }); dirty(h); } }
            6 => { let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(7), LPARAM(0)); }
            _ => {}
        }
    }
}
/// Windows only lets the program in front hand over the front. After a click or a key that is Tide; else its standing is borrowed for a moment.
fn front(hwnd: HWND) {
    unsafe {
        use windows::Win32::System::Threading::*;
        let f = GetForegroundWindow();
        if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd { let _ = SetFocus(Some(hwnd)); return; }
        let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(f, None));
        let join = other != 0 && other != me && !IsHungAppWindow(f).as_bool() && AttachThreadInput(me, other, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        if join { let _ = AttachThreadInput(me, other, false); }
    }
}
fn show(hwnd: HWND) {
    let was = unsafe { IsWindowVisible(hwnd).as_bool() };
    with(hwnd, |a| { a.leaving = false; if !was { a.open = Spring::at(0.0); a.look_drives(); a.reload_all(); } a.open.to = 1.0; });
    used(hwnd);
    dirty(hwnd);
    unsafe {
        if IsIconic(hwnd).as_bool() { let _ = ShowWindow(hwnd, SW_RESTORE); }
        frame(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        front(hwnd);
    }
}
fn hide(hwnd: HWND) {
    dirty(hwnd);
    // Nothing is heard from a window that can't be seen.
    with(hwnd, |a| a.hush());
    // A window that lies in the taskbar has nothing to fade: it would wait there for ever.
    if unsafe { IsIconic(hwnd).as_bool() } { with(hwnd, |a| { a.leaving = false; a.big = false; a.open = Spring::at(0.0); }); unsafe { let _ = ShowWindow(hwnd, SW_HIDE); } return thin(); }
    with(hwnd, |a| { a.leaving = true; a.open.to = 0.0; });
    frame(hwnd);
}
/// Alt and the key under Esc: down from the top of the screen the pointer is on, and up again.
fn toggle() {
    unsafe {
        let down = windows().into_iter().find(|&h| with(h, |a| a.dropped).unwrap_or(false));
        if let Some(h) = down { if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && GetForegroundWindow() == h && with(h, |a| a.open.to > 0.0).unwrap_or(false) { return hide(h); } }
        // It keeps to itself: the folder it showed last is there again, whatever the other windows do.
        let Some(hwnd) = down.or_else(|| { let h = spare().or_else(|| create(spot(None)).ok())?; with(h, |a| { a.renew(false); a.full = None }); Some(h) }) else { return };
        let mut c = POINT::default();
        let _ = GetCursorPos(&mut c);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(c, MONITOR_DEFAULTTONEAREST), &mut mi);
        let r = mi.rcWork;
        let s = scale(hwnd);
        let w = ((1900.0 * s) as i32).min((r.right - r.left) * 92 / 100);
        let h = ((r.bottom - r.top) * 62 / 100).max(((620.0 * s) as i32).min(r.bottom - r.top));
        let _ = ShowWindow(hwnd, SW_HIDE);
        if IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() { let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); let _ = ShowWindow(hwnd, SW_HIDE); }
        with(hwnd, |a| { a.dropped = true; a.leaving = false; a.open = Spring::between(0.0, 1.0); a.reload_all(); });
        used(hwnd);
        dirty(hwnd);
        let _ = SetWindowPos(hwnd, None, r.left + (r.right - r.left - w) / 2, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        frame(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        front(hwnd);
    }
}
fn keep(hwnd: HWND) {
    unsafe {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let mut r = RECT::default();
        if with(hwnd, |a| !a.dropped && !a.leaving && a.full.is_none()).unwrap_or(false) && IsWindowVisible(hwnd).as_bool() && GetWindowPlacement(hwnd, &mut p).is_ok() && p.showCmd == SW_SHOWNORMAL.0 as u32 && GetWindowRect(hwnd, &mut r).is_ok() { with(hwnd, |a| a.prefs.window = Some([r.left, r.top, r.right - r.left, r.bottom - r.top])); }
        with(hwnd, |a| { if let Some(work::Place::Dir(d)) = a.other.as_ref().map(|o| o.place.clone()) { a.prefs.second = Some(d); } a.prefs.save() });
    }
}
/// The right-click menu follows the system's dark setting only when asked through this older door.
fn dark_menus() {
    unsafe {
        if let Ok(m) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
            if let Some(f) = GetProcAddress(m, PCSTR(135 as *const u8)) { let f: extern "system" fn(i32) -> i32 = std::mem::transmute(f); f(2); }
        }
    }
}
/// The folders pinned in Explorer, so nothing has to be set up twice.
fn pinned() -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::*;
    let key = PROPERTYKEY { fmtid: GUID::from_u128(0x30c8eef4_a832_41e2_ab32_e3c3ca28fd29), pid: 2 };
    let mut out = Vec::new();
    let _ = (|| -> Result<()> {
        unsafe {
            let q: IShellItem = SHCreateItemFromParsingName(w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}"), None)?;
            let e: IEnumShellItems = q.BindToHandler(None, &BHID_EnumItems)?;
            loop {
                let mut one = [None];
                if e.Next(&mut one, None).is_err() { break; }
                let Some(i) = one[0].take() else { break };
                let i: IShellItem2 = i.cast()?;
                if !i.GetBool(&key).map(|b| b.as_bool()).unwrap_or(false) { continue; }
                if let Ok(s) = i.GetDisplayName(SIGDN_FILESYSPATH) { let p = PathBuf::from(s.to_string().unwrap_or_default()); CoTaskMemFree(Some(s.0 as _)); if p.is_dir() && !out.contains(&p) { out.push(p) } }
            }
            Ok(())
        }
    })();
    out
}

/// Files dropped on the window go to the folder under the pointer, handled by that folder itself.
#[implement(IDropTarget)]
struct Drop { hwnd: HWND, inner: RefCell<Option<(PathBuf, IDropTarget, IDataObject)>>, right: std::cell::Cell<bool>, joins: RefCell<Option<String>> }
impl Drop {
    fn over(&self, data: Option<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, eff: *mut DROPEFFECT) -> Result<()> {
        let data = data.or_else(|| self.inner.borrow().as_ref().map(|i| i.2.clone()));
        let hwnd = self.hwnd;
        let spot = with(hwnd, |a| {
            let mut p = POINT { x: pt.x, y: pt.y };
            let h = HWND(a.hwnd as _);
            unsafe { let _ = ScreenToClient(h, &mut p); }
            let s = scale(h);
            a.mouse = (p.x as f32 / s, p.y as f32 / s);
            a.landing(a.mouse.0, a.mouse.1)
        }).flatten();
        dirty(hwnd);
        let mut cur = self.inner.borrow_mut();
        // Folders brought to a collection join it: nothing on the disk moves.
        let joins = spot.as_ref().and_then(|s| s.0.to_str()?.strip_prefix(app::JOIN).map(String::from)).filter(|_| data.as_ref().is_some_and(|d| { let v = shell::dropped(d); !v.is_empty() && v.len() < 60 && v.iter().all(|p| p.is_dir()) }));
        // Or into the Recycle Bin, as they go there with the Delete key.
        let bin = spot.as_ref().is_some_and(|s| s.0.as_os_str() == app::BIN);
        let joins = if bin { data.as_ref().map(shell::dropped).filter(|v| !v.is_empty() && v.iter().all(|p| tide_core::dir::here(p) && p.parent().is_some())).map(|_| app::BIN.to_string()) } else { joins };
        *self.joins.borrow_mut() = joins.clone();
        if bin {
            if let Some(c) = cur.take() { unsafe { let _ = c.1.DragLeave(); } }
            with(hwnd, |a| a.drop = spot.map(|s| s.1).filter(|_| joins.is_some()));
            unsafe { *eff = DROPEFFECT(if joins.is_some() { eff.read().0 & DROPEFFECT_MOVE.0 } else { 0 }); }
            return Ok(());
        }
        if joins.is_some() {
            if let Some(c) = cur.take() { unsafe { let _ = c.1.DragLeave(); } }
            with(hwnd, |a| a.drop = spot.map(|s| s.1));
            unsafe { *eff = if eff.read().0 & DROPEFFECT_LINK.0 != 0 { DROPEFFECT_LINK } else { DROPEFFECT(eff.read().0 & DROPEFFECT_COPY.0) }; }
            return Ok(());
        }
        // Files go into its folder, when there is only one it could be.
        let spot = spot.and_then(|(d, r)| match d.to_str().and_then(|t| t.strip_prefix(app::JOIN)) { Some(id) => with(hwnd, |a| a.prefs.coll(id).filter(|c| c.from.len() == 1).map(|c| c.from[0].path.clone())).flatten().map(|d| (d, r)), None => Some((d, r)) });
        match (spot, data) {
            (Some((dir, r)), Some(d)) => {
                with(hwnd, |a| a.drop = Some(r));
                if cur.as_ref().is_none_or(|c| c.0 != dir) {
                    if let Some(c) = cur.take() { unsafe { let _ = c.1.DragLeave(); } }
                    if let Ok(t) = shell::receiver(&dir) { unsafe { let _ = t.DragEnter(&d, keys, *pt, eff); } *cur = Some((dir, t, d)); return Ok(()); }
                } else if let Some(c) = cur.as_ref() { return unsafe { c.1.DragOver(keys, *pt, eff) }; }
            }
            _ => { if let Some(c) = cur.take() { unsafe { let _ = c.1.DragLeave(); } } with(hwnd, |a| a.drop = None); }
        }
        unsafe { *eff = DROPEFFECT_NONE }
        Ok(())
    }
}
impl IDropTarget_Impl for Drop_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> { self.right.set(k.0 & 2 != 0); HELD.with(|h| *h.borrow_mut() = d.cloned()); self.over(d.cloned(), k, pt, e) }
    fn DragOver(&self, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> { self.over(HELD.with(|h| h.borrow().clone()), k, pt, e) }
    fn DragLeave(&self) -> Result<()> { let hwnd = self.hwnd; if let Some(c) = self.inner.borrow_mut().take() { unsafe { let _ = c.1.DragLeave(); } } HELD.with(|h| *h.borrow_mut() = None); with(hwnd, |a| a.drop = None); Ok(()) }
    fn Drop(&self, d: Ref<IDataObject>, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        let hwnd = self.hwnd;
        HELD.with(|h| *h.borrow_mut() = None);
        self.over(d.cloned(), k, pt, e)?;
        let c = self.inner.borrow_mut().take();
        with(hwnd, |a| if let Some(r) = a.drop.take() { a.beat(fun::Beat::Landed(r)) });
        if let (Some(id), Some(d)) = (self.joins.borrow_mut().take(), d.as_ref()) {
            let v = shell::dropped(d);
            // Nothing is told of a move: the other side would remove the files itself.
            if id == app::BIN { unsafe { *e = DROPEFFECT_NONE; } with(hwnd, |a| a.work.push(work::Job::Op(shell::Op::Bin(v)))); } else { with(hwnd, |a| a.add_folders(&id, v, false)); }
            dirty(hwnd);
            return Ok(());
        }
        let r = if let (Some(c), Some(d)) = (c, d.as_ref()) {
            let v = shell::dropped(d);
            let what = unsafe { *e };
            // That folder takes none of it.
            if what == DROPEFFECT_NONE { unsafe { let _ = c.1.DragLeave(); } dirty(hwnd); return Ok(()); }
            // Plain files are moved and copied by us, so it can be undone. The rest (a picture out of
            // a browser, a mail attachment, a right-button drag) is left to the folder itself. So is what lies
            // in the temporary folder: an archive program removes it again as soon as the drop returns.
            if !v.is_empty() && v.iter().all(|p| tide_core::dir::here(p)) && !v.iter().any(|p| shell::passing(p)) && k.0 & 2 == 0 && !self.right.get() && matches!(what, DROPEFFECT_COPY | DROPEFFECT_MOVE) {
                unsafe { let _ = c.1.DragLeave(); *e = DROPEFFECT_NONE; }
                with(hwnd, |a| a.work.push(work::Job::Op(shell::Op::Put(v, c.0, what == DROPEFFECT_MOVE))));
                Ok(())
            } else { with(hwnd, |a| a.outside()); unsafe { c.1.Drop(d, k, *pt, e) } }
        } else { Ok(()) };
        with(hwnd, |a| a.reload_all());
        dirty(hwnd);
        r
    }
}
thread_local! { static HELD: RefCell<Option<IDataObject>> = const { RefCell::new(None) }; }
#[cfg(test)]
mod tests {
    use super::beside;
    #[test]
    fn a_new_window_finds_its_place() {
        let work = [0, 0, 7680, 2100];
        let a = [2790, 400, 2100, 1225];
        assert_eq!(beside(a, &[], work), a, "alone, it goes where the last one was");
        let b = beside(a, &[a], work);
        assert_eq!(b, [4890, 400, 2100, 1225], "the second goes to the right of the first");
        let c = beside(a, &[a, b], work);
        assert_eq!(c, [690, 400, 2100, 1225], "the third to the left");
        let d = beside(a, &[a, b, c], work);
        assert_eq!(d, [2834, 444, 2100, 1225], "with no room left, a step down and right");
        assert_ne!(beside(a, &[a, b, c, d], work), d);
        // A small screen that one window nearly fills.
        for n in 0..30 { let t: Vec<[i32; 4]> = (0..n).map(|_| [50, 30, 1800, 1000]).collect(); let p = beside([50, 30, 1800, 1000], &t, [0, 0, 1920, 1040]); assert!(p[0] >= 0 && p[1] >= 0 && p[0] + p[2] <= 1920 && p[1] + p[3] <= 1040, "{n}: {p:?}"); }
    }
}
