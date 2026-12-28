//! What a picture file says about itself, turning one without touching its pixels, which pictures look alike,
//! and the steps of moving ones. All of it is read by this file alone, from files that strangers made.
use crate::dir;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// How much is read in one go, and how often at most before a file counts as nonsense.
const BITE: usize = 32 << 10;
const BITES: u32 = 48;
/// Parts of a file that are looked at, one after another, before giving up.
const PARTS: usize = 400;
/// Entries in one list of notes. Cameras write about 60.
const NOTES: usize = 512;
/// Letters of a camera's or a lens' name.
const LETTERS: usize = 80;
/// Notes that go along into a new picture, in bytes. A JPEG has room for 65 533.
const CARRY: usize = 48 << 10;
/// Pictures in one moving picture.
pub const STEPS: usize = 10_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// As a person sees it, after turning.
    pub w: u32,
    pub h: u32,
    /// How the file asks to be turned, 1 to 8 as cameras count it; 1 is upright. Only where Windows does as it is asked: in
    /// a PNG, WebP or TIFF it doesn't (tried in December 2026), so such a picture is seen the way it is stored, and that is
    /// what counts here. For HEIC and AVIF the pixels Windows gives are turned already; for a JPEG whoever draws them has to.
    pub turned: u8,
    /// What the clock of the camera showed, in seconds since 1970 as if that clock ran in Greenwich.
    pub taken: Option<u32>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    /// "1/250 s, f/2.8, ISO 100, 35 mm"
    pub exposure: Option<String>,
    /// It moves.
    pub frames: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort { Png, Jpg, Gif, Bmp, Webp, Tif, Heic, Psd, Ico, Svg }

/// Reads the beginning of the file and little else: well under 1 ms when Windows still has it in memory, but a
/// sleeping disk has to wake, so ask on a worker. `None` for what is no picture, is kept online, or leads to another computer.
pub fn facts(p: &Path) -> Option<Facts> {
    let mut f = open(p)?;
    let mut s = Src::new(&mut f, BITES)?;
    let (sort, mut f, notes) = seen(&mut s)?;
    // Raw photos are TIFFs inside, and those are shown the way the camera was held.
    if sort == Sort::Tif && raw(p) {
        f.turned = notes.and_then(|t| t.read(&mut s)).and_then(|n| n.turned).unwrap_or(1);
        if f.turned >= 5 { std::mem::swap(&mut f.w, &mut f.h); }
    }
    Some(f)
}
/// Whether something that is built like a TIFF is a raw photo, going by its name.
pub fn raw(p: &Path) -> bool { !matches!(crate::kind::ext(&p.to_string_lossy()).to_ascii_lowercase().as_str(), "tif" | "tiff") }
/// The same for bytes that are there already.
pub fn facts_in(b: &[u8]) -> Option<Facts> { seen(&mut Src::new(&mut std::io::Cursor::new(b), BITES)?).map(|s| s.1) }
/// What kind of picture this is, by what is in it and not by its name.
pub fn sort_in(b: &[u8]) -> Option<Sort> {
    let mut c = std::io::Cursor::new(b);
    let mut s = Src::new(&mut c, 3)?;
    // Many things begin like a drawing.
    sniff(&mut s).filter(|k| *k != Sort::Svg || svg(&mut s).is_some())
}
fn open(p: &Path) -> Option<std::fs::File> {
    if dir::leads_out(p) || dir::online(p) { return None; }
    std::fs::File::open(dir::exact(p)).ok()
}

trait Bytes: Read + Seek {}
impl<T: Read + Seek> Bytes for T {}
/// A window on a file that moves along. Every question about bytes that are not there gets `None`.
struct Src<'a> { r: &'a mut dyn Bytes, len: u64, buf: Vec<u8>, at: u64, left: u32 }
impl<'a> Src<'a> {
    fn new(r: &'a mut dyn Bytes, bites: u32) -> Option<Src<'a>> { let len = r.seek(SeekFrom::End(0)).ok()?; Some(Src { r, len, buf: vec![], at: 0, left: bites }) }
    fn get(&mut self, off: u64, n: usize) -> Option<&[u8]> {
        let end = off.checked_add(n as u64)?;
        if end > self.len || n > 1 << 20 { return None; }
        if off < self.at || end > self.at + self.buf.len() as u64 {
            self.left = self.left.checked_sub(1 + (n / BITE) as u32)?;
            self.r.seek(SeekFrom::Start(off)).ok()?;
            self.buf.clear();
            self.at = off;
            Read::take(&mut *self.r, n.max(BITE) as u64).read_to_end(&mut self.buf).ok()?;
        }
        let i = (off - self.at) as usize;
        self.buf.get(i..i + n)
    }
    fn u8(&mut self, o: u64) -> Option<u8> { self.get(o, 1).map(|b| b[0]) }
    fn le16(&mut self, o: u64) -> Option<u32> { self.get(o, 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as u32) }
    fn be16(&mut self, o: u64) -> Option<u32> { self.get(o, 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as u32) }
    fn le24(&mut self, o: u64) -> Option<u32> { self.get(o, 3).map(|b| u32::from_le_bytes([b[0], b[1], b[2], 0])) }
    fn le32(&mut self, o: u64) -> Option<u32> { self.get(o, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) }
    fn be32(&mut self, o: u64) -> Option<u32> { self.get(o, 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]])) }
    /// A number of `n` bytes, 0 to 8, the large end first.
    fn be(&mut self, o: u64, n: usize) -> Option<u64> { if n > 8 { return None; } self.get(o, n).map(|b| b.iter().fold(0, |a, c| a << 8 | *c as u64)) }
}

/// Size before turning, and where the notes of the camera are.
#[derive(Default)]
struct Raw { w: u32, h: u32, turned: Option<u8>, frames: bool, notes: Option<Tiff> }

fn sniff(s: &mut Src) -> Option<Sort> {
    let n = s.len.min(32) as usize;
    let b = s.get(0, n)?;
    let ftyp = b.len() >= 12 && &b[4..8] == b"ftyp";
    Some(match b {
        _ if b.starts_with(b"\x89PNG\r\n\x1a\n") => Sort::Png,
        _ if b.starts_with(b"\xff\xd8\xff") => Sort::Jpg,
        _ if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") => Sort::Gif,
        _ if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") => Sort::Webp,
        _ if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") => Sort::Tif,
        _ if b.starts_with(b"8BPS\0\x01") || b.starts_with(b"8BPS\0\x02") => Sort::Psd,
        _ if b.starts_with(b"BM") => Sort::Bmp,
        _ if b.starts_with(&[0, 0, 1, 0]) || b.starts_with(&[0, 0, 2, 0]) => Sort::Ico,
        _ if ftyp => {
            let size = s.be32(0)?.clamp(16, 256) as usize;
            let b = s.get(0, size)?;
            // One of its names has to be a picture's; films begin the same way.
            let named = |n: &[u8]| matches!(n, b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1" | b"avif" | b"avis");
            if !named(&b[8..12]) && !b[16..].chunks_exact(4).any(named) { return None; }
            Sort::Heic
        }
        _ => {
            let b = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b);
            if b.trim_ascii_start().first() != Some(&b'<') { return None; }
            Sort::Svg
        }
    })
}
fn seen(s: &mut Src) -> Option<(Sort, Facts, Option<Tiff>)> {
    let sort = sniff(s)?;
    let r = match sort {
        Sort::Png => png(s)?, Sort::Jpg => jpg(s)?, Sort::Gif => gif(s)?, Sort::Bmp => bmp(s)?, Sort::Webp => webp(s)?, Sort::Tif => tif(s)?,
        Sort::Heic => heic(s)?, Sort::Ico => ico(s)?, Sort::Svg => svg(s)?,
        Sort::Psd => Raw { w: s.be32(18)?, h: s.be32(14)?, ..Raw::default() },
    };
    if r.w == 0 || r.h == 0 { return None; }
    let mut f = Facts { w: r.w, h: r.h, turned: 1, frames: r.frames, ..Facts::default() };
    let mut notes = Notes::default();
    // Notes that make no sense don't make the picture wrong.
    if let Some(t) = r.notes { notes = t.read(s).unwrap_or_default(); }
    f.turned = r.turned.or(notes.turned.filter(|_| sort == Sort::Jpg)).unwrap_or(1);
    if f.turned >= 5 { std::mem::swap(&mut f.w, &mut f.h); }
    (f.taken, f.camera, f.lens, f.exposure) = (notes.taken, notes.camera, notes.lens, notes.exposure);
    Some((sort, f, r.notes))
}

