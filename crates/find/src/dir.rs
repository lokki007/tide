//! Reading one folder, as fast as Windows allows, and putting it in the order people expect.
use crate::{kind::{self, Kind}, Sorted};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;

pub struct Raw<'a> { pub name: &'a [u16], pub attrs: u32, pub size: u64, pub written: u32, pub created: u32 }
impl Raw<'_> {
    pub fn is_dir(&self) -> bool { self.attrs & FILE_ATTRIBUTE_DIRECTORY != 0 }
    pub fn is_link(&self) -> bool { self.attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 }
    pub fn hidden(&self) -> bool { self.attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 }
}
fn unix(t: FILETIME) -> u32 {
    let v = ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
    (v / 10_000_000).saturating_sub(11_644_473_600).min(u32::MAX as u64) as u32
}
/// A time that a file has, 0 when it has none.
pub fn secs(t: std::io::Result<std::time::SystemTime>) -> u32 { t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs().min(u32::MAX as u64) as u32) }
/// Where Windows keeps the note that a file came from another computer.
pub fn zone(p: &Path) -> PathBuf { let mut s = p.as_os_str().to_owned(); s.push(":Zone.Identifier"); s.into() }
/// Works past 260 characters, which deep project folders reach easily.
pub fn wide(p: &Path, tail: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let mut w: Vec<u16> = p.as_os_str().encode_wide().map(|c| if c == b'/' as u16 { b'\\' as u16 } else { c }).collect();
    let s = String::from_utf16_lossy(&w[..w.len().min(4)]);
    if s.starts_with(r"\\?\") || s.starts_with(r"\\.\") {
    } else if s.starts_with(r"\\") {
        w.splice(0..2, r"\\?\UNC\".encode_utf16());
    } else {
        w.splice(0..0, r"\\?\".encode_utf16());
    }
    if !tail.is_empty() {
        if w.last() != Some(&(b'\\' as u16)) { w.push(b'\\' as u16); }
        w.extend(tail.encode_utf16());
    }
    w.push(0);
    w
}
/// The path spelled so that Windows changes nothing about it. Otherwise it drops a dot or a space at the end of a
/// name, and a question about `x.` gets the answer for `x`.
pub fn exact(p: &Path) -> PathBuf {
    if !p.is_absolute() { return p.to_path_buf(); }
    let mut clean = PathBuf::new();
    for c in p.components() { if c == std::path::Component::ParentDir { if clean.parent().is_some() { clean.pop(); } } else { clean.push(c) } }
    let mut w = wide(&clean, "");
    w.pop();
    PathBuf::from(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&w))
}
/// What Windows notes about the name itself, without going where a link leads.
pub fn itself(p: &Path) -> std::io::Result<std::fs::Metadata> { std::fs::symlink_metadata(exact(p)) }
pub fn is_link(p: &Path) -> bool { itself(p).is_ok_and(|m| m.file_type().is_symlink()) }
/// Whether some part of it ends in a dot or a space. One part of Windows reads such a name as it is and another
/// without its end, so what was looked at may not be what gets opened.
pub fn slippery(p: &Path) -> bool { p.components().any(|c| matches!(c, std::path::Component::Normal(n) if n.to_string_lossy().ends_with(['.', ' ']))) }
/// What it is really called, capitals and all.
pub fn called(p: &Path) -> Option<String> {
    unsafe {
        let mut d: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(wide(p, "").as_ptr(), FindExInfoBasic, &mut d as *mut _ as *mut _, FindExSearchNameMatch, std::ptr::null(), 0);
        if h == INVALID_HANDLE_VALUE { return None; }
        FindClose(h);
        Some(String::from_utf16_lossy(&d.cFileName[..d.cFileName.iter().position(|c| *c == 0).unwrap_or(d.cFileName.len())]))
    }
}
pub fn each(p: &Path, mut f: impl FnMut(Raw)) -> std::io::Result<()> {
    unsafe {
        let w = wide(p, "*");
        let mut d: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(w.as_ptr(), FindExInfoBasic, &mut d as *mut _ as *mut _, FindExSearchNameMatch, std::ptr::null(), FIND_FIRST_EX_LARGE_FETCH);
        if h == INVALID_HANDLE_VALUE {
            let e = std::io::Error::last_os_error();
            return if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) { Ok(()) } else { Err(e) };
        }
        loop {
            let n = d.cFileName.iter().position(|&c| c == 0).unwrap_or(260);
            let name = &d.cFileName[..n];
            if !matches!(name, [46] | [46, 46]) {
                f(Raw { name, attrs: d.dwFileAttributes, size: ((d.nFileSizeHigh as u64) << 32) | d.nFileSizeLow as u64, written: unix(d.ftLastWriteTime), created: unix(d.ftCreationTime) });
            }
            if FindNextFileW(h, &mut d) == 0 { break; }
        }
        let e = GetLastError();
        FindClose(h);
        if e == ERROR_NO_MORE_FILES { Ok(()) } else { Err(std::io::Error::from_raw_os_error(e as i32)) }
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub hidden: bool,
    pub size: u64,
    /// When it was last changed.
    pub time: u32,
    /// When it turned up here: the later of made and changed, so an unpacked old file counts as new.
    pub landed: u32,
    pub kind: Kind,
    /// A few words shown beside the name: a drive, a folder, "3 copies".
    pub note: String,
}
impl Item {
    pub fn at(path: PathBuf) -> Option<Item> {
        use std::os::windows::fs::MetadataExt;
        // What a link points at says more than the link, unless another computer had to be asked for it.
        let m = if leads_out(&path) { itself(&path) } else { std::fs::metadata(exact(&path)) }.ok()?;
        let dir = m.file_attributes() & 0x10 != 0;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string_lossy().into_owned());
        let (w, c) = (secs(m.modified()), secs(m.created()));
        Some(Item { kind: if dir { Kind::Folder } else { kind::of(&name) }, dir, hidden: m.file_attributes() & 6 != 0, size: if dir { 0 } else { m.len() }, time: w, landed: w.max(c), note: String::new(), name, path })
    }
}
pub fn list(p: &Path) -> std::io::Result<Vec<Item>> {
    let mut out = Vec::new();
    each(p, |r| {
        let name = String::from_utf16_lossy(r.name);
        // Join the raw name so odd characters still lead back to the real file.
        let path = p.join(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(r.name));
        out.push(Item { kind: if r.is_dir() { Kind::Folder } else { kind::of(&name) }, dir: r.is_dir(), hidden: r.hidden(), size: if r.is_dir() { 0 } else { r.size }, time: r.written, landed: r.written.max(r.created), note: String::new(), name, path });
    })?;
    Ok(out)
}

