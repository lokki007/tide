use std::path::PathBuf;
use tide_core::pics::*;

// Small pictures made for these tests: 24 by 16 before turning, and 20 by 12 for those that move.
const JPG: &[u8] = include_bytes!("pics/turned.jpg");
const WEBP: &[u8] = include_bytes!("pics/turned.webp");
const AVIF: &[u8] = include_bytes!("pics/turned.avif");
const TIF: &[u8] = include_bytes!("pics/plain.tif");
const GIFS: &[u8] = include_bytes!("pics/moves.gif");
const PNGS: &[u8] = include_bytes!("pics/moves.png");
const WEBPS: &[u8] = include_bytes!("pics/moves.webp");
const TAKEN: u32 = 1_741_529_100; // 2025-03-09 14:05:00

struct Room(PathBuf);
impl Room { fn new(n: &str) -> Room { let d = std::env::temp_dir().join(format!("tide-pics-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); Room(d) } }
impl Drop for Room { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
/// Numbers that only look random, so that every run is the same.
struct Dice(u64);
impl Dice { fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 } fn to(&mut self, n: usize) -> usize { (self.next() % n as u64) as usize } }

#[test]
fn what_a_camera_wrote() {
    let f = facts_in(JPG).unwrap();
    assert_eq!((f.w, f.h, f.turned, f.taken, f.frames), (16, 24, 6, Some(TAKEN), false));
    assert_eq!((f.camera.as_deref(), f.lens.as_deref(), f.exposure.as_deref()), (Some("Kodak One"), Some("Prime 35"), Some("1/250 s, f/2.8, ISO 100, 35 mm")));
    let w = facts_in(WEBP).unwrap();
    // Windows shows this one lying on its side, whatever it asks for.
    assert_eq!((w.w, w.h, w.turned, w.taken), (24, 16, 1, Some(TAKEN)));
    let a = facts_in(AVIF).unwrap();
    assert_eq!((a.w, a.h, a.turned, a.taken, a.camera.as_deref()), (16, 24, 6, Some(TAKEN), Some("Kodak One")));
    let t = facts_in(TIF).unwrap();
    assert_eq!((t.w, t.h, t.turned, t.taken), (24, 16, 1, None));
}
#[test]
fn sizes_of_every_kind() {
    let size = |b: &[u8]| facts_in(b).map(|f| (f.w, f.h));
    assert_eq!((size(GIFS), size(PNGS), size(WEBPS)), (Some((20, 12)), Some((20, 12)), Some((20, 12))));
    assert!([GIFS, PNGS, WEBPS].iter().all(|b| facts_in(b).unwrap().frames));
    let mut bmp = b"BM".to_vec();
    bmp.extend([0; 12]);
    for v in [40i32, 300, -200] { bmp.extend(v.to_le_bytes()); }
    assert_eq!(size(&bmp), Some((300, 200)));
    let mut psd = b"8BPS\0\x01".to_vec();
    psd.extend([0; 8]);
    for v in [70u32, 90] { psd.extend(v.to_be_bytes()); }
    assert_eq!(size(&psd), Some((90, 70)));
    let mut ico = vec![0, 0, 1, 0, 2, 0];
    for s in [16u8, 0] { ico.extend([s, s, 0, 0, 1, 0, 32, 0, 1, 0, 0, 0, 38, 0, 0, 0]); }
    ico.extend([0; 8]);
    assert_eq!(size(&ico), Some((256, 256)));
    let svg = |t: &str| size(t.as_bytes());
    assert_eq!(svg("<?xml version='1.0'?>\n<!-- <svg width=\"9\" height=\"9\"> -->\n<svg xmlns='a>b' viewBox=\"0 0 120.4 80\">"), Some((120, 80)));
    assert_eq!(svg("\u{feff}<svg width = \"1in\" height='48px' viewBox='0 0 1 1'>"), Some((96, 48)));
    assert_eq!(svg("<svg width='50' height='100%' viewBox='0,0,2,4'/>"), Some((50, 100)));
    assert_eq!(svg("<svg stroke-width='3' data-height='4' viewBox='0 0 7 8'>"), Some((7, 8)));
    for t in ["<svg", "<svg>", "<html><svg viewBox='0 0 1 1'>", "<svg viewBox='0 0 -1 5'>", "<svg viewBox='0 0 NaN inf'>", "<svgx viewBox='0 0 1 1'>", "<", "", "hello <svg viewBox='0 0 1 1'>"] { assert_eq!(svg(t), None, "{t}"); }
    // A film begins the way some photos do.
    assert_eq!(size(b"\0\0\0\x18ftypisom\0\0\0\0isomiso2mdat"), None);
    // An ending does not make a picture.
    assert_eq!(size(b"BM is how this note begins, and it goes on for a while"), None);
}
#[test]
fn a_still_gif_that_goes_round_is_still() {
    let m = moves(GIFS).unwrap();
    let one = m.one(GIFS, 0);
    assert!(!facts_in(&one).unwrap().frames && moves(&one).is_none());
    // Cut in the middle of the first picture there is only the promise to go on.
    let first = GIFS.windows(8).position(|w| w == b"NETSCAPE").unwrap();
    assert!(facts_in(&GIFS[..first + 30]).is_some_and(|f| f.w == 20));
}
#[test]
fn asks_the_disk_little_and_only_here() {
    let r = Room::new("facts");
    let p = r.0.join("a.jpg");
    let mut b = JPG.to_vec();
    b.resize(30 << 20, 0);
    std::fs::write(&p, &b).unwrap();
    let t = std::time::Instant::now();
    for _ in 0..200 { assert_eq!(facts(&p).unwrap().w, 16); }
    let each = t.elapsed().as_micros() / 200;
    println!("{each} millionths of a second each");
    assert!(each < 5000, "{each}");
    assert!(facts(&r.0).is_none() && facts(&r.0.join("none.jpg")).is_none() && facts(&r.0.join("a.jpg.")).is_none());
    if std::os::windows::fs::symlink_file(r"\\localhost\no-such-share\x.jpg", r.0.join("far.jpg")).is_ok() { assert!(facts(&r.0.join("far.jpg")).is_none()); }
}

#[test]
fn four_turns_are_none() {
    for o in 1..=8 {
        assert_eq!((0..4).fold(o, |o, _| turned(o, true)), o);
        assert_eq!(turned(turned(o, true), false), o);
        assert_ne!(turned(o, true), turned(o, false));
        // The same thing worked out from what each number means: mirrored or not stays, one quarter more.
        let ((m, q), (n, r)) = (way(o), way(turned(o, true)));
        assert_eq!((m, (q + 1) % 4), (n, r), "{o}");
    }
    assert_eq!((turned(0, true), turned(99, true)), (6, 6));
}
#[test]
fn a_jpeg_turns_without_a_bit_of_it_changing() {
    let a = turn(JPG.to_vec(), true).unwrap();
    assert_eq!((facts_in(&a).unwrap().turned, a.len()), (3, JPG.len()));
    assert_eq!(a.iter().zip(JPG).filter(|(a, b)| a != b).count(), 1);
    assert_eq!(turn(a, false).unwrap(), JPG);
    // Without any notes, some are added; the picture behind them is the same.
    let i = JPG.windows(2).position(|w| w == [0xff, 0xe1]).unwrap();
    let n = u16::from_be_bytes([JPG[i + 2], JPG[i + 3]]) as usize;
    let bare = [&JPG[..i], &JPG[i + 2 + n..]].concat();
    assert_eq!(facts_in(&bare).unwrap().turned, 1);
    let t = turn(bare.clone(), false).unwrap();
    let f = facts_in(&t).unwrap();
    assert_eq!((f.turned, f.w, f.h), (8, 16, 24));
    assert!(t.ends_with(&bare[i..]));
    assert_eq!(facts_in(&turn(t, true).unwrap()).unwrap().turned, 1);
    // Notes that say nothing about which way is up keep everything else they say.
    let mut mute = JPG.to_vec();
    let at = JPG.windows(4).position(|w| w == [0x12, 1, 3, 0] || w == [1, 0x12, 0, 3]).unwrap();
    let be = JPG[at] == 1;
    // One number lower is a note nobody reads.
    mute[at + be as usize] = 0x11;
    let was = facts_in(&mute).unwrap();
    assert_eq!(was.turned, 1);
    let f = facts_in(&turn(mute, true).unwrap()).unwrap();
    assert_eq!((f.turned, f.taken, f.lens, f.camera, f.exposure), (6, was.taken, was.lens, was.camera, was.exposure));
}
#[test]
fn both_ways_of_writing_it_agree() {
    let words = b"http://ns.adobe.com/xap/1.0/\0<x tiff:Orientation=\"6\"/><tiff:Orientation>6</tiff:Orientation>";
    let mut b = JPG[..2].to_vec();
    b.extend([0xff, 0xe1]);
    b.extend((words.len() as u16 + 2).to_be_bytes());
    b.extend(words);
    b.extend(&JPG[2..]);
    let t = turn(b, true).unwrap();
    let has = |w: &[u8]| t.windows(w.len()).any(|x| x == w);
    assert!(has(b"tiff:Orientation=\"3\"") && has(b"<tiff:Orientation>3<") && !has(b"\"6\""));
}
/// A TIFF of `w` by `h` with one byte to a dot and some notes; `big`: the large end of a number first.
fn tif(w: u32, h: u32, big: bool, more: &[(u16, u16, u32, u32)]) -> Vec<u8> {
    let two = |v: u16| if big { v.to_be_bytes() } else { v.to_le_bytes() };
    let four = |v: u32| if big { v.to_be_bytes() } else { v.to_le_bytes() };
    let mut b = if big { b"MM\0*".to_vec() } else { b"II*\0".to_vec() };
    let px = (w * h).next_multiple_of(2);
    b.extend(four(8 + px));
    b.extend((0..px).map(|i| i as u8));
    let mut l = vec![(0x100u16, 4u16, 1u32, w), (0x101, 4, 1, h), (0x102, 4, 1, 8), (0x103, 4, 1, 1), (0x106, 4, 1, 1), (0x111, 4, 1, 8), (0x117, 4, 1, w * h)];
    l.extend(more);
    l.sort();
    b.extend(two(l.len() as u16));
    for (t, k, n, v) in l { b.extend(two(t)); b.extend(two(k)); b.extend(four(n)); b.extend(four(v)); }
    b.extend(four(0));
    b
}
#[test]
fn a_tiff_keeps_all_but_its_dots() {
    // Behind the lists: words, two numbers with a line through them, and a list of the camera's with a date in it.
    let base = tif(6, 4, true, &[(0x10e, 2, 0, 0), (0x11a, 5, 1, 0), (0x11b, 5, 1, 0), (0x8769, 4, 1, 0)]).len() as u32;
    let mut old = tif(6, 4, true, &[(0x10e, 2, 5, base), (0x11a, 5, 1, base + 6), (0x11b, 5, 1, base + 14), (0x8769, 4, 1, base + 22)]);
    old.extend(b"word\0\0");
    for v in [72u32, 1, 300, 1] { old.extend(v.to_be_bytes()); }
    old.extend([0, 1, 0x90, 3, 0, 2, 0, 0, 0, 20]);
    old.extend((base + 40).to_be_bytes());
    old.extend([0; 4]);
    old.extend(b"2025:03:09 14:05:00\0");
    let f = facts_in(&old).unwrap();
    assert_eq!((f.w, f.h, f.taken), (6, 4, Some(TAKEN)));
    let new = tif(4, 6, false, &[]);
    let t = tif_dots(&old, &new).unwrap();
    let f = facts_in(&t).unwrap();
    assert_eq!((f.w, f.h, f.taken), (4, 6, Some(TAKEN)));
    assert_eq!(t[8..32], new[8..32]);
    let has = |w: &[u8]| t.windows(w.len()).any(|x| x == w);
    assert!(has(b"word\0") && has(&[44, 1, 0, 0, 1, 0, 0, 0, 72, 0, 0, 0, 1, 0, 0, 0]));
    // What was across is down now: the first of the two stands where the number for down points.
    let at = t.windows(8).rposition(|w| w == [0x1b, 1, 5, 0, 1, 0, 0, 0]).unwrap();
    let to = u32::from_le_bytes(t[at + 8..at + 12].try_into().unwrap()) as usize;
    assert_eq!(t[to], 72);
    // Twice is as good as once: nothing is lost on the way.
    assert_eq!(facts_in(&tif_dots(&t, &tif(6, 4, false, &[])).unwrap()).unwrap().taken, Some(TAKEN));
    // Layers, smaller copies, a photo inside, or another page.
    for m in [(0x14a, 4, 1, 8), (0x935c, 7, 4, 0)] { assert!(tif_dots(&tif(6, 4, false, &[m]), &new).is_err()); }
    let mut two = tif(6, 4, false, &[]);
    let n = two.len();
    two[n - 4] = 8;
    assert!(tif_dots(&two, &new).unwrap_err().contains("pages"));
    // A list that leads to itself.
    let round = tif(6, 4, false, &[(0x8769, 4, 1, 32)]);
    assert!(tif_dots(&round, &new).is_err());
}
/// A BMP of `w` by `h` whose dots say where they are; `bits` to a dot, from the bottom up unless `down`.
fn bmp(w: usize, h: usize, bits: usize, down: bool) -> Vec<u8> {
    let row = (w * bits).div_ceil(32) * 4;
    let table = if bits <= 8 { 4usize << bits } else { 0 };
    let mut b = b"BM".to_vec();
    for v in [(54 + table + row * h) as i32, 0, 54 + table as i32, 40, w as i32, if down { -(h as i32) } else { h as i32 }] { b.extend(v.to_le_bytes()); }
    b.extend([1, 0, bits as u8, 0]);
    for v in [0i32, 0, 111, 222, 0, 0] { b.extend(v.to_le_bytes()); }
    b.extend((0..table).map(|i| i as u8));
    let mut px = vec![0u8; row * h];
    for y in 0..h { for x in 0..w { set(&mut px, row, bits, x, if down { y } else { h - 1 - y }, x * 7 + y * 31 + 1); } }
    b.extend(px);
    b
}
fn set(px: &mut [u8], row: usize, bits: usize, x: usize, y: usize, v: usize) {
    if bits >= 8 { for k in 0..bits / 8 { px[y * row + x * bits / 8 + k] = (v * (k + 1)) as u8; } } else { px[y * row + x * bits / 8] |= ((v & ((1 << bits) - 1)) << (8 - bits - x * bits % 8)) as u8; }
}
/// The dot seen at a place, whichever way the lines are stored.
fn dot(b: &[u8], x: usize, y: usize) -> Vec<u8> {
    let n = |o: usize| i32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let (from, w, h, bits) = (n(10) as usize, n(18) as usize, n(22), b[28] as usize);
    let row = (w * bits).div_ceil(32) * 4;
    let l = from + if h < 0 { y } else { h as usize - 1 - y } * row;
    if bits >= 8 { b[l + x * bits / 8..][..bits / 8].to_vec() } else { vec![b[l + x * bits / 8] >> (8 - bits - x * bits % 8) & ((1 << bits) - 1)] }
}
#[test]
fn a_bmp_turns_dot_by_dot() {
    for bits in [1, 4, 8, 16, 24, 32] { for down in [false, true] {
        let (w, h) = (37, 21);
        let b = bmp(w, h, bits, down);
        let t = turn(b.clone(), true).unwrap();
        assert_eq!(facts_in(&t).map(|f| (f.w, f.h)), Some((h as u32, w as u32)));
        for y in 0..w { for x in 0..h { assert_eq!(dot(&t, x, y), dot(&b, y, h - 1 - x), "{bits} {down} {x} {y}"); } }
        assert_eq!(turn(t, false).unwrap(), b);
    } }
    let mut long = bmp(5, 5, 24, false);
    long.extend([7; 40]);
    assert!(turn(long, true).is_err());
    assert!(turn(bmp(5, 5, 24, false)[..90].to_vec(), true).is_err());
}
#[test]
fn dots_go_where_the_number_says() {
    // Two by three, one number each; what a camera means by 1 to 8, written out by hand.
    let px = [1, 2, 3, 4, 5, 6];
    let want: [&[u8]; 8] = [&[1, 2, 3, 4, 5, 6], &[2, 1, 4, 3, 6, 5], &[6, 5, 4, 3, 2, 1], &[5, 6, 3, 4, 1, 2], &[1, 3, 5, 2, 4, 6], &[5, 3, 1, 6, 4, 2], &[6, 4, 2, 5, 3, 1], &[2, 4, 6, 1, 3, 5]];
    for o in 1..=8u8 {
        let (v, w, h) = spin(&px, 2, 3, 8, 2, 1, o);
        assert_eq!((v.as_slice(), w * h), (want[o as usize - 1], 6), "{o}");
        // Shown as asked and then turned is the same as asking for one quarter more.
        for right in [true, false] {
            let a = spin(&v, w, h, 8, w, 1, if right { 6 } else { 8 }).0;
            assert_eq!(spin(&px, 2, 3, 8, 2, 1, turned(o, right)).0, a);
        }
    }
}
#[test]
fn what_can_t_be_turned_says_so() {
    for b in [GIFS, PNGS, WEBP, AVIF, TIF, b"", b"\xff\xd8\xff", b"nothing"] { let e = turn(b.to_vec(), true).unwrap_err(); assert!(!e.is_empty() && e.len() < 120, "{e}"); }
}
#[test]
fn notes_go_along_and_the_place_only_if_wanted() {
    for b in [JPG, WEBP, AVIF] {
        let with = notes_for_in(b, 12, 8, true).unwrap();
        let bare = notes_for_in(b, 12, 8, false).unwrap();
        assert!(with.len() > bare.len());
        // The tag that leads to the place, in either order of bytes.
        let place = |v: &[u8]| v.windows(4).any(|w| w == [0x25, 0x88, 4, 0] || w == [0x88, 0x25, 0, 4]);
        assert!(place(&with) && !place(&bare));
        let mut plain = JPG[..2].to_vec();
        let i = JPG.windows(2).position(|w| w == [0xff, 0xdb]).unwrap();
        plain.extend(&JPG[i..]);
        let f = facts_in(&with_notes(plain, &bare)).unwrap();
        assert_eq!((f.turned, f.taken, f.camera.as_deref(), f.lens.as_deref(), f.exposure.as_deref()), (1, Some(TAKEN), Some("Kodak One"), Some("Prime 35"), Some("1/250 s, f/2.8, ISO 100, 35 mm")));
        let f = facts_in(&with_notes(PNGS.to_vec(), &with)).unwrap();
        assert_eq!((f.taken, f.turned, f.w), (Some(TAKEN), 1, 20));
    }
    assert!(notes_for_in(GIFS, 1, 1, true).is_none());
}

#[test]
fn moving_pictures_come_apart() {
    for (b, n) in [(GIFS, "gif"), (PNGS, "png"), (WEBPS, "webp")] {
        let m = moves(b).unwrap();
        assert_eq!((m.w, m.h, m.steps.iter().map(|s| s.ms).collect::<Vec<_>>()), (20, 12, vec![50, 100, 150, 200]), "{n}");
        for (i, s) in m.steps.iter().enumerate() { assert_eq!(facts_in(&m.one(b, i)).map(|f| (f.w, f.h, f.frames)), Some((s.w, s.h, false)), "{n} {i}"); }
        assert!(m.one(b, 99).is_empty());
        // Half of it still shows what came in.
        if n == "gif" { assert!(moves(&b[..b.len() - 40]).unwrap().steps.len() < 4); }
    }
}
#[test]
fn each_step_leaves_what_it_should() {
    let at = |x, side, after, over| { let mut s = moves(GIFS).unwrap().steps[0].clone(); (s.x, s.y, s.w, s.h, s.after, s.over) = (x, 0, side, side, after, over); s };
    let dot = |x, after, over| at(x, 1, after, over);
    let (red, half) = ([0, 0, 255, 255], [128, 0, 0, 128]);
    let mut s = Stage::new(3, 1);
    s.put(&dot(0, After::Stay, true), &red);
    s.put(&dot(1, After::Back, true), &red);
    s.put(&dot(2, After::Clear, true), &red);
    assert_eq!(s.data, [red, [0; 4], red].concat());
    s.put(&dot(0, After::Stay, true), &half);
    assert_eq!(s.data, [[128, 0, 127, 255], [0; 4], [0; 4]].concat());
    s.put(&dot(0, After::Stay, false), &half);
    assert_eq!(s.data[..4], half);
    // Over the edge, far away, or with fewer dots than promised.
    s.put(&dot(3, After::Back, true), &red);
    s.put(&dot(u32::MAX, After::Clear, true), &red);
    s.put(&at(2, 9, After::Back, true), &[255; 9 * 9 * 4]);
    s.put(&at(2, 9, After::Back, true), &[255; 5]);
    assert_eq!(s.data[8..], [0; 4]);
}
/// Files from strangers. Nothing here may fall over, hang or ask for much memory.
#[test]
fn broken_on_purpose() {
    let mut d = Dice(0x9e37_79b9_7f4a_7c15);
    let t = std::time::Instant::now();
    let small = bmp(9, 7, 4, false);
    let all = [JPG, WEBP, AVIF, TIF, GIFS, PNGS, WEBPS, &small, b"<svg width='10' height='20' viewBox='0 0 10 20'><g/></svg>"];
    for b in all {
        for i in 0..b.len() { look(b[..i].to_vec()); }
        for _ in 0..6000 {
            let mut v = b.to_vec();
            for _ in 0..1 + d.to(6) {
                // Most of what matters stands at the beginning.
                let i = if d.to(3) > 0 { d.to(v.len().min(400)) } else { d.to(v.len()) };
                match d.to(5) {
                    0 => v[i] = d.next() as u8, 1 => v[i] = [0, 1, 0x7f, 0x80, 0xff][d.to(5)], 2 => v[i] ^= 1 << d.to(8),
                    3 => for k in i..(i + 4).min(v.len()) { v[k] = [0xff, 0][d.to(2)]; },
                    _ => { let (x, n) = (d.to(v.len()), d.to(24)); let c = v[x..(x + n).min(v.len())].to_vec(); v.splice(i..i, c); }
                }
            }
            look(v);
        }
    }
    println!("{:?}", t.elapsed());
    fn look(v: Vec<u8>) {
        let _ = (facts_in(&v), sort_in(&v), png_dots(&v, PNGS), png_dots(PNGS, &v), tif_dots(&v, TIF), tif_dots(TIF, &v));
        if let Some(n) = notes_for_in(&v, 5, 6, true) { assert!(n.len() < 64 << 10); let _ = facts_in(&with_notes(v.clone(), &n)); }
        if let Some(m) = moves(&v) {
            let mut s = (m.w as u64 * m.h as u64 <= 1 << 16).then(|| Stage::new(m.w, m.h));
            for (i, k) in m.steps.iter().enumerate() {
                assert!(m.one(&v, i).len() < v.len() + 2000);
                if let Some(s) = &mut s { if k.w as u64 * k.h as u64 <= 1 << 16 { s.put(k, &vec![200; (k.w * k.h * 4) as usize]); } }
            }
        }
        for right in [true, false] { if let Ok(n) = turn(v.clone(), right) { assert!(n.len() < v.len() * 2 + 100); } }
    }
}

// Likeness: made-up photos and screens, drawn as a rule for each dot so that they can be shown in any size.
type Draw = Box<dyn Fn(f64, f64) -> f64>;
fn photo(seed: u64) -> Draw {
    let mut d = Dice(seed * 7919 + 13);
    let mut r = move || d.to(1000) as f64 / 1000.0;
    let sky = (r() * 80.0 + 120.0, r() * 90.0);
    let v: Vec<[f64; 5]> = (0..14).map(|_| [r(), r(), 0.05 + r() * 0.25, 0.05 + r() * 0.25, r() * 220.0 - 110.0]).collect();
    Box::new(move |x, y| sky.0 - sky.1 * y + v.iter().map(|b| b[4] * (-((x - b[0]) / b[2]).powi(2) - ((y - b[1]) / b[3]).powi(2)).exp()).sum::<f64>())
}
/// A program with a bar at the top and one at the side that never change, and lines of words that do.
fn screen(seed: u64) -> Draw {
    let mut d = Dice(seed * 104_729 + 77);
    let mut side = Dice(5);
    let names: Vec<f64> = (0..20).map(|_| 0.04 + side.to(100) as f64 / 1100.0).collect();
    let lines: Vec<(f64, f64)> = (0..40).map(|_| { let a = d.to(5) as f64 * 0.03; (0.2 + a, if d.to(8) == 0 { 0.0 } else { 0.2 + a + 0.05 + d.to(600) as f64 / 1000.0 }) }).collect();
    Box::new(move |x, y| {
        let ink = |i: f64| if (i * 2.0).fract() < 0.5 { 90.0 } else { 0.0 };
        if y < 0.04 { return 70.0; }
        if x < 0.16 { return 45.0 + if x > 0.02 && x < names[((y * 40.0) as usize / 2).min(19)] && (y * 40.0).fract() < 0.5 { ink(x * 300.0) } else { 0.0 }; }
        let (a, z) = lines[((y * 40.0) as usize).min(39)];
        30.0 + if x > a && x < z && (y * 40.0).fract() < 0.6 { ink(x * 300.0) + 40.0 } else { 0.0 }
    })
}
/// What is seen of it between two corners, 32 by 32, each dot the mean of 36; `f` is what happened to the brightness.
fn seen(p: &Draw, cut: [f64; 4], f: &dyn Fn(f64, usize) -> f64) -> Print {
    const K: usize = 6;
    let mut g = vec![0u8; 1024];
    for (i, g) in g.iter_mut().enumerate() {
        let mut sum = 0.0;
        for k in 0..K * K {
            let (x, y) = (((i % 32) as f64 + ((k % K) as f64 + 0.5) / K as f64) / 32.0, ((i / 32) as f64 + ((k / K) as f64 + 0.5) / K as f64) / 32.0);
            sum += f(p(cut[0] + x * (cut[2] - cut[0]), cut[1] + y * (cut[3] - cut[1])), i).clamp(0.0, 255.0);
        }
        *g = (sum / (K * K) as f64).round() as u8;
    }
    print(&g)
}
const ALL: [f64; 4] = [0.0, 0.0, 1.0, 1.0];
#[test]
fn copies_are_found_and_other_pictures_are_not() {
    let mut v = vec![];
    let n = 60;
    for s in 0..n {
        let p = photo(s as u64);
        let same = |v: f64, _: usize| v;
        // Saved again: small mistakes that differ from place to place.
        let again = |v: f64, i: usize| v + ((i * 7919) % 5) as f64 - 2.0;
        v.push((seen(&p, ALL, &same), 3000, 2000, 4_000_000, 50));
        v.push((seen(&p, ALL, &again), 3000, 2000, 900_000, 60));
        v.push((seen(&p, ALL, &again), 1200, 800, 200_000, 70));
        v.push((seen(&p, ALL, &|v, _| v * 1.06 + 4.0), 3000, 2000, 3_000_000, 80));
        v.push((seen(&p, [0.0, 0.0, 0.98, 1.0], &same), 2940, 2000, 3_900_000, 90));
        v.push((seen(&p, [0.01, 0.01, 0.99, 0.99], &again), 2940, 1960, 800_000, 95));
    }
    let g = groups(&v, ALIKE);
    // Never two different ones together, and nearly every copy found.
    for g in &g { assert!(g.iter().all(|i| i / 6 == g[0] / 6), "{g:?}"); assert_eq!(g[0] % 6, 0); }
    let found: usize = g.iter().map(|g| g.len()).sum();
    println!("{found} of {}", v.len());
    assert!(found * 100 >= v.len() * 95);
}
#[test]
fn screens_of_one_program_stay_apart() {
    let v: Vec<_> = (0..120).map(|s| (seen(&screen(s), ALL, &|v, _| v), 1920, 1080, 300_000 + s, s as u32)).collect();
    assert!(v.iter().all(|p| !p.0.plain()));
    let g = groups(&v, ALIKE);
    assert!(g.is_empty(), "{g:?}");
    // The same screen, saved smaller, is found all the same.
    let mut w = v.clone();
    w.push((seen(&screen(3), ALL, &|v, i| v + (i % 3) as f64), 960, 540, 50_000, 500));
    assert_eq!(groups(&w, ALIKE), vec![vec![3, 120]]);
}
#[test]
fn next_to_nothing_is_like_nothing() {
    let white: Draw = Box::new(|_, _| 255.0);
    let page: Draw = Box::new(|_, y| if y < 0.05 { 225.0 } else { 255.0 });
    let cursor: Draw = Box::new(|x, y| if x < 0.02 && y < 0.05 { 0.0 } else { 250.0 });
    let fog: Draw = Box::new(|x, y| 128.0 + ((x * 900.0) as i64 ^ (y * 700.0) as i64) as f64 % 2.0);
    let v: Vec<_> = [&white, &page, &cursor, &fog, &white, &page].iter().map(|p| (seen(p, ALL, &|v, _| v), 800, 600, 10, 1)).collect();
    assert!(v.iter().all(|p| p.0.plain()), "{v:?}");
    assert!(groups(&v, 23).is_empty());
    assert_eq!((alike(v[0].0, v[1].0), print(&[]), print(&[1; 1000])), (128, Print::default(), Print::default()));
    // Black and white halves are few steps, too; two of them must not be taken for the same picture by that alone.
    assert!(groups(&[], 10).is_empty() && groups(&[(Print { steps: 1, waves: 1 }, 0, 0, 0, 0); 3], 10).is_empty());
}
#[test]
fn the_best_leads_and_nothing_chains() {
    let p = |bits: u32| Print { steps: (1u64 << bits) - 1, waves: 0xff00 };
    // Largest, then most bytes, then oldest.
    let v = [(p(0), 100, 100, 9, 9), (p(1), 200, 200, 5, 9), (p(1), 200, 200, 7, 9), (p(2), 200, 200, 7, 3)];
    assert_eq!(groups(&v, 10), vec![vec![3, 2, 1, 0]]);
    // Each is like the one before, the last is not like the first.
    let v: Vec<_> = (0..5).map(|i| (p(i * 8), 100 + i, 100 + i, 5, 5)).collect();
    assert_eq!(groups(&v, 10), vec![vec![4, 3], vec![2, 1]]);
    // Another shape is another picture.
    assert!(groups(&[(p(3), 100, 200, 1, 1), (p(3), 200, 100, 1, 1)], 10).is_empty());
}
#[test]
fn a_hundred_thousand_at_once() {
    let mut d = Dice(99);
    let mut v = vec![];
    // Half of them from few programs, whose pictures share most of what can be seen.
    let base: Vec<Print> = (0..40).map(|_| Print { steps: d.next(), waves: d.next() }).collect();
    for i in 0..100_000usize {
        let mut p = if i % 2 == 0 { Print { steps: d.next(), waves: d.next() } } else { base[d.to(40)] };
        if i % 2 == 1 { for _ in 0..30 { if d.to(2) == 0 { p.steps ^= 1 << d.to(64) } else { p.waves ^= 1 << d.to(64) } } }
        v.push((p, 1920, 1080 + (i % 3) as u32, i as u64, 5));
    }
    for i in 0..1000 { let mut c = v[i * 7]; c.0.steps ^= 5; c.1 = 1910; c.4 = 9; v.push(c); }
    let t = std::time::Instant::now();
    let g = groups(&v, ALIKE);
    let took = t.elapsed();
    println!("{took:?}, {} groups", g.len());
    let mut of = vec![usize::MAX; v.len()];
    for (k, g) in g.iter().enumerate() { for i in g { assert_eq!(of[*i], usize::MAX); of[*i] = k; } }
    let found = (0..1000).filter(|i| of[100_000 + i] != usize::MAX && of[100_000 + i] == of[i * 7]).count();
    assert!(found > 980, "{found}");
    assert!(took.as_secs() < 20);
    // The same answer as asking about every pair, on a part that is small enough for it.
    let w = &v[98_000..];
    let g = groups(w, 20);
    for g in &g { for i in &g[1..] { assert!(alike(w[g[0]].0, w[*i].0) <= 20); } }
    let lead: Vec<usize> = { let mut lone = vec![true; w.len()]; for g in &g { for i in g { lone[*i] = false; } } (0..w.len()).filter(|i| lone[*i]).collect() };
    for (n, a) in lead.iter().enumerate() { for b in &lead[..n] { assert!(alike(w[*a].0, w[*b].0) > if (w[*a].1, w[*a].2) == (w[*b].1, w[*b].2) { 8 } else { 20 }); } }
}
