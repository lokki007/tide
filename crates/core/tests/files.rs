//! Names, marks and rules, on real files in a folder of their own.
use std::path::{Path, PathBuf};
use std::sync::{atomic::AtomicBool, Mutex};
use tide_core::{dir::{self, Item}, kind::Kind, marks::*, rename::{dated, free, local, plan_all, Case, Old, Way}, rules::*};

struct Own(PathBuf);
impl Own { fn new(n: &str) -> Own { let d = std::env::temp_dir().join(format!("tide-files-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); Own(d) } fn put(&self, n: &str) -> PathBuf { let p = self.0.join(n); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(&p, n).unwrap(); p } }
impl Drop for Own { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
fn old(n: &str) -> Old { Old { folder: r"C:\x".into(), name: n.into(), ..Default::default() } }
fn named(v: &[Old], w: &Way) -> Vec<String> { plan_all(v, w).into_iter().map(|r| r.unwrap_or_else(|e| format!("! {e}"))).collect() }
fn with(s: &str) -> Way { Way { with: s.into(), ..Default::default() } }

#[test]
fn names_with_letters_numbers_and_dates() {
    let case = |c, n: &str| named(&[old(n)], &Way { case: c, ..Default::default() })[0].clone();
    assert_eq!(case(Case::Lower, "My FILE.JPG"), "my file.JPG", "the ending stays as it is");
    assert_eq!(case(Case::Upper, "straße.Tar"), "STRAßE.Tar");
    assert_eq!(case(Case::Title, "don't STOP me-now.txt"), "Don't Stop Me-Now.txt");
    assert_eq!(case(Case::Sentence, "  the END of it.md"), "The end of it.md");
    assert_eq!(case(Case::Keep, "aB.C"), "aB.C");
    assert_eq!(named(&[Old { dir: true, ..old("v1.DIR") }], &Way { case: Case::Lower, ..Default::default() }), ["v1.dir"], "a folder has no ending");
    assert_eq!(named(&[old("IMG a.JPG")], &Way { find: "img ".into(), with: "Trip ".into(), case: Case::Upper, ..Default::default() }), ["TRIP A.JPG"]);
    let v = [old("a.txt"), old("b.txt")];
    assert_eq!(named(&v, &Way { start: 9, ..with("x {n}") }), ["x 09.txt", "x 10.txt"]);
    assert_eq!(named(&v, &Way { start: 99, ..with("x") }), ["x 099.txt", "x 100.txt"]);
    assert_eq!(named(&v, &with("{n:007}")), ["007.txt", "008.txt"]);
    assert_eq!(named(&v, &with("{n:5}")), ["5.txt", "6.txt"]);
    assert_eq!(named(&v[..1], &Way { start: usize::MAX, ..with("x {n}") })[0], format!("x {}.txt", usize::MAX), "senseless numbers do no harm");
    // 2024-02-29 23:05:09
    let t = 1_709_247_909;
    assert_eq!(dated(t, "yyyy-mm-dd"), "2024-02-29");
    assert_eq!(dated(t, "d.mmm yy, hh.mm.ss"), "d.Feb 24, 23.05.09");
    assert_eq!(dated(t, "dd mmmm YYYY hhmi"), "29 February 2024 2305");
    assert_eq!((dated(0, "yyyy-mm-dd hh"), dated(u32::MAX, "yyyy-mm-dd")), ("1970-01-01 00".into(), "2106-02-07".into()));
    let v = [Old { changed: Some(t), taken: Some(86_400), ..old("a.jpg") }, Old { changed: Some(t), ..old("b.jpg") }];
    assert_eq!(named(&v, &with("{date} {name}")), ["2024-02-29 a.jpg", "2024-02-29 b.jpg"]);
    assert_eq!(named(&v, &with("{date}")), ["2024-02-29 01.jpg", "2024-02-29 02.jpg"], "one day for two files gets numbers");
    assert_eq!(named(&v, &with("{taken:dd.mm.} {name}")), ["02.01. a.jpg", "! Nothing in it says when it was taken"]);
    assert_eq!(named(&[old("{n}{date}.txt")], &with("{name} {what} {")), ["{n}{date} {what} {.txt"], "signs in old names, and signs that are none, are only letters");
    assert!(named(&v, &with("{date:hh:mm}"))[0].starts_with("! A name can't contain"));
    assert!(plan_all(&[], &with("{n}")).is_empty());
    let l = local(t);
    assert!(l.abs_diff(t) <= 15 * 3600 && l.abs_diff(t) % 900 == 0);
}
#[test]
fn a_free_name() {
    let have = |v: &'static [&'static str]| move |p: &Path| v.iter().any(|n| p.file_name().unwrap() == *n);
    let f = |n: &str, folder, v: &'static [&'static str]| free(Path::new(r"C:\x"), n, folder, &have(v)).file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(f("a.txt", false, &[]), "a.txt");
    assert_eq!(f("a.txt", false, &["a.txt", "a (2).txt"]), "a (3).txt");
    assert_eq!(f("v1.2", true, &["v1.2"]), "v1.2 (2)");
    assert_eq!(f(".gitignore", false, &[".gitignore"]), ".gitignore (2)");
}

#[test]
fn marks_are_written_and_read_again() {
    let d = Own::new("marks");
    let f = d.0.join("sub").join("marks.txt");
    let m = Mutex::new(Marks::load(&f));
    let (a, b, c) = (PathBuf::from(r"C:\Some\Ä File.txt"), PathBuf::from(r"C:\Some\100%25 tab.txt"), PathBuf::from(r"C:\Some"));
    {
        let mut m = m.lock().unwrap();
        assert!(m.star(&a, true) && m.tag(&a, " Red ", true) && m.tag(&a, "to do, \"x\"\n", true) && m.note(&a, "one\ntwo\t% %41\u{2028}x"));
        assert!(m.tag(&b, "RED", true) && m.colour("empty", 0x123456));
        assert!(m.set(&c, |m| { m.colour = Some(0xffaa00); m.glyph = Some('\u{E8B7}') }));
        assert!(!m.star(Path::new("not a whole path"), true));
        assert_eq!(m.get(Path::new("c:/some/ä file.TXT")).unwrap().tags, ["Red", "to do   x"], "capitals and slashes make no difference");
        assert_eq!(m.get(&b).unwrap().tags, ["Red"], "the way it was written first counts");
        assert_eq!(m.tags().iter().find(|t| t.name == "Red").unwrap().colour, 0xe08585);
    }
    save(&m).unwrap();
    let again = Marks::load(&f);
    let was = m.lock().unwrap();
    for p in [&a, &b, &c] { assert_eq!(was.get(p), again.get(p)); assert!(again.get(p).is_some()); }
    assert_eq!((again.tags(), again.get(&a).unwrap().note.as_str()), (was.tags(), "one\ntwo\t% %41\u{2028}x"));
    assert_eq!(std::fs::read_dir(f.parent().unwrap()).unwrap().count(), 1, "nothing half written stays");
    drop(was);
    // Taking everything away leaves nothing behind.
    { let mut m = m.lock().unwrap(); m.set(&a, |m| *m = Mark::default()); assert!(m.get(&a).is_none() && m.len() == 2); }
    assert!(!std::fs::read_to_string(&f).unwrap().is_empty());
}
#[test]
fn a_file_of_marks_from_elsewhere() {
    let d = Own::new("strange");
    let f = d.0.join("marks.txt");
    // A newer version wrote things this one does not know: they stay.
    std::fs::write(&f, "tide-marks 9\nview=C:\\x\tbig\nat=C:\\a.txt\tstar\tshape=round\tnote=hi\nat=C:\\b.txt\tshape=square\nat=relative\tstar\nat=\nat=C:\\c.txt\tcolour=zz\tid=q:1\tgone=-1\tglyph=ffffffff\tstar\nrubbish\n").unwrap();
    let m = Mutex::new(Marks::load(&f));
    { let mut m = m.lock().unwrap(); assert!(m.get(Path::new(r"C:\a.txt")).unwrap().star && m.get(Path::new(r"C:\b.txt")).is_none() && m.get(Path::new(r"C:\c.txt")).unwrap().glyph.is_none()); m.note(Path::new(r"C:\a.txt"), "ho"); }
    save(&m).unwrap();
    let t = std::fs::read_to_string(&f).unwrap();
    for w in ["tide-marks 9\n", "view=C:\\x\tbig", "shape=round", "at=C:\\b.txt\tshape=square", "note=ho"] { assert!(t.contains(w), "{w} in {t}"); }
    // No such file at all: it is kept, not written over.
    for (n, junk) in [b"\xff\xfe\0\0 something else".to_vec(), (0..200_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect()].into_iter().enumerate() {
        std::fs::write(&f, &junk).unwrap();
        let m = Mutex::new(Marks::load(&f));
        assert!(m.lock().unwrap().is_empty());
        m.lock().unwrap().star(Path::new(r"C:\new.txt"), true);
        save(&m).unwrap();
        assert!(Marks::load(&f).get(Path::new(r"C:\new.txt")).is_some());
        assert_eq!(std::fs::read(d.0.join(if n == 0 { "marks-not-read.txt" } else { "marks-not-read (2).txt" })).unwrap(), junk);
    }
    // Cut off anywhere, and every letter swapped for another: read what is left, never fall over.
    let whole = "tide-marks 1\ntag=e08585\tred\nat=C:\\Ä.txt\tstar\ttag=red\tid=1f:a\tgone=5\tnote=%C3%\n".as_bytes();
    for i in 0..whole.len() { std::fs::write(&f, &whole[..i]).unwrap(); let _ = Marks::load(&f).with(|_| true); for c in [0u8, b'\t', b'%', 0xff] { let mut w = whole.to_vec(); w[i] = c; std::fs::write(&f, w).unwrap(); let _ = Marks::load(&f).with(|_| true); } }
}
#[test]
fn marks_go_along() {
    let mut m = Marks::default();
    let p = |s: &str| PathBuf::from(format!(r"C:\{s}"));
    for f in ["d", r"d\one", r"d\e\two", "d2", "d e", "x", "y"] { m.note(&p(f), f); }
    let note = |m: &Marks, f: &str| m.get(&p(f)).map(|m| m.note.clone()).unwrap_or_default();
    m.moved(&[(p("D"), Some(p(r"new\f")))], 100);
    assert_eq!((note(&m, r"new\f\e\two"), note(&m, r"new\f"), note(&m, "d2"), note(&m, "d e"), note(&m, r"d\one")), (r"d\e\two".into(), "d".into(), "d2".into(), "d e".into(), String::new()), "everything below, and no neighbour");
    m.moved(&[(p("x"), Some(p("y"))), (p("y"), Some(p("x")))], 100);
    assert_eq!((note(&m, "x"), note(&m, "y")), ("y".into(), "x".into()), "two change places");
    m.moved(&[(p("x"), Some(p("X")))], 100);
    assert_eq!(m.with(|m| m.note == "y"), [p("X")], "only a capital changes");
    m.moved(&[(p(r"new\f"), None)], 100);
    assert!(note(&m, r"new\f\one").is_empty() && m.with(|_| true).len() == 4);
    m.came(&[p(r"new\f")]);
    assert_eq!(note(&m, r"new\f\e\two"), r"d\e\two", "back from the bin");
    // Another file with the name of a deleted one starts with nothing.
    m.moved(&[(p("d2"), None)], 100);
    m.star(&p("d2"), true);
    assert!(note(&m, "d2").is_empty());
    m.tag(&p("d2"), "a", true); m.tag(&p("X"), "b", true); m.tag(&p("X"), "a", true);
    assert!(m.rename_tag("A", "B"));
    assert_eq!((m.get(&p("X")).unwrap().tags.len(), m.get(&p("d2")).unwrap().tags.clone(), m.tags().len()), (1, vec!["B".to_string()], 1), "two tags become one");
    assert_eq!(m.drop_tag("b").len(), 2);
    assert!(m.tags().is_empty() && m.with(|m| !m.tags.is_empty()).is_empty());
    m.moved(&[(PathBuf::from("C:\\"), Some(PathBuf::from("D:\\")))], 1);
    assert!(m.get(Path::new(r"D:\X")).is_some(), "a whole drive");
}
#[test]
fn marks_are_found_again() {
    let d = Own::new("heal");
    let stop = AtomicBool::new(false);
    let f = |n: &str| d.put(n);
    let (a, b, c, saved, gone) = (f("a.txt"), f(r"in\b.txt"), f(r"in\c.txt"), f("saved.txt"), f("gone.txt"));
    let m = Mutex::new(Marks::load(&d.0.join("marks.txt")));
    let far = [PathBuf::from(r"\\no-such-pc-here\x\y.txt"), PathBuf::from(r"B:\not\there.txt")];
    for p in [&a, &b, &c, &saved, &gone].into_iter().chain(&far) { let n = p.display().to_string(); m.lock().unwrap().note(p, &n); }
    let t = std::time::Instant::now();
    assert!(heal(&m, 1000, &stop).is_empty() && t.elapsed().as_secs() < 2, "nothing moved, and nobody far away was asked");
    save(&m).unwrap();
    // While nobody looked.
    std::fs::rename(&a, d.0.join("other.txt")).unwrap();
    std::fs::rename(d.0.join("in"), d.0.join("out")).unwrap();
    std::fs::remove_file(&gone).unwrap();
    std::fs::remove_file(&saved).unwrap();
    std::fs::write(&saved, "saved as a new file").unwrap();
    let m = Mutex::new(Marks::load(&d.0.join("marks.txt")));
    let mut v = heal(&m, 2000, &stop);
    v.sort();
    let at = |p: &Path| m.lock().unwrap().get(p).map(|m| m.note.clone());
    assert_eq!(v.len(), 4, "{v:?}");
    assert_eq!((at(&d.0.join("other.txt")), at(&d.0.join(r"out\b.txt")), at(&a), at(&gone)), (Some(a.display().to_string()), Some(b.display().to_string()), None, None));
    assert_eq!(at(&saved), Some(saved.display().to_string()), "saved by writing it anew: the marks stay with the name");
    assert!(far.iter().all(|p| at(p).is_some()), "what can't be reached is not taken for deleted");
    // A different file with the name of the deleted one does not get its marks, and after 60 days they are forgotten.
    std::fs::write(&gone, "new").unwrap();
    assert!(heal(&m, 3000, &stop).is_empty() && at(&gone).is_none());
    let n = m.lock().unwrap().len();
    heal(&m, 2000 + KEPT, &stop);
    assert_eq!(m.lock().unwrap().len(), n - 1);
}
#[test]
fn many_marks_are_quick() {
    let d = Own::new("quick");
    let m = Mutex::new(Marks::load(&d.0.join("marks.txt")));
    let p = |i: usize| PathBuf::from(format!(r"C:\Pictures\Year {}\Trip {}\IMG_{i:06}.jpg", i % 20, i % 700));
    { let mut m = m.lock().unwrap(); for i in 0..100_000 { m.set(&p(i), |m| { m.star = i % 3 == 0; m.tags = vec![["red", "blue", "later"][i % 3].into()]; }); } }
    let t = std::time::Instant::now();
    save(&m).unwrap();
    let saved = t.elapsed();
    let t = std::time::Instant::now();
    let again = Marks::load(&d.0.join("marks.txt"));
    let read = t.elapsed();
    assert_eq!(again.len(), 100_000);
    let t = std::time::Instant::now();
    for i in 0..1000 { assert!(again.get(&p(i * 97)).is_some()); }
    let got = t.elapsed();
    let t = std::time::Instant::now();
    m.lock().unwrap().moved(&(0..1000).map(|i| (p(i), Some(PathBuf::from(format!(r"D:\new\{i}.jpg"))))).collect::<Vec<_>>(), 5);
    println!("100 000 marks: save {saved:?}, read {read:?}, 1000 looks {got:?}, 1000 moves {:?}", t.elapsed());
    assert!(saved.as_secs() < 5 && read.as_secs() < 5 && t.elapsed().as_secs() < 3);
}

fn item(p: &Path) -> Item { Item::at(p.into()).unwrap() }
#[test]
fn patterns() {
    for (p, n, y) in [("*.psd", "a.PSD", true), ("*.psd", "a.psd.txt", false), ("IMG_????.jpg", "img_0001.jpg", true), ("IMG_????.jpg", "img_001.jpg", false), ("invoice", "My Invoice 3.pdf", true), ("*", "", true), ("?", "", false), ("a*b*c", "a-b-b-c", true), ("**", "x", true), ("*ä?", "xÄy", true), ("", "x", true)] { assert_eq!(like(p, n), y, "{p} {n}"); }
    let t = std::time::Instant::now();
    assert!(!like(&format!("{}b", "*a".repeat(100)), &"a".repeat(255)));
    assert!(t.elapsed().as_millis() < 200, "a nasty pattern takes no time");
}
#[test]
fn rules_move_only_what_they_should() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = Own::new("rules");
    for n in ["one.pdf", "two.pdf", "small.pdf", "IMG_1.jpg", "half.zip", "half.zip.part", "x.crdownload", "used.pdf", "written.pdf", r"deep\in.pdf", "desktop.ini"] { d.put(n); }
    std::fs::write(d.0.join("two.pdf"), vec![0; 5000]).unwrap();
    std::fs::write(d.0.join("one.pdf"), vec![0; 5000]).unwrap();
    d.put(r"Papers\one.pdf");
    std::process::Command::new("attrib").arg("+h").arg(d.0.join("desktop.ini")).status().unwrap();
    // One program reads this without letting it be moved, another writes and would allow it.
    let _used = std::fs::OpenOptions::new().read(true).share_mode(1).open(d.0.join("used.pdf")).unwrap();
    let _written = std::fs::OpenOptions::new().append(true).share_mode(7).open(d.0.join("written.pdf")).unwrap();
    for n in ["used.pdf", "written.pdf"] { assert!(dir::here(&d.0.join(n))); }
    let items = dir::list(&d.0).unwrap();
    let r = |name: &str, kind, bigger, to: &str| Rule { on: true, folder: d.0.clone(), name: name.into(), kind, bigger, smaller: None, to: d.0.join(to) };
    let short = |v: Vec<(PathBuf, PathBuf, usize)>| { let mut v: Vec<_> = v.into_iter().map(|(a, b, n)| format!("{} > {} {n}", a.strip_prefix(&d.0).unwrap().display(), b.strip_prefix(&d.0).unwrap().display())).collect(); v.sort(); v };
    let rules = [Rule { on: false, ..r("*", None, None, "Off") }, r("", Some(Kind::Pdf), Some(100), "Papers"), r("img_*; *.png", None, None, "Shots"), r("*", None, None, "Rest")];
    assert_eq!(short(plan(&rules, &items)), [r"IMG_1.jpg > Shots\IMG_1.jpg 2", r"one.pdf > Papers\one (2).pdf 1", r"small.pdf > Rest\small.pdf 3", r"two.pdf > Papers\two.pdf 1"], "the first that fits, a new name when one is taken, nothing half, hidden or in use");
    // What a rule put somewhere is not moved on, so nothing goes round.
    let round = [r("", None, None, "Papers"), Rule { folder: d.0.join("Papers"), to: d.0.clone(), ..r("", None, None, "x") }];
    assert!(plan(&round, &dir::list(&d.0.join("Papers")).unwrap()).is_empty() && plan(&round, &items).is_empty());
    assert!(trouble(&round, 0).is_some() && trouble(&round[..1], 0).is_none() && trouble(&[Rule::default()], 0).is_some() && trouble(&round, 9).is_none());
    // A file where the folder should be, a place that is no whole path, the same place.
    d.put("Shut");
    for to in [d.0.join("Shut"), PathBuf::from("Papers"), PathBuf::new(), d.0.clone()] { assert!(plan(&[Rule { to: to.clone(), ..r("", None, None, "x") }], &items).is_empty(), "{to:?}"); }
    // Two of one name from two folders never meet.
    let two = [item(&d.0.join("one.pdf")), item(&d.0.join(r"deep\in.pdf"))];
    let v = plan(&[r("", None, None, "Q"), Rule { folder: d.0.join("deep"), ..r("", None, None, "Q") }], &[two[0].clone(), Item { name: "one.pdf".into(), ..two[1].clone() }]);
    assert_eq!(v.iter().map(|x| x.1.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>(), ["one.pdf", "one (2).pdf"]);
}
#[test]
fn sorted_by_kind() {
    let d = Own::new("kinds");
    for n in ["a.png", "b.mp4", "c.docx", "d.mp3", "e.exe", "f.zip", "g.weird", "h.pdf", r"Pictures\old.png", "Zips"] { d.put(n); }
    let mut v: Vec<_> = by_kind(&dir::list(&d.0).unwrap()).into_iter().map(|(a, b, n)| { assert_eq!(b.parent().unwrap(), d.0.join(NAMES[n])); (a.file_name().unwrap().to_string_lossy().into_owned(), NAMES[n]) }).collect();
    v.sort();
    assert_eq!(v, [("Zips".into(), "Other"), ("a.png".into(), "Pictures"), ("b.mp4".into(), "Videos"), ("c.docx".into(), "Documents"), ("d.mp3".into(), "Music"), ("e.exe".into(), "Programs"), ("g.weird".into(), "Other"), ("h.pdf".to_string(), "Documents")], "f.zip stays: a file is called like its folder");
}