/// "file 9" before "file 10", and capitals do not matter. Looks at the bytes where it can and keeps nothing: a long folder
/// is put in order while a person waits.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    // The digits from here on, without zeros in front.
    fn run<'a>(s: &'a [u8], k: &mut usize) -> &'a [u8] {
        let from = *k;
        while s.get(*k).is_some_and(u8::is_ascii_digit) { *k += 1; }
        &s[from + s[from..*k].iter().take_while(|&&c| c == b'0').count()..*k]
    }
    loop {
        let o = match (x.get(i), y.get(j)) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => { let (m, n) = (run(x, &mut i), run(y, &mut j)); m.len().cmp(&n.len()).then_with(|| m.cmp(n)) }
            (Some(p), Some(q)) if p.is_ascii() && q.is_ascii() => { i += 1; j += 1; p.to_ascii_lowercase().cmp(&q.to_ascii_lowercase()) }
            _ => {
                let (Some(p), Some(q)) = (a[i..].chars().next(), b[j..].chars().next()) else { return a.cmp(b) };
                i += p.len_utf8();
                j += q.len_utf8();
                p.to_lowercase().cmp(q.to_lowercase())
            }
        };
        if o != Ordering::Equal { return o; }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort { Name, Newest, Largest, Kind, Changed, Ending }
