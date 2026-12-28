//! What Windows itself does for files: icons, thumbnails, the right-click menu, copying, the bin.
use crate::gfx::Pixels;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn wide(p: &Path) -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() }
/// Windows drops a dot or a space at the end of a name before it looks, and would then act on the neighbour
/// that is really called that.
pub fn slips(p: &Path) -> bool { p.components().any(|c| matches!(c, std::path::Component::Normal(n) if n.to_string_lossy().ends_with(['.', ' ']))) }
const SLIPS: &str = "A name that ends in a dot or a space can't be handled safely. Rename it first";
pub fn item(p: &Path) -> Result<IShellItem> {
    if slips(p) { return Err(E_INVALIDARG.into()); }
    // Windows itself accepts either slash, its shell only this one.
    let w = wide(Path::new(&p.to_string_lossy().replace('/', "\\")));
    unsafe { SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None) }
}
/// Files from any mix of folders, as one thing Windows can act on.
pub fn many(paths: &[PathBuf]) -> Result<IShellItemArray> {
    unsafe {
        let mut ids: Vec<*const ITEMIDLIST> = Vec::new();
        for p in paths { if let Ok(i) = item(p) { ids.push(SHGetIDListFromObject(&i)?); } }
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
    let read = || { use std::io::Read; let mut b = vec![]; std::fs::File::open(p).ok()?.take(1 << 20).read_to_end(&mut b).ok()?; (b.len() < 1 << 20).then_some(b) };
    match tide_core::kind::ext(&p.to_string_lossy()).to_lowercase().as_str() {
        "lnk" => read().is_none_or(|b| names_a_server(&b) || leads_on(&b)),
        "url" | "website" => read().is_none_or(|b| !plain_link(&b)),
        "library-ms" | "searchconnector-ms" | "search-ms" | "scf" | "appref-ms" | "theme" | "themepack" | "deskthemepack" => true,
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
        "iconfile" => { let v = v.trim().as_bytes(); v.is_empty() || v.len() > 3 && v[0].is_ascii_alphabetic() && v[1] == b':' && (v[2] == b'\\' || v[2] == b'/') && !v.contains(&b'%') && !names_a_server(v) && !leads_on(v) && [&b".ico"[..], b".exe", b".dll", b".icl"].iter().any(|e| v.to_ascii_lowercase().ends_with(e)) }
        "url" | "baseurl" | "workingdirectory" => { let v = v.trim().to_ascii_lowercase(); v.starts_with("http://") || v.starts_with("https://") || k.trim().eq_ignore_ascii_case("workingdirectory") && !names_a_server(v.as_bytes()) && !v.contains('%') }
        _ => true,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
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
    if !icon.is_empty() { return if held(&icon) { Drawn::Itself } else { plain() } }
    if held(&to) { return Drawn::Itself; }
    if to.is_empty() { return plain(); }
    let e = tide_core::kind::ext(&to).to_ascii_lowercase();
    if Path::new(&to).is_dir() { Drawn::Folder } else if e == "lnk" || e == "url" { plain() } else { Drawn::Kind(e) }
}
/// Whether something is there and no part of the way to it, drive included, leads to another computer.
fn on_this_pc(p: &Path) -> bool {
    let Some(root) = p.ancestors().last() else { return false };
    // 4 is a network drive that got a letter.
    if root.as_os_str().is_empty() || unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(&HSTRING::from(root.as_os_str())) } == 4 { return false; }
    p.strip_prefix(root).is_ok_and(|rest| tide_core::dir::within(root, rest).is_some())
}
/// What a shortcut points at and where its picture is, as written in it.
fn shortcut(p: &Path) -> Option<(String, String)> {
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
pub enum Done { Renamed(PathBuf, PathBuf), Made(PathBuf), /// Where each was, and what the bin calls it.
    Binned(Vec<(PathBuf, Option<PathBuf>)>), Put(Vec<(Option<PathBuf>, PathBuf)>),
    /// Something that happened but can't be taken back exactly. It stands in line so that undo never
    /// skips past it to an older action nobody is thinking of.
    Fixed(String),
    /// Many names at once.
    Renames(Vec<(PathBuf, PathBuf)>),
    /// A collection that was removed, and where it stood. Nothing on the disk has to do with it.
    Coll(usize, crate::colls::Coll) }
impl Done {
    /// Where everything went: from, and to, when it is still somewhere.
    pub fn went(&self) -> Vec<(PathBuf, Option<PathBuf>)> {
        match self {
            Done::Renamed(a, b) => vec![(a.clone(), Some(b.clone()))], Done::Renames(v) => v.iter().map(|(a, b)| (a.clone(), Some(b.clone()))).collect(),
            Done::Binned(v) => v.iter().map(|x| (x.0.clone(), None)).collect(), Done::Put(v) => v.iter().filter_map(|(a, b)| Some((a.clone()?, Some(b.clone())))).collect(), _ => vec![],
        }
    }
    /// The same for taking it back.
    pub fn back(&self) -> Vec<(PathBuf, Option<PathBuf>)> {
        match self {
            Done::Renamed(a, b) => vec![(b.clone(), Some(a.clone()))], Done::Renames(v) => v.iter().map(|(a, b)| (b.clone(), Some(a.clone()))).collect(),
            Done::Made(p) => vec![(p.clone(), None)], Done::Put(v) => v.iter().map(|(a, b)| (b.clone(), a.clone())).collect(), _ => vec![],
        }
    }
    /// Every path that is something else than before.
    pub fn paths(&self) -> Vec<PathBuf> {
        match self {
            Done::Renamed(a, b) => vec![a.clone(), b.clone()], Done::Made(p) => vec![p.clone()], Done::Binned(v) => v.iter().map(|x| x.0.clone()).collect(),
            Done::Put(v) => v.iter().flat_map(|(a, b)| a.iter().chain([b]).cloned()).collect(), Done::Renames(v) => v.iter().flat_map(|(a, b)| [a.clone(), b.clone()]).collect(), Done::Fixed(_) | Done::Coll(..) => vec![],
        }
    }
}
#[derive(Clone, Debug)]
pub enum Op { Bin(Vec<PathBuf>), Rename(PathBuf, String), Renames(Vec<(PathBuf, String)>), /// A picture from the clipboard, already a PNG.
    Picture(PathBuf, Vec<u8>), Folder(PathBuf), Put(Vec<PathBuf>, PathBuf, bool), Undo(Done) }

/// Runs on a worker with its own apartment. `Err` carries words for a person.
pub fn run_op(owner: isize, op: Op) -> std::result::Result<(Option<Done>, String), String> {
    let plain = |e: Error| { let m = e.message(); if m.is_empty() { "Windows would not do that".to_string() } else { m } };
    unsafe {
        match op {
            Op::Bin(mut paths) => {
                if paths.iter().any(|p| slips(p)) { return Err(SLIPS.into()); }
                paths.retain(|p| p.symlink_metadata().is_ok());
                if paths.is_empty() { return Err("It is not there any more".into()); }
                let n = paths.len();
                let f: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(plain)?;
                if owner != 0 { let _ = f.SetOwnerWindow(HWND(owner as _)); }
                // Asks first when something is too big for the bin or lives where there is none.
                f.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD).map_err(plain)?;
                let log: std::rc::Rc<std::cell::RefCell<Vec<(Option<PathBuf>, PathBuf)>>> = Default::default();
                let sink: IFileOperationProgressSink = Sink { log: log.clone() }.into();
                let c = f.Advise(&sink).map_err(plain)?;
                f.DeleteItems(&many(&paths).map_err(plain)?).map_err(plain)?;
                let r = f.PerformOperations();
                let _ = f.Unadvise(c);
                let log = log.take();
                let gone: Vec<(PathBuf, Option<PathBuf>)> = paths.into_iter().filter(|p| !tide_core::dir::here(p)).map(|p| { let l = p.to_string_lossy().to_lowercase(); let b = log.iter().find(|(f, _)| f.as_ref().is_some_and(|f| f.to_string_lossy().to_lowercase() == l)).map(|x| x.1.clone()); (p, b) }).collect();
                if gone.is_empty() { return Err(r.err().map(plain).unwrap_or_else(|| "Nothing was deleted".into())); }
                let words = if gone.len() < n { format!("{} of {n} moved to the Recycle Bin, the rest are in use", gone.len()) } else if n == 1 { format!("{} moved to the Recycle Bin", file_name(&gone[0].0)) } else { format!("{n} items moved to the Recycle Bin") };
                // Windows asks before it deletes something for good. Then it must not be said to lie in the bin.
                let lost = gone.iter().filter(|g| g.1.is_none()).count();
                let words = if lost == 0 { words } else if lost == gone.len() { if lost == 1 { format!("{} deleted for good", file_name(&gone[0].0)) } else { format!("{lost} items deleted for good") } } else { format!("{words}, {lost} of them deleted for good") };
                Ok((Some(Done::Binned(gone)), words))
            }
            Op::Put(paths, to, moving) => {
                if slips(&to) || paths.iter().any(|p| slips(p)) { return Err(SLIPS.into()); }
                let f: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(plain)?;
                if owner != 0 { let _ = f.SetOwnerWindow(HWND(owner as _)); }
                // A copy into its own folder gets a new name; anything else that clashes is asked about.
                let same = paths.iter().all(|p| p.parent().is_some_and(|d| alike(d, &to)));
                // Whatever is here already belongs to somebody: merging into it must not make undo carry it off.
                let there: std::collections::HashSet<String> = std::fs::read_dir(&to).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect();
                if moving && same { return Ok((None, String::new())); }
                f.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | FOFX_ADDUNDORECORD | if same { FOF_RENAMEONCOLLISION } else { FILEOPERATION_FLAGS(0) }).map_err(plain)?;
                let log: std::rc::Rc<std::cell::RefCell<Vec<(Option<PathBuf>, PathBuf)>>> = Default::default();
                let sink: IFileOperationProgressSink = Sink { log: log.clone() }.into();
                let c = f.Advise(&sink).map_err(plain)?;
                let (a, d) = (many(&paths).map_err(plain)?, item(&to).map_err(plain)?);
                if moving { f.MoveItems(&a, &d) } else { f.CopyItems(&a, &d) }.map_err(plain)?;
                let r = f.PerformOperations();
                let _ = f.Unadvise(c);
                // Only the things that were asked for, not every file inside them.
                let top: Vec<_> = log.take().into_iter().filter(|(_, t)| t.parent().is_some_and(|d| alike(d, &to))).collect();
                if top.is_empty() { return match r { Err(e) if e.code().0 as u32 != 0x800704C7 && e.code().0 as u32 != 0x80270000 => Err(plain(e)), _ => Ok((None, "Stopped, nothing changed".into())) }; }
                let what = if top.len() == 1 { file_name(&top[0].1) } else { format!("{} items", top.len()) };
                let words = format!("{what} {} to {}", if moving { "moved" } else { "copied" }, if to.parent().is_none() { to.to_string_lossy().into_owned() } else { file_name(&to) });
                let (old, new): (Vec<_>, Vec<_>) = top.into_iter().partition(|(_, t)| there.contains(&file_name(t).to_lowercase()));
                if old.is_empty() { return Ok((Some(Done::Put(new)), words)); }
                Ok((Some(Done::Fixed(format!("{words} was joined with what was there, so it can't be undone"))), words))
            }
            Op::Undo(Done::Fixed(t)) => Err(t),
            Op::Undo(Done::Coll(..)) => Ok((None, String::new())),
            Op::Undo(Done::Put(v)) => {
                let n = v.len();
                let mut back = 0;
                let mut bin = vec![];
                for (from, to) in v {
                    match from {
                        Some(f) if !tide_core::dir::here(&f) && tide_core::dir::here(&to) => { if move_exact(&to, &f).is_ok() || move_far(&to, &f) { back += 1 } }
                        Some(_) => {}
                        // A copy goes to the bin, never straight away: it may have been changed since.
                        None => bin.push(to),
                    }
                }
                if !bin.is_empty() { if let Ok((Some(Done::Binned(b)), _)) = run_op(owner, Op::Bin(bin)) { back += b.len() } }
                if back == 0 { Err("Could not put it back, something is in the way".into()) } else { Ok((None, if back == n { "Undone".into() } else { format!("{back} of {n} undone") })) }
            }
            Op::Rename(from, name) => {
                let name = tide_core::rename::tidy(&name).to_string();
                if let Some(w) = tide_core::rename::wrong(&name) { return Err(w); }
                let to = from.with_file_name(&name);
                if to == from { return Ok((None, String::new())); }
                move_exact(&from, &to)?;
                Ok((Some(Done::Renamed(from, to)), format!("Renamed to {name}")))
            }
            Op::Renames(v) => {
                let v: Vec<(PathBuf, PathBuf)> = v.into_iter().map(|(p, n)| { let t = p.with_file_name(n); (p, t) }).filter(|(a, b)| a != b).collect();
                if v.is_empty() { return Ok((None, String::new())); }
                many_names(&v, false)?;
                let n = v.len();
                Ok((Some(Done::Renames(v)), format!("{n} renamed")))
            }
            Op::Undo(Done::Renames(v)) => { let n = v.len(); let v: Vec<_> = v.into_iter().map(|(a, b)| (b, a)).collect(); many_names(&v, true)?; Ok((None, format!("{n} have their old names back"))) }
            Op::Picture(at, png) => {
                let t = GetLocalTime();
                let stem = format!("Picture {}-{:02}-{:02} {:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute);
                for i in 1..1000 {
                    let p = at.join(if i == 1 { format!("{stem}.png") } else { format!("{stem} ({i}).png") });
                    match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
                        Ok(mut f) => { use std::io::Write; if let Err(e) = f.write_all(&png) { drop(f); let _ = std::fs::remove_file(&p); return Err(words(&e)); } return Ok((Some(Done::Put(vec![(None, p.clone())])), format!("{} made from the clipboard", file_name(&p)))) }
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                        Err(e) => return Err(words(&e)),
                    }
                }
                Err("Could not find a free name".into())
            }
            Op::Folder(at) => {
                for i in 1..1000 {
                    let p = at.join(if i == 1 { "New folder".to_string() } else { format!("New folder {i}") });
                    match std::fs::create_dir(&p) {
                        Ok(()) => return Ok((Some(Done::Made(p)), "New folder made".into())),
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                        Err(e) => return Err(words(&e)),
                    }
                }
                Err("Could not find a free name".into())
            }
            Op::Undo(Done::Renamed(from, to)) => { move_exact(&to, &from)?; Ok((None, format!("{} has its old name back", file_name(&from)))) }
            // Only an empty folder goes, so nothing put in it since can be lost.
            Op::Undo(Done::Made(p)) => std::fs::remove_dir(&p).map(|_| (None, "New folder removed".into())).map_err(|e| words(&e)),
            Op::Undo(Done::Binned(v)) => {
                let n = v.len();
                let mut back = 0;
                let mut lost = vec![];
                for (p, b) in &v {
                    match b.as_deref().and_then(|b| Some((b, b.file_name()?.to_str()?.strip_prefix("$R")?))) {
                        Some((b, id)) if !tide_core::dir::here(p) && move_exact(b, p).is_ok() => {
                            // The bin keeps a small note beside each thing it holds; without the thing it means nothing.
                            let _ = std::fs::remove_file(b.with_file_name(format!("$I{id}")));
                            back += 1;
                        }
                        _ => lost.push(p.clone()),
                    }
                }
                if !lost.is_empty() { back += restore(&lost).map_err(plain)?; }
                if back == 0 { Err("Not found in the Recycle Bin any more".into()) } else { Ok((None, if back == n { format!("Put back {}", if n == 1 { file_name(&v[0].0) } else { format!("{n} items") }) } else { format!("Put back {back} of {n}") })) }
            }
        }
    }
}
fn alike(a: &Path, b: &Path) -> bool { a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) || a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() }
/// The same place, written the way it is on disk.
pub fn spelled(p: &Path) -> PathBuf {
    // Steps back are taken out first, the way Windows does it, and every slash gets the same direction.
    let mut clean = PathBuf::new();
    for c in p.components() { match c { std::path::Component::ParentDir => { if clean.parent().is_some() { clean.pop(); } } std::path::Component::CurDir => {} c => clean.push(c) } }
    let p = clean.as_path();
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
fn move_exact(from: &Path, to: &Path) -> std::result::Result<(), String> {
    use windows::Win32::Storage::FileSystem::*;
    let (a, b) = (tide_core::dir::wide(from, ""), tide_core::dir::wide(to, ""));
    unsafe { MoveFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), MOVE_FILE_FLAGS(0)) }.map_err(|_| {
        let e = std::io::Error::last_os_error();
        if matches!(e.raw_os_error(), Some(80 | 183)) { "Something with that name is already there".into() } else { words(&e) }
    })
}
/// All of them or none: when one can't be done, the ones before it are put back. What lies inside a folder
/// goes before the folder itself, and after it on the way back.
fn many_names(v: &[(PathBuf, PathBuf)], back: bool) -> std::result::Result<(), String> {
    let mut deep: std::collections::BTreeMap<usize, Vec<(String, String)>> = Default::default();
    for (a, b) in v { deep.entry(a.components().count()).or_default().push((a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned())); }
    let mut levels: Vec<_> = deep.into_values().collect();
    if !back { levels.reverse(); }
    let mut did: Vec<(PathBuf, PathBuf)> = vec![];
    for (a, b) in levels.iter().flat_map(|l| tide_core::rename::steps(l)) {
        let (a, b) = (PathBuf::from(a), PathBuf::from(b));
        if let Err(e) = move_exact(&a, &b) {
            let stuck: Vec<String> = did.iter().rev().filter(|(a, b)| move_exact(b, a).is_err()).map(|(a, b)| format!("{} is now {}", file_name(a), file_name(b))).collect();
            return Err(if stuck.is_empty() { format!("Nothing was renamed. {}: {e}", file_name(&a)) } else { format!("Stopped at {}: {e}. {}", file_name(&a), stuck.join(", ")) });
        }
        did.push((a, b));
    }
    Ok(())
}
/// To another drive, which a plain rename cannot do.
fn move_far(from: &Path, to: &Path) -> bool {
    let Some(d) = to.parent() else { return false };
    let r = (|| -> Result<()> { unsafe {
        let f: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        f.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR)?;
        let w = HSTRING::from(to.file_name().unwrap_or_default());
        f.MoveItem(&item(from)?, &item(d)?, &w, None)?;
        f.PerformOperations()
    } })();
    r.is_ok() && tide_core::dir::here(to)
}
/// Hears from Windows what every file ended up being called.
#[implement(IFileOperationProgressSink)]
struct Sink { log: std::rc::Rc<std::cell::RefCell<Vec<(Option<PathBuf>, PathBuf)>>> }
impl Sink {
    fn add(&self, from: Option<&IShellItem>, hr: HRESULT, new: Option<&IShellItem>) {
        let p = |i: &IShellItem| unsafe { let s = i.GetDisplayName(SIGDN_FILESYSPATH).ok()?; let t = s.to_string().ok(); CoTaskMemFree(Some(s.0 as _)); t.map(PathBuf::from) };
        if hr.is_ok() { if let Some(n) = new.and_then(p) { self.log.borrow_mut().push((from.and_then(p), n)); } }
    }
}
#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> { Ok(()) }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostMoveItem(&self, _: u32, i: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> { self.add(i.as_ref(), hr, n.as_ref()); Ok(()) }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> { self.add(None, hr, n.as_ref()); Ok(()) }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PostDeleteItem(&self, _: u32, i: Ref<IShellItem>, hr: HRESULT, n: Ref<IShellItem>) -> Result<()> { self.add(i.as_ref(), hr, n.as_ref()); Ok(()) }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> { Ok(()) }
    fn ResetTimer(&self) -> Result<()> { Ok(()) }
    fn PauseTimer(&self) -> Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> Result<()> { Ok(()) }
}
/// Files on the clipboard, and whether they were cut.
pub fn clip_files() -> (Vec<PathBuf>, bool) {
    unsafe {
        let Ok(d) = OleGetClipboard() else { return (vec![], false) };
        let f = FORMATETC { cfFormat: windows::Win32::System::DataExchange::RegisterClipboardFormatW(w!("Preferred DropEffect")) as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let mut cut = false;
        if let Ok(mut m) = d.GetData(&f) {
            let p = windows::Win32::System::Memory::GlobalLock(m.u.hGlobal) as *const u32;
            if !p.is_null() { cut = *p & DROPEFFECT_MOVE.0 != 0; let _ = windows::Win32::System::Memory::GlobalUnlock(m.u.hGlobal); }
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
fn restore(want: &[PathBuf]) -> Result<usize> {
    unsafe {
        let bin: IShellItem = SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        let list: IEnumShellItems = bin.BindToHandler(None, &BHID_EnumItems)?;
        let from = PROPERTYKEY { fmtid: GUID::from_u128(0x9b174b33_40ff_11d2_a27e_00c04fc30871), pid: 2 };
        let when = PROPERTYKEY { fmtid: GUID::from_u128(0x9b174b33_40ff_11d2_a27e_00c04fc30871), pid: 3 };
        let mut found: std::collections::HashMap<String, (u64, IShellItem)> = Default::default();
        let keys: std::collections::HashSet<String> = want.iter().map(|p| p.to_string_lossy().to_lowercase()).collect();
        loop {
            let mut one = [None];
            let mut n = 0;
            if list.Next(&mut one, Some(&mut n)).is_err() || n == 0 { break; }
            let Some(it) = one[0].take() else { break };
            let i2: IShellItem2 = it.cast()?;
            let take = |s: PWSTR| { let t = s.to_string().unwrap_or_default(); CoTaskMemFree(Some(s.0 as _)); t };
            let Ok(dir) = i2.GetString(&from).map(take) else { continue };
            // The parsing name keeps the extension even when Windows is told to hide it.
            let name = it.GetDisplayName(SIGDN_PARENTRELATIVEEDITING).map(take).unwrap_or_default();
            let real = it.GetDisplayName(SIGDN_FILESYSPATH).map(take).unwrap_or_default();
            let ext = Path::new(&real).extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
            let t = i2.GetFileTime(&when).map(|t| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64).unwrap_or(0);
            let base = Path::new(&dir).join(&name).to_string_lossy().to_lowercase();
            for k in [base.clone(), format!("{base}{ext}")] {
                // The same place may have been emptied more than once: the latest is the one meant.
                if keys.contains(&k) && found.get(&k).is_none_or(|f| t > f.0) { found.insert(k, (t, it.clone())); }
            }
        }
        let mut n = 0;
        for p in want {
            if tide_core::dir::here(p) { continue; }
            if let Some((_, it)) = found.get(&p.to_string_lossy().to_lowercase()) {
                let m: IContextMenu = it.BindToHandler(None, &BHID_SFUIObject)?;
                if verb(&m, s!("undelete"), HWND::default()).is_ok() && tide_core::dir::here(p) { n += 1; }
            }
        }
        Ok(n)
    }
}
fn verb(m: &IContextMenu, v: PCSTR, hwnd: HWND) -> Result<()> {
    unsafe {
        let h = CreatePopupMenu()?;
        let _ = m.QueryContextMenu(h, 0, 1, 0x6fff, CMF_NORMAL);
        let i = CMINVOKECOMMANDINFO { cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32, fMask: 0x0000_0400 | 0x0000_0100, hwnd, lpVerb: v, nShow: SW_SHOWNORMAL.0, ..Default::default() };
        let r = m.InvokeCommand(&i);
        let _ = DestroyMenu(h);
        r
    }
}
/// Same clipboard Explorer uses, so files can be pasted there and the other way round.
pub fn copy(paths: &[PathBuf], cut: bool, hwnd: HWND) -> Result<()> {
    unsafe {
        let m: IContextMenu = many(paths)?.BindToHandler(None, &BHID_SFUIObject)?;
        verb(&m, if cut { s!("cut") } else { s!("copy") }, hwnd)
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
pub enum Chosen { Nothing, Ours(usize), Copy, Cut, Paste, Delete, Rename, Theirs }
/// The full Windows menu with our own lines on top. Lines for things Tide does itself come back to it,
/// so that they can be undone; the rest are carried out here.
pub fn menu(paths: &[PathBuf], background: Option<&Path>, ours: &[String], hwnd: HWND, at: POINT) -> Result<Chosen> {
    unsafe {
        let m: Option<IContextMenu> = match background {
            Some(d) => (|| { let f: IShellFolder = item(d)?.BindToHandler(None, &BHID_SFObject)?; f.CreateViewObject(hwnd) })().ok(),
            None => many(paths).and_then(|a| a.BindToHandler(None, &BHID_SFUIObject)).ok(),
        };
        let h = CreatePopupMenu()?;
        if let Some(m) = &m { let _ = m.QueryContextMenu(h, 0, 1, 0x6fff, CMF_NORMAL | if windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) < 0 { CMF_EXTENDEDVERBS } else { 0 }); }
        for (i, t) in ours.iter().enumerate() { InsertMenuW(h, i as u32, MF_BYPOSITION | MF_STRING, 0x7000 + i, &HSTRING::from(t.as_str()))?; }
        if !ours.is_empty() { InsertMenuW(h, ours.len() as u32, MF_BYPOSITION | MF_SEPARATOR, 0, None)?; }
        MENU.with(|c| *c.borrow_mut() = m.as_ref().and_then(|m| m.cast().ok()));
        let id = TrackPopupMenuEx(h, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, hwnd, None).0 as usize;
        MENU.with(|c| *c.borrow_mut() = None);
        let mut chosen = Chosen::Nothing;
        if id >= 0x7000 { chosen = Chosen::Ours(id - 0x7000) } else if let (true, Some(m)) = (id > 0, &m) {
            let mut b = [0u16; 64];
            let named = m.GetCommandString(id - 1, GCS_VERBW, None, PSTR(b.as_mut_ptr() as _), 64).is_ok();
            let v = if named { String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(0)]).to_lowercase() } else { String::new() };
            chosen = match v.as_str() { "copy" => Chosen::Copy, "cut" => Chosen::Cut, "paste" => Chosen::Paste, "delete" => Chosen::Delete, "rename" => Chosen::Rename, _ => Chosen::Theirs };
            if chosen != Chosen::Theirs { let _ = DestroyMenu(h); return Ok(chosen); }
            let i = CMINVOKECOMMANDINFO { cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd, lpVerb: PCSTR((id - 1) as *const u8), nShow: SW_SHOWNORMAL.0, ..Default::default() };
            let _ = m.InvokeCommand(&i);
        }
        let _ = DestroyMenu(h);
        Ok(chosen)
    }
}
pub fn clip_text(set: Option<&str>) -> Option<String> {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        OpenClipboard(None).ok()?;
        let r = (|| {
            if let Some(t) = set {
                let u: Vec<u16> = t.encode_utf16().chain([0]).collect();
                let g = GlobalAlloc(GMEM_MOVEABLE, u.len() * 2).ok()?;
                std::ptr::copy_nonoverlapping(u.as_ptr(), GlobalLock(g) as *mut u16, u.len());
                let _ = GlobalUnlock(g);
                EmptyClipboard().ok()?;
                SetClipboardData(13, Some(HANDLE(g.0))).ok()?;
                return Some(String::new());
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

/// Lets a person choose folders, more than one if they like.
pub fn choose(hwnd: HWND) -> Vec<PathBuf> {
    (|| -> Result<Vec<PathBuf>> { unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)?;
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
            let p = GlobalLock(g) as *const u8;
            if p.is_null() { return None; }
            let v = std::slice::from_raw_parts(p, n).to_vec();
            let _ = GlobalUnlock(g);
            Some(v)
        };
        let r = get(png).filter(|v| v.starts_with(b"\x89PNG\r\n\x1a\n")).map(Ok).or_else(|| get(CF_DIB.0 as u32).map(Err));
        let _ = CloseClipboard();
        match r? { Ok(v) => Some(v), Err(dib) => to_png(&dib) }
    }
}
/// `dib`: a bitmap without its file header, as the clipboard keeps it. Read by Windows itself.
pub fn to_png(dib: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Imaging::*;
    let n = |i: usize| dib.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let (head, bits, pack, used) = (n(0)?, n(12)? >> 16, n(16)?, n(32)?);
    if head < 40 || head > 200 || dib.len() > 1 << 30 { return None; }
    let table = if bits <= 8 { if used == 0 { 1u32 << bits } else { used.min(256) } } else { 0 } * 4 + if pack == 3 && head == 40 { 12 } else { 0 };
    let mut f = b"BM".to_vec();
    for v in [14 + dib.len() as u32, 0, 14 + head + table] { f.extend(v.to_le_bytes()); }
    f.extend_from_slice(dib);
    (|| -> Result<Vec<u8>> { unsafe {
        let w: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let s = w.CreateStream()?;
        s.InitializeFromMemory(&f)?;
        let from = w.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let out = windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let e = w.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        e.Initialize(&out, WICBitmapEncoderNoCache)?;
        let (mut fr, mut o) = (None, None);
        e.CreateNewFrame(&mut fr, &mut o)?;
        let fr = fr.ok_or_else(Error::empty)?;
        fr.Initialize(o.as_ref())?;
        fr.WriteSource(&from, std::ptr::null())?;
        fr.Commit()?;
        e.Commit()?;
        let mut st = STATSTG::default();
        out.Stat(&mut st, STATFLAG_NONAME)?;
        let mut v = vec![0u8; st.cbSize as usize];
        out.Seek(0, STREAM_SEEK_SET, None)?;
        out.Read(v.as_mut_ptr() as _, v.len() as u32, None).ok()?;
        Ok(v)
    } })().ok()
}
