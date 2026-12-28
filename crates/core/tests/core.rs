use tide_core::{ask::Ask, clear, dir::*, index::*, kind, paths::*, projects, walk};
use std::path::PathBuf;
use std::sync::atomic::*;

fn vol() -> Volume {
    let mut v = Volume::new("Z:\\");
    let d = |v: &mut Volume, p, n: &str| v.add(p, New { name: n, flags: flags_for(n, true, 0), size: 0, landed: 1000 });
    let f = |v: &mut Volume, p, n: &str| v.add(p, New { name: n, flags: 0, size: 5, landed: 1000 });
    let a = d(&mut v, NONE, "House Work");
    let b = d(&mut v, a, "Nora");
    f(&mut v, b, "Year In Review.pdf");
    f(&mut v, b, "review-notes.md");
    let w = d(&mut v, NONE, "Windows");
    f(&mut v, w, "review.dll");
    f(&mut v, a, "Резюме Анна.docx");
    f(&mut v, a, "İstanbul ẞtraße.txt");
    v
}
fn names(v: &Volume, q: &[&str]) -> Vec<String> {
    v.search(&Ask::plain(&q.join(" ")), 10, 2000).into_iter().map(|(_, i)| v.name(i)).collect()
}
#[test]
fn names_come_back_exactly() {
    let v = vol();
    let all: Vec<String> = (0..v.len() as u32).map(|i| v.name(i)).collect();
    assert!(all.contains(&"Резюме Анна.docx".into()) && all.contains(&"İstanbul ẞtraße.txt".into()) && all.contains(&"Year In Review.pdf".into()));
}
#[test]
fn search_finds_and_ranks() {
    let v = vol();
    let r = names(&v, &["review"]);
    assert_eq!(r.len(), 3);
    assert_eq!(r[2], "review.dll", "system files come last");
    assert_eq!(names(&v, &["РЕЗЮМЕ"]), ["Резюме Анна.docx"]);
    assert_eq!(names(&v, &["nora", "pdf"]), ["Year In Review.pdf"], "a word may name a folder above");
    assert!(names(&v, &["pdfreview"]).is_empty(), "a match may not run into the next name");
    assert!(names(&v, &["zzz"]).is_empty());
}
#[test]
fn survives_disk_and_damage() {
    let t = std::env::temp_dir().join(format!("tide-{}.idx", std::process::id()));
    let v = vol();
    v.save(&t).unwrap();
    let w = Volume::load(&t, &vol().root).unwrap();
    assert_eq!(names(&v, &["review"]), names(&w, &["review"]));
    assert_eq!(w.dir("house work\\NORA"), v.dir("House Work\\Nora"));
    let b = std::fs::read(&t).unwrap();
    for cut in [0, 7, 8, 40, b.len() / 2, b.len() - 1] { std::fs::write(&t, &b[..cut]).unwrap(); assert!(Volume::load(&t, &vol().root).is_none(), "cut at {cut}"); }
    std::fs::remove_file(t).unwrap();
}
#[test]
fn reads_pasted_paths() {
    let p = |s: &str| read(s).map(|p| p.to_string_lossy().into_owned());
    for (s, w) in [(r#""G:\Field-Notes""#, r"G:\Field-Notes"), ("G:/boat/core/", r"G:\boat\core"), ("/g/boat/core", r"G:\boat\core"), ("/mnt/c/Users", r"C:\Users"), ("file:///G:/a%20b/c.md", r"G:\a b\c.md"), (r"G:\a\b.ts:120:8", r"G:\a\b.ts"), ("[x](/G:/a/b.ts:12)", r"G:\a\b.ts"), ("G:", r"G:\"), ("G:\\", r"G:\"), ("`G:\\x`.", r"G:\x"), ("cd G:\\x", r"G:\x"), (r"\\nas\share\x", r"\\nas\share\x")] {
        let s2 = s.trim_end_matches("`.").to_string();
        assert_eq!(p(if s.ends_with("`.") { &s2 } else { s }).as_deref(), Some(w), "{s}");
    }
    for s in ["review", "", " ", "a", "12:30", "http://x.com/a", "50%", "%nope%"] { assert_eq!(p(s), None, "{s}"); }
    // Nothing about this PC gets into the address of another one, however the slashes are written.
    for s in [r"\\evil\%USERNAME%", r"/\evil\%USERNAME%", r"\/evil\%USERNAME%", "//evil/%USERNAME%", "file:%5C%5Cevil%5C%25USERNAME%25"] { assert!(p(s).is_none_or(|t| t.contains("%USERNAME%")), "{s}: {:?}", p(s)); }
}
#[test]
fn natural_order_and_words() {
    let mut v = vec!["file 10", "File 9", "file 09b", "alpha", "file"];
    v.sort_by(|a, b| natural(a, b));
    assert_eq!(v, ["alpha", "file", "File 9", "file 09b", "file 10"]);
    assert_eq!(size_words(999), "999 B");
    assert_eq!(size_words(1536), "1.5 KB");
    assert_eq!(kind::ext(".gitignore"), "");
    assert_eq!(projects::home_of("gitdir: G:/boat/.git/worktrees/x\n"), Some(PathBuf::from(r"G:\boat")));
    assert_eq!(projects::home_of("gitdir: ../.git/modules/x"), None);
}
#[test]
fn walks_and_follows_a_real_folder() {
    let root = std::env::temp_dir().join(format!("tide-walk-{}", std::process::id()));
    std::fs::create_dir_all(root.join("a/node_modules/deep")).unwrap();
    std::fs::create_dir_all(root.join("a/old/dial/ext")).unwrap();
    std::fs::write(root.join("a/One.txt"), "x").unwrap();
    let r = root.to_string_lossy().into_owned();
    let mut v = walk::scan(&r, 4, &AtomicUsize::new(0), &AtomicBool::new(false)).unwrap();
    assert!(v.dir("a\\node_modules").is_some() && v.dir("a\\node_modules\\deep").is_none());
    assert_eq!(names(&v, &["one"]), ["One.txt"]);
    assert_eq!(locate(&root.join("dial/ext"), &[&v]), Found::Moved(root.join("a\\old\\dial\\ext")));
    assert_eq!(locate(&root.join("nothing-like-it-9q"), &[&v]), Found::Gone);
    std::fs::rename(root.join("a/One.txt"), root.join("a/Two.txt")).unwrap();
    assert!(v.refresh("a\\One.txt") && v.refresh("a\\Two.txt"));
    assert!(names(&v, &["one"]).is_empty());
    assert_eq!(names(&v, &["two"]), ["Two.txt"]);
    std::fs::rename(root.join("a/old"), root.join("moved")).unwrap();
    v.refresh("a\\old");
    v.refresh("moved");
    assert!(v.dir("moved\\dial\\ext").is_some());
    assert_eq!(names(&v, &["dial"]).len(), 1);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn understands_plain_words() {
    let speech = |q: &str, m| Some(Ask::parse(q, m, m)).filter(|a| !a.heard.is_empty());
    let m = 10_000 * 86_400;
    let a = speech("the signed PDF from last week", m).unwrap();
    assert_eq!((a.words, a.kind, a.since), (vec!["signed".to_string()], Some(kind::Kind::Pdf), m - 13 * 86_400));
    let a = speech("videos today", m).unwrap();
    assert!(a.words.is_empty() && a.kind == Some(kind::Kind::Video) && a.since == m);
    for q in ["music", "video", "week plan", "review notes"] { assert_eq!(speech(q, m), None, "{q}"); }
}
#[test]
fn twins_only_when_every_byte_matches() {
    let d = std::env::temp_dir().join(format!("tide-twins-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let big = vec![7u8; 600_000];
    let mut other = big.clone();
    *other.last_mut().unwrap() = 8;
    for (n, b) in [("a.bin", &big), ("b.bin", &big), ("c.bin", &other)] { std::fs::write(d.join(n), b).unwrap(); }
    let t = clear::twins(&[d.clone()]);
    assert_eq!(t.len(), 1);
    assert!(t[0].name != "c.bin");
    // Remembered, but not longer than it is true.
    assert_eq!(clear::twins(&[d.clone()]).len(), 1);
    std::fs::write(d.join("b.bin"), &other).unwrap();
    let t = clear::twins(&[d.clone()]);
    assert!(t.len() == 1 && t[0].name != "a.bin", "{t:?}");
    // What some program keeps beside the content would be lost with "the copy".
    std::fs::write(d.join("b.bin"), &big).unwrap();
    assert_eq!(clear::twins(&[d.clone()]).len(), 1);
    std::fs::write(d.join("b.bin:colours"), "red").unwrap();
    std::fs::File::options().write(true).open(d.join("b.bin")).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(9)).unwrap();
    assert!(clear::twins(&[d.clone()]).is_empty());
    std::fs::write(d.join("a.bin:Zone.Identifier"), "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://www.example.com/x/a.bin\r\n").unwrap();
    assert_eq!(clear::source(&d.join("a.bin")).as_deref(), Some("example.com"));
    assert_eq!(clear::source(&d.join("b.bin")), None);
    std::fs::remove_dir_all(d).unwrap();
}
fn learn(v: Volume, root: &str, rels: &[&str]) -> Volume {
    let list = std::sync::RwLock::new(Some(v));
    let seen = deepen(&list, root, tide_core::index::ask(root, rels.iter().map(|r| (r.to_string(), CAME))), true, &AtomicBool::new(false));
    let mut v = list.into_inner().unwrap().unwrap();
    v.refresh_all(&seen);
    v
}
#[test]
fn new_capitals_make_no_second_file() {
    let root = std::env::temp_dir().join(format!("tide-capitals-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("Report.txt"), "x").unwrap();
    let r = root.to_string_lossy().into_owned();
    // Windows tells of both names, and the disk finds the file under either of them.
    for order in [["report.TXT", "Report.txt"], ["Report.txt", "report.TXT"]] {
        let v = learn(Volume::new(&r), &r, &order);
        let names: Vec<String> = (0..v.len() as u32).filter(|&i| v.path(i).extension().is_some()).map(|i| v.name(i).to_string()).collect();
        assert_eq!(names, ["Report.txt"], "{order:?}");
    }
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn many_changes_at_once() {
    let root = std::env::temp_dir().join(format!("tide-many-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let r = root.to_string_lossy().into_owned();
    let mut v = walk::scan(&r, 2, &AtomicUsize::new(0), &AtomicBool::new(false)).unwrap();
    std::fs::create_dir_all(root.join("new/sub")).unwrap();
    std::fs::write(root.join("new/sub/kept.pdf"), "x").unwrap();
    std::fs::write(root.join("new/kept2.pdf"), "x").unwrap();
    // A new folder is read whole, and its parts are reported as well: nothing may appear twice.
    let all = ["new\\sub\\kept.pdf", "new\\sub", "new", "new\\kept2.pdf"];
    v = learn(v, &r, &all);
    v = learn(v, &r, &all);
    assert_eq!(names(&v, &["kept"]).len(), 2);
    std::fs::remove_file(root.join("new/kept2.pdf")).unwrap();
    v = learn(v, &r, &all);
    assert_eq!(names(&v, &["kept"]), ["kept.pdf"]);
    std::fs::remove_dir_all(root.join("new")).unwrap();
    v = learn(v, &r, &all);
    assert!(names(&v, &["kept"]).is_empty());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn working_copies_never_fill_what_landed() {
    let root = std::env::temp_dir().join(format!("tide-landed-{}", std::process::id()));
    for d in ["app/.git", "copy/img", "app/img", "loose/6c42264d-a3d3-45aa-9654-12c4bfb56e02", "part/img"] { std::fs::create_dir_all(root.join(d)).unwrap(); }
    std::fs::write(root.join("copy/.git"), format!("gitdir: {}/app/.git/worktrees/copy", root.display())).unwrap();
    std::fs::write(root.join("part/.git"), "gitdir: ../app/.git/modules/part").unwrap();
    for f in ["copy/img/a.png", "copy/b.pdf", "app/img/c.png", "app/d.pdf", "loose/6c42264d-a3d3-45aa-9654-12c4bfb56e02/e.pdf", "part/img/f.png", "loose/AGENTS.md"] { std::fs::write(root.join(f), "x").unwrap(); }
    let mut v = Volume::new(&root.to_string_lossy());
    for d in ["app", "copy", "loose", "part"] { v.refresh(d); }
    // `.git` itself is only listed, never read.
    let l = tide_core::landed::find(&[&v], 1, 50, tide_core::now());
    let mut notes: Vec<&str> = l.iter().map(|i| i.note.as_str()).collect();
    notes.sort();
    assert_eq!(notes, ["app, 1 more", "loose", "part"]);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn a_saved_drive_still_follows_changes() {
    let root = std::env::temp_dir().join(format!("tide-again-{}", std::process::id()));
    std::fs::create_dir_all(root.join("one/two")).unwrap();
    std::fs::create_dir_all(root.join("AppData/x/Cache/deep")).unwrap();
    std::fs::create_dir_all(root.join("mine/cache/deep")).unwrap();
    std::fs::write(root.join("one/two/first.txt"), "x").unwrap();
    let r = root.to_string_lossy().into_owned();
    let mut v = walk::scan(&r, 3, &AtomicUsize::new(0), &AtomicBool::new(false)).unwrap();
    assert!(v.dir("appdata\\x\\cache").is_some() && v.dir("appdata\\x\\cache\\deep").is_none() && v.dir("mine\\cache\\deep").is_some());
    std::fs::write(root.join("one/two/later.txt"), "x").unwrap();
    v.refresh("one\\two\\later.txt");
    let f = root.join("t.idx");
    v.save(&f).unwrap();
    let mut v = Volume::load(&f, &r).unwrap();
    for n in ["first", "later"] {
        std::fs::write(root.join(format!("one/two/{n}.txt")), "longer").unwrap();
        v.refresh(&format!("one\\two\\{n}.txt"));
        let h = v.search(&Ask::plain(n), 9, 2000);
        assert_eq!((h.len(), v.size(h[0].1)), (1, 6), "{n}");
        std::fs::remove_file(root.join(format!("one/two/{n}.txt"))).unwrap();
        v.refresh(&format!("one\\two\\{n}.txt"));
        assert!(names(&v, &[n]).is_empty(), "{n}");
    }
    // The folder's own date changes all the time and must not lose track of what is in it.
    v.refresh("one\\two");
    assert!(v.dir("one\\two").is_some());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn a_project_shows_its_newest_work_from_every_copy() {
    let mut v = Volume::new("Z:\\");
    let d = |v: &mut Volume, p, n: &str| v.add(p, New { name: n, flags: flags_for(n, true, 0), size: 0, landed: 1 });
    let f = |v: &mut Volume, p, n: &str, t| v.add(p, New { name: n, flags: 0, size: 5, landed: t });
    let app = d(&mut v, NONE, "App");
    d(&mut v, app, ".git");
    f(&mut v, app, "old.rs", 100);
    f(&mut v, app, "Main.rs", 5000);
    f(&mut v, app, "Cargo.lock", 9000);
    let out = d(&mut v, app, "node_modules");
    f(&mut v, out, "built.js", 9000);
    let copy = d(&mut v, NONE, "App-fix");
    f(&mut v, copy, ".git", 6000);
    f(&mut v, copy, "old.rs", 6010);
    f(&mut v, copy, "fixed.rs", 8000);
    // Another repository inside it is a project of its own.
    let sub = d(&mut v, app, "Other");
    d(&mut v, sub, ".git");
    f(&mut v, sub, "theirs.rs", 9000);
    let p = projects::Project { name: "App".into(), path: "Z:\\App".into(), touched: 0, copies: vec!["Z:\\App-fix".into()] };
    let got = &projects::newest(&[&v], &[p], 5, 10_000)[0];
    let got: Vec<(&str, &str)> = got.iter().map(|i| (i.name.as_str(), i.note.as_str())).collect();
    assert_eq!(got, [("fixed.rs", "App-fix"), ("Main.rs", ""), ("old.rs", "")]);
}
/// The index is only a file: whatever stands in it, the program goes on.
#[test]
fn a_changed_index_never_breaks_anything() {
    let t = std::env::temp_dir().join(format!("tide-fuzz-{}.idx", std::process::id()));
    vol().save(&t).unwrap();
    let good = std::fs::read(&t).unwrap();
    let mut s = 88172645463325252u64;
    let mut next = |n: usize| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s % n as u64) as usize };
    let mut taken = 0;
    for _ in 0..1200 {
        let mut b = good.clone();
        for _ in 0..1 + next(3) { let i = next(b.len()); b[i] = next(256) as u8; }
        std::fs::write(&t, &b).unwrap();
        // Either it is refused, or everything that is asked of it has an answer.
        if let Some(v) = Volume::load(&t, &vol().root) {
            taken += 1;
            names(&v, &["review"]);
            v.dir("House Work\\Nora");
            for i in 0..v.len() as u32 { v.path(i); v.alive(i); v.under(i, kind::Group::All, 50); }
            projects::find(&[&v]);
            learn(v, r"C:\", &[r"House Work\x.txt"]);
        }
    }
    std::fs::remove_file(t).unwrap();
    assert!(taken > 0, "some changes are harmless and must get through");
}
#[test]
fn many_new_names_at_once() {
    use tide_core::rename::*;
    let f = |v: &[&str]| v.iter().map(|s| ("C:\\x".to_string(), s.to_string(), false)).collect::<Vec<_>>();
    let plan = |names: &[(String, String, bool)], find: &str, with: &str| {
        let old: Vec<Old> = names.iter().map(|(f, n, d)| Old { folder: f.clone(), name: n.clone(), dir: *d, ..Default::default() }).collect();
        plan_all(&old, &Way { find: find.into(), with: with.into(), ..Default::default() })
    };
    let all = |v: Vec<Result<String, String>>| v.into_iter().map(|r| r.unwrap_or_else(|_| "-".into())).collect::<Vec<_>>();
    assert_eq!(all(plan(&f(&["a.txt", "b.JPG"]), "", "trip {n}")), ["trip 01.txt", "trip 02.JPG"]);
    assert_eq!(all(plan(&f(&["a.txt", "b.jpg"]), "", "trip")), ["trip 01.txt", "trip 02.jpg"], "one name for two files gets numbers");
    assert_eq!(all(plan(&f(&["a{n}.txt"]), "", "{name} old")), ["a{n} old.txt"], "signs in an old name are only letters");
    assert_eq!(all(plan(&f(&["IMG_1.png", "img_2.png"]), "img_", "Photo ")), ["Photo 1.png", "Photo 2.png"]);
    assert_eq!(all(plan(&f(&["a1.txt", "a2.txt"]), "a1", "a2")), ["-", "-"], "two files can't share a name");
    assert_eq!(all(plan(&[("C:\\a".into(), "one.pdf".into(), false), ("C:\\b".into(), "one.pdf".into(), false)], "one", "uno")), ["uno.pdf", "uno.pdf"], "two folders may both have one");
    for bad in ["..\\up", "a/b", "c:x", "NUL", "com1.txt", "a\nb"] { assert!(plan(&f(&["x"]), "", bad)[0].is_err(), "{bad}"); }
    // Names that change places go through a third one, and nobody is ever written over on the way.
    let long = "n".repeat(250);
    for (names, end) in [(vec![("a", "b"), ("b", "A"), ("c", "d")], vec!["b", "A", "d"]), (vec![("a", "b"), ("b", "c"), ("c", "e")], vec!["b", "c", "e"]), (vec![("c", "a"), ("a", "b"), ("b", "c"), ("x", "X")], vec!["a", "b", "c", "X"]), (vec![(long.as_str(), "s"), ("s", long.as_str())], vec!["s", long.as_str()])] {
        let m: Vec<(PathBuf, PathBuf)> = names.iter().map(|(x, y)| (x.into(), y.into())).collect();
        let mut disk: Vec<PathBuf> = m.iter().map(|m| m.0.clone()).collect();
        for (x, y) in steps(&m) {
            assert!(y.as_os_str().len() <= 255 && !disk.iter().any(|d| d.to_string_lossy().to_lowercase() == y.to_string_lossy().to_lowercase() && *d != x), "{y:?} was taken");
            let i = disk.iter().position(|d| *d == x).unwrap();
            disk[i] = y;
        }
        assert_eq!(disk, end.iter().map(PathBuf::from).collect::<Vec<_>>());
    }
    // A folder and what lies in it: the file ends up under the folder's new name, and is told first.
    let m: Vec<(PathBuf, PathBuf)> = vec![("C:\\x".into(), "C:\\y".into()), ("C:\\x\\a".into(), "C:\\x\\b".into())];
    assert_eq!(settled(&m), [(PathBuf::from("C:\\x\\a"), PathBuf::from("C:\\y\\b")), ("C:\\x".into(), "C:\\y".into())]);
    assert_eq!(steps(&[("a".into(), "A".into())]).len(), 1, "only a capital changes");
}
#[test]
fn search_can_be_narrowed() {
    let v = vol();
    let ask = |g, w: Option<&str>| { let mut a = Ask::plain("review"); a.group = g; a.within = w.map(|w| PathBuf::from(format!("{}{w}", v.root))); v.search(&a, 50, 2000).len() };
    let every = ask(kind::Group::All, None);
    assert!(every > 0);
    assert!(ask(kind::Group::Music, None) == 0, "no music has that name");
    assert!(ask(kind::Group::All, Some("House Work")) >= 1);
    assert_eq!(ask(kind::Group::All, Some("nowhere")), 0);
}

#[test]
fn what_starts_a_program_is_known() {
    for n in ["a.EXE", "Report.pdf.lnk", "x.url", "run.Ps1", "a.b.cmd", "s.scr", "x.library-ms", "x.xll", "x.appxbundle", "x.msu", "x.never-heard-of", "x.exe."] { assert!(kind::starts(n), "{n}"); }
    for n in ["a.pdf", "exe", "notes.txt", "photo.exe.png", "folder", "a.zip"] { assert!(!kind::starts(n), "{n}"); }
}

#[test]
fn a_link_is_only_read_never_followed() {
    let d = std::env::temp_dir().join(format!("tide-links-{}", std::process::id()));
    std::fs::create_dir_all(d.join("real")).unwrap();
    assert!(!leads_out(&d.join("real")));
    assert!(leads_out(&d.join("not there")));
    // `x` and `x.` are two folders, and a question about one must not be answered with the other.
    use tide_core::dir::{exact, here, is_link};
    std::fs::create_dir(d.join("x")).unwrap();
    assert!(here(&d.join("x")) && !here(&d.join("x.")) && !here(&d.join("x ")) && !leads_out(&d.join("x")));
    std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(d.join("j")).arg(d.join("real")).output().unwrap();
    std::fs::rename(exact(&d.join("j")), exact(&d.join("x."))).unwrap();
    assert!(is_link(&d.join("x.")) && !is_link(&d.join("x")));
    // Nothing gets opened by itself at such a name, nor below it.
    std::fs::write(d.join("real").join("f"), "a").unwrap();
    assert!(leads_out(&d.join("x.")) && leads_out(&d.join("x.").join("f")) && !leads_out(&d.join("real").join("f")));
    assert_eq!(tide_core::dir::note(&d.join("x.").join("f")), None);
    assert_eq!(exact(std::path::Path::new(r"C:\a\..\b/c.")).to_str(), Some(r"\\?\C:\b\c."));
    std::fs::remove_dir(exact(&d.join("x."))).unwrap();
    // Making links needs a right that not every account has.
    use std::os::windows::fs::symlink_dir;
    if symlink_dir(d.join("real"), d.join("near")).is_err() { eprintln!("SKIPPED: no links may be made on this account"); } else {
        assert!(!leads_out(&d.join("near")));
        symlink_dir(r"\\no-such-pc-here\x", d.join("far")).unwrap();
        symlink_dir(d.join("far"), d.join("round")).unwrap();
        let t = std::time::Instant::now();
        assert!(leads_out(&d.join("far")) && leads_out(&d.join("round")));
        // The way out hides in the middle of the way, or behind steps back.
        symlink_dir(d.join("far").join("x"), d.join("via")).unwrap();
        symlink_dir(r"real\..\far\x", d.join("back")).unwrap();
        symlink_dir(d.join("near").join("..").join("real"), d.join("fine")).unwrap();
        symlink_dir(d.join("loop"), d.join("loop")).unwrap();
        assert!(leads_out(&d.join("via")) && leads_out(&d.join("back")) && leads_out(&d.join("loop")) && !leads_out(&d.join("fine")));
        // Nor by anything that looks at files by itself.
        let far = |p: &str| { let at = d.join(p); std::os::windows::fs::symlink_file(r"\\no-such-pc-here\x\y", &at).unwrap(); at };
        std::fs::create_dir_all(d.join("p").join(".git")).unwrap();
        assert_eq!(tide_core::dir::note(&far("note.txt")), None);
        assert_eq!(tide_core::clear::source(&d.join("note.txt")), None);
        far("p\\.git\\index");
        assert!(tide_core::dir::within(&d.join("p"), std::path::Path::new(".git\\index")).is_none() && tide_core::dir::within(&d, std::path::Path::new("far\\HEAD")).is_none());
        assert!(tide_core::dir::within(&d, std::path::Path::new("near")).is_some());
        assert!(tide_core::dir::Item::at(d.join("far")).is_some_and(|i| i.dir) && tide_core::dir::here(&d.join("far")));
        assert!(t.elapsed().as_millis() < 400, "nobody was asked");
    }
    std::fs::remove_dir_all(&d).unwrap();
}
#[test]
fn a_list_of_names_holds_names_only() {
    let t = std::env::temp_dir().join(format!("tide-names-{}.idx", std::process::id()));
    vol().save(&t).unwrap();
    assert!(Volume::load(&t, "C:\\").is_none(), "of another drive");
    let good = std::fs::read(&t).unwrap();
    // Names are kept in small letters; one of the same length that is a way out of its folder.
    let at = good.windows(6).position(|w| w == b"review").unwrap();
    for bad in [&b"..\\..\\"[..], b"a/b/cd", b"rev\0ew"] { let mut b = good.clone(); b[at..at + 6].copy_from_slice(bad); std::fs::write(&t, &b).unwrap(); assert!(Volume::load(&t, &vol().root).is_none()); }
    std::fs::remove_file(&t).unwrap();
}

#[test]
fn what_starts_something() {
    use tide_core::kind::{starts, turns};
    for n in [".exe", ".bat", ".lnk", "a.exe", "a.php", "a.rb", "a.lua", "a.unheard", "a.exe. ."] { assert!(starts(n), "{n}"); }
    for n in [".gitignore", ".env", "a.txt", "a.png", "none", ""] { assert!(!starts(n), "{n}"); }
    assert!("\u{202e}\u{2066}\u{202a}\u{2069}".chars().all(turns) && !"\u{200e}\u{200f}aא".chars().any(turns));
}
