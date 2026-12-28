//! The Recycle Bin: what lies in it, putting things back, and letting them go for good.
//! Windows keeps every deleted thing as "$R..." with a small note "$I..." beside it, in a folder for each person on
//! each drive. A stick from somebody else can hold such notes too, so nothing in them is taken on trust.
use crate::shell::{self, Done};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use tide_core::dir;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;

/// More than this is not listed.
const MOST: usize = 200_000;
#[derive(Clone, Debug)]
pub struct Binned { pub name: String, /// Where it was, name included.
    pub from: PathBuf, /// Seconds since 1970.
    pub gone: u32, pub size: u64, pub dir: bool, /// What `put_back` and `drop_for_good` know it by: where it lies now.
    pub id: PathBuf }

/// The number Windows knows this person by, as text. That is what their folder in each bin is called.
fn me() -> Option<String> {
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).ok()?;
        // Aligned for what Windows writes into it.
        let mut b = [0u64; 32];
        let mut n = 0;
        let r = GetTokenInformation(t, TokenUser, Some(b.as_mut_ptr() as _), size_of_val(&b) as u32, &mut n);
        let _ = CloseHandle(t);
        r.ok()?;
        let s = (*(b.as_ptr() as *const TOKEN_USER)).User.Sid.0 as *const u8;
        let count = *s.add(1) as usize;
        let top = (2..8).fold(0u64, |v, i| v << 8 | *s.add(i) as u64);
        Some((0..count).fold(format!("S-{}-{top}", *s), |v, i| format!("{v}-{}", (s.add(8 + 4 * i) as *const u32).read_unaligned())))
    }
}
/// This person's own folder in the bin of each drive of this PC.
fn mine() -> Vec<PathBuf> {
    let Some(me) = me() else { return vec![] };
    (b'A'..=b'Z').map(|l| format!("{}:\\", l as char)).filter(|r| matches!(unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(&HSTRING::from(r.as_str())) }, 2 | 3 | 6))
        .map(|r| Path::new(&r).join("$Recycle.Bin").join(&me)).filter(|d| dir::here(d) && !dir::is_link(d) && !dir::is_link(d.parent().unwrap_or(d))).collect()
}
/// Reads a note: how large it was, when it went, and where it was.
fn note(b: &[u8]) -> Option<(u64, u32, PathBuf)> {
    let n = |i: usize| Some(u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?));
    let (size, t) = (n(8)?, n(16)?);
    let text = match n(0)? { 1 => b.get(24..)?, 2 => { let long = u32::from_le_bytes(b.get(24..28)?.try_into().ok()?) as usize; b.get(28..28usize.checked_add(long.checked_mul(2)?)?)? } _ => return None };
    let w: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).take(32_768).collect();
    let from = PathBuf::from(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&w));
    from.file_name()?;
    Some((size, (t / 10_000_000).saturating_sub(11_644_473_600).min(u32::MAX as u64) as u32, from))
}
fn note_of(id: &Path) -> Option<PathBuf> { Some(id.with_file_name(format!("$I{}", id.file_name()?.to_str()?.strip_prefix("$R")?))) }
fn read(id: &Path) -> Option<(u64, u32, PathBuf)> {
    use std::io::Read;
    let mut b = vec![];
    let n = note_of(id)?;
    if dir::is_link(&n) { return None; }
    std::fs::File::open(dir::exact(&n)).ok()?.take(70_000).read_to_end(&mut b).ok()?;
    note(&b)
}
/// Everything in the bin that this person put there, newest first. For a worker: about 0.1 ms for each.
pub fn list(stop: &AtomicBool) -> Vec<Binned> {
    let mut out = vec![];
    for d in mine() {
        // One look at the folder tells what is there and what is a folder; only the notes have to be opened.
        let Ok(v) = dir::list(&d) else { continue };
        for i in v.into_iter().filter(|i| i.name.starts_with("$R")) {
            if stop.load(Relaxed) || out.len() >= MOST { return out; }
            if let Some((size, gone, from)) = read(&i.path) { out.push(Binned { name: from.file_name().unwrap_or_default().to_string_lossy().into_owned(), from, gone, size, dir: i.dir, id: i.path }) }
        }
    }
    out.sort_by(|a, b| b.gone.cmp(&a.gone).then_with(|| dir::natural(&a.name, &b.name)));
    out
}
/// Only what lies directly in this person's own bin, whatever somebody hands in here.
fn is_binned(id: &Path, mine: &[PathBuf]) -> bool {
    id.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("$R") && n.len() > 2) && id.parent().is_some_and(|d| mine.iter().any(|m| m.to_string_lossy().eq_ignore_ascii_case(&d.to_string_lossy()))) && dir::here(id)
}
/// Whether something from this drive's bin may go back there. A note from a stranger's stick could name the folder of
/// programs that start with Windows, or another computer.
fn may_go(id: &Path, from: &Path) -> bool {
    let disk = |p: &Path| match p.components().next() { Some(Component::Prefix(x)) => match x.kind() { Prefix::Disk(l) => Some(l.to_ascii_uppercase()), _ => None }, _ => None };
    disk(from).is_some() && disk(from) == disk(id) && from.is_absolute() && from.file_name().is_some() && !shell::slips(from)
        && from.components().skip(2).all(|c| matches!(c, Component::Normal(n) if tide_core::rename::wrong(&n.to_string_lossy()).is_none()))
}
/// Puts these back where they were. Where something else has the name by now, it gets a number: nothing is written over.
/// A folder that is gone is made again. For a worker. What it gives back can be undone, which puts them in the bin again.
/// Last: from where in the bin each came, and where it is.
pub fn put_back(ids: &[PathBuf]) -> std::result::Result<(Done, String, Vec<(PathBuf, PathBuf)>), String> {
    let mine = mine();
    let (mut back, mut wrong, mut other, mut from_to) = (vec![], None, None, vec![]);
    for id in ids {
        let r = (|| {
            if !is_binned(id, &mine) { return Err("It is not in the Recycle Bin any more".to_string()); }
            let (_, _, from) = read(id).ok_or("Nothing says where it was")?;
            if !may_go(id, &from) { return Err(format!("{} can't go back to where it was", from.file_name().unwrap_or_default().to_string_lossy())); }
            let up = from.parent().ok_or("Nothing says where it was")?;
            // Never through a link to another computer.
            if dir::strays(up) { return Err("Its folder is on another computer".into()); }
            let mut made = vec![];
            shell::make_way(up, &mut made)?;
            let name = from.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let to = tide_core::rename::free(up, &name, dir::itself(id).is_ok_and(|m| m.is_dir()), &dir::here);
            if let Err(e) = shell::move_exact(id, &to) { for d in made.iter().rev() { let _ = std::fs::remove_dir(dir::exact(d)); } return Err(e); }
            if let Some(n) = note_of(id) { let _ = std::fs::remove_file(dir::exact(&n)); }
            if to != from { other = to.file_name().map(|n| n.to_string_lossy().into_owned()); }
            from_to.push((id.clone(), to.clone()));
            back.push((None, to));
            Ok(())
        })();
        if let Err(e) = r { wrong = Some(e) }
    }
    refresh();
    if back.is_empty() { return Err(wrong.unwrap_or_else(|| "Nothing was chosen".into())); }
    let n = back.len();
    let what = if n == 1 { back[0].1.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { format!("{n} items") };
    let said = format!("Put back {what}");
    let words = match (wrong, other) { (Some(e), _) => format!("Put back {n} of {}. {e}", ids.len()), (_, Some(o)) => format!("{said}. The name was taken, so it is {o} now"), _ => said.clone() };
    Ok((Done::Steps { said, steps: vec![Done::Put(back)], name: None }.sealed(), words, from_to))
}
/// Lets these go for good. The person has been asked already: nothing brings them back. For a worker; it is in
/// `shell::flows` meanwhile and can be held and stopped.
pub fn drop_for_good(owner: isize, ids: &[PathBuf]) -> std::result::Result<String, String> {
    let mine = mine();
    let l = shell::going(owner, if ids.len() == 1 { "Deleting for good".into() } else { format!("Deleting {} items for good", ids.len()) }, true);
    let (mut n, mut wrong) = (0, None);
    for id in ids {
        l.at(0, 0);
        if l.stopped() { wrong = Some("Stopped".to_string()); break; }
        if !is_binned(id, &mine) { continue; }
        // The note goes last: as long as something is left, it says what that was.
        match gone(id, &l) { Ok(()) => { n += 1; if let Some(n) = note_of(id) { let _ = std::fs::remove_file(dir::exact(&n)); } } Err(e) => wrong = Some(if e.kind() == std::io::ErrorKind::Interrupted { "Stopped".into() } else { shell::words(&e) }) }
    }
    drop(l);
    refresh();
    match (n, wrong) { (0, Some(e)) => Err(e), (0, None) => Err("It is not in the Recycle Bin any more".into()), (_, Some(e)) => Ok(format!("{n} of {} deleted for good. {e}", ids.len())), (1, None) => Ok("Deleted for good".into()), _ => Ok(format!("{n} items deleted for good")) }
}
/// Deletes one thing with everything in it. A link goes as a link; what it leads to is not touched. No recursion, so no depth is too deep.
fn gone(p: &Path, l: &shell::Live) -> std::io::Result<()> {
    let one = |p: &Path, folder: bool| {
        let del = || if folder { std::fs::remove_dir(p) } else { std::fs::remove_file(p) };
        del().or_else(|e| {
            if e.raw_os_error() != Some(5) { return Err(e); }
            // "Read only" is no reason to stay in the bin.
            let _ = unsafe { windows::Win32::Storage::FileSystem::SetFileAttributesW(&HSTRING::from(p.as_os_str()), windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL) };
            del()
        })
    };
    let mut todo = vec![(dir::exact(p), false)];
    while let Some((p, emptied)) = todo.pop() {
        l.wait();
        if l.stopped() { return Err(std::io::ErrorKind::Interrupted.into()); }
        let m = std::fs::symlink_metadata(&p)?;
        use std::os::windows::fs::MetadataExt;
        let folder = m.file_attributes() & 0x10 != 0;
        // 0x400: a link of any sort.
        if !folder || m.file_attributes() & 0x400 != 0 || emptied { one(&p, folder)?; continue; }
        todo.push((p.clone(), true));
        for e in std::fs::read_dir(&p)? { todo.push((e?.path(), false)); }
    }
    Ok(())
}
/// Bytes and things in the bins of all drives, as Windows counts them. For a worker: a full bin takes seconds. Nothing when
/// Windows can't say, which is not the same as empty.
pub fn size() -> Option<(u64, u64)> {
    let mut i = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    if unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut i) }.is_err() { return None; }
    // Not aligned to eight bytes on every Windows, so they are copied out.
    let (a, b) = (i.i64Size, i.i64NumItems);
    Some((a.max(0) as u64, b.max(0) as u64))
}
/// Empties the bins of all drives. Windows does it, and does not ask: the caller has. For a worker.
pub fn empty() -> std::result::Result<(), String> {
    match unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) } {
        Ok(()) => Ok(()),
        // That is also what it says when there was nothing in it.
        Err(_) if size().is_some_and(|s| s.1 == 0) => Ok(()),
        Err(e) => { let m = e.message(); Err(if m.is_empty() { "Windows would not empty the Recycle Bin".into() } else { m }) }
    }
}
/// The picture of the bin on the desktop, full or empty.
fn refresh() {
    let _ = unsafe { SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, None) }.map(|id| unsafe { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_IDLIST, Some(id as _), None); windows::Win32::System::Com::CoTaskMemFree(Some(id as _)) });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deleted_things_are_listed_put_back_and_dropped() {
        let _alone = shell::tests::quiet();
        shell::tests::unseen();
        let d = shell::tests::Own::new("bin");
        let stop = AtomicBool::new(false);
        let (a, b, c) = (d.put("a.txt", b"one"), d.put(r"deep\er\b.txt", b"two!"), d.put("c.txt", b"x"));
        std::process::Command::new("attrib").arg("+r").arg(&b).status().unwrap();
        std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(d.0.join(r"deep\way")).arg(d.put(r"kept\k.txt", b"k").parent().unwrap()).output().unwrap();
        for p in [&a, &d.0.join("deep"), &c] { shell::run_op(0, shell::Op::Bin(vec![p.clone()])).unwrap(); }
        // Only what this test deleted is looked at or touched.
        let mine = || list(&stop).into_iter().filter(|b| b.from.starts_with(&d.0)).collect::<Vec<_>>();
        let v = mine();
        assert_eq!(v.len(), 3, "{v:?}");
        let of = |v: &[Binned], n: &str| v.iter().find(|b| b.name == n).unwrap().clone();
        let (x, y) = (of(&v, "a.txt"), of(&v, "deep"));
        assert_eq!((x.size, x.dir, &x.from, y.dir, y.size), (3, false, &a, true, 4));
        assert!(tide_core::now().abs_diff(x.gone) < 60);
        assert!(size().unwrap().1 >= 3);
        // The name is taken by now: the one from the bin gets a number, and undo takes it back there.
        std::fs::write(&a, "new").unwrap();
        let (done, words, _) = put_back(&[x.id.clone()]).unwrap();
        assert!(words.contains("a (2).txt") && std::fs::read(&a).unwrap() == b"new" && std::fs::read(d.0.join("a (2).txt")).unwrap() == b"one", "{words}");
        assert!(put_back(&[x.id]).is_err());
        shell::run_op(0, shell::Op::Undo(done)).unwrap();
        assert!(!d.0.join("a (2).txt").exists() && mine().len() == 3);
        // Its folder is gone as well.
        let z = of(&mine(), "c.txt");
        let kept = std::fs::read(d.0.join(r"kept\k.txt")).unwrap();
        // For good, read-only files and links in it included. What the link led to stays.
        drop_for_good(0, &[y.id.clone()]).unwrap();
        assert!(!dir::here(&y.id) && !dir::here(&note_of(&y.id).unwrap()) && std::fs::read(d.0.join(r"kept\k.txt")).unwrap() == kept);
        std::fs::remove_dir_all(&d.0).unwrap();
        put_back(&[z.id]).unwrap();
        assert_eq!(std::fs::read(&c).unwrap(), b"x");
        drop_for_good(0, &mine().into_iter().map(|b| b.id).collect::<Vec<_>>()).unwrap();
        assert!(mine().is_empty());
        // Nothing else can be reached through here, whatever is asked for.
        let bins = super::mine();
        for p in [c.clone(), bins[0].clone(), bins[0].join("$Rnot-there"), bins[0].join("..").join("$Rx"), bins[0].join("desktop.ini")] { assert!(!is_binned(&p, &bins) && drop_for_good(0, &[p.clone()]).is_err() && put_back(&[p]).is_err()); }
        assert!(c.exists());
    }
    #[test]
    fn a_note_from_a_stranger() {
        let write = |v: u64, p: &str| { let w: Vec<u16> = p.encode_utf16().chain([0]).collect(); let mut b = v.to_le_bytes().to_vec(); b.extend(7u64.to_le_bytes()); b.extend(133_800_000_000_000_000u64.to_le_bytes()); if v == 2 { b.extend((w.len() as u32).to_le_bytes()); } b.extend(w.iter().flat_map(|c| c.to_le_bytes())); if v == 1 { b.resize(24 + 520, 0); } b };
        for v in [1, 2] { let (s, t, p) = note(&write(v, r"E:\a\b.txt")).unwrap(); assert_eq!((s, t, p.to_str()), (7, 1_735_526_400, Some(r"E:\a\b.txt"))); }
        let id = Path::new(r"E:\$Recycle.Bin\S-1-5-21-1\$RABC.txt");
        assert!(may_go(id, Path::new(r"e:\a\b.txt")));
        for p in [r"C:\Windows\x.exe", r"\\far\share\x", r"\\?\C:\x", r"\\?\E:\x", r"E:x", r"x", r"E:\a\..\..\x", r"E:\a\con", r"E:\a\b.", r"E:\a\b:c", r"\x", r"E:\a|b\c", "E:\\"] { assert!(!may_go(id, Path::new(p)), "{p}"); }
        let whole = write(2, r"E:\a\b.txt");
        for i in 0..whole.len() { let _ = note(&whole[..i]); let mut w = whole.clone(); w[i] = 0xff; let _ = note(&w); }
        assert!(note(&whole[..20]).is_none());
        assert!(me().unwrap().starts_with("S-1-"));
    }
}