fn png(s: &mut Src) -> Option<Raw> {
    if s.get(12, 4)? != b"IHDR" { return None; }
    let mut r = Raw { w: s.be32(16)?, h: s.be32(20)?, ..Raw::default() };
    let mut at = 8u64;
    for _ in 0..PARTS {
        let Some(n) = s.be32(at) else { break };
        let Some(k) = s.get(at + 4, 4).map(|k| [k[0], k[1], k[2], k[3]]) else { break };
        match &k { b"IDAT" | b"IEND" => break, b"acTL" => r.frames = s.be32(at + 8).unwrap_or(0) > 1, b"eXIf" => r.notes = Tiff::at(s, at + 8, at + 8 + n as u64), _ => {} }
        at += n as u64 + 12;
    }
    Some(r)
}
/// Where each part of a JPEG begins and ends, without its two bytes of name and two of length, up to the picture.
fn segments(s: &mut Src, mut f: impl FnMut(&mut Src, u8, u64, u64) -> bool) -> Option<()> {
    let mut at = 2u64;
    for _ in 0..PARTS {
        if s.u8(at)? != 0xff { return None; }
        // Any number of these may stand before a name.
        while s.u8(at + 1)? == 0xff { at += 1; }
        let k = s.u8(at + 1)?;
        if matches!(k, 0x01 | 0xd0..=0xd8) { at += 2; continue; }
        if k == 0xd9 || k == 0 { return None; }
        let n = s.be16(at + 2)? as u64;
        if n < 2 { return None; }
        if !f(s, k, at + 4, at + 2 + n) || k == 0xda { return Some(()); }
        at += 2 + n;
    }
    None
}
/// The part that says how large the picture is; three of the names between them mean something else.
fn frame(k: u8) -> bool { matches!(k, 0xc0..=0xcf) && !matches!(k, 0xc4 | 0xc8 | 0xcc) }
fn jpg(s: &mut Src) -> Option<Raw> {
    let mut r = Raw::default();
    segments(s, |s, k, a, z| {
        match k {
            0xe1 if r.notes.is_none() && z - a > 14 && s.get(a, 6) == Some(b"Exif\0\0") => r.notes = Tiff::at(s, a + 6, z),
            _ if frame(k) => { (r.h, r.w) = (s.be16(a + 1).unwrap_or(0), s.be16(a + 3).unwrap_or(0)); return false; }
            _ => {}
        }
        true
    });
    Some(r)
}
fn gif(s: &mut Src) -> Option<Raw> {
    let mut r = Raw { w: s.le16(6)?, h: s.le16(8)?, ..Raw::default() };
    let table = |f: u8| if f & 0x80 != 0 { 3u64 << ((f & 7) + 1) } else { 0 };
    let mut at = 13 + table(s.u8(10)?);
    let (mut n, mut round) = (0, false);
    // Blocks of at most 255 bytes, so a second picture far down is never reached. That it is meant to go round says enough then.
    let sure = (|| loop {
        match s.u8(at)? {
            0x2c => {
                n += 1;
                if n == 1 && (r.w == 0 || r.h == 0) { (r.w, r.h) = (s.le16(at + 5)?, s.le16(at + 7)?); }
                if n > 1 { return Some(()); }
                at += 11 + table(s.u8(at + 9)?);
            }
            0x21 => { round |= s.u8(at + 1)? == 0xff && s.get(at + 3, 8)? == b"NETSCAPE"; at += 2; }
            0x3b => return Some(()),
            _ => return Some(()),
        }
        loop { let k = s.u8(at)? as u64; at += 1 + k; if k == 0 { break; } }
    })();
    r.frames = n > 1 || sure.is_none() && round && n == 1;
    Some(r)
}
fn bmp(s: &mut Src) -> Option<Raw> {
    let (w, h) = match s.le32(14)? { 12 => (s.le16(18)?, s.le16(20)?), 16..=1024 => (s.le32(18)?, s.le32(22)?), _ => return None };
    // A height below nothing says that the first line is on top.
    Some(Raw { w: if w > i32::MAX as u32 { 0 } else { w }, h: (h as i32).unsigned_abs(), ..Raw::default() })
}
fn webp(s: &mut Src) -> Option<Raw> {
    let mut r = Raw::default();
    let mut at = 12u64;
    for _ in 0..PARTS {
        let Some(k) = s.get(at, 4).map(|k| [k[0], k[1], k[2], k[3]]) else { break };
        let Some(n) = s.le32(at + 4) else { break };
        let a = at + 8;
        match &k {
            b"VP8X" => { r.frames = s.u8(a)? & 2 != 0; (r.w, r.h) = (s.le24(a + 4)? + 1, s.le24(a + 7)? + 1); if s.u8(a)? & 8 == 0 { break; } }
            b"VP8 " if r.w == 0 => { if s.get(a + 3, 3)? != [0x9d, 1, 0x2a] { return None; } (r.w, r.h) = (s.le16(a + 6)? & 0x3fff, s.le16(a + 8)? & 0x3fff); break; }
            b"VP8L" if r.w == 0 => { if s.u8(a)? != 0x2f { return None; } let v = s.le32(a + 1)?; (r.w, r.h) = ((v & 0x3fff) + 1, (v >> 14 & 0x3fff) + 1); break; }
            b"EXIF" => { let skip = if s.get(a, 6) == Some(b"Exif\0\0") { 6 } else { 0 }; r.notes = Tiff::at(s, a + skip, a + n as u64); break; }
            _ => {}
        }
        at = a + n as u64 + (n & 1) as u64;
    }
    Some(r)
}
fn ico(s: &mut Src) -> Option<Raw> {
    let n = s.le16(4)?.min(256);
    let mut r = Raw::default();
    for i in 0..n as u64 {
        // Nothing stands for 256.
        let side = |b: u8| if b == 0 { 256 } else { b as u32 };
        let (w, h) = (side(s.u8(6 + 16 * i)?), side(s.u8(7 + 16 * i)?));
        if s.u8(9 + 16 * i)? != 0 || s.le32(18 + 16 * i)? as u64 >= s.len { return None; }
        if w * h > r.w * r.h { (r.w, r.h) = (w, h); }
    }
    Some(r)
}
fn tif(s: &mut Src) -> Option<Raw> {
    let t = Tiff::at(s, 0, s.len)?;
    let mut r = Raw { notes: Some(t), ..Raw::default() };
    let first = t.first(s)?;
    let first = t.list(s, first)?;
    let mut lists = vec![];
    // Raw photos keep a small picture first and the real one in a list below.
    if let Some(e) = first.iter().find(|e| e.tag == 0x14a) { for i in 0..e.n.min(8) { if let Some(l) = t.num(s, e, i).and_then(|o| t.list(s, o)) { lists.push(l) } } }
    lists.insert(0, first);
    for l in &lists {
        let mut one = |tag| l.iter().find(|e| e.tag == tag).and_then(|e| t.num(s, e, 0));
        if let (Some(w), Some(h)) = (one(0x100), one(0x101)) { if w as u64 * h as u64 > r.w as u64 * r.h as u64 { (r.w, r.h) = (w, h); } }
    }
    Some(r)
}