pub fn sort(v: &mut [Item], by: Sort) { arrange(v, by, true) }
/// `first`: folders before files where the order is by name or kind.
pub fn arrange(v: &mut [Item], by: Sort, first: bool) {
    let up = |a: &Item, b: &Item| if first { b.dir.cmp(&a.dir) } else { Ordering::Equal };
    match by {
        Sort::Name => v.order(&mut |a, b| up(a, b).then_with(|| natural(&a.name, &b.name))),
        Sort::Newest => v.order(&mut |a, b| b.landed.cmp(&a.landed).then_with(|| natural(&a.name, &b.name))),
        Sort::Changed => v.order(&mut |a, b| b.time.cmp(&a.time).then_with(|| natural(&a.name, &b.name))),
        Sort::Ending => v.sort_by_cached_key(|a| (first && !a.dir, crate::kind::ext(&a.name).to_lowercase(), a.name.to_lowercase())),
        Sort::Largest => v.order(&mut |a, b| b.size.cmp(&a.size).then_with(|| natural(&a.name, &b.name))),
        Sort::Kind => v.order(&mut |a, b| up(a, b).then_with(|| a.kind.word().cmp(b.kind.word())).then_with(|| natural(&a.name, &b.name))),
    }
}
/// What stands before the tenths: a point or a comma.
pub static POINT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(b'.');
pub fn size_words(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (n as f64, 0);
    while v >= 1000.0 && i < 4 { v /= 1024.0; i += 1; }
    if i == 0 { format!("{n} B") } else if v < 10.0 { format!("{v:.1} {}", U[i]).replacen('.', &(POINT.load(std::sync::atomic::Ordering::Relaxed) as char).to_string(), 1) } else { format!("{v:.0} {}", U[i]) }
}
pub fn age_words(t: u32, now: u32) -> String {
    let s = now.saturating_sub(t);
    match s { 0..=59 => "now".into(), 60..=3599 => format!("{} min", s / 60), 3600..=86_399 => format!("{} h", s / 3600), 86_400..=172_799 => "yesterday".into(), 172_800..=1_209_599 => format!("{} days", s / 86_400), 1_209_600..=5_183_999 => format!("{} weeks", s / 604_800), 5_184_000..=63_071_999 => format!("{} months", s / 2_592_000), _ => format!("{} years", s / 31_536_000) }
}
/// What Windows notes at a file of a cloud service that is not on this PC.
pub const AWAY: u32 = FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_OFFLINE;
/// Kept by a cloud service, with nothing but its name on this PC.
pub fn online(p: &Path) -> bool { use std::os::windows::fs::MetadataExt; itself(p).is_ok_and(|m| m.file_attributes() & AWAY != 0) }
/// Whether something has this name. A link counts as itself, whatever it points at.
pub fn here(p: &Path) -> bool { itself(p).is_ok() }
/// `rel` inside `base`, if it is there and no part of the way leads to another computer.
pub fn within(base: &Path, rel: &Path) -> Option<PathBuf> {
    let mut at = base.to_path_buf();
    if leads_out(&at) { return None; }
    for c in rel.components() { at.push(c); if leads_out(&at) { return None; } }
    Some(at)
}
/// Whether the way to `p` leaves this PC through a link somewhere, looked at from the drive down so that nothing behind such a
/// link is ever asked for. What is not there yet leads nowhere.
pub fn strays(p: &Path) -> bool {
    let v: Vec<&Path> = p.ancestors().collect();
    for a in v.into_iter().rev().skip(1) { if !here(a) { return slippery(p); } if leads_out(a) { return true; } }
    false
}
/// The link on the way to `p`, or `p` itself, that leads to another computer or can't be followed. What is written with the name of that
/// computer is no secret, and what is not there leads nowhere. Nothing behind the link is asked for.
pub fn abroad(p: &Path) -> Option<PathBuf> {
    use std::path::{Component, Prefix::*};
    // However it is written, there is one way to it. A dot at the end of a name is dropped by one part of Windows and kept by another.
    let bare: PathBuf = p.components().map(|c| match c { Component::Normal(n) => n.to_string_lossy().trim_end_matches(['.', ' ']).to_string().into(), c => c.as_os_str().to_owned() }).collect();
    if slippery(p) && !bare.eq(p) { if let Some(l) = abroad(&bare) { return Some(l); } }
    let p = &exact(p);
    match p.components().next() {
        Some(Component::Prefix(d)) => match d.kind() { UNC(..) | VerbatimUNC(..) => return None, Disk(_) | VerbatimDisk(_) => {} _ => return Some(p.into()) },
        _ => return None,
    }
    let v: Vec<&Path> = p.ancestors().filter(|a| a.file_name().is_some()).collect();
    for a in v.into_iter().rev() { match itself(a) { Err(_) => return None, Ok(m) => if m.file_type().is_symlink() && leads_out(a) { return Some(a.into()); } } }
    None
}
/// Whether it is written with the letter of a drive that belongs to this PC: a stick, a disk, a disc or memory. The letter of a
/// place on another computer looks just the same. Nothing is asked for on the drive.
pub fn own_drive(p: &Path) -> bool {
    use std::path::{Component, Prefix::*};
    let Some(Component::Prefix(d)) = p.components().next() else { return false };
    let (Disk(d) | VerbatimDisk(d)) = d.kind() else { return false };
    p.has_root() && matches!(unsafe { GetDriveTypeW([d as u16, 58, 92, 0].as_ptr()) }, 2 | 3 | 5 | 6)
}
/// Whether a path is plainly written, begins with a drive of this PC, and no part of the way leads to another one. What is not
/// there counts: nobody has to be asked for it. This is the one answer to "may this be looked at without a person's word".
pub fn on_this_pc(p: &Path) -> bool { own_drive(p) && p.components().skip(2).all(|c| matches!(c, std::path::Component::Normal(_))) && !strays(p) }
/// Whether two paths are the same for Windows, where capitals, the kind of slash and a slash at the end make no difference.
pub fn same(a: &Path, b: &Path) -> bool { let (mut a, mut b) = (a.components(), b.components()); loop { match (a.next(), b.next()) { (None, None) => return true, (Some(x), Some(y)) if part(x) == part(y) => {} _ => return false } } }
/// Whether `p` is `d` or lies somewhere in it.
pub fn inside(p: &Path, d: &Path) -> bool { let mut p = p.components(); d.components().all(|x| p.next().is_some_and(|y| part(x) == part(y))) }
fn part(c: std::path::Component) -> String { c.as_os_str().to_string_lossy().to_lowercase() }
/// Whether a file that was here is no more, though its drive is. Only asked for what has a drive letter, and never behind a
/// link to another computer: a list from a file may name anything, and looking for it there would be calling that computer.
pub fn thrown_away(p: &Path) -> bool {
    let s = p.to_string_lossy();
    let b = s.as_bytes();
    if !(b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\') { return false; }
    !strays(p) && Path::new(&s[..3]).is_dir() && !here(p)
}
/// The beginning of a small file that a program left there, read only if it lies on this computer.
pub fn note(p: &Path) -> Option<String> {
    use std::io::Read;
    if leads_out(p) || online(p) { return None; }
    let mut b = Vec::new();
    std::fs::File::open(exact(p)).ok()?.take(64 << 10).read_to_end(&mut b).ok()?;
    Some(String::from_utf8_lossy(&b).into_owned())
}
/// Whether this is a link whose other end is on another computer. Only links themselves are read, step by
/// step from the drive down, and never what they point at. One that can't be followed counts as well.
/// So does a name that could be taken for another one. Where `p` itself lies does not matter: somebody went there on purpose.
pub fn leads_out(p: &Path) -> bool {
    if slippery(p) { return true; }
    let link = |p: &Path| itself(p).map(|m| m.file_type().is_symlink());
    // The part that is a link, and what comes after it.
    let (mut at, mut rest) = match link(p) { Ok(true) => (p.to_path_buf(), PathBuf::new()), Ok(false) => return false, Err(_) => return true };
    for _ in 0..24 {
        let Ok(to) = std::fs::read_link(exact(&at)) else { return true };
        let full = at.parent().unwrap_or(&at).join(to).join(&rest);
        let t = full.to_string_lossy().replace('/', "\\");
        let volume = t.strip_prefix(r"\\?\").is_some_and(|t| t.to_lowercase().starts_with("volume{"));
        let t = if volume { t.as_str() } else { t.strip_prefix(r"\\?\").unwrap_or(&t) };
        if !volume && !own_drive(Path::new(t)) { return true; }
        // Without `.` and `..`, every part below is one that Windows would go through.
        let mut clean = PathBuf::new();
        let root = if volume { 2 } else { 0 };
        for c in Path::new(t).components() { match c { std::path::Component::ParentDir => { if clean.components().count() > 2 + root { clean.pop(); } } std::path::Component::CurDir => {} c => clean.push(c) } }
        if slippery(&clean) { return true; }
        let parts: Vec<PathBuf> = clean.ancestors().map(Path::to_path_buf).collect();
        let mut next = None;
        for a in parts.iter().rev().skip(1) { match link(a) { Ok(true) => { next = Some(a.clone()); break } Ok(false) => {} Err(_) => return true } }
        let Some(n) = next else { return false };
        rest = clean.strip_prefix(&n).map(Path::to_path_buf).unwrap_or_default();
        at = n;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The order is the one of the plain way, letter by letter, which is slow and easy to believe.
    #[test]
    fn the_quick_order_is_the_plain_one() {
        fn plain(a: &str, b: &str) -> Ordering {
            let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
            loop {
                match (x.peek().copied(), y.peek().copied()) {
                    (None, None) => return a.cmp(b),
                    (None, _) => return Ordering::Less,
                    (_, None) => return Ordering::Greater,
                    (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                        let run = |i: &mut std::iter::Peekable<std::str::Chars>| { let mut s = String::new(); while let Some(c) = i.next_if(|c| c.is_ascii_digit()) { if !(s.is_empty() && c == '0') { s.push(c) } } s };
                        let (m, n) = (run(&mut x), run(&mut y));
                        let o = m.len().cmp(&n.len()).then_with(|| m.cmp(&n));
                        if o != Ordering::Equal { return o; }
                    }
                    (Some(p), Some(q)) => { let o = p.to_lowercase().cmp(q.to_lowercase()); if o != Ordering::Equal { return o; } x.next(); y.next(); }
                }
            }
        }
        const BITS: [&str; 28] = ["a", "A", "b", "B", "0", "00", "1", "2", "10", "9", "é", "É", "ß", "İ", "ǅ", "я", "Я", " ", ".", "_", "-", "z", "Z", "文", "😀", "007", "x", "\u{212a}"];
        let mut s = 0x1234_5678_9abc_def0u64;
        let mut rnd = |n: usize| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s % n as u64) as usize };
        for _ in 0..200_000 {
            let mut word = |n: usize| (0..n).map(|_| BITS[rnd(BITS.len())]).collect::<String>();
            // Many share a beginning, so that the comparison goes deep.
            let (a, b, same) = (word(4), word(5), word(3));
            for (a, b) in [(a.clone(), b.clone()), (format!("{same}{a}"), format!("{}{b}", same.to_uppercase())), (same.clone(), format!("{same}{b}"))] { assert_eq!(natural(&a, &b), plain(&a, &b), "{a:?} {b:?}"); }
        }
    }
    #[test]
    fn paths_as_windows_compares_them() {
        let p = Path::new;
        assert!(same(p(r"C:\A\b"), p("c:/a/B/")) && !same(p(r"C:\a"), p(r"C:\ab")) && !same(p(r"C:\a\b"), p(r"C:\a")));
        assert!(inside(p(r"g:\SUB\x"), p(r"G:\sub")) && inside(p(r"G:\sub"), p(r"G:\Sub\")) && !inside(p(r"G:\subway"), p(r"G:\sub")) && !inside(p(r"G:\"), p(r"G:\sub")));
    }
    #[test]
    fn a_letter_may_stand_for_another_computer() {
        let win = std::env::var("SystemRoot").unwrap();
        assert!(own_drive(Path::new(&win)) && on_this_pc(Path::new(&win)) && on_this_pc(&Path::new(&win).join("not there")));
        for p in [r"\\server\share\a", r"\\?\UNC\server\share", "a.txt", r"C:a.txt", "", r"\a"] { assert!(!own_drive(Path::new(p)) && !on_this_pc(Path::new(p)), "{p}"); }
        assert!(!on_this_pc(&Path::new(&win).join("..").join("x")) && !on_this_pc(&Path::new(&win).join("x.")));
        // A letter nobody has.
        if let Some(l) = (b'D'..=b'Z').rev().find(|l| unsafe { GetDriveTypeW([*l as u16, 58, 92, 0].as_ptr()) } == 1) { assert!(!on_this_pc(Path::new(&format!("{}:\\x", l as char)))); }
    }
    #[test]
    fn a_link_is_found_however_its_path_is_written() {
        let d = std::env::temp_dir().join(format!("tide-abroad-{}", std::process::id()));
        std::fs::create_dir_all(d.join("real")).unwrap();
        // One that leads nowhere can't be followed, which counts the same.
        std::fs::create_dir_all(d.join("gone")).unwrap();
        for (l, to) in [("near", "real"), ("away", "gone")] { assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(d.join(l)).arg(d.join(to)).output().unwrap().status.success()); }
        std::fs::remove_dir(d.join("gone")).unwrap();
        let long = |p: PathBuf| PathBuf::from(format!(r"\\?\{}", p.display()));
        let turned = |p: PathBuf| PathBuf::from(format!("//?/{}", p.display().to_string().replace('\\', "/")));
        for f in [|p: PathBuf| p, long, turned] {
            for way in ["away/x/y", "away./x", "away", "real/../away/x", "./away"] { assert_eq!(abroad(&f(d.join(way.replace('/', "\\")))), Some(exact(&d.join("away"))), "{way}"); }
            assert!(abroad(&f(d.join("near"))).is_none() && abroad(&f(d.join("real").join("x"))).is_none());
        }
        assert!(abroad(Path::new("//./C:/x")).is_some() && abroad(Path::new("//pc/share/x")).is_none());
        assert!(abroad(Path::new(r"\\.\C:\x")).is_some() && abroad(Path::new(r"\\pc\share\x")).is_none() && abroad(Path::new(r"\\?\UNC\pc\share")).is_none());
        for l in ["near", "away"] { std::fs::remove_dir(d.join(l)).unwrap(); }
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn only_files_of_this_pc_are_missed() {
        let d = std::env::temp_dir().join(format!("tide-thrown-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), "a").unwrap();
        assert!(!thrown_away(&d.join("a.txt")) && thrown_away(&d.join("b.txt")));
        // Nothing is asked of another computer, however it is written, so none of this takes any time.
        let t = std::time::Instant::now();
        for p in [r"\\no-such-pc-here\share\a.txt", "//no-such-pc-here/share/a.txt", r"\\?\UNC\no-such-pc-here\share\a.txt", r"\\.\pipe\x", "a.txt", "", r"C:"] { assert!(!thrown_away(Path::new(p)), "{p}"); }
        assert!(t.elapsed().as_millis() < 500);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
