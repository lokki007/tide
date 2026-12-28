//! Tide's own small files: read only when they can be one, and written so that there is always a whole one.
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, OnceLock};

/// All of a file, unless it is larger than it can be. Asks the file itself, so nobody can swap it in between.
pub fn read(p: &Path, most: u64) -> Result<Vec<u8>> {
    let mut b = vec![];
    std::fs::File::open(crate::dir::exact(p))?.take(most + 1).read_to_end(&mut b)?;
    if b.len() as u64 > most { return Err(Error::new(ErrorKind::InvalidData, "too large")); }
    Ok(b)
}
/// Beside the old one first, down to the disk, and then in its place: whatever happens, one of the two is there whole.
pub fn save(p: &Path, b: &[u8]) -> Result<()> { save_with(p, |f| f.write_all(b)) }
pub fn save_with(p: &Path, f: impl FnOnce(&mut std::fs::File) -> Result<()>) -> Result<()> {
    static NO: AtomicU64 = AtomicU64::new(0);
    if let Some(d) = p.parent() { std::fs::create_dir_all(d)?; }
    // A name nobody else writes under at the same time, not even another Tide.
    let mut new = p.as_os_str().to_owned();
    new.push(format!(".{}-{}.new", std::process::id(), NO.fetch_add(1, Relaxed)));
    let r = (|| { let mut o = std::fs::OpenOptions::new().write(true).create_new(true).open(&new)?; f(&mut o)?; o.sync_all()?; drop(o); replace(new.as_ref(), p) })();
    if r.is_err() { let _ = std::fs::remove_file(&new); }
    r
}
/// A program that looks for viruses may hold the old one for a moment.
fn replace(new: &Path, p: &Path) -> Result<()> {
    let mut n = 0;
    loop {
        match std::fs::rename(new, p) { Err(e) if n < 10 && matches!(e.raw_os_error(), Some(5 | 32)) => { n += 1; std::thread::sleep(std::time::Duration::from_millis(20 * n)) } r => return r }
    }
}
/// Where the newest goes as long as another program holds the file itself, and where when it holds the first of these, too.
fn kept(p: &Path) -> [PathBuf; 3] { ["", "2", "3"].map(|x| { let mut n = p.as_os_str().to_owned(); n.push(".kept"); n.push(x); n.into() }) }
/// For what must not be lost: when the file can't be written, all of it goes beside it, and `own` finds it there.
pub fn keep(p: &Path, b: &[u8]) -> Result<()> {
    match save(p, b) {
        Ok(()) => { for k in kept(p) { if k.exists() { let _ = std::fs::remove_file(k); } } Ok(()) }
        Err(e) => if kept(p).iter().any(|k| save(k, b).is_ok()) { Ok(()) } else { Err(e) },
    }
}
/// Which of them is the newest. One that could not be taken away again is older than the file.
pub fn newest(p: &Path) -> PathBuf {
    std::iter::once(p.to_path_buf()).chain(kept(p)).max_by_key(|p| std::fs::metadata(p).ok().filter(|m| m.is_file()).and_then(|m| m.modified().ok())).unwrap_or(p.into())
}
/// Reads what `keep` wrote.
pub fn own(p: &Path, most: u64) -> Result<Vec<u8>> { read(&newest(p), most) }
/// What is to be written, only the newest of each file, and whether somebody is at it.
static DUE: Mutex<(Vec<(PathBuf, Vec<u8>)>, bool)> = Mutex::new((vec![], false));
/// What could not be written at all, for the next try, and nothing while that is made. Only asked for while `DUE` is held.
static LEFT: Mutex<Vec<(PathBuf, Option<Vec<u8>>)>> = Mutex::new(vec![]);
fn left() -> std::sync::MutexGuard<'static, Vec<(PathBuf, Option<Vec<u8>>)>> { LEFT.lock().unwrap_or_else(|e| e.into_inner()) }
static DONE: Condvar = Condvar::new();
/// Who hears of it when a file could not be written after all.
pub static FAILED: OnceLock<Box<dyn Fn(&Path, &Error) + Send + Sync>> = OnceLock::new();
fn due() -> std::sync::MutexGuard<'static, (Vec<(PathBuf, Vec<u8>)>, bool)> { DUE.lock().unwrap_or_else(|e| e.into_inner()) }
/// The same as `keep`, but nobody waits for the disk. What comes for the same file meanwhile takes the place of the older one.
pub fn later(p: PathBuf, b: Vec<u8>) {
    let mut d = due();
    d.0.retain(|x| x.0 != p);
    for x in left().iter_mut().filter(|x| x.0 == p) { x.1 = None }
    d.0.push((p, b));
    start(d);
}
/// Tries once more what could not be written before.
pub fn again() {
    let mut d = due();
    for x in left().iter_mut() { if let Some(b) = x.1.take() { d.0.push((x.0.clone(), b)) } }
    if !d.0.is_empty() { start(d) }
}
fn start(mut d: std::sync::MutexGuard<'static, (Vec<(PathBuf, Vec<u8>)>, bool)>) {
    if std::mem::replace(&mut d.1, true) { return; }
    let work = || loop {
        let Some((p, b)) = ({ let mut d = due(); let n = (!d.0.is_empty()).then(|| d.0.remove(0)); d.1 = n.is_some(); n }) else { DONE.notify_all(); return };
        let r = keep(&p, &b);
        let d = due();
        let mut l = left();
        let known = l.iter().any(|x| x.0 == p);
        l.retain(|x| x.0 != p);
        if let Err(e) = r {
            // Something newer is on its way already.
            let b = (!d.0.iter().any(|x| x.0 == p)).then_some(b);
            l.push((p.clone(), b));
            drop((l, d));
            // Said once, not with every try.
            if let (false, Some(f)) = (known, FAILED.get()) { f(&p, &e) }
        }
    };
    drop(d);
    if std::thread::Builder::new().name("writes".into()).spawn(work).is_err() { work() }
}
/// Waits until all of it is written. For the end of the program, and before anything is read again.
pub fn rest() { let _ = DONE.wait_timeout_while(due(), std::time::Duration::from_secs(5), |d| d.1); }
/// Whether Tide itself writes a file of this name into its folder. Anything else there is somebody else's.
pub fn ours(n: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    matches!(n, "tide.txt" | "tide-damaged.txt" | "marks.txt" | "marks-not-read.txt" | "marks-more.txt" | "stash.txt" | "stash-more.txt" | "picture-words.txt" | "resume.txt" | "wallpaper.jpg" | "last-crash.txt")
        || n.strip_suffix(".idx").is_some_and(|l| l.len() == 1 && l.as_bytes()[0].is_ascii_uppercase())
        || n.strip_prefix("marks-not-read (").and_then(|n| n.strip_suffix(").txt")).is_some_and(digits)
        || n.rsplit_once('.').filter(|n| matches!(n.1, "kept" | "kept2" | "kept3")).is_some_and(|(n, _)| matches!(n, "tide.txt" | "marks.txt" | "stash.txt"))
        || half(n)
}
/// One that was being written: "marks.txt.<program>-<number>.new", or as 0.3 called it.
fn half(n: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    matches!(n, "tide.new" | "picture-words.new") || n.strip_suffix(".new").and_then(|n| n.rsplit_once('.')).is_some_and(|(n, no)| !half(n) && ours(n) && no.split_once('-').is_some_and(|(a, b)| digits(a) && digits(b)))
}
/// Takes away what a program that was stopped in the middle left beside its files. For the start.
pub fn sweep(d: &Path) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let old = || e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 600);
        if half(&n) && e.path().is_file() && old() { let _ = std::fs::remove_file(e.path()); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nobody_waits_and_the_newest_is_kept() {
        let d = std::env::temp_dir().join(format!("tide-later-{}", std::process::id()));
        for n in 0..500 { for f in ["a.txt", "b.txt"] { later(d.join(f), format!("{f} {n}").into_bytes()); } }
        rest();
        for f in ["a.txt", "b.txt"] { assert_eq!(read(&d.join(f), 99).unwrap(), format!("{f} 499").as_bytes()); }
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn what_another_program_holds_is_kept_beside_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = std::env::temp_dir().join(format!("tide-kept-{}", std::process::id()));
        let (f, k) = (d.join("stash.txt"), d.join("stash.txt.kept"));
        let hold = |p: &Path| std::fs::OpenOptions::new().read(true).share_mode(0).open(p).unwrap();
        keep(&f, b"one").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        keep(&f, b"two").unwrap();
        assert_eq!(own(&f, 9).unwrap(), b"two", "even now");
        // The one beside it is held as well.
        let both = hold(&k);
        keep(&f, b"more").unwrap();
        assert_eq!(own(&f, 9).unwrap(), b"more");
        drop(both);
        keep(&f, b"two").unwrap();
        drop(held);
        assert_eq!((own(&f, 9).unwrap(), std::fs::read(&f).unwrap()), (b"two".to_vec(), b"one".to_vec()));
        keep(&f, b"three").unwrap();
        assert!(own(&f, 9).unwrap() == b"three" && !k.exists());
        // One that nobody could take away is older than what was written after it.
        std::fs::write(&k, "two").unwrap();
        std::fs::File::options().write(true).open(&k).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60)).unwrap();
        assert_eq!(own(&f, 9).unwrap(), b"three");
        std::fs::remove_file(&k).unwrap();
        // Neither works: it is tried again later, unless there is something newer by then.
        for k in kept(&f) { std::fs::create_dir(k).unwrap(); }
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        later(f.clone(), b"four".into());
        rest();
        drop(held);
        assert_eq!(read(&f, 9).unwrap(), b"three");
        // Now and then something that looks for viruses has it for a moment, so more than once, as in the program itself.
        for _ in 0..40 { again(); rest(); if read(&f, 9).unwrap() == b"four" { break; } std::thread::sleep(std::time::Duration::from_millis(100)); }
        assert_eq!(read(&f, 9).unwrap(), b"four");
        assert!(ours("stash.txt.kept") && ours("stash.txt.kept3") && ours("stash.txt.kept.1-2.new") && !ours("Report.txt.kept") && !ours("stash.txt.kept.kept"));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn there_is_always_a_whole_file() {
        let d = std::env::temp_dir().join(format!("tide-store-{}", std::process::id()));
        let f = d.join("in").join("a.txt");
        save(&f, b"one").unwrap();
        // Stopped half way: the old one stays, and nothing else is left.
        assert!(save_with(&f, |f| { f.write_all(b"tw")?; Err(Error::other("stop")) }).is_err());
        assert_eq!(read(&f, 3).unwrap(), b"one");
        assert!(read(&f, 2).is_err() && std::fs::read_dir(d.join("in")).unwrap().count() == 1);
        std::thread::scope(|s| for n in 0..8 { let f = &f; s.spawn(move || for _ in 0..10 { save(f, &vec![b'0' + n; 5000]).unwrap() }); });
        let b = read(&f, 5000).unwrap();
        assert!(b.len() == 5000 && b.iter().all(|c| *c == b[0]));
        assert_eq!(std::fs::read_dir(d.join("in")).unwrap().count(), 1);
        // Leftovers of another day go, somebody else's files stay.
        for (n, age) in [("stash.txt.12-3.new", 900), ("C.idx.7-0.new", 900), ("tide.new", 900), ("marks.txt.1-1.new", 0), ("Report.new", 900), ("Records.tmp", 900), ("b.txt.12-3.new", 900), ("my.newer", 900)] { let f = std::fs::File::create(d.join("in").join(n)).unwrap(); f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age)).unwrap(); }
        sweep(&d.join("in"));
        let mut left: Vec<String> = std::fs::read_dir(d.join("in")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["Records.tmp", "Report.new", "a.txt", "b.txt.12-3.new", "marks.txt.1-1.new", "my.newer"]);
        for n in ["marks-not-read (2).txt", "C.idx", "tide.txt", "tide.txt.4-5.new"] { assert!(ours(n), "{n}"); }
        for n in ["draft.old", "forecast.new", "archive.idx", "marks-not-read-me.md", "marks-not-read (x).txt", "tide.txt.a-5.new", "c.idx"] { assert!(!ours(n), "{n}"); }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