/// The boxes between `a` and `z`: name, beginning and end of what is in them.
fn boxes(s: &mut Src, a: u64, z: u64) -> Vec<([u8; 4], u64, u64)> {
    let (mut at, mut v) = (a, vec![]);
    while v.len() < PARTS {
        if at.checked_add(8).is_none_or(|e| e > z) { break; }
        let (Some(n), Some(k)) = (s.be32(at), s.get(at + 4, 4).map(|k| [k[0], k[1], k[2], k[3]])) else { break };
        let (head, n) = match n { 0 => (8, z - at), 1 => match s.be(at + 8, 8) { Some(n) => (16, n), None => break }, n => (8, n as u64) };
        let Some(end) = at.checked_add(n) else { break };
        if n < head || end > z { break; }
        v.push((k, at + head, end));
        at = end;
    }
    v
}
fn heic(s: &mut Src) -> Option<Raw> {
    let top = boxes(s, 0, s.len);
    let find = |v: &[([u8; 4], u64, u64)], k: &[u8; 4]| v.iter().find(|b| &b.0 == k).map(|b| (b.1, b.2));
    let moves = matches!(s.get(8, 4)?, b"avis" | b"msf1" | b"hevc" | b"hevx") && find(&top, b"moov").is_some();
    let (a, z) = find(&top, b"meta")?;
    let meta = boxes(s, a + 4, z);
    let (p, _) = find(&meta, b"pitm")?;
    let main = if s.u8(p)? == 0 { s.be16(p + 4)? } else { s.be32(p + 4)? };
    let iprp = find(&meta, b"iprp").map(|(a, z)| boxes(s, a, z))?;
    let props = find(&iprp, b"ipco").map(|(a, z)| boxes(s, a, z))?;
    let mut r = Raw { frames: moves, turned: Some(1), ..Raw::default() };
    for (a, z) in iprp.iter().filter(|b| &b.0 == b"ipma").map(|b| (b.1, b.2)) {
        let (v, wide) = (s.u8(a)?, s.u8(a + 3)? & 1 == 1);
        let mut at = a + 8;
        for _ in 0..s.be32(a + 4)?.min(4096) {
            if at >= z { break; }
            let id = if v == 0 { s.be16(at)? } else { s.be32(at)? };
            at += if v == 0 { 2 } else { 4 };
            let n = s.u8(at)?;
            at += 1;
            for _ in 0..n {
                let i = if wide { s.be16(at)? & 0x7fff } else { s.u8(at)? as u32 & 0x7f };
                at += if wide { 2 } else { 1 };
                if id != main || i == 0 { continue; }
                match props.get(i as usize - 1) {
                    Some((k, a, z)) if k == b"ispe" && z - a >= 12 => (r.w, r.h) = (s.be32(a + 4)?, s.be32(a + 8)?),
                    // Quarters against the clock.
                    Some((k, a, z)) if k == b"irot" && z > a => r.turned = Some([1, 8, 3, 6][(s.u8(*a)? & 3) as usize]),
                    _ => {}
                }
            }
        }
    }
    r.notes = heic_notes(s, &meta);
    Some(r)
}
/// The camera's notes are a thing of their own in there, whose place is written in a table.
fn heic_notes(s: &mut Src, meta: &[([u8; 4], u64, u64)]) -> Option<Tiff> {
    let find = |k: &[u8; 4]| meta.iter().find(|b| &b.0 == k).map(|b| (b.1, b.2));
    let (a, z) = find(b"iinf")?;
    let head = if s.u8(a)? == 0 { 6 } else { 8 };
    let id = boxes(s, a + head, z).into_iter().find_map(|(k, a, _)| {
        if &k != b"infe" { return None; }
        let (id, n) = match s.u8(a)? { 2 => (s.be16(a + 4)?, 2), 3 => (s.be32(a + 4)?, 4), _ => return None };
        (s.get(a + 4 + n + 2, 4)? == b"Exif").then_some(id)
    })?;
    let (a, z) = find(b"iloc")?;
    let v = s.u8(a)?;
    let (x, y) = (s.u8(a + 4)?, s.u8(a + 5)?);
    let (os, ls, bs, is) = ((x >> 4) as usize, (x & 15) as usize, (y >> 4) as usize, if v > 0 { (y & 15) as usize } else { 0 });
    let (n, mut at) = if v < 2 { (s.be16(a + 6)?, a + 8) } else { (s.be32(a + 6)?, a + 10) };
    for _ in 0..n.min(4096) {
        if at >= z { return None; }
        let it = if v < 2 { s.be16(at)? } else { s.be32(at)? };
        at += if v < 2 { 2 } else { 4 };
        let way = if v > 0 { at += 2; s.be16(at - 2)? & 15 } else { 0 };
        let base = s.be(at + 2, bs)?;
        at += 2 + bs as u64;
        let parts = s.be16(at)? as u64;
        at += 2;
        if it == id {
            if way != 0 || parts == 0 { return None; }
            let o = base.checked_add(s.be(at + is as u64, os)?)?;
            let end = o.checked_add(s.be(at + (is + os) as u64, ls)?)?;
            let skip = s.be32(o)? as u64;
            return Tiff::at(s, o + 4 + skip, end);
        }
        at += parts * (is + os + ls) as u64;
    }
    None
}
fn svg(s: &mut Src) -> Option<Raw> {
    let n = s.len.min(64 << 10) as usize;
    let t = String::from_utf8_lossy(s.get(0, n)?).into_owned();
    // Past remarks and the lines before the drawing, which may hold anything.
    let mut rest = t.as_str();
    let tag = loop {
        rest = &rest[rest.find('<')?..];
        rest = if let Some(r) = rest.strip_prefix("<!--") { &r[r.find("-->")?..] } else if let Some(r) = rest.strip_prefix("<svg") { if r.starts_with(|c: char| c.is_whitespace() || c == '>') { break &r[..tag_end(r)?]; } return None } else if rest.starts_with("<?") || rest.starts_with("<!") { &rest[1..] } else { return None };
    };
    let attr = |k: &str| {
        let mut r = tag;
        loop {
            let i = r.find('=')?;
            let name = r[..i].trim_end().rsplit(char::is_whitespace).next()?;
            let v = r[i + 1..].trim_start();
            let q = v.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let end = v[1..].find(q)? + 1;
            if name == k { return Some(&v[1..end]); }
            r = &v[end + 1..];
        }
    };
    let long = |v: &str| {
        let v = v.trim();
        let i = v.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(v.len());
        let by = match v[i..].trim() { "" | "px" => 1.0, "pt" => 4.0 / 3.0, "pc" => 16.0, "in" => 96.0, "cm" => 96.0 / 2.54, "mm" => 9.6 / 2.54, _ => return None };
        v[..i].parse::<f64>().ok().map(|n| n * by).filter(|n| *n > 0.0)
    };
    let view = attr("viewBox").and_then(|v| { let n: Vec<f64> = v.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()).take(5).map_while(|p| p.parse().ok()).collect(); (n.len() == 4 && n[2] > 0.0 && n[3] > 0.0).then(|| (n[2], n[3])) });
    let (w, h) = match (attr("width").and_then(long), attr("height").and_then(long), view) { (Some(w), Some(h), _) => (w, h), (Some(w), None, Some(v)) => (w, w * v.1 / v.0), (None, Some(h), Some(v)) => (h * v.0 / v.1, h), (_, _, Some(v)) => v, _ => return None };
    let whole = |v: f64| if v.is_finite() { v.round().clamp(1.0, 1e6) as u32 } else { 0 };
    Some(Raw { w: whole(w), h: whole(h), ..Raw::default() })
}
/// Where a tag ends; the sign for it may also stand inside quotes.
fn tag_end(t: &str) -> Option<usize> {
    let mut q = 0;
    t.bytes().position(|c| { if q != 0 { if c == q { q = 0; } } else if c == b'"' || c == b'\'' { q = c; } else { return c == b'>'; } false })
}

/// The lists of notes cameras write: a TIFF file, or a piece of another file that is built like one.
#[derive(Clone, Copy)]
struct Tiff { base: u64, end: u64, be: bool }
/// One note: `n` things of `kind`, beginning at `at` in the file.
struct Note { tag: u16, kind: u16, n: u32, at: u64 }
#[derive(Default)]
struct Notes { turned: Option<u8>, taken: Option<u32>, camera: Option<String>, lens: Option<String>, exposure: Option<String> }
fn wide(kind: u16) -> u64 { match kind { 1 | 2 | 6 | 7 => 1, 3 | 8 => 2, 4 | 9 | 11 | 13 => 4, 5 | 10 | 12 => 8, _ => 0 } }
impl Tiff {
    fn at(s: &mut Src, base: u64, end: u64) -> Option<Tiff> {
        let end = end.min(s.len);
        if end.checked_sub(base)? < 14 { return None; }
        let be = match s.get(base, 4)? { b"II*\0" => false, b"MM\0*" => true, _ => return None };
        Some(Tiff { base, end, be })
    }
    fn first(&self, s: &mut Src) -> Option<u32> { self.u32(s, self.base + 4) }
    fn u16(&self, s: &mut Src, o: u64) -> Option<u16> { if o + 2 > self.end { return None; } if self.be { s.be16(o) } else { s.le16(o) }.map(|v| v as u16) }
    fn u32(&self, s: &mut Src, o: u64) -> Option<u32> { if o + 4 > self.end { return None; } if self.be { s.be32(o) } else { s.le32(o) } }
    /// Those notes of a list whose content is there.
    fn list(&self, s: &mut Src, off: u32) -> Option<Vec<Note>> {
        if off < 8 { return None; }
        let a = self.base + off as u64;
        let n = self.u16(s, a)? as usize;
        if n > NOTES { return None; }
        let mut v = Vec::with_capacity(n);
        for i in 0..n as u64 {
            let e = a + 2 + 12 * i;
            let (tag, kind, n) = (self.u16(s, e)?, self.u16(s, e + 2)?, self.u32(s, e + 4)?);
            let size = n as u64 * wide(kind);
            let at = if size <= 4 { e + 8 } else { self.base + self.u32(s, e + 8)? as u64 };
            if size > 0 && at + size <= self.end { v.push(Note { tag, kind, n, at }); }
        }
        Some(v)
    }
    fn num(&self, s: &mut Src, e: &Note, i: u32) -> Option<u32> {
        if i >= e.n { return None; }
        let at = e.at + i as u64 * wide(e.kind);
        match e.kind { 3 => self.u16(s, at).map(|v| v as u32), 4 | 13 => self.u32(s, at), 1 | 7 => s.u8(at).map(|v| v as u32), _ => None }
    }
    /// A broken number, as cameras write exposures.
    fn part(&self, s: &mut Src, e: &Note) -> Option<(u32, u32)> { if e.kind != 5 { return None; } Some((self.u32(s, e.at)?, self.u32(s, e.at + 4)?)).filter(|p| p.0 > 0 && p.1 > 0) }
    fn text(&self, s: &mut Src, e: &Note) -> Option<String> {
        if e.kind != 2 { return None; }
        let b = s.get(e.at, e.n.min(4 * LETTERS as u32) as usize)?;
        let t = String::from_utf8_lossy(b.split(|c| *c == 0).next()?).into_owned();
        // Signs that turn the direction of writing could make the line around it read as something else.
        let t: String = t.chars().filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}' | '\u{fffd}')).take(LETTERS).collect();
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        (!t.is_empty()).then_some(t)
    }
    fn read(&self, s: &mut Src) -> Option<Notes> {
        let mut o = Notes::default();
        let first = self.first(s)?;
        let l = self.list(s, first)?;
        let of = |l: &[Note], t: u16| l.iter().position(|e| e.tag == t);
        if let Some(i) = of(&l, 0x112) { o.turned = self.num(s, &l[i], 0).filter(|v| (1..=8).contains(v)).map(|v| v as u8); }
        let make = of(&l, 0x10f).and_then(|i| self.text(s, &l[i]));
        let model = of(&l, 0x110).and_then(|i| self.text(s, &l[i]));
        // Many write their name into both.
        o.camera = match (make, model) { (Some(a), Some(b)) => { let one = a.split(' ').next().unwrap_or("").to_lowercase(); Some(if b.to_lowercase().starts_with(&one) { b } else { format!("{a} {b}") }) } (a, b) => b.or(a) };
        let Some(l) = of(&l, 0x8769).and_then(|i| self.num(s, &l[i], 0)).and_then(|o| self.list(s, o)) else { return Some(o) };
        o.taken = [0x9003, 0x9004].iter().find_map(|t| of(&l, *t).and_then(|i| self.text(s, &l[i])).and_then(|t| clock(&t)));
        o.lens = of(&l, 0xa434).and_then(|i| self.text(s, &l[i]));
        let part = |s: &mut Src, t: u16| of(&l, t).and_then(|i| self.part(s, &l[i])).map(|p| p.0 as f64 / p.1 as f64);
        let short = |v: f64| { let t = format!("{v:.1}"); t.strip_suffix(".0").map(str::to_string).unwrap_or(t) };
        let mut e = vec![];
        if let Some(v) = part(s, 0x829a).filter(|v| *v < 1e5) { e.push(if v >= 0.3 { format!("{} s", short(v)) } else { format!("1/{:.0} s", 1.0 / v) }); }
        if let Some(v) = part(s, 0x829d).filter(|v| *v < 1000.0) { e.push(format!("f/{}", short(v))); }
        if let Some(v) = of(&l, 0x8827).and_then(|i| self.num(s, &l[i], 0)).filter(|v| *v > 0) { e.push(format!("ISO {v}")); }
        if let Some(v) = part(s, 0x920a).filter(|v| *v < 1e5) { e.push(format!("{} mm", short(v))); }
        if !e.is_empty() { o.exposure = Some(e.join(", ")); }
        Some(o)
    }
}
/// "2025:03:09 14:05:00" in seconds. Cameras whose clock was never set write zeros.
fn clock(t: &str) -> Option<u32> {
    let b = t.as_bytes();
    if b.len() < 19 { return None; }
    let n = |a: usize, z: usize| b[a..z].iter().try_fold(0i64, |v, c| c.is_ascii_digit().then(|| v * 10 + (c - b'0') as i64));
    let (y, m, d, h, i, s) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let long = match m { 2 => 28 + leap as i64, 4 | 6 | 9 | 11 => 30, 1..=12 => 31, _ => return None };
    if !(1970..2106).contains(&y) || !(1..=long).contains(&d) || h > 23 || i > 59 || s > 60 { return None; }
    // Years that begin in March, so that the odd day comes last.
    let (y, m) = if m < 3 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1 - 719_468;
    u32::try_from(days * 86_400 + h * 3600 + i * 60 + s).ok()
}

