use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use tide_core::{pack::*, sheet};

/// A folder of its own for each test, which goes away with it.
struct Room(PathBuf);
impl Room {
    fn new(name: &str) -> Room { let p = std::env::temp_dir().join(format!("tide-pack-{name}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&p); std::fs::create_dir_all(&p).unwrap(); Room(p) }
    fn at(&self, s: &str) -> PathBuf { self.0.join(s) }
    fn put(&self, s: &str, b: impl AsRef<[u8]>) -> PathBuf { let p = self.at(s); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(&p, b).unwrap(); p }
    fn dir(&self, s: &str) -> PathBuf { let p = self.at(s); std::fs::create_dir_all(&p).unwrap(); p }
}
impl Drop for Room { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

static GO: AtomicBool = AtomicBool::new(false);
fn un(a: &Path, into: &Path) -> Result<PathBuf, String> { unpack(a, into, None, &|_, _| {}, &GO) }
fn zip(files: &[PathBuf], to: &Path) -> Result<(), String> { pack(files, to, &|_, _| {}, &GO) }
/// Every file and folder below, with `\`, in order.
fn below(p: &Path) -> Vec<String> {
    fn go(p: &Path, up: &str, out: &mut Vec<String>) {
        for e in std::fs::read_dir(p).unwrap() { let e = e.unwrap(); let n = format!("{up}{}", e.file_name().to_string_lossy()); if e.file_type().unwrap().is_dir() { go(&e.path(), &format!("{n}\\"), out); } out.push(n); }
    }
    let mut v = vec![];
    go(&tide_core::dir::exact(p), "", &mut v);
    v.sort();
    v
}
fn sum(b: &[u8]) -> u32 { let mut c = !0u32; for &x in b { c ^= x as u32; for _ in 0..8 { c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }; } } !c }

/// A zip written by hand, so that it can say anything.
#[derive(Clone)]
struct F { name: Vec<u8>, data: Vec<u8>, how: u16, flags: u16, size: Option<u32>, crc: Option<u32>, at: Option<u32>, attr: u32, by: u16, extra: Vec<u8> }
fn f(name: &str, data: &[u8]) -> F { F { name: name.into(), data: data.into(), how: 0, flags: 0x800, size: None, crc: None, at: None, attr: 0, by: 20, extra: vec![] } }
fn squeezed(name: &str, data: &[u8]) -> F { let mut x = f(name, &miniz_oxide::deflate::compress_to_vec(data, 6)); x.how = 8; x.size = Some(data.len() as u32); x.crc = Some(sum(data)); x }
fn made(v: &[F]) -> Vec<u8> {
    let (mut b, mut l) = (vec![], vec![]);
    for f in v {
        let at = f.at.unwrap_or(b.len() as u32);
        let head = |b: &mut Vec<u8>| {
            for x in [20, f.flags, f.how, 0x6000, 0x5a21] { b.extend(x.to_le_bytes()); }
            for x in [f.crc.unwrap_or_else(|| sum(&f.data)), f.data.len() as u32, f.size.unwrap_or(f.data.len() as u32)] { b.extend(x.to_le_bytes()); }
            b.extend((f.name.len() as u16).to_le_bytes());
        };
        b.extend(b"PK\x03\x04");
        head(&mut b);
        b.extend([0, 0]);
        b.extend(&f.name);
        b.extend(&f.data);
        l.extend(b"PK\x01\x02");
        l.extend(f.by.to_le_bytes());
        head(&mut l);
        l.extend((f.extra.len() as u16).to_le_bytes());
        l.extend([0; 6]);
        l.extend(f.attr.to_le_bytes());
        l.extend(at.to_le_bytes());
        l.extend(&f.name);
        l.extend(&f.extra);
    }
    let from = b.len() as u32;
    b.extend(&l);
    b.extend(b"PK\x05\x06\0\0\0\0");
    for _ in 0..2 { b.extend((v.len() as u16).to_le_bytes()); }
    b.extend((l.len() as u32).to_le_bytes());
    b.extend(from.to_le_bytes());
    b.extend([0, 0]);
    b
}
/// The same for a tar: name, kind, target, content.
fn tar(v: &[(&str, u8, &str, &[u8])]) -> Vec<u8> {
    let mut b = vec![];
    for (name, kind, to, data) in v {
        let mut long = |k: u8, d: &[u8]| { b.extend(head("x", k, "", d.len())); b.extend(d); b.resize(b.len().next_multiple_of(512), 0); };
        if name.len() > 99 { long(b'L', format!("{name}\0").as_bytes()); }
        b.extend(head(&name[..name.len().min(99)], *kind, to, data.len()));
        b.extend(*data);
        b.resize(b.len().next_multiple_of(512), 0);
    }
    b.resize(b.len() + 1024, 0);
    fn head(name: &str, kind: u8, to: &str, n: usize) -> [u8; 512] {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        for (at, v, w) in [(100, 0o644, 7), (124, n, 11), (136, 1_000_000_000, 11)] { h[at..at + w].copy_from_slice(format!("{v:0w$o}").as_bytes()); }
        h[148..156].fill(b' ');
        h[156] = kind;
        h[157..157 + to.len()].copy_from_slice(to.as_bytes());
        h[257..265].copy_from_slice(b"ustar\x0000");
        let s: u32 = h.iter().map(|&x| x as u32).sum();
        h[148..155].copy_from_slice(format!("{s:06o}\0").as_bytes());
        h
    }
    b
}
fn gz(d: &[u8]) -> Vec<u8> {
    let mut b = vec![0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 3];
    b.extend(b"..\\..\\evil\0");
    b.extend(miniz_oxide::deflate::compress_to_vec(d, 6));
    b.extend(sum(d).to_le_bytes());
    b.extend((d.len() as u32).to_le_bytes());
    b
}
/// Packs with Windows' tar, to have something it packed. `raw`: only the packing, whatever is inside.
fn windows(args: &[&str], dir: &Path) { let s = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\tar.exe"); assert!(std::process::Command::new(s).args(args).current_dir(dir).status().unwrap().success(), "{args:?}"); }
/// Whether that tar can take a name in other letters than those of the language Windows is set to. Older ones can't.
fn worldly() -> bool {
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CAN.get_or_init(|| {
        let r = Room::new("letters");
        r.put("in/Резюме 日本.txt", "x");
        let s = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\tar.exe");
        std::process::Command::new(s).args(["-a", "-cf", "x.7z", "in"]).current_dir(&r.0).output().unwrap().status.success()
    })
}
/// Something that does not get smaller.
fn noise(n: usize) -> Vec<u8> { let mut x = 0x9e37_79b9_7f4a_7c15u64; (0..n).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x as u8 }).collect() }
fn time(p: &Path) -> u64 { std::fs::metadata(p).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() }

#[test]
fn there_and_back() {
    let r = Room::new("back");
    let long: String = "words and more words ".repeat(200_000);
    let (big, hard) = (long.as_bytes(), noise(2_500_000));
    r.put("in/Year in review.txt", "hello");
    r.put("in/Резюме/日本 é.txt", "x".repeat(5000));
    r.put("in/sub/big.txt", big);
    r.put("in/sub/hard.bin", &hard);
    r.put("in/empty.txt", "");
    r.dir("in/nothing in here");
    let deep = format!("in/{}/end.txt", vec!["quite a long name for a folder"; 12].join("/"));
    let d = tide_core::dir::exact(&r.at(&deep));
    std::fs::create_dir_all(d.parent().unwrap()).unwrap();
    std::fs::write(&d, "deep").unwrap();
    std::fs::File::options().write(true).open(r.at("in/Year in review.txt")).unwrap().set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_234_567_891)).unwrap();
    let z = r.at("a.zip");
    let told = AtomicU64::new(0);
    pack(&[r.at("in")], &z, &|a, b| { assert!(a <= b && a >= told.load(Relaxed)); told.store(a, Relaxed); }, &GO).unwrap();
    assert_eq!(told.load(Relaxed), 5 + 5000 + 4_200_000 + 2_500_000 + 4);
    let p = Pack::open(&z).unwrap();
    let e = |n: &str| p.entries().iter().position(|e| e.name == n).unwrap_or_else(|| panic!("{n}"));
    assert!(p.entries()[e(r"in\sub\big.txt")].packed < 100_000 && p.entries()[e(r"in\sub\hard.bin")].packed == 2_500_000, "packed, and stored as it is");
    assert_eq!(p.entries()[e(r"in\Year in review.txt")].time, 1_234_567_891);
    assert_eq!(p.read(e(r"in\sub\big.txt"), usize::MAX).unwrap(), big);
    assert_eq!(p.read(e(r"in\sub\big.txt"), 7).unwrap(), b"words a");
    assert_eq!(p.read(e(r"in\sub\hard.bin"), 3).unwrap(), &hard[..3]);
    assert!(p.read(e("in"), 9).is_err() && p.read(9999, 9).is_err());
    drop(p);
    // One thing at the top is put there itself; the second time it gets a number.
    let o = r.dir("out");
    assert_eq!(un(&z, &o).unwrap(), o.join("in"));
    assert_eq!(below(&o.join("in")), below(&r.at("in")));
    assert_eq!(std::fs::read(o.join("in/sub/big.txt")).unwrap(), big);
    assert_eq!(std::fs::read(o.join("in/sub/hard.bin")).unwrap(), hard);
    assert_eq!(time(&o.join("in/Year in review.txt")), 1_234_567_891);
    assert_eq!(time(&o.join("in/sub")), time(&r.at("in/sub")), "folders keep their time as well");
    std::fs::write(o.join("in/empty.txt"), "mine").unwrap();
    assert_eq!(un(&z, &o).unwrap(), o.join("in (2)"));
    assert_eq!(std::fs::read(o.join("in/empty.txt")).unwrap(), b"mine");
    assert_eq!(std::fs::read_dir(&o).unwrap().count(), 2, "nothing hidden is left");
    // Windows reads it too.
    let w = r.dir("windows");
    let z = if worldly() { z } else { std::fs::remove_dir_all(r.at("in/Резюме")).unwrap(); let z = r.at("plain.zip"); zip(&[r.at("in")], &z).unwrap(); z };
    windows(&["-xf", z.to_str().unwrap()], &w);
    assert_eq!(std::fs::read(w.join("in/sub/big.txt")).unwrap(), big);
    if worldly() { assert_eq!(std::fs::read(w.join("in/Резюме/日本 é.txt")).unwrap().len(), 5000); }
}
#[test]
fn packing_starts_where_all_of_it_lies() {
    let r = Room::new("common");
    let (a, b) = (r.put("x/one/a.txt", "a"), r.put("x/two/b.txt", "b"));
    let z = r.at("z.zip");
    zip(&[a.clone(), b, r.at("x/one")], &z).unwrap();
    let names: Vec<String> = Pack::open(&z).unwrap().entries().iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, [r"one", r"one\a.txt", r"two\b.txt", "two"], "each once, though a.txt was chosen twice");
    // Never over something that is there, and nothing is left of the try.
    assert!(zip(&[a.clone()], &z).unwrap_err().contains("already"));
    assert!(zip(&[r.at("x/none")], &r.at("y.zip")).is_err());
    // A file somebody else holds on to: no zip, rather than one that lacks it.
    let _held = { use std::os::windows::fs::OpenOptionsExt; std::fs::File::options().read(true).share_mode(0).open(&a).unwrap() };
    assert!(zip(&[r.at("x")], &r.at("y.zip")).unwrap_err().contains("a.txt"));
    let mut left: Vec<_> = std::fs::read_dir(&r.0).unwrap().map(|e| e.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, ["x", "z.zip"]);
}
#[test]
fn links_stay_out() {
    let r = Room::new("links");
    r.put("secret/key.txt", "secret");
    r.put("in/a.txt", "a");
    // A junction needs no rights.
    assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/j"]).arg(r.at("in\\way")).arg(r.at("secret")).stdout(std::process::Stdio::null()).status().unwrap().success());
    zip(&[r.at("in")], &r.at("z.zip")).unwrap();
    assert_eq!(Pack::open(&r.at("z.zip")).unwrap().entries().iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["in", r"in\a.txt"]);
    let mut l = f("out", b"../../secret");
    (l.by, l.attr) = (3 << 8 | 20, 0o120_777 << 16);
    let z = r.put("l.zip", made(&[l, f("out/key.txt", b"x"), f("b", b"b")]));
    let p = Pack::open(&z).unwrap();
    assert!(p.entries()[0].link);
    let o = un(&z, &r.dir("o")).unwrap();
    assert_eq!(below(&o), ["b", "out (2)", r"out (2)\key.txt"]);
}
#[test]
fn bad_names_are_made_safe() {
    for (a, b) in [("..", "_"), ("", "_"), ("con", "_con"), ("NUL.txt", "_NUL.txt"), ("com1", "_com1"), ("COM¹.a", "_COM¹.a"), ("lpt9 .x", "_lpt9 .x"), ("conin$", "_conin$"), ("com10", "com10"), ("console", "console"), ("a.", "a"), ("a. . ", "a"), ("x:y", "x_y"), ("C:", "C_"), ("a\0b", "a_b"), ("photo\u{202e}gpj.exe", "photo_gpj.exe"), (" a", " a"), ("naïve 日本.txt", "naïve 日本.txt"), ("a.txt::$DATA", "a.txt__$DATA")] { assert_eq!(safe(a), b, "{a:?}"); assert_eq!(safe(b), b); }
    let long = safe(&format!("{}.jpeg", "ж".repeat(400)));
    assert!(long.ends_with("ж.jpeg") && long.chars().count() < 200 && safe(&long) == long);
    let r = Room::new("names");
    let bad = ["../up.txt", "..\\..\\up2.txt", "/abs.txt", "C:\\Windows\\drive.txt", "\\\\server\\share\\x.txt", "a.txt:stream", "con", "sub/aux.txt", "dot.", "dot", "sp ", "A.TXT", "a.txt", "f", "f/in.txt", "\\\\?\\C:\\y.txt", "x/../../z.txt", "./here.txt"];
    let z = r.put("t.zip", made(&bad.map(|n| f(n, n.as_bytes()))));
    let p = Pack::open(&z).unwrap();
    let n: Vec<&str> = p.entries()[..bad.len()].iter().map(|e| e.name.as_str()).collect();
    assert_eq!(n, [r"_\up.txt", r"_\_\up2.txt", "abs.txt", r"C_\Windows\drive.txt", r"server\share\x.txt", "a.txt_stream", "_con", r"sub\_aux.txt", "dot", "dot (2)", "sp", "A.TXT", "a (2).txt", "f", r"f (2)\in.txt", r"_ (2)\C_\y.txt".replace("_ (2)", "_").as_str(), r"x\_\_\z.txt", "here.txt"]);
    let o = un(&z, &r.dir("o")).unwrap();
    assert_eq!(o, r.at("o").join("t"));
    let there = below(&o);
    for e in p.entries() { assert!(there.contains(&e.name), "{}", e.name); }
    assert_eq!(there.len(), p.entries().len());
    assert_eq!(std::fs::read(o.join("a (2).txt")).unwrap(), b"a.txt");
    assert_eq!(std::fs::read_dir(&r.0).unwrap().count(), 2, "nothing went anywhere else");
}
#[test]
fn old_names_and_other_ways_to_write_them() {
    let r = Room::new("old");
    let mut dos = f("", b"1");
    (dos.name, dos.flags) = (b"caf\x82/\xe1.txt".to_vec(), 0);
    let mut plain = f("grün.txt", b"2");
    plain.flags = 0;
    let mut dir = f("d/", b"");
    dir.attr = 16;
    let z = r.put("z.zip", made(&[dos, plain, dir]));
    let p = Pack::open(&z).unwrap();
    assert_eq!(p.entries().iter().map(|e| (e.name.as_str(), e.dir)).collect::<Vec<_>>(), [(r"café\ß.txt", false), ("grün.txt", false), ("d", true), ("café", true)]);
    // Something in front, as in a program that unpacks itself, and something behind.
    let mut b = vec![b'M'; 700];
    b.extend(made(&[f("a.txt", b"hello")]));
    let p = Pack::open(&r.put("s.exe", &b)).unwrap();
    assert_eq!(p.read(0, 99).unwrap(), b"hello");
    b.extend([7; 50]);
    assert_eq!(Pack::open(&r.put("t.exe", &b)).unwrap().read(0, 99).unwrap(), b"hello");
}
#[test]
fn a_large_zip_is_read() {
    // The long form, with sizes and places in 64 bits.
    let r = Room::new("large");
    let mut a = f("a.txt", b"hello");
    let mut b = made(std::slice::from_ref(&a));
    let end = b.len() - 22;
    let from = 30 + 5 + 5;
    a.extra = [1u16.to_le_bytes(), 24u16.to_le_bytes()].concat();
    for v in [5u64, 5, 0] { a.extra.extend(v.to_le_bytes()); }
    b.truncate(end);
    b.splice(from + 30..from + 32, (a.extra.len() as u16).to_le_bytes());
    for at in [20, 24, 42] { b.splice(from + at..from + at + 4, [255; 4]); }
    b.extend(&a.extra);
    let size = (b.len() - from) as u64;
    let at = b.len() as u64;
    b.extend(b"PK\x06\x06");
    for v in [44u64, 0, 1, 1, size, from as u64] { b.extend(v.to_le_bytes()); if v == 44 { b.extend([45, 0, 45, 0]); } }
    b.extend(b"PK\x06\x07\0\0\0\0");
    b.extend(at.to_le_bytes());
    b.extend([1, 0, 0, 0]);
    b.extend(b"PK\x05\x06\0\0\0\0");
    b.extend([255; 12]);
    b.extend([0, 0]);
    let p = Pack::open(&r.put("a.zip", &b)).unwrap();
    assert_eq!((p.entries()[0].size, p.read(0, 99).unwrap()), (5, b"hello".to_vec()));
    // As many files as only the long form can count, there and back.
    r.dir("many");
    for i in 0..70 { r.put(&format!("many/{i}.txt"), i.to_string()); }
    zip(&[r.at("many")], &r.at("m.zip")).unwrap();
    let many: Vec<F> = (0..66_000).map(|i| f(&format!("{i}"), b"")).collect();
    let p = Pack::open(&r.put("n.zip", made(&many))).unwrap();
    assert_eq!(p.entries().len(), 66_000, "a count that began again at 0");
}
#[test]
fn liars_are_refused_and_leave_nothing() {
    let r = Room::new("liars");
    let o = r.dir("o");
    let good = squeezed("a.txt", &b"some text ".repeat(500));
    let with = |g: &dyn Fn(&mut F)| { let mut x = good.clone(); g(&mut x); made(&[f("first.txt", b"1"), x]) };
    for (what, b) in [
        ("another check", with(&|x| x.crc = Some(1))),
        ("less than said", with(&|x| x.size = Some(6000))),
        ("more than said", with(&|x| x.size = Some(10))),
        ("cut data", with(&|x| { x.data.truncate(20) })),
        ("more data than needed", with(&|x| { x.data.extend([0; 9]) })),
        ("stored with two sizes", with(&|x| x.how = 0)),
        ("the same bytes twice", with(&|x| x.at = Some(0))),
        ("beyond the end", with(&|x| x.at = Some(1 << 30))),
        ("in the middle of another", with(&|x| x.at = Some(20))),
    ] {
        let z = r.put("z.zip", b);
        let e = un(&z, &o).expect_err(what);
        assert!(e.contains("damaged"), "{what}: {e}");
        assert_eq!(std::fs::read_dir(&o).unwrap().count(), 0, "{what}");
    }
    // The list has another name than the file itself.
    let mut b = made(std::slice::from_ref(&good));
    b[30] = b'b';
    assert!(un(&r.put("z.zip", &b), &o).unwrap_err().contains("damaged"));
    let mut lock = good.clone();
    lock.flags |= 1;
    let z = r.put("z.zip", made(&[f("open.txt", b"1"), lock]));
    let p = Pack::open(&z).unwrap();
    assert!(p.entries()[1].locked && p.read(1, 9).unwrap_err().contains("password") && p.read(0, 9).unwrap() == b"1");
    assert!(un(&z, &o).unwrap_err().contains("password"));
    // What can be opened can be taken out of it.
    assert_eq!(unpack(&z, &o, Some(&[0]), &|_, _| {}, &GO).unwrap(), o.join("open.txt"));
    let mut odd = good.clone();
    odd.how = 12;
    assert!(un(&r.put("z.zip", made(&[odd])), &o).unwrap_err().contains("can't read"));
    // Small, and says that 3 GB come out of it.
    let mut bomb = good.clone();
    bomb.size = Some(3 << 30);
    assert!(un(&r.put("z.zip", made(&[bomb])), &o).unwrap_err().contains("fill a drive"));
    assert_eq!(std::fs::read_dir(&o).unwrap().count(), 1);
    let deep = "a/".repeat(5000);
    assert!(Pack::open(&r.put("z.zip", made(&[f(&deep, b"")]))).is_err());
    for b in [&b""[..], b"PK\x05\x06", b"PK\x03\x04", b"hello", &[0; 600]] { assert!(Pack::open(&r.put("z.zip", b)).is_err()); }
    assert!(Pack::open(&o).is_err() && Pack::open(&r.at("none.zip")).is_err());
    assert!(un(&r.put("z.zip", made(&[])), &o).is_err());
}
#[test]
fn damage_anywhere_never_harms() {
    let r = Room::new("harm");
    let o = r.dir("o");
    let z = made(&[squeezed("a/one.txt", &b"some text ".repeat(50)), f("a/two.txt", b"two"), f("b/", b""), squeezed("c.txt", b"c")]);
    let t = tar(&[("a/", b'5', "", b""), ("a/one.txt", b'0', "", b"hello"), (&"long/".repeat(40), b'5', "", b""), ("l", b'2', "/x", b"")]);
    let g = gz(&t);
    let whole: &[u8] = &b"some text ".repeat(50);
    let mut n = noise(60_000).into_iter();
    let mut any = move |m: usize| (n.next().unwrap() as usize | (n.next().unwrap() as usize) << 8) % m;
    for (name, b) in [("z.zip", &z), ("t.tar", &t), ("t.tgz", &g)] {
        for i in 0..60 {
            let mut b = b.clone();
            if i % 4 == 0 { b.truncate(any(b.len())); } else { for _ in 0..1 + i % 3 { let k = any(b.len()); b[k] = [0, 255, any(256) as u8][i % 3]; } }
            let p = r.put(name, &b);
            if let Ok(p) = Pack::open(&p) { for (i, e) in p.entries().iter().enumerate() { if let Ok(d) = p.read(i, 1 << 20) { assert!(!e.name.ends_with("one.txt") || name != "z.zip" || d == whole, "damage that was not noticed"); } } }
            match un(&p, &o) { Ok(p) => { if p.is_dir() { std::fs::remove_dir_all(tide_core::dir::exact(&p)).unwrap() } else { std::fs::remove_file(p).unwrap() } } Err(e) => assert!(!e.is_empty()) }
            assert_eq!(std::fs::read_dir(&o).unwrap().count(), 0);
        }
    }
}
#[test]
fn chosen_things() {
    let r = Room::new("some");
    let o = r.dir("o");
    let z = r.put("z.zip", made(&[f("d/a.txt", b"1"), f("d/e/b.txt", b"2"), f("d/e/c.txt", b"3"), f("x.txt", b"4"), f("q/a.txt", b"5")]));
    let p = Pack::open(&z).unwrap();
    let i = |n: &str| p.entries().iter().position(|e| e.name == n).unwrap();
    let go = |v: &[usize]| unpack(&z, &o, Some(v), &|_, _| {}, &GO);
    assert_eq!(go(&[i(r"d\e\b.txt")]).unwrap(), o.join("b.txt"));
    // A folder nobody listed can be chosen as well, and what is chosen in it comes once.
    assert_eq!(go(&[i(r"d\e\c.txt"), i(r"d\e")]).unwrap(), o.join("e"));
    assert_eq!(below(&o.join("e")), ["b.txt", "c.txt"]);
    let two = go(&[0, 4, 0]).unwrap();
    assert_eq!((two.clone(), below(&two)), (o.join("z"), vec!["a (2).txt".into(), "a.txt".into()]));
    assert!(go(&[]).is_err() && go(&[99]).is_err());
    let t = r.put("t.tar", tar(&[("d/a", b'0', "", b"1"), ("d/b", b'0', "", b"2"), ("c", b'1', "d/a", b"")]));
    let some = |v: &[usize]| unpack(&t, &o, Some(v), &|_, _| {}, &GO);
    assert_eq!(std::fs::read(some(&[1]).unwrap()).unwrap(), b"2");
    assert!(some(&[2]).unwrap_err().contains("choose both"));
    assert_eq!(below(&some(&[0, 2]).unwrap()), ["a", "c"]);
}
#[test]
fn stopping_leaves_nothing() {
    let r = Room::new("stop");
    let o = r.dir("o");
    for i in 0..4 { r.put(&format!("in/{i}.bin"), noise(2_000_000)); }
    let stop = AtomicBool::new(false);
    let z = r.at("z.zip");
    assert_eq!(pack(&[r.at("in")], &z, &|a, _| if a > 0 { stop.store(true, Relaxed) }, &stop).unwrap_err(), STOPPED);
    assert_eq!(std::fs::read_dir(&r.0).unwrap().count(), 2);
    zip(&[r.at("in")], &z).unwrap();
    windows(&["-czf", "t.tgz", "in"], &r.0);
    windows(&["-cJf", "t.txz", "--options", "xz:compression-level=0", "in"], &r.0);
    for n in ["z.zip", "t.tgz", "t.txz"] {
        stop.store(false, Relaxed);
        assert_eq!(unpack(&r.at(n), &o, None, &|a, _| if a > 0 { stop.store(true, Relaxed) }, &stop).unwrap_err(), STOPPED, "{n}");
        assert_eq!(std::fs::read_dir(&o).unwrap().count(), 0, "{n}");
    }
}
#[test]
fn where_it_came_from_goes_along() {
    let r = Room::new("zone");
    let mark = "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/a.zip\r\n";
    let zone = |p: &Path| std::fs::read_to_string(format!("{}:Zone.Identifier", p.display()));
    let (z, t) = (r.put("z.zip", made(&[squeezed("a.exe", b"MZ"), f("d/b.txt", b"b"), f("e:Zone.Identifier", b"[ZoneTransfer]\r\nZoneId=0")])), r.put("t.tgz", gz(&tar(&[("a.exe", b'0', "", b"MZ"), ("d/b.txt", b'0', "", b"b")]))));
    let o = r.dir("o");
    assert!(zone(&un(&z, &o).unwrap().join("a.exe")).is_err());
    for a in [&z, &t] {
        std::fs::write(format!("{}:Zone.Identifier", a.display()), mark).unwrap();
        let p = un(a, &o).unwrap();
        for n in ["a.exe", "d/b.txt"] { assert_eq!(zone(&p.join(n)).unwrap(), mark, "{n}"); }
        if a == &t { assert_eq!(time(&p.join("a.exe")), 1_000_000_000); }
    }
}
#[test]
fn tars_and_what_windows_reads() {
    let r = Room::new("tar");
    let o = r.dir("o");
    let long = format!("{}/ж.txt", "folder".repeat(20));
    let t = tar(&[("./", b'5', "", b""), ("../up.txt", b'0', "", b"up"), ("/abs", b'0', "", b"abs"), ("con", b'0', "", b"con"), (&long, b'0', "", b"long"), ("link", b'2', "../../x", b""), ("same", b'1', "/abs", b""), ("lost", b'1', "nowhere", b""), ("pipe", b'6', "", b""), ("Резюме.txt", b'0', "", b"ok"), ("d/", b'5', "", b"")]);
    r.put("t.tar", &t);
    r.put("t.tar.gz", gz(&t));
    // Only the packing, which works for anything.
    for (x, how) in [("xz", "-cJf"), ("bz2", "-cjf"), ("zst", "--zstd")] {
        for (from, to) in [("t.tar", format!("t.tar.{x}")), ("lone.txt", format!("lone.txt.{x}")), ("trick.txt", format!("trick.tar.{x}"))] {
            if from == "lone.txt" { r.put(from, "just one file\n".repeat(20_000)); }
            // A list that tells tar to fetch other files. It has to stay a text.
            if from == "trick.txt" { r.put("secret.txt", "secret"); r.put(from, format!("#mtree\nstolen.txt type=file contents={}\n./secret.txt type=file\n", r.at("secret.txt").display().to_string().replace('\\', "/"))); }
            if how == "--zstd" { windows(&["--format=raw", "--zstd", "-cf", &to, from], &r.0) } else { windows(&["--format=raw", how, &to, from], &r.0) }
        }
    }
    let mut want = vec!["_".to_string(), r"_\up.txt".into(), "abs".into(), "_con".into(), "same".into(), "Резюме.txt".into(), "d".into(), "folder".repeat(20), long.replace('/', "\\")];
    want.sort();
    for n in ["t.tar", "t.tar.gz", "t.tar.xz", "t.tar.bz2", "t.tar.zst"] {
        let p = Pack::open(&r.at(n)).unwrap_or_else(|e| panic!("{n}: {e}"));
        let e = p.entries();
        assert_eq!(e.iter().filter(|e| e.link).map(|e| e.name.as_str()).collect::<Vec<_>>(), ["link", "lost"], "{n}");
        let i = e.iter().position(|e| e.name == "same").unwrap();
        assert_eq!((e[i].size, p.read(i, 2).unwrap()), (3, b"ab".to_vec()));
        let u = un(&r.at(n), &o).unwrap_or_else(|e| panic!("{n}: {e}"));
        assert!(u.file_name().unwrap().to_str().unwrap().starts_with('t'));
        assert_eq!(below(&u), want, "{n}");
        assert_eq!(std::fs::read(u.join("same")).unwrap(), b"abs");
        assert_eq!(std::fs::read(u.join("Резюме.txt")).unwrap(), b"ok");
    }
    r.put("lone.txt.gz", [gz(b"one "), gz(b"two")].concat());
    let p = Pack::open(&r.at("lone.txt.gz")).unwrap();
    assert_eq!((p.entries()[0].name.as_str(), p.entries()[0].size, p.read(0, 99).unwrap()), ("lone.txt", 7, b"one two".to_vec()));
    for x in ["xz", "bz2", "zst"] {
        let p = Pack::open(&r.at(&format!("lone.txt.{x}"))).unwrap();
        assert_eq!((p.entries().len(), p.entries()[0].name.as_str(), p.entries()[0].size), (1, "lone.txt", 280_000));
        assert_eq!(p.read(0, 4).unwrap(), b"just");
        assert_eq!(std::fs::read(un(&r.at(&format!("lone.txt.{x}")), &r.dir(x)).unwrap()).unwrap(), "just one file\n".repeat(20_000).as_bytes());
        let p = Pack::open(&r.at(&format!("trick.tar.{x}"))).unwrap();
        assert!(p.entries().len() == 1 && p.read(0, 999).unwrap().starts_with(b"#mtree"), "{x}");
        // Cut short, or changed in the middle: nothing comes out.
        let whole = std::fs::read(r.at(&format!("t.tar.{x}"))).unwrap();
        let mut bent = whole.clone();
        bent[whole.len() / 2] ^= 0x55;
        let n = std::fs::read_dir(&o).unwrap().count();
        for b in [&whole[..whole.len() / 2], &whole[..whole.len() - 1], &bent] { let e = un(&r.put(&format!("bad.tar.{x}"), b), &o).unwrap_err(); assert!(e.contains("damaged"), "{x}: {e}"); }
        assert_eq!(std::fs::read_dir(&o).unwrap().count(), n);
    }
    let mut b = gz(&t);
    let n = b.len();
    b[n - 6] ^= 1;
    assert!(un(&r.put("bad.tgz", &b), &o).unwrap_err().contains("damaged"));
}
/// How far Windows' tar has come is asked all the time while it reads, and must not move it.
#[test]
fn asking_how_far_it_is_disturbs_nothing() {
    let r = Room::new("far");
    for i in 0..60 { r.put(&format!("in/{i}.bin"), noise(1_000_000 + i)); }
    windows(&["-a", "-cf", "x.7z", "--options=compression=store", "in"], &r.0);
    std::thread::scope(|s| for n in 0..4 { let r = &r; s.spawn(move || for i in 0..3 {
        let most = std::sync::atomic::AtomicU64::new(0);
        let to = r.at(&format!("out{n}{i}"));
        std::fs::create_dir(&to).unwrap();
        let d = unpack(&r.at("x.7z"), &to, None, &|a, _| { most.fetch_max(a, std::sync::atomic::Ordering::SeqCst); }, &AtomicBool::new(false)).unwrap();
        assert!(d.starts_with(&to) && most.into_inner() > 0);
        std::fs::remove_dir_all(&to).unwrap();
    }); });
}
#[test]
fn seven_zip_and_rar() {
    let r = Room::new("7z");
    let name = if worldly() { "Резюме 日本.txt" } else { "Plain.txt" };
    r.put(&format!("in/{name}"), "hello");
    r.put("in/sub/a.txt", "a".repeat(100_000));
    windows(&["-a", "-cf", "x.7z", "in"], &r.0);
    let p = Pack::open(&r.at("x.7z")).unwrap();
    let i = p.entries().iter().position(|e| e.name == format!("in\\{name}")).unwrap();
    assert_eq!(p.read(i, 99).unwrap(), b"hello");
    fn anywhere<T: Send + Sync>(_: &T) {}
    anywhere(&p);
    // Two at once, on the same open file.
    std::thread::scope(|s| { for _ in 0..4 { s.spawn(|| assert_eq!(p.read(i, 99).unwrap(), b"hello")); } });
    let u = un(&r.at("x.7z"), &r.dir("o")).unwrap();
    assert_eq!(below(&u), below(&r.at("in")));
    assert_eq!(time(&u.join("sub/a.txt")), time(&r.at("in/sub/a.txt")));
    let b = std::fs::read(r.at("x.7z")).unwrap();
    assert!(Pack::open(&r.put("bad.7z", &b[..b.len() - 9])).is_err());
    // The newer rar, written by hand, with one file that is only stored.
    let block = |head: &[u8], data: &[u8]| { let mut h = vec![head.len() as u8]; h.extend(head); [&sum(&h).to_le_bytes()[..], &h, data].concat() };
    let mut file = vec![2, 2, 5, 4, 5, 0x20];
    file.extend(sum(b"rared").to_le_bytes());
    let name = if worldly() { "../ж.txt" } else { "../z.txt" };
    let known = format!("_\\{}", &name[3..]);
    let name = name.as_bytes();
    file.extend([0, 0, name.len() as u8]);
    file.extend(name);
    let rar = [&b"Rar!\x1a\x07\x01\x00"[..], &block(&[1, 0, 0], b""), &block(&file, b"rared"), &block(&[5, 0, 0], b"")].concat();
    let z = r.put("x.rar", rar);
    let p = Pack::open(&z).unwrap();
    assert_eq!((p.entries()[0].name.as_str(), p.read(0, 99).unwrap()), (known.as_str(), b"rared".to_vec()));
}
/// Needs 14 GB for a minute: `cargo test --release --test pack -- --ignored`.
#[test]
#[ignore]
fn more_than_four_gigabytes() {
    use std::io::{Read, Write};
    let r = Room::new("giant");
    let block = noise(64 << 20);
    { let mut f = std::fs::File::create(r.put("in/a.bin", "")).unwrap(); for _ in 0..70 { f.write_all(&block).unwrap(); } f.write_all(b"end").unwrap(); }
    r.put("in/z.txt", "after 4 GB");
    let t = std::time::Instant::now();
    zip(&[r.at("in")], &r.at("z.zip")).unwrap();
    println!("packed in {:?}", t.elapsed());
    windows(&["-xf", "z.zip", "in/z.txt"], &r.0);
    let p = Pack::open(&r.at("z.zip")).unwrap();
    assert_eq!((p.entries()[1].size, p.read(2, 99).unwrap()), ((70 * block.len() + 3) as u64, b"after 4 GB".to_vec()));
    let t = std::time::Instant::now();
    let u = un(&r.at("z.zip"), &r.dir("o")).unwrap();
    println!("unpacked in {:?}", t.elapsed());
    let (mut f, mut b) = (std::fs::File::open(u.join("a.bin")).unwrap(), vec![0; block.len()]);
    for _ in 0..70 { f.read_exact(&mut b).unwrap(); assert!(b == block); }
    b.clear();
    f.read_to_end(&mut b).unwrap();
    assert_eq!(b, b"end");
}
/// Writes a gigabyte before it knows.
#[test]
#[ignore]
fn what_was_made_to_fill_a_drive() {
    let r = Room::new("fill");
    let one = gz(&vec![0; 100 << 20]);
    r.put("z.gz", one.repeat(40));
    r.put("t.tgz", { let mut b = vec![]; for i in 0..40 { let mut t = tar(&[(&format!("{i}"), b'0', "", &[])]); t[..512].copy_from_slice(&tar(&[(&format!("{i}"), b'0', "", &vec![0; 100 << 20])])[..512]); b.extend(gz(&t[..512])); b.extend(&one); } b });
    let o = r.dir("o");
    for n in ["z.gz", "t.tgz"] {
        let t = std::time::Instant::now();
        assert!(un(&r.at(n), &o).unwrap_err().contains("fill a drive"), "{n}");
        println!("{n} refused in {:?}", t.elapsed());
        assert_eq!(std::fs::read_dir(&o).unwrap().count(), 0);
        let t = std::time::Instant::now();
        let p = Pack::open(&r.at(n)).map(|p| p.entries().len());
        println!("{n} listed in {:?}: {p:?}", t.elapsed());
        assert!(t.elapsed().as_secs() < 25);
    }
}
#[test]
fn names_that_are_free() {
    let r = Room::new("free");
    // The number stands before the whole ending, and two archives in one folder never write into each other.
    for (n, m) in [("a.txt", "a (2).txt"), ("a (2).txt", "a (2) (2).txt"), ("x.tar.gz", "x (2).tar.gz"), (".env", ".env (2)"), ("none", "none (2)")] {
        let v = made(&[f(n, b"1"), f(n, b"2")]);
        assert_eq!(Pack::open(&r.put("z.zip", v)).unwrap().entries()[1].name, m);
    }
    assert!(opens("A.ZIP") && opens("a.tar.gz") && !opens("a.docx") && !opens("zip"));
}
#[test]
fn nothing_is_left_out_of_a_zip() {
    let r = Room::new("alike");
    use std::os::windows::ffi::OsStringExt;
    let half = |n: u16| std::ffi::OsString::from_wide(&[n, 122]);
    for n in ["k.txt", "\u{212a}.txt", "å.txt", "\u{212b}.txt"] { r.put(&format!("in/{n}"), n); }
    for n in [0xd800, 0xd801] { std::fs::write(r.at("in").join(half(n)), "half").unwrap(); }
    // The folder and one that lies in it were both chosen: that one goes in once.
    zip(&[r.at("in"), r.at("in\\k.txt")], &r.at("z.zip")).unwrap();
    let p = Pack::open(&r.at("z.zip")).unwrap();
    assert_eq!(p.entries().iter().filter(|e| !e.dir).count(), 6);
    let o = r.dir("o");
    un(&r.at("z.zip"), &o).unwrap();
    assert_eq!(below(&o).iter().filter(|n| n.contains('\\') || n.contains('.')).count(), 6, "{:?}", below(&o));
}
#[test]
fn small_files_that_cost_nothing_much() {
    let r = Room::new("cheap");
    // Thousands of second names, each of which asks for the sum of a long first one.
    let mut e = f(&"n".repeat(60_000), b"x");
    for _ in 0..6000 { e.extra.extend([0x75, 0x70, 6, 0, 1, 1, 2, 3, 4, 65]); }
    let mut many = vec![];
    for i in 0..32 { let mut e = e.clone(); e.name[0] = 65 + i; many.push(e); }
    let p = r.put("names.zip", made(&many));
    let t = std::time::Instant::now();
    let _ = Pack::open(&p);
    assert!(t.elapsed().as_millis() < 900, "{:?}", t.elapsed());
    // Two long names that are the same but for capitals.
    let (a, b) = (format!("{}.txt", "a".repeat(235)), format!("{}.txt", "A".repeat(235)));
    let o = r.dir("long");
    un(&r.put("long.zip", made(&[f(&a, b"1"), f(&b, b"2")])), &o).unwrap();
    assert_eq!(below(&o).iter().filter(|n| n.ends_with(".txt")).count(), 2);
    // Letters that are none, in a table: they don't grow.
    let mut s = xlsx("<c t=\"s\"><v>0</v></c>", &[]);
    assert!(sheet::read(&r.put("s.xlsx", &s), 0).is_ok());
    s.truncate(s.len() / 2);
    assert!(sheet::read(&r.put("s.xlsx", &s), 0).is_err());
}

