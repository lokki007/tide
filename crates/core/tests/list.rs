//! The list of all names against a real folder: whatever happens there, it says the same as reading everything again.
use std::path::{Path, PathBuf};
use std::sync::{atomic::*, RwLock};
use tide_core::{ask::Ask, index::*, kind::Group, walk};

struct Dir(PathBuf);
impl Dir {
    fn new(n: &str) -> Dir { let d = std::env::temp_dir().join(format!("tide-list-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); Dir(std::fs::canonicalize(&d).unwrap().to_string_lossy().trim_start_matches(r"\\?\").into()) }
    fn put(&self, n: &str) { let p = self.0.join(n); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, "x").unwrap(); }
    fn go(&self, a: &str, b: &str) { std::fs::rename(self.0.join(a), self.0.join(b)).unwrap(); }
    fn root(&self) -> String { self.0.to_string_lossy().into_owned() }
    fn scan(&self) -> Volume { walk::scan(&self.root(), 4, &AtomicUsize::new(0), &AtomicBool::new(false)).unwrap() }
    fn link(&self, a: &str, b: &str) { assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(self.0.join(a)).arg(self.0.join(b)).output().unwrap().status.success()); }
}
impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
/// Everything that is there, as a person would see it.
fn all(v: &Volume) -> Vec<String> {
    let mut a: Vec<String> = (0..v.len() as u32).filter(|&i| v.alive(i)).map(|i| format!("{}{} {}", v.path(i).display(), if v.flags[i as usize] & DIR != 0 { "\\" } else { "" }, v.size(i))).collect();
    a.sort();
    a
}
fn learn(list: &RwLock<Option<Volume>>, root: &str, rels: &[(&str, u8)]) -> usize {
    let seen = deepen(list, root, ask(root, rels.iter().map(|r| (r.0.to_string(), r.1))), true, &AtomicBool::new(false));
    list.write().unwrap().as_mut().unwrap().refresh_all(&seen)
}
fn check(d: &Dir, list: &RwLock<Option<Volume>>, what: &str) { assert_eq!(all(list.read().unwrap().as_ref().unwrap()), all(&d.scan()), "{what}"); }

#[test]
fn a_drive_that_is_away_is_no_empty_drive() {
    let d = Dir::new("away");
    d.put("a.txt");
    assert!(walk::scan(&d.0.join("nothing here").to_string_lossy(), 4, &AtomicUsize::new(0), &AtomicBool::new(false)).is_none());
    let list = RwLock::new(Some(d.scan()));
    let root = d.root();
    std::fs::remove_dir_all(&d.0).unwrap();
    assert_eq!(learn(&list, &root, &[("a.txt", WENT)]), 0, "pulled out is not deleted");
    assert!(list.read().unwrap().as_ref().unwrap().alive(0));
}
#[test]
fn one_change_after_another() {
    let d = Dir::new("one");
    for f in ["quarterly plan.txt", "real/in.txt", "x/old one.txt", "y/deep/er/new one.txt", "z.txt"] { d.put(f); }
    d.link("way", "real");
    let list = RwLock::new(Some(d.scan()));
    let root = d.root();
    let name = |q: &str| { let g = list.read().unwrap(); let v = g.as_ref().unwrap(); v.search(&Ask::plain(q), 9, 0).iter().map(|x| v.name(x.1)).collect::<Vec<_>>() };
    assert_eq!(learn(&list, &root, &[("way", 0), ("z.txt", 0), ("real", 0)]), 0, "nothing changed");
    check(&d, &list, "a way to another folder is a folder, and nobody goes in");
    // Both names are asked about, and Windows finds the file by either.
    d.go("quarterly plan.txt", "Quarterly PLAN.txt");
    assert_eq!(learn(&list, &root, &[("quarterly plan.txt", WENT), ("Quarterly PLAN.txt", CAME)]), 1);
    assert_eq!(name("quarterly"), ["Quarterly PLAN.txt"]);
    // Another folder gets the name within a moment.
    d.go("x", "was x");
    d.go("y", "x");
    // Nobody who searches has to wait while new folders are read.
    let reader = list.read().unwrap();
    let seen = deepen(&list, &root, ask(&root, [("x", CAME | WENT), ("y", WENT), ("was x", CAME)].map(|r| (r.0.to_string(), r.1))), true, &AtomicBool::new(false));
    drop(reader);
    list.write().unwrap().as_mut().unwrap().refresh_all(&seen);
    check(&d, &list, "what is in it now, not what was");
    assert!(list.read().unwrap().as_ref().unwrap().dir("x\\deep\\er").is_some());
    // The other kind under the same name.
    std::fs::remove_file(d.0.join("z.txt")).unwrap();
    d.put("z.txt/in it.txt");
    learn(&list, &root, &[("z.txt", 0)]);
    check(&d, &list, "a file became a folder");
    // It comes back from the disk with all that, and goes on from there.
    let f = d.0.with_extension("idx");
    list.read().unwrap().as_ref().unwrap().save(&f).unwrap();
    let list = RwLock::new(Volume::load(&f, &root));
    let _ = std::fs::remove_file(&f);
    check(&d, &list, "after it was stored");
    std::fs::remove_dir_all(d.0.join("x")).unwrap();
    learn(&list, &root, &[("x\\deep\\er\\new one.txt", WENT), ("x\\deep", WENT), ("x", WENT)]);
    check(&d, &list, "a folder went");
}
#[test]
fn what_windows_noted_meanwhile() {
    let d = Dir::new("noted");
    for f in ["same/a.txt", "x/old.txt", "y/deep/new.txt", "gone/b.txt", "far/c/d.txt", "node_modules/m.js", "small.txt"] { d.put(f); }
    let list = RwLock::new(Some(d.scan()));
    if list.read().unwrap().as_ref().unwrap().mark.0 == 0 { eprintln!("SKIPPED: this drive keeps no record of its changes"); return; }
    let stop = AtomicBool::new(false);
    let catch = |what: &str| {
        let (seen, mark) = missed(&list, &d.root(), &stop).expect("Windows can say what changed");
        let n = { let mut g = list.write().unwrap(); let v = g.as_mut().unwrap(); v.mark = mark; v.refresh_all(&seen) };
        check(&d, &list, what);
        n
    };
    assert_eq!(catch("nothing happened"), 0);
    std::fs::write(d.0.join("same/a.txt"), "longer").unwrap();
    d.go("x", "was x");
    d.go("y", "x");
    std::fs::remove_dir_all(d.0.join("gone")).unwrap();
    d.go("far/c", "same/c");
    d.go("small.txt", "SMALL.txt");
    d.put("node_modules/more.js");
    for i in 0..50 { d.put(&format!("made/{i}/of/it.txt")); }
    assert!(catch("all of it at once") > 0);
    assert!(all(list.read().unwrap().as_ref().unwrap()).iter().any(|n| n.contains("SMALL.txt")));
    // Emptied and made again with the same name.
    std::fs::remove_dir_all(d.0.join("made/7")).unwrap();
    std::fs::create_dir(d.0.join("made/7")).unwrap();
    catch("a new folder in the place of an old one");
    // Another record, or one that begins later, says nothing.
    for m in [(1, 1), (0, 0)] { list.write().unwrap().as_mut().unwrap().mark = m; assert!(missed(&list, &d.root(), &stop).is_none()); }
}
#[test]
fn the_listener_waits_for_a_drive_to_come_back() {
    let d = Dir::new("back");
    let at = d.0.join("drive");
    std::fs::create_dir(&at).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let p = at.clone();
    std::thread::spawn(move || walk::watch(&p, |c| tx.send(c).is_ok()));
    let wait = |ok: &dyn Fn(&Option<Vec<(String, u8)>>) -> bool, act: &dyn Fn()| { for _ in 0..100 { act(); while let Ok(c) = rx.recv_timeout(std::time::Duration::from_millis(100)) { if ok(&c) { return true; } } } false };
    let has = |n: &str| { let n = n.to_string(); move |c: &Option<Vec<(String, u8)>>| c.as_ref().is_some_and(|c| c.iter().any(|x| x.0 == n && x.1 & CAME != 0)) };
    let write = |n: &str| { let (at, n) = (at.clone(), n.to_string()); move || { let _ = std::fs::remove_file(at.join(&n)); let _ = std::fs::write(at.join(&n), "x"); } };
    assert!(wait(&has("one"), &write("one")));
    std::fs::remove_dir_all(&at).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    std::fs::create_dir(&at).unwrap();
    assert!(wait(&|c| c.is_none(), &|| {}), "it says that it can't know what happened meanwhile");
    assert!(wait(&has("two"), &write("two")), "and hears again");
}
#[test]
fn a_drive_that_is_to_be_taken_out_is_let_go() {
    let d = Dir::new("eject");
    let at = d.0.join("drive");
    std::fs::create_dir(&at).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let p = at.clone();
    std::thread::spawn(move || walk::watch(&p, |c| tx.send(c).is_ok()));
    let hears = || { for n in 0..20 { std::fs::write(at.join(format!("f{n}")), "x").unwrap(); if rx.recv_timeout(std::time::Duration::from_millis(100)).is_ok() { return true; } } false };
    assert!(hears());
    let on = walk::ears(&at);
    assert_eq!(on.len(), 1);
    let t = std::time::Instant::now();
    walk::let_go(on[0]);
    assert!(walk::ears(&at).is_empty() && t.elapsed().as_millis() < 900, "closed at once: {:?}", t.elapsed());
    while rx.recv_timeout(std::time::Duration::from_millis(50)).is_ok() {}
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(!hears() && walk::ears(&at).is_empty(), "and not opened again right away");
}
#[test]
fn only_links_and_what_is_not_here_stay_shut() {
    let asked = std::cell::Cell::new(0);
    let go = |attrs: u32, link: bool| walk::enters(attrs, || { asked.set(asked.get() + 1); link });
    assert!(go(0x10, true) && asked.get() == 0, "without the mark nobody is asked");
    assert!(go(0x410, false), "a folder that a cloud service keeps here");
    assert!(!go(0x410, true) && !go(0x40_0410, false) && !go(0x4_0410, false) && !go(0x1410, false) && !go(0x20, false));
}
#[test]
fn a_clock_set_wrong_pins_nothing() {
    let now = tide_core::now();
    let mut v = Volume::new("Z:\\");
    let d = v.add(NONE, New { name: "Papers", flags: DIR, size: 0, landed: now - 1000 });
    for i in 0..30 { v.add(d, New { name: &format!("letter {i}.pdf"), flags: 0, size: 10, landed: now - 60 * i }); }
    v.add(d, New { name: "letter z.pdf", flags: 0, size: 10, landed: now + 86_400 * 1500 });
    let first = |v: &Volume, q: &str| { let a = Ask::parse(q, now / 86_400 * 86_400, now); v.name(v.search(&a, 50, now)[0].1) };
    assert_eq!(first(&v, "pdfs this year"), "letter 0.pdf");
    assert_ne!(first(&v, "letter"), "letter z.pdf");
    assert_eq!(v.name(v.under(NONE, Group::All, 1)[0]), "letter 0.pdf");
    assert_eq!(tide_core::landed::find(&[&v], 14, 1, now)[0].name, "letter 0.pdf");
}
#[test]
fn sizes_follow_every_change() {
    let d = Dir::new("sums");
    for f in ["a/1.txt", "a/b/2.txt"] { d.put(f); }
    let mut v = d.scan();
    let sum = |v: &Volume| { let t = v.totals().of(v.dir("a").unwrap()); (t.bytes, t.files) };
    assert_eq!(sum(&v), (2, 2));
    std::fs::write(d.0.join("a/1.txt"), "12345").unwrap();
    v.refresh("a\\1.txt");
    assert_eq!(sum(&v), (6, 2));
    d.put("a/c/3.txt");
    v.refresh("a\\c");
    assert_eq!(sum(&v), (7, 3));
    std::fs::remove_dir_all(d.0.join("a/b")).unwrap();
    v.refresh("a\\b");
    assert_eq!(sum(&v), (6, 2));
}
/// Fifty thousand things in one folder, and many of them asked for at once.
#[test]
fn a_very_full_folder_costs_no_more() {
    let mut v = Volume::new("Z:\\");
    v.begin();
    let d = v.add(NONE, New { name: "all", flags: DIR, size: 0, landed: 1 });
    for i in 0..50_000 { v.add(d, New { name: &format!("Part {i:05}"), flags: DIR, size: 0, landed: 1 }); }
    v.holds(d, 50_000);
    v.finish();
    let t = std::time::Instant::now();
    for i in (0..50_000).step_by(2) { assert_eq!(v.dir(&format!("all\\part {i:05}")), Some(d + 1 + i)); }
    assert!(v.dir("all\\part").is_none() && v.dir("all\\zzz").is_none());
    assert!(t.elapsed().as_millis() < 400, "{:?}", t.elapsed());
}
#[test]
fn a_list_of_another_disk_or_another_time_is_not_taken() {
    let d = Dir::new("disk");
    let f = d.0.join("x.idx");
    let v = d.scan();
    v.save(&f).unwrap();
    let good = std::fs::read(&f).unwrap();
    assert!(Volume::load(&f, &d.root()).is_some() && Volume::load(&f, "Q:\\").is_none());
    let mut b = good.clone();
    b[48] ^= 1;
    std::fs::write(&f, &b).unwrap();
    assert!(Volume::load(&f, &d.root()).is_none(), "the number of the disk");
    // As 0.3 wrote it: five numbers, and its own sign at both ends.
    let old = [b"TIDEid03".as_slice(), &3u64.to_le_bytes(), &0u64.to_le_bytes(), &0u64.to_le_bytes(), &5u64.to_le_bytes(), &0u64.to_le_bytes(), b"Z:\\", b"TIDEid03"].concat();
    for b in [&old[..], &good[..good.len() - 1], &[good.as_slice(), b"x"].concat(), &good[..70], b""] { std::fs::write(&f, b).unwrap(); assert!(Volume::load(&f, "Z:\\").is_none() && Volume::load(&f, &d.root()).is_none()); }
    // Numbers larger than any file: nothing is set aside for them.
    for at in [8, 16, 24] { let mut b = good.clone(); b[at..at + 8].copy_from_slice(&(u64::MAX / 21).to_le_bytes()); std::fs::write(&f, &b).unwrap(); assert!(Volume::load(&f, &d.root()).is_none()); }
}
/// `cargo test --release --test list -- --ignored --nocapture`, with TIDE_TRY=a folder with many files
#[test]
#[ignore]
fn how_long_it_takes() {
    let root = std::env::var("TIDE_TRY").unwrap();
    let t = std::time::Instant::now();
    let v = walk::scan(&root, 4, &AtomicUsize::new(0), &AtomicBool::new(false)).unwrap();
    println!("read again: {} names in {:?}", v.len(), t.elapsed());
    let f = Path::new(&root).join("part 1").join("changed.txt");
    let list = RwLock::new(Some(v));
    std::fs::write(&f, "x").unwrap();
    let t = std::time::Instant::now();
    let (seen, _) = missed(&list, &root, &AtomicBool::new(false)).unwrap();
    println!("asked what changed: {} names looked at, {:?}, {} changes", seen.len(), t.elapsed(), list.write().unwrap().as_mut().unwrap().refresh_all(&seen));
    std::fs::remove_file(f).unwrap();
}