// Turning.

/// What a picture asks for once somebody has turned it a quarter further. The mirrored ones go the same way round.
pub fn turned(now: u8, right: bool) -> u8 {
    const RIGHT: [u8; 9] = [6, 6, 7, 8, 5, 2, 3, 4, 1];
    const LEFT: [u8; 9] = [8, 8, 5, 6, 7, 4, 1, 2, 3];
    let now = if now > 8 { 1 } else { now as usize };
    if right { RIGHT[now] } else { LEFT[now] }
}
/// Mirrored first if so, then this many quarters to the right: how to show what asks for `turned`.
pub fn way(turned: u8) -> (bool, u8) { match turned { 2 => (true, 0), 3 => (false, 2), 4 => (true, 2), 5 => (true, 3), 6 => (false, 1), 7 => (true, 1), 8 => (false, 3), _ => (false, 0) } }

/// A JPEG, turned by changing only the note that says which way is up: not one bit of the picture itself
/// is touched, and turning back gives the same file again when the note was there before. A BMP has no such note, so
/// its dots change places, and nothing else. For a worker.
pub fn turn(b: Vec<u8>, right: bool) -> Result<Vec<u8>, String> {
    let broken = || "This picture is damaged".to_string();
    let was = facts_in(&b).ok_or_else(broken)?;
    let to = turned(was.turned, right);
    let new = match sort_in(&b) {
        Some(Sort::Jpg) => turn_jpg(b, to)?,
        Some(Sort::Bmp) => return turn_bmp(b, right),
        _ => return Err("This kind of picture can't be turned without loss".into()),
    };
    // Asked again, as every other program will.
    let now = facts_in(&new).ok_or_else(broken)?;
    if now.turned != to || (now.w, now.h) != (was.h, was.w) { return Err("This picture has notes that can't be changed safely".into()); }
    Ok(new)
}
fn turn_jpg(mut b: Vec<u8>, to: u8) -> Result<Vec<u8>, String> {
    // Name, beginning and end of every note that is cut out of the file.
    let (mut notes, mut words, mut after) = (None, vec![], 2usize);
    {
        let mut c = std::io::Cursor::new(&b);
        let mut s = Src::new(&mut c, u32::MAX).ok_or("This picture is damaged")?;
        let mut only_first = true;
        segments(&mut s, |s, k, a, z| {
            if z > s.len { return false; }
            if k == 0xe0 && only_first { after = z as usize; }
            only_first = false;
            if k == 0xe1 && notes.is_none() && s.get(a, 6) == Some(b"Exif\0\0") { notes = Tiff::at(s, a + 6, z).map(|_| (a as usize, z as usize)); }
            if k == 0xe1 && s.get(a, 28) == Some(b"http://ns.adobe.com/xap/1.0/") { words.push((a as usize, z as usize)); }
            !frame(k)
        });
    }
    // Newer programs write the same thing a second time, in words. One figure for another: nothing moves.
    for (a, z) in words { if let Some(w) = b.get_mut(a..z) { in_words(w, to); } }
    let (a, z, part) = match notes {
        Some((a, z)) => { let mut p = b[a..z].to_vec(); set_turned(&mut p, 6, to)?; (a - 4, z, p) }
        None => { let mut p = b"Exif\0\0MM\0*\0\0\0\x08\0\0\0\0\0\0".to_vec(); set_turned(&mut p, 6, to)?; (after, after, p) }
    };
    if part.len() > 65_533 { return Err("The notes in this picture are full, so it can't be turned without loss".into()); }
    let mut seg = vec![0xff, 0xe1];
    seg.extend((part.len() as u16 + 2).to_be_bytes());
    seg.extend(part);
    if seg.len() == z - a { b[a..z].copy_from_slice(&seg); } else { b.splice(a..z, seg); }
    Ok(b)
}
fn turn_bmp(mut b: Vec<u8>, right: bool) -> Result<Vec<u8>, String> {
    let odd = || "This BMP is of a kind that can't be turned without loss".to_string();
    let n32 = |b: &[u8], o: usize| b.get(o..o + 4).map(|v| u32::from_le_bytes(v.try_into().unwrap())).ok_or_else(odd);
    let (from, head, w, h) = (n32(&b, 10)? as usize, n32(&b, 14)?, n32(&b, 18)? as i32, n32(&b, 22)? as i32);
    let (bits, pack) = (n32(&b, 28)? as usize & 0xffff, n32(&b, 30)?);
    if !(40..=124).contains(&head) || w <= 0 || h == 0 || h == i32::MIN || !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32) || !matches!(pack, 0 | 3 | 6) { return Err(odd()); }
    let (wide, tall) = (w as usize, h.unsigned_abs() as usize);
    let row = (wide * bits).div_ceil(32) * 4;
    let end = row.checked_mul(tall).and_then(|n| n.checked_add(from)).filter(|e| *e <= b.len() && from >= 14 + head as usize).ok_or_else(odd)?;
    // Behind the dots there may be colours that are found by counting from the start.
    if b.len() - end > 3 || head == 124 && n32(&b, 14 + 116)? != 0 { return Err(odd()); }
    // Lines are filled up, so a picture of one dot by very many grows when it is turned.
    let grown = (tall * bits).div_ceil(32) * 4;
    if grown.checked_mul(wide).and_then(|n| n.checked_add(from)).is_none_or(|n| n > 600_000_000 || n > b.len().saturating_mul(4).max(1 << 20)) { return Err(odd()); }
    // Stored from the bottom up, going right looks like going left.
    let (px, _, _) = spin(&b[from..end], wide, tall, bits, row, 4, if right == (h > 0) { 8 } else { 6 });
    b.truncate(from);
    b.extend(px);
    let (size, dots) = (b.len() as u32, (b.len() - from) as u32);
    let (x, y, told) = (n32(&b, 38)?, n32(&b, 42)?, n32(&b, 34)? != 0);
    let mut put = |o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    put(2, size);
    put(18, tall as u32);
    put(22, if h < 0 { -w } else { w } as u32);
    if pack != 0 || told { put(34, dots); }
    put(38, y);
    put(42, x);
    Ok(b)
}
/// Dots in the order that `turned` asks for, with the new width and height. `bits` to a dot, `row` bytes to a line; new lines
/// are filled up to a multiple of `even`. About 0.1 s for a photo.
pub fn spin(px: &[u8], w: usize, h: usize, bits: usize, row: usize, even: usize, turned: u8) -> (Vec<u8>, usize, usize) {
    let (nw, nh) = if (5..=8).contains(&turned) { (h, w) } else { (w, h) };
    let to = (nw * bits).div_ceil(8).next_multiple_of(even);
    let mut out = vec![0u8; to * nh];
    let from = |x: usize, y: usize| match turned { 2 => (w - 1 - x, y), 3 => (w - 1 - x, h - 1 - y), 4 => (x, h - 1 - y), 5 => (y, x), 6 => (y, h - 1 - x), 7 => (w - 1 - y, h - 1 - x), 8 => (w - 1 - y, x), _ => (x, y) };
    // In small squares: going down a whole column would fetch every line anew for each dot.
    const S: usize = 32;
    for a in (0..nh).step_by(S) { for b in (0..nw).step_by(S) { for y in a..(a + S).min(nh) { for x in b..(b + S).min(nw) {
        let (u, v) = from(x, y);
        if bits >= 8 { let n = bits / 8; out[y * to + x * n..][..n].copy_from_slice(&px[v * row + u * n..][..n]); } else {
            let one = px[v * row + u * bits / 8] >> (8 - bits - u * bits % 8) & ((1 << bits) - 1);
            out[y * to + x * bits / 8] |= one << (8 - bits - x * bits % 8);
        }
    } } } }
    (out, nw, nh)
}
/// `old` with the dots of `new`, which is the same PNG turned by a quarter: words, colours and everything else that
/// was in it stay as they were, also what this program has never heard of.
pub fn png_dots(old: &[u8], new: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "This picture is damaged".to_string();
    fn parts(b: &[u8]) -> Option<Vec<(&[u8], &[u8], &[u8])>> {
        let (mut at, mut v) = (8, vec![]);
        loop {
            let n = u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize;
            let all = b.get(at..at.checked_add(n)?.checked_add(12)?)?;
            v.push((&all[4..8], &all[8..8 + n], all));
            if &all[4..8] == b"IEND" { return Some(v); }
            at += n + 12;
        }
    }
    if sort_in(old) != Some(Sort::Png) || sort_in(new) != Some(Sort::Png) { return Err(bad()); }
    let (a, b) = (parts(old).ok_or_else(bad)?, parts(new).ok_or_else(bad)?);
    let (x, y) = (a[0], b[0]);
    if x.0 != b"IHDR" || y.0 != b"IHDR" || x.1.len() != 13 || y.1.len() != 13 { return Err(bad()); }
    // Windows writes some kinds as another that holds the same; what belongs to the old kind only has to go then.
    let same = x.1[8..10] == y.1[8..10];
    let mut out = old[..8].to_vec();
    let mut done = false;
    for (k, v, all) in &a {
        match *k {
            b"IHDR" => out.extend(y.2),
            b"IDAT" => if !done { done = true; for p in b.iter().filter(|p| p.0 == b"IDAT" || !same && matches!(p.0, b"PLTE" | b"tRNS")) { out.extend(p.2); } },
            b"PLTE" | b"tRNS" | b"sBIT" | b"bKGD" | b"hIST" if !same => {}
            // Dots to a metre, across and down.
            b"pHYs" if v.len() == 9 => chunk(&mut out, b"pHYs", &[&v[4..8], &v[..4], &v[8..]]),
            _ => out.extend(*all),
        }
    }
    Ok(out)
}
/// The same for a TIFF: `new` is one that Windows wrote and holds only the dots, everything else comes from `old`.
pub fn tif_dots(old: &[u8], new: &[u8]) -> Result<Vec<u8>, String> {
    let odd = || "This kind of TIFF can't be turned without loss".to_string();
    let (mut c, mut d) = (std::io::Cursor::new(old), std::io::Cursor::new(new));
    let (mut o, mut n) = (Src::new(&mut c, u32::MAX).ok_or_else(odd)?, Src::new(&mut d, u32::MAX).ok_or_else(odd)?);
    let (len, size) = (o.len, n.len);
    let (t, u) = (Tiff::at(&mut o, 0, len).ok_or_else(odd)?, Tiff::at(&mut n, 0, size).ok_or_else(odd)?);
    let lists = |s: &mut Src, t: &Tiff| -> Option<(Vec<Note>, u32)> { let f = t.first(s)?; let l = t.list(s, f)?; let k = t.u16(s, f as u64)?; Some((l, t.u32(s, f as u64 + 2 + 12 * k as u64)?)) };
    let ((a, more), (b, _)) = (lists(&mut o, &t).ok_or_else(odd)?, lists(&mut n, &u).ok_or_else(odd)?);
    if u.be { return Err(odd()); }
    if more != 0 { return Err("This TIFF has several pages, and only all of them could be turned together".into()); }
    let has = |t: u16| a.iter().find(|e| e.tag == t);
    // Layers and smaller copies would stay as they were, and a photo packed as a JPEG would lose something.
    let pack = has(0x103).and_then(|e| t.num(&mut o, e, 0)).unwrap_or(1);
    if has(0x14a).is_some() || has(0x935c).is_some() || !matches!(pack, 1..=5 | 8 | 32_773 | 32_946) { return Err(odd()); }
    // Windows gives some kinds as another one, colours for the printer's or the eye's; written back they would not be the same.
    let kind = |s: &mut Src, t: &Tiff, l: &[Note], tag: u16, none: u32| match l.iter().find(|e| e.tag == tag) { Some(e) => t.num(s, e, 0), None => Some(none) };
    for (tag, none) in [(0x102, 1), (0x106, 1), (0x115, 1), (0x153, 1)] {
        let (x, y) = (kind(&mut o, &t, &a, tag, none), kind(&mut n, &u, &b, tag, none));
        // Black on white or white on black is the same thing said the other way round.
        if x.is_none() || x != y && !(tag == 0x106 && matches!((x, y), (Some(0 | 1), Some(0 | 1)))) { return Err(odd()); }
    }
    // How the dots are stored is the new file's business, all else the old one's.
    let how = |t: u16| matches!(t, 0xfe..=0x103 | 0x106 | 0x10a | 0x111 | 0x115..=0x119 | 0x11c | 0x120..=0x125 | 0x13d | 0x142..=0x145 | 0x152..=0x15b | 0x200..=0x209);
    // Notes may all point at the same place; honest ones together are no larger than their file.
    let mut room = old.len() + new.len();
    let mut l: Vec<Old> = vec![];
    for e in b.iter().filter(|e| how(e.tag)) { l.push(Old::take(&mut n, &u, e, &mut room).ok_or_else(odd)?); }
    for e in a.iter().filter(|e| !how(e.tag)) {
        let mut e = Old::take(&mut o, &t, e, &mut room).ok_or_else(odd)?;
        // Dots to an inch, across and down.
        e.tag = match e.tag { 0x11a => 0x11b, 0x11b => 0x11a, t => t };
        l.push(e);
    }
    if has(0x140).is_none() { if let Some(e) = b.iter().find(|e| e.tag == 0x140) { l.push(Old::take(&mut n, &u, e, &mut room).ok_or_else(odd)?); } }
    let mut out = new.to_vec();
    let mut first = [0; 4];
    lay(&mut out, l, (&mut o, &t, &mut room), 0, &mut first).ok_or_else(odd)?;
    out[4..8].copy_from_slice(&first);
    Ok(out)
}
/// One note taken out of a file, its numbers the small end first.
struct Old { tag: u16, kind: u16, n: u32, v: Vec<u8> }
impl Old {
    fn take(s: &mut Src, t: &Tiff, e: &Note, room: &mut usize) -> Option<Old> {
        let size = (e.n as u64 * wide(e.kind)) as usize;
        *room = room.checked_sub(size)?;
        let mut v = Vec::new();
        // In bites, because a picture's own words may be many.
        while v.len() < size { let n = (size - v.len()).min(BITE); v.extend_from_slice(s.get(e.at + v.len() as u64, n)?); }
        let one = match e.kind { 3 | 8 => 2, 4 | 9 | 11 | 13 | 5 | 10 => 4, 12 => 8, _ => 1 };
        if t.be && one > 1 { v.chunks_exact_mut(one).for_each(|c| c.reverse()); }
        Some(Old { tag: e.tag, kind: e.kind, n: e.n, v })
    }
}
/// Writes a list at the end of `out`, and before it the lists it leads to. `at` becomes the way to it.
fn lay(out: &mut Vec<u8>, mut l: Vec<Old>, from: (&mut Src, &Tiff, &mut usize), deep: u32, at: &mut [u8; 4]) -> Option<()> {
    let (s, t, room) = from;
    for e in l.iter_mut().filter(|e| matches!(e.tag, 0x8769 | 0x8825 | 0xa005)) {
        if deep > 2 || e.v.len() != 4 { return None; }
        let mut below = vec![];
        for e in t.list(s, u32::from_le_bytes([e.v[0], e.v[1], e.v[2], e.v[3]]))? { below.push(Old::take(s, t, &e, room)?); }
        let mut to = [0; 4];
        lay(out, below, (&mut *s, t, &mut *room), deep + 1, &mut to)?;
        e.v = to.to_vec();
    }
    l.sort_by_key(|e| e.tag);
    l.dedup_by_key(|e| e.tag);
    let mut list = (l.len() as u16).to_le_bytes().to_vec();
    for e in &l {
        list.extend(e.tag.to_le_bytes());
        list.extend(e.kind.to_le_bytes());
        list.extend(e.n.to_le_bytes());
        if e.v.len() <= 4 { list.extend(e.v.iter().copied().chain([0; 4]).take(4)); continue; }
        if out.len() % 2 == 1 { out.push(0); }
        list.extend(u32::try_from(out.len()).ok()?.to_le_bytes());
        out.extend(&e.v);
    }
    if out.len() % 2 == 1 { out.push(0); }
    *at = u32::try_from(out.len()).ok()?.to_le_bytes();
    out.extend(list);
    out.extend([0; 4]);
    Some(())
}
fn in_words(b: &mut [u8], to: u8) {
    const K: &[u8] = b"tiff:Orientation";
    for i in memchr::memmem::find_iter(&b.to_vec(), K) {
        let at = match b.get(i + K.len()..i + K.len() + 2) { Some([b'=', b'"' | b'\'']) => i + K.len() + 2, Some([b'>', _]) => i + K.len() + 1, _ => continue };
        if let Some([c, b'"' | b'\'' | b'<']) = b.get_mut(at..at + 2) { if c.is_ascii_digit() { *c = b'0' + to; } }
    }
}
/// Changes the note in the first list, or writes that list once more at the end, with the note in it. Nothing that
/// was there moves, so whatever else points into it still does.
fn set_turned(b: &mut Vec<u8>, base: usize, to: u8) -> Result<(), String> {
    let bad = || "The notes in this picture are damaged, so it can't be turned without loss".to_string();
    let be = b.get(base).ok_or_else(bad)? == &b'M';
    let u16_at = |b: &[u8], o: usize| b.get(o..o + 2).map(|v| if be { u16::from_be_bytes([v[0], v[1]]) } else { u16::from_le_bytes([v[0], v[1]]) }).ok_or_else(bad);
    let u32_at = |b: &[u8], o: usize| b.get(o..o + 4).map(|v| if be { u32::from_be_bytes([v[0], v[1], v[2], v[3]]) } else { u32::from_le_bytes([v[0], v[1], v[2], v[3]]) }).ok_or_else(bad);
    let two = |v: u16| if be { v.to_be_bytes() } else { v.to_le_bytes() };
    let four = |v: u32| if be { v.to_be_bytes() } else { v.to_le_bytes() };
    let off = u32_at(b, base + 4)? as usize;
    let a = base + off;
    let n = u16_at(b, a)? as usize;
    let end = a + 2 + 12 * n + 4;
    if off < 8 || n > NOTES || end > b.len() { return Err(bad()); }
    for e in (a + 2..end - 4).step_by(12) {
        if u16_at(b, e)? != 0x112 { continue; }
        match (u16_at(b, e + 2)?, u32_at(b, e + 4)?) {
            (3, 1) => b[e + 8..e + 10].copy_from_slice(&two(to as u16)),
            (4, 1) => b[e + 8..e + 12].copy_from_slice(&four(to as u32)),
            _ => return Err(bad()),
        }
        return Ok(());
    }
    // They stand in order.
    let mut i = a + 2;
    while i < end - 4 && u16_at(b, i)? < 0x112 { i += 12; }
    let new = [two(n as u16 + 1).as_slice(), &b[a + 2..i], &two(0x112), &two(3), &four(1), &two(to as u16), &[0, 0], &b[i..end]].concat();
    if (b.len() - base) % 2 == 1 { b.push(0); }
    let at = u32::try_from(b.len() - base).map_err(|_| bad())?;
    b[base + 4..base + 8].copy_from_slice(&four(at));
    b.extend(new);
    Ok(())
}