// ---- Spreadsheets

fn xlsx(sheet: &str, more: &[(&str, &str)]) -> Vec<u8> {
    let rel = |v: &str| format!(r#"<?xml version="1.0"?><Relationships xmlns="r">{v}</Relationships>"#);
    let mut v = vec![
        ("_rels/.rels", rel(r#"<Relationship Id="r1" Type="http://x/officeDocument" Target="xl/workbook.xml"/>"#)),
        ("xl/workbook.xml", r#"<workbook><sheets><sheet name="A &amp; B" sheetId="1" r:id="r1"/><sheet name="Gone" state="hidden" r:id="r2"/><sheet name="Two" r:id="r2"/><sheet name="Far" r:id="r9"/></sheets></workbook>"#.into()),
        ("xl/_rels/workbook.xml.rels", rel(r#"<Relationship Id="r1" Type="x/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="r2" Type="x/worksheet" Target="/xl/worksheets/sheet2.xml"/><Relationship Id="r3" Type="x/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="r4" Type="x/styles" Target="styles.xml"/><Relationship Id="r9" Type="x/worksheet" TargetMode="External" Target="\\server\share\x.xml"/>"#)),
        ("xl/sharedStrings.xml", "<sst><si><t>one</t></si><si><r><t>two </t></r><r><rPr><b/></rPr><t xml:space=\"preserve\">parts &#x41;</t></r><rPh sb=\"0\"><t>aside</t></rPh></si><si/><si><t><![CDATA[<raw> &amp;]]></t></si></sst>".into()),
        ("xl/styles.xml", r#"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="[$-409]d/mmm/yy\ h:mm;@"/><numFmt numFmtId="165" formatCode="&quot;day&quot; 0.0"/></numFmts><cellStyleXfs><xf numFmtId="14"/></cellStyleXfs><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="164"/><xf numFmtId="165"/><xf numFmtId="10"/><xf numFmtId="46"/><xf numFmtId="20"/></cellXfs></styleSheet>"#.into()),
        ("xl/worksheets/sheet1.xml", sheet.into()),
        ("xl/worksheets/sheet2.xml", r#"<worksheet><sheetData><row><c><v>7</v></c></row></sheetData></worksheet>"#.into()),
    ];
    for (n, t) in more { v.retain(|x| x.0 != *n); v.push((n, t.to_string())); }
    made(&v.iter().map(|(n, t)| squeezed(n, t.as_bytes())).collect::<Vec<_>>())
}
#[test]
fn spreadsheets() {
    let r = Room::new("xlsx");
    let s = r#"<worksheet><!-- > --><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="s"><v>1</v></c><c r="D1" t="s"><v>3</v></c></row>
<row r="3"><c r="A3"><v>0.30000000000000004</v></c><c r="B3" s="1"><v>45730</v></c><c r="C3" s="2"><v>45730.396</v></c><c r="D3" s="3"><v>2.5</v></c><c r="E3" s="4"><v>0.155</v></c><c r="F3" s="5"><v>1.5</v></c><c r="G3" s="6"><v>0.25</v></c><c r="H3" s="1"><v>59</v></c></row>
<row><c t="b"><v>1</v></c><c t="inlineStr"><is><t>in &lt;line&gt;</t></is></c><c t="str"><f>A1&amp;B1</f><v>made</v></c><c t="e"><v>#DIV/0!</v></c><c/><c t="s"><v>99</v></c><c><v>1E+25</v></c></row></sheetData></worksheet>"#;
    let p = r.put("a.xlsx", xlsx(s, &[]));
    assert_eq!(sheet::read(&p, 0).unwrap().sheets, ["A & B", "Two"], "neither the hidden one nor the one that lies elsewhere");
    let g = sheet::read(&p, 0).unwrap();
    assert_eq!(g.rows, [vec!["one", "", "two parts A", "<raw> &amp;"], vec![], vec!["0.3", "2025-03-14", "2025-03-14 09:30:14", "2.5", "15.50%", "36:00", "06:00", "1900-02-28"], vec!["TRUE", "in <line>", "made", "#DIV/0!", "", "", "1e25"]]);
    assert_eq!((g.sheet.as_str(), g.sheets.len()), ("A & B", 2));
    assert!(g.cut, "a text that isn't there is not passed over");
    assert_eq!(sheet::read(&p, 1).unwrap().rows, [["7"]]);
    assert!(sheet::read(&p, 2).unwrap_err().contains("no such sheet"));
    // Very far out, very many, very long.
    let far = r#"<worksheet><sheetData><row r="2"><c r="KN2"><v>300</v></c><c r="KO2"><v>301</v></c><c r="ZZZZZZZZZ9"><v>5</v></c></row><row r="1048576"><c><v>1</v></c></row><row r="99999999999999999999"><c><v>1</v></c></row></sheetData></worksheet>"#;
    let g = sheet::read(&r.put("b.xlsx", xlsx(far, &[])), 0).unwrap();
    assert!(g.cut && g.rows.len() == 2 && g.rows[1].len() == 300 && g.rows[1][299] == "300");
    let many = format!("<worksheet><sheetData>{}</sheetData></worksheet>", "<row><c t=\"str\"><v>x</v></c></row>".repeat(20_050));
    let g = sheet::read(&r.put("c.xlsx", xlsx(&many, &[])), 0).unwrap();
    assert!(g.cut && g.rows.len() == 20_000);
    // One long text that every cell points at.
    let wide = format!("<worksheet><sheetData>{}</sheetData></worksheet>", format!("<row>{}</row>", "<c t=\"s\"><v>0</v></c>".repeat(300)).repeat(2000));
    let g = sheet::read(&r.put("d.xlsx", xlsx(&wide, &[("xl/sharedStrings.xml", &format!("<sst><si><t>{}</t></si></sst>", "é".repeat(9000)))])), 0).unwrap();
    assert!(g.cut && g.rows[0][0].chars().count() == 2000 && g.rows.iter().flatten().map(|s| s.len()).sum::<usize>() < 140 << 20);
    // What would grow without end elsewhere means nothing here.
    let bomb = r#"<!DOCTYPE x [<!ENTITY a "aaaa"><!ENTITY b "&a;&a;>"><!ENTITY c SYSTEM "file:///c:/x">]><worksheet><sheetData><row><c t="str"><v>&b;&c;&#0;&#x110000;&amp</v></c></row></sheetData></worksheet>"#;
    assert_eq!(sheet::read(&r.put("e.xlsx", xlsx(bomb, &[])), 0).unwrap().rows, [["&b;&c;&#x110000;&amp"]]);
    for (n, b) in [("f.xlsx", b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1rest".to_vec()), ("g.xlsx", made(&[f("a.txt", b"x")])), ("h.xlsx", vec![])] { assert!(sheet::read(&r.put(n, b), 0).is_err()); }
    assert!(sheet::read(&r.at("f.xlsx"), 0).unwrap_err().contains("password"));
}
#[test]
fn open_document_sheets() {
    let r = Room::new("ods");
    let x = r#"<office:document-content><office:automatic-styles><style:style style:name="h"><style:table-properties table:display="false"/></style:style></office:automatic-styles><office:body><office:spreadsheet><table:tracked-changes><table:table-cell><text:p>no</text:p></table:table-cell></table:tracked-changes>
<table:table table:name="One"><table:table-column/><table:table-row><table:table-cell office:value-type="string"><office:annotation><text:p>note</text:p></office:annotation><text:p>a<text:s text:c="2"/><text:span>b</text:span></text:p><text:p>c</text:p></table:table-cell><table:table-cell table:number-columns-repeated="2"/><table:table-cell office:value-type="float" office:value="1.5" table:number-columns-repeated="2"><text:p>1,50</text:p></table:table-cell><table:table-cell office:date-value="2025-03-14T09:30:00"/><table:table-cell table:number-columns-repeated="16000"/></table:table-row>
<table:table-row table:number-rows-repeated="2"><table:table-cell/></table:table-row><table:table-row table:number-rows-repeated="2"><table:table-cell><text:p>x</text:p></table:table-cell></table:table-row><table:table-row table:number-rows-repeated="1048000"><table:table-cell table:number-columns-repeated="16384"/></table:table-row></table:table>
<table:table table:name="Gone" table:style-name="h"><table:table-row><table:table-cell><text:p>no</text:p></table:table-cell></table:table-row></table:table><table:table table:name="Two"><table:table-row table:number-rows-repeated="18446744073709551615"><table:table-cell table:number-columns-repeated="18446744073709551615"><text:p>x</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#;
    let p = r.put("a.ods", made(&[f("mimetype", b"application/vnd.oasis.opendocument.spreadsheet"), squeezed("content.xml", x.as_bytes())]));
    assert_eq!(sheet::read(&p, 0).unwrap().sheets, ["One", "Two"]);
    let g = sheet::read(&p, 0).unwrap();
    assert_eq!(g.rows, [vec!["a  b\nc", "", "", "1,50", "1,50", "2025-03-14 09:30:00"], vec![], vec![], vec!["x"], vec!["x"]]);
    assert!(!g.cut && g.sheet == "One");
    let g = sheet::read(&p, 1).unwrap();
    assert!(g.cut && g.rows[0].len() == 300 && g.rows.len() <= 20_000);
}
#[test]
fn damaged_spreadsheets() {
    let r = Room::new("bent");
    let good = r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" s="2"><v>45730.4</v></c></row></sheetData></worksheet>"#;
    let mut n = noise(20_000).into_iter();
    for i in 0..300 {
        let mut b = good.as_bytes().to_vec();
        for _ in 0..1 + i % 4 { let k = n.next().unwrap() as usize % b.len(); b[k] = [b'<', b'>', b'"', b'&', 0xff, n.next().unwrap()][i % 6]; }
        if i % 5 == 0 { b.truncate(n.next().unwrap() as usize % b.len()); }
        let mut v = vec![];
        for (name, t) in [("_rels/.rels", &b"<Relationship Id='1' Type='officeDocument' Target='xl/workbook.xml'/>"[..]), ("xl/workbook.xml", b"<sheet name='a' r:id='1'/>"), ("xl/_rels/workbook.xml.rels", b"<Relationship Id='1' Type='worksheet' Target='s.xml'/>"), ("xl/s.xml", &b[..])] { v.push(squeezed(name, t)); }
        let g = sheet::read(&r.put("a.xlsx", made(&v)), 0).unwrap();
        assert!(g.rows.len() <= 20_000);
    }
}