// Notes for a new picture.

/// The camera's notes, written afresh for a copy of `p` that is `w` by `h` and stands upright: who, when, with what
/// and how. Without the small picture, which would show the old one, and without what only the maker can read.
/// Where it was taken goes along only with `place`. For a worker.
pub fn notes_for(p: &Path, w: u32, h: u32, place: bool) -> Option<Vec<u8>> { let mut f = open(p)?; carried(&mut Src::new(&mut f, 4 * BITES)?, w, h, place) }
pub fn notes_for_in(b: &[u8], w: u32, h: u32, place: bool) -> Option<Vec<u8>> { carried(&mut Src::new(&mut std::io::Cursor::new(b), 4 * BITES)?, w, h, place) }
fn carried(s: &mut Src, w: u32, h: u32, place: bool) -> Option<Vec<u8>> {
    let t = seen(s)?.2?;
    let two = |v: u16| if t.be { v.to_be_bytes() } else { v.to_le_bytes() };
    let four = |v: u32| if t.be { v.to_be_bytes() } else { v.to_le_bytes() };
    let first = t.first(s)?;
    let first = t.list(s, first)?;
    let below = |s: &mut Src, tag: u16| first.iter().find(|e| e.tag == tag).and_then(|e| t.num(s, e, 0)).and_then(|o| t.list(s, o)).unwrap_or_default();
    let (exif, gps) = (below(s, 0x8769), if place { below(s, 0x8825) } else { vec![] });
    let mut room = CARRY;
    let mut take = |s: &mut Src, l: &[Note], want: &dyn Fn(u16) -> bool| -> Vec<(u16, u16, u32, Vec<u8>)> {
        let mut v: Vec<(u16, u16, u32, Vec<u8>)> = vec![];
        for e in l.iter().filter(|e| want(e.tag)) {
            let n = (e.n as u64 * wide(e.kind)) as usize;
            if n > room || v.iter().any(|x| x.0 == e.tag) { continue; }
            if let Some(b) = s.get(e.at, n) { v.push((e.tag, e.kind, e.n, b.to_vec())); room -= n; }
        }
        v
    };
    let mut a = take(s, &first, &|t| matches!(t, 0x10e | 0x10f | 0x110 | 0x131 | 0x132 | 0x13b | 0x8298 | 0x9c9b..=0x9c9f));
    // Not the maker's own, not the colours, which the copy says itself, not the way to lists that stay behind, not the old size, not which way was up.
    let mut b = take(s, &exif, &|t| (0x8000..0xb000).contains(&t) && !matches!(t, 0x927c | 0xa001 | 0xa002 | 0xa003 | 0xa005 | 0x8769 | 0x8825 | 0xa20c | 0xa214));
    let c = take(s, &gps, &|t| t < 0x40);
    if a.is_empty() && b.is_empty() && c.is_empty() { return None; }
    b.push((0xa002, 4, 1, four(w).to_vec()));
    b.push((0xa003, 4, 1, four(h).to_vec()));
    a.push((0x112, 3, 1, two(1).to_vec()));
    a.push((0x8769, 4, 1, vec![0; 4]));
    if !c.is_empty() { a.push((0x8825, 4, 1, vec![0; 4])); }
    let mut out = if t.be { b"MM\0*".to_vec() } else { b"II*\0".to_vec() };
    out.extend(four(8));
    let mut ways = vec![];
    for (i, mut l) in [a, b, c].into_iter().enumerate() {
        if l.is_empty() { continue; }
        l.sort_by_key(|e| e.0);
        let at = out.len();
        if i > 0 { let tag = [0, 0x8769, 0x8825][i]; if let Some(w) = ways.iter().find(|w: &&(u16, usize)| w.0 == tag).map(|w| w.1) { out[w..w + 4].copy_from_slice(&four(at as u32)); } }
        out.extend(two(l.len() as u16));
        let mut far = at + 2 + 12 * l.len() + 4;
        let mut tail = vec![];
        for (tag, kind, n, mut v) in l {
            if tag == 0x8769 || tag == 0x8825 { ways.push((tag, out.len() + 8)); }
            out.extend(two(tag));
            out.extend(two(kind));
            out.extend(four(n));
            if v.len() <= 4 { v.resize(4, 0); out.extend(v); } else {
                out.extend(four(far as u32));
                if v.len() % 2 == 1 { v.push(0); }
                far += v.len();
                tail.extend(v);
            }
        }
        out.extend([0; 4]);
        out.extend(tail);
    }
    Some(out)
}
/// Puts such notes into a JPEG or PNG that was just written and has none. Anything else comes back as it was.
pub fn with_notes(mut b: Vec<u8>, notes: &[u8]) -> Vec<u8> {
    match sort_in(&b) {
        Some(Sort::Jpg) if notes.len() < 65_000 => {
            // Behind the first part if that is the usual one.
            let at = if b.get(2..4) == Some(&[0xff, 0xe0]) { 4 + b.get(4..6).map_or(0, |n| u16::from_be_bytes([n[0], n[1]]) as usize) } else { 2 };
            if at > b.len() { return b; }
            let mut p = vec![0xff, 0xe1];
            p.extend((notes.len() as u16 + 8).to_be_bytes());
            p.extend(b"Exif\0\0");
            p.extend(notes);
            b.splice(at..at, p);
        }
        Some(Sort::Png) if b.len() >= 33 => { let mut p = vec![]; chunk(&mut p, b"eXIf", &[notes]); b.splice(33..33, p); }
        _ => {}
    }
    b
}
fn chunk(out: &mut Vec<u8>, name: &[u8; 4], parts: &[&[u8]]) {
    static T: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ c >> 1 } else { c >> 1 })));
    out.extend((parts.iter().map(|p| p.len()).sum::<usize>() as u32).to_be_bytes());
    let a = out.len();
    out.extend(name);
    for p in parts { out.extend_from_slice(p); }
    let c = !out[a..].iter().fold(!0u32, |c, b| t[(c as u8 ^ b) as usize] ^ c >> 8);
    out.extend(c.to_be_bytes());
}

// Moving pictures.

/// What happens to a picture's place before the next one comes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum After { Stay, Clear, Back }
#[derive(Clone, Debug)]
pub struct Step { pub x: u32, pub y: u32, pub w: u32, pub h: u32, pub ms: u32, pub after: After, /// Drawn on top of what is there; otherwise its see-through parts make holes.
    pub over: bool, parts: Vec<(usize, usize)> }
pub struct Moves { pub w: u32, pub h: u32, pub steps: Vec<Step>, sort: Sort, head: Vec<(usize, usize)> }
/// The steps of a moving GIF, PNG or WebP. `None` when it holds one picture only. As fast as going through the bytes once.
pub fn moves(b: &[u8]) -> Option<Moves> {
    let m = match sort_in(b)? { Sort::Gif => gif_steps(b), Sort::Png => png_steps(b), Sort::Webp => webp_steps(b), _ => None }?;
    (m.steps.len() > 1 && m.w > 0 && m.h > 0).then_some(m)
}
/// Too fast to be meant: every browser shows such pictures at ten a second.
fn pace(ms: u32) -> u32 { if ms <= 10 { 100 } else { ms.min(600_000) } }
fn gif_steps(b: &[u8]) -> Option<Moves> {
    let n16 = |o: usize| b.get(o..o + 2).map(|v| u16::from_le_bytes([v[0], v[1]]) as u32);
    let table = |f: u8| if f & 0x80 != 0 { 3usize << ((f & 7) + 1) } else { 0 };
    let mut m = Moves { w: n16(6)?, h: n16(8)?, steps: vec![], sort: Sort::Gif, head: vec![] };
    let mut at = 13 + table(*b.get(10)?);
    b.get(at)?;
    m.head = vec![(10, at)];
    let mut say: Option<usize> = None;
    let past = |mut at: usize| -> Option<usize> { loop { let k = *b.get(at)? as usize; at += 1 + k; if k == 0 { return Some(at); } } };
    // One that was cut off while it came in still shows what is there.
    let _ = (|| -> Option<()> {
        while m.steps.len() < STEPS {
            match b.get(at)? {
                0x21 => { if *b.get(at + 1)? == 0xf9 && *b.get(at + 2)? == 4 { b.get(at + 6)?; say = Some(at); } at = past(at + 2)?; }
                0x2c => {
                    let end = past(at + 11 + table(*b.get(at + 9)?))?;
                    let (ms, after) = say.map_or((100, After::Stay), |s| (pace(n16(s + 4).unwrap_or(0) * 10), match b[s + 3] >> 2 & 7 { 2 => After::Clear, 3 => After::Back, _ => After::Stay }));
                    let mut parts = vec![(at, end)];
                    if let Some(s) = say.take() { parts.push((s, s + 7)); }
                    m.steps.push(Step { x: n16(at + 1)?, y: n16(at + 3)?, w: n16(at + 5)?, h: n16(at + 7)?, ms, after, over: true, parts });
                    at = end;
                }
                _ => return None,
            }
        }
        None
    })();
    if m.w == 0 || m.h == 0 { (m.w, m.h) = m.steps.first().map(|s| (s.w, s.h))?; }
    Some(m)
}
fn png_steps(b: &[u8]) -> Option<Moves> {
    let n32 = |o: usize| b.get(o..o + 4).map(|v| u32::from_be_bytes([v[0], v[1], v[2], v[3]]));
    let n16 = |o: usize| b.get(o..o + 2).map(|v| u16::from_be_bytes([v[0], v[1]]) as u32);
    if b.get(12..16)? != b"IHDR" || n32(8)? != 13 { return None; }
    let mut m = Moves { w: n32(16)?, h: n32(20)?, steps: vec![], sort: Sort::Png, head: vec![] };
    let (mut at, mut moving, mut data) = (8usize, false, false);
    while let (Some(n), Some(k)) = (n32(at), b.get(at + 4..at + 8)) {
        let Some(end) = at.checked_add(12 + n as usize).filter(|e| *e <= b.len()) else { break };
        match k {
            b"acTL" => moving = true,
            b"PLTE" | b"tRNS" | b"gAMA" | b"cHRM" | b"sRGB" | b"iCCP" | b"sBIT" if !data && m.head.len() < 16 => m.head.push((at, end)),
            b"fcTL" if n == 26 && moving => {
                if m.steps.len() >= STEPS { break; }
                let (w, h, x, y) = (n32(at + 12)?, n32(at + 16)?, n32(at + 20)?, n32(at + 24)?);
                if w == 0 || h == 0 || x.checked_add(w).is_none_or(|v| v > m.w) || y.checked_add(h).is_none_or(|v| v > m.h) { return None; }
                let (num, den) = (n16(at + 28)?, n16(at + 30)?);
                m.steps.push(Step { x, y, w, h, ms: pace(num * 1000 / if den == 0 { 100 } else { den }), after: [After::Stay, After::Clear, After::Back][(b[at + 32] as usize).min(2)], over: b[at + 33] == 1, parts: vec![] });
            }
            // The first picture is one of the steps only if it was announced.
            b"IDAT" => { data = true; if let Some(s) = m.steps.last_mut() { s.parts.push((at + 8, end - 4)); } }
            b"fdAT" if n >= 4 => { if let Some(s) = m.steps.last_mut() { s.parts.push((at + 12, end - 4)); } }
            b"IEND" => break,
            _ => {}
        }
        at = end;
    }
    m.steps.retain(|s| !s.parts.is_empty());
    Some(m)
}
fn webp_steps(b: &[u8]) -> Option<Moves> {
    let n24 = |o: usize| b.get(o..o + 3).map(|v| u32::from_le_bytes([v[0], v[1], v[2], 0]));
    let next = |at: usize, z: usize| -> Option<(&[u8], usize, usize, usize)> { let n = u32::from_le_bytes(b.get(at + 4..at + 8)?.try_into().ok()?) as usize; let e = at.checked_add(8 + n)?; (e <= z).then(|| (&b[at..at + 4], at + 8, e, e + (n & 1))) };
    let (k, a, _, mut at) = next(12, b.len())?;
    if k != b"VP8X" || b.get(a)? & 2 == 0 { return None; }
    let mut m = Moves { w: n24(a + 4)? + 1, h: n24(a + 7)? + 1, steps: vec![], sort: Sort::Webp, head: vec![] };
    while let Some((k, a, z, to)) = next(at, b.len()) {
        if m.steps.len() >= STEPS { break; }
        if k == b"ANMF" && z - a > 16 {
            let how = b[a + 15];
            let mut s = Step { x: n24(a)? * 2, y: n24(a + 3)? * 2, w: n24(a + 6)? + 1, h: n24(a + 9)? + 1, ms: pace(n24(a + 12)?), after: if how & 1 == 1 { After::Clear } else { After::Stay }, over: how & 2 == 0, parts: vec![] };
            if s.x + s.w > m.w || s.y + s.h > m.h { return None; }
            let mut i = a + 16;
            while let Some((k, _, e, to)) = next(i, z) { if matches!(k, b"ALPH" | b"VP8 " | b"VP8L") && s.parts.len() < 2 { s.parts.push((i, e)); } i = to; }
            if !s.parts.is_empty() { m.steps.push(s); }
        }
        at = to;
    }
    Some(m)
}
impl Moves {
    /// Step `i` as a file of its own, holding one still picture that any reader understands.
    pub fn one(&self, b: &[u8], i: usize) -> Vec<u8> {
        let Some(s) = self.steps.get(i) else { return vec![] };
        let cut = |p: &(usize, usize)| b.get(p.0..p.1).unwrap_or(&[]);
        let mut o = vec![];
        match self.sort {
            Sort::Gif => {
                o.extend(b"GIF89a");
                for v in [s.w, s.h] { o.extend((v as u16).to_le_bytes()); }
                o.extend(self.head.iter().flat_map(cut));
                if let Some(p) = s.parts.get(1) { o.extend(cut(p)); o.push(0); }
                let p = cut(&s.parts[0]);
                o.extend([0x2c, 0, 0, 0, 0]);
                o.extend(p.get(5..).unwrap_or(&[]));
                o.push(0x3b);
            }
            Sort::Png => {
                o.extend(b"\x89PNG\r\n\x1a\n");
                chunk(&mut o, b"IHDR", &[&s.w.to_be_bytes(), &s.h.to_be_bytes(), &b[24..29]]);
                o.extend(self.head.iter().flat_map(cut));
                chunk(&mut o, b"IDAT", &s.parts.iter().map(cut).collect::<Vec<_>>());
                chunk(&mut o, b"IEND", &[]);
            }
            _ => {
                o.extend(b"RIFF\0\0\0\0WEBP");
                if s.parts.len() > 1 {
                    o.extend(b"VP8X\x0a\0\0\0\x10\0\0\0");
                    for v in [s.w - 1, s.h - 1] { o.extend(&v.to_le_bytes()[..3]); }
                }
                for p in &s.parts { o.extend(cut(p)); if o.len() % 2 == 1 { o.push(0); } }
                let n = o.len() as u32 - 8;
                o[4..8].copy_from_slice(&n.to_le_bytes());
            }
        }
        o
    }
}
/// The sheet that a moving picture is drawn on, step by step. Premultiplied, four bytes a dot. The caller has
/// decided that `w` by `h` is not too much.
pub struct Stage { pub w: u32, pub h: u32, pub data: Vec<u8>, then: Option<(After, [usize; 4], Vec<u8>)> }
impl Stage {
    pub fn new(w: u32, h: u32) -> Stage { Stage { w, h, data: vec![0; w as usize * h as usize * 4], then: None } }
    /// Draws one step whose dots are `px`, `s.w` by `s.h` of them. What reaches over the edge is left out.
    pub fn put(&mut self, s: &Step, px: &[u8]) {
        let row = self.w as usize * 4;
        if let Some((a, [x, y, w, h], old)) = self.then.take() {
            for j in 0..h { let to = &mut self.data[(y + j) * row + x * 4..][..w * 4]; if a == After::Back { to.copy_from_slice(&old[j * w * 4..][..w * 4]) } else { to.fill(0) } }
        }
        if px.len() < s.w as usize * s.h as usize * 4 { return; }
        let (x, y) = (s.x.min(self.w), s.y.min(self.h));
        let (w, h) = (s.w.min(self.w - x) as usize, s.h.min(self.h - y) as usize);
        let (x, y) = (x as usize, y as usize);
        if s.after != After::Stay {
            let mut old = vec![];
            if s.after == After::Back { for j in 0..h { old.extend_from_slice(&self.data[(y + j) * row + x * 4..][..w * 4]); } }
            self.then = Some((s.after, [x, y, w, h], old));
        }
        for j in 0..h {
            let from = &px[j * s.w as usize * 4..][..w * 4];
            let to = &mut self.data[(y + j) * row + x * 4..][..w * 4];
            if !s.over { to.copy_from_slice(from); continue; }
            for (t, f) in to.chunks_exact_mut(4).zip(from.chunks_exact(4)) {
                match f[3] { 0 => {} 255 => t.copy_from_slice(f), a => for k in 0..4 { t[k] = (f[k] as u32 + (t[k] as u32 * (255 - a as u32) + 127) / 255).min(255) as u8; } }
            }
        }
    }
}

// Which pictures look alike.

/// The look of a picture in 128 bits: where it gets brighter from left to right, and its large shapes.
/// All zero for one that has next to nothing in it, such as a single colour or an empty page; it is like no other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Print { pub steps: u64, pub waves: u64 }
impl Print { pub fn plain(&self) -> bool { self.steps == 0 && self.waves == 0 } }
/// From a grey picture of 32 by 32, squeezed to that size whatever its shape was. About 5 millionths of a second.
pub fn print(gray: &[u8]) -> Print {
    const N: usize = 32;
    if gray.len() != N * N { return Print::default(); }
    static WAVE: std::sync::OnceLock<[[f32; N]; 11]> = std::sync::OnceLock::new();
    let wave = WAVE.get_or_init(|| std::array::from_fn(|k| std::array::from_fn(|x| (std::f32::consts::PI * k as f32 * (2 * x + 1) as f32 / (2 * N) as f32).cos())));
    // Nine columns and eight rows, each the mean of what lies in it.
    let mut small = [[0f32; 9]; 8];
    for (y, row) in gray.chunks_exact(N).enumerate() {
        for c in 0..9 {
            let (a, z) = (c as f32 * N as f32 / 9.0, (c + 1) as f32 * N as f32 / 9.0);
            for (x, v) in row.iter().enumerate().take(z.ceil() as usize).skip(a as usize) { small[y / 4][c] += *v as f32 * ((x as f32 + 1.0).min(z) - (x as f32).max(a)); }
        }
    }
    // Sums of 128 / 9 dots.
    let (mut steps, mut clear) = (0u64, 0);
    for (y, r) in small.iter().enumerate() { for x in 0..8 { let d = (r[x + 1] - r[x]) * 9.0 / 128.0;
        // Less than this is noise in what is meant to be even.
        if d > 1.5 { steps |= 1 << (y * 8 + x); } if d.abs() > 2.0 { clear += 1; } } }
    for (a, b) in small.iter().zip(&small[1..]) { for (a, b) in a.iter().zip(b) { if (a - b).abs() * 9.0 / 128.0 > 2.0 { clear += 1; } } }
    let mut rows = [[0f32; 11]; N];
    for (r, line) in rows.iter_mut().zip(gray.chunks_exact(N)) { for k in 0..11 { r[k] = line.iter().zip(&wave[k]).map(|(g, w)| *g as f32 * w).sum(); } }
    // The slowest 64 waves, without the one that is only how bright all of it is.
    let mut v = [0f32; 64];
    let mut i = 0;
    'all: for s in 1..=10usize { for a in 0..=s { let b = s - a; v[i] = rows.iter().zip(&wave[b]).map(|(r, w)| r[a] * w).sum(); i += 1; if i == 64 { break 'all; } } }
    let mut order = v;
    order.sort_by(f32::total_cmp);
    let waves = v.iter().enumerate().filter(|(_, x)| **x > order[31] + EVEN).fold(0u64, |w, (i, _)| w | 1 << i);
    if clear < CLEAR { return Print::default(); }
    Print { steps, waves }
}
/// A wave this weak is noise: a tenth of a shade, up and down across the whole picture.
const EVEN: f32 = 20.0;
/// So many of the 127 borders between neighbours have to show, or there is too little to compare. A bar across an
/// empty page makes 9.
const CLEAR: u32 = 20;
/// How different two pictures look: 0 is the same, about 64 has nothing in common. A plain one is like nothing.
pub fn alike(a: Print, b: Print) -> u32 { if a.plain() || b.plain() { return 128; } (a.steps ^ b.steps).count_ones() + (a.waves ^ b.waves).count_ones() }
/// A good `most` for `groups`: finds copies that were scaled, saved again, made a little brighter or trimmed.
pub const ALIKE: u32 = 10;
/// Comparisons before `groups` stops looking and gives what it has, some seconds of work. A hundred thousand
/// ordinary pictures need a hundredth of it.
const LOOKS: u64 = 1_500_000_000;
/// Pictures that look alike, as places in `v`: print, width and height as seen, bytes, and when it was made. In every group the best is
/// first: the most dots, then the most bytes, which were squeezed least, then the oldest. Everything in a group is like
/// that best one, not merely like something that is like it. `most` is how different they may be, 23 at the utmost.
/// Two of the very same size were not trimmed, so they have to be much closer: that is what keeps two screenshots
/// of one program apart. For a worker; under a second for 100 000.
pub fn groups(v: &[(Print, u32, u32, u64, u32)], most: u32) -> Vec<Vec<usize>> {
    let most = most.min(23);
    let mut order: Vec<u32> = (0..v.len().min(u32::MAX as usize) as u32).filter(|i| { let p = &v[*i as usize]; !p.0.plain() && p.1 > 0 && p.2 > 0 }).collect();
    order.sort_by_key(|i| { let p = &v[*i as usize]; (std::cmp::Reverse((p.1 as u64 * p.2 as u64, p.3)), p.4, *i) });
    // The 128 bits in eight lots of 16. When two prints differ in few bits, some lot of theirs differs in no more than
    // an eighth of that, so only those whose lot is the same or a bit or two off have to be looked at.
    let lot = |p: Print, k: u32| { let g = |v: u64| (0..8).fold(0u32, |o, i| o | ((v >> (i * 8 + k) & 1) as u32) << i); g(p.steps) << 8 | g(p.waves) };
    let near: Vec<u32> = (0..=0xffffu32).filter(|m| m.count_ones() <= most / 8).collect();
    let lots: Vec<(Vec<u32>, Vec<u32>)> = (0..8).map(|k| {
        let mut from = vec![0u32; 0x1_0001];
        let own: Vec<u32> = order.iter().map(|i| lot(v[*i as usize].0, k)).collect();
        for o in &own { from[*o as usize + 1] += 1; }
        for i in 0..0x1_0000 { from[i + 1] += from[i]; }
        let (mut next, mut all) = (from.clone(), vec![0u32; own.len()]);
        for (rank, o) in own.iter().enumerate() { all[next[*o as usize] as usize] = rank as u32; next[*o as usize] += 1; }
        (from, all)
    }).collect();
    let mut taken = vec![false; order.len()];
    let mut out = vec![];
    let mut looks = 0u64;
    for r in 0..order.len() {
        if taken[r] { continue; }
        taken[r] = true;
        let a = &v[order[r] as usize];
        let mut g: Vec<u32> = vec![];
        for (k, (from, all)) in lots.iter().enumerate() {
            let own = lot(a.0, k as u32);
            for m in &near {
                let (x, z) = (from[(own ^ m) as usize] as usize, from[(own ^ m) as usize + 1] as usize);
                // In each lot they stand from best to worst, and all that are better have been dealt with.
                let row = &all[x..z];
                let row = &row[row.partition_point(|j| *j as usize <= r)..];
                looks += row.len() as u64;
                for &j in row {
                    let b = &v[order[j as usize] as usize];
                    if taken[j as usize] || alike(a.0, b.0) > if (a.1, a.2) == (b.1, b.2) { most * 2 / 5 } else { most } { continue; }
                    // The same shape, but for what was trimmed.
                    let (p, q) = (a.1 as f64 * b.2 as f64, b.1 as f64 * a.2 as f64);
                    if (p - q).abs() > 0.045 * p { continue; }
                    taken[j as usize] = true;
                    g.push(j);
                }
            }
        }
        if !g.is_empty() { g.sort_unstable(); out.push(std::iter::once(r as u32).chain(g).map(|r| order[r as usize] as usize).collect()); }
        if looks > LOOKS { break; }
    }
    out
}
