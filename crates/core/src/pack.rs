//! Zips and other archives: looking inside, unpacking, and making a zip.
//!
//! An archive comes from a stranger, so nothing in it is believed. Names are made safe before anybody sees them, sizes
//! are held against what really comes out, and everything is written into a hidden folder first, which takes its place
//! at the end or goes away again.
//!
//! Zip, tar and gz are read here. 7z and rar are read by Windows' own `tar.exe`, which hands over one plain tar, and for
//! bz2, xz and zst it only takes the packing off. It never writes a file itself, so there is one way to the disk for all of them.
//!
//! Everything here reads or writes files and belongs on a worker, apart from `opens`, `entries` and `safe`.
use crate::dir;
use miniz_oxide::deflate::core::{compress, create_comp_flags_from_zip_params, CompressorOxide, TDEFLFlush, TDEFLStatus};
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, Write};
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// More things than this in one archive are not opened.
pub const ENTRIES: usize = 200_000;
/// All names of one archive together, in bytes.
const NAMES: usize = 64 << 20;
/// One name with its folders, in bytes, and how many folders deep.
const NAME: usize = 4096;
const DEEP: usize = 100;
/// The list at the end of a zip.
const LIST: u64 = 128 << 20;
/// Up to this much may come out of any archive, however small it is. Beyond it, `RATIO` counts.
const FREE: u64 = 1 << 30;
/// What grows to more than this many times its size was made to fill a drive.
const RATIO: u64 = 200;
/// Room that is left on the drive.
const ROOM: u64 = 64 << 20;
/// How long `open` and `read` may take for an archive that has to be read from the front.
const LOOK: Duration = Duration::from_secs(20);
/// What Windows' tar may use, so that a made-up archive can't take the PC's memory.
const MEMORY: usize = 3 << 30;
const CHUNK: usize = 256 << 10;

/// What an error says when it was the person who stopped it.
pub const STOPPED: &str = "Stopped";
const BROKEN: &str = "The archive is damaged";
const BOMB: &str = "This archive would grow to more than 200 times its size. That is how an archive looks that was made to fill a drive, so it was not unpacked";
const LOCKED: &str = "This is locked with a password, which Tide can't open";
const ODD: &str = "Windows can't read this archive. It may be damaged, locked with a password, or packed in a way Windows doesn't know";
type Res<T> = Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Already safe: folders with `\`, no way out of the folder, nothing Windows would read as something else, and no two alike.
    pub name: String,
    pub dir: bool,
    pub size: u64,
    /// 0 where the archive packs everything together.
    pub packed: u64,
    /// Seconds since 1970, 0 when it isn't known.
    pub time: u32,
    pub locked: bool,
    /// A link to somewhere else. It is shown, and left out when unpacking.
    pub link: bool,
}
/// How the bytes come out of the file.
#[derive(Clone, Copy)]
enum Way { Zip, Tar, Gz, /// Through Windows' tar, with what goes before and after it.
    Squeezed(&'static [u8], &'static [u8]), /// Read by Windows' tar and handed over as a tar.
    Whole }
struct Rec { at: u64, until: u64, how: u16, crc: u32, name: (usize, usize) }
enum Inner { Zip(Vec<u8>, Vec<Rec>), /// For a second name of the same file: which one is the first.
    Rest(Way, Vec<Option<usize>>) }
/// An archive that was looked into. The file stays open for reading as long as this lives; it can still be renamed and deleted.
pub struct Pack { path: PathBuf, file: File, inner: Inner, entries: Vec<Entry> }

/// When to give up: a person stopped it, or it takes longer than looking may take.
struct Halt<'a> { stop: &'a AtomicBool, by: Option<Instant> }
impl Halt<'_> {
    fn ok(&self) -> Res<()> {
        if self.stop.load(Relaxed) { return Err(STOPPED.into()); }
        if self.by.is_some_and(|t| Instant::now() > t) { return Err("This archive takes too long to look into. It can still be unpacked".into()); }
        Ok(())
    }
}
static NEVER: AtomicBool = AtomicBool::new(false);

/// Whether a person would expect to look inside. `Pack::open` goes by what is in the file, so it reads a docx as well. Fast.
pub fn opens(name: &str) -> bool {
    matches!(crate::kind::ext(name).to_ascii_lowercase().as_str(), "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "tbz" | "tbz2" | "xz" | "txz" | "zst" | "tzst" | "jar" | "cbz" | "cbr")
}
impl Pack {
    /// Looks inside. A zip takes a few ms, one with 200 000 names about a second; what has to be read from the front may take up to 20 s and then gives up.
    pub fn open(p: &Path) -> Res<Pack> { Pack::look(p, &Halt { stop: &NEVER, by: Some(Instant::now() + LOOK) }) }
    fn look(p: &Path, halt: &Halt) -> Res<Pack> {
        let (file, way) = begin(p)?;
        let mut names = Names::default();
        let inner = if let Way::Zip = way { let (list, recs) = zip_list(&file, &mut names, halt)?; Inner::Zip(list, recs) } else {
            let mut twins = vec![];
            let mut firsts: HashMap<String, usize> = HashMap::new();
            stream(p, &file, way, halt, &AtomicU64::new(0), &mut |h, body| {
                let dir = matches!(h.what, What::Dir);
                let first = if let What::Twin(t) = &h.what { firsts.get(&plain(t)).copied() } else { None };
                let size = match first { Some(f) => names.list[f].size, None if h.size == u64::MAX => count(body)?, None => h.size };
                let link = matches!(h.what, What::Link) || matches!(h.what, What::Twin(_)) && first.is_none();
                if let (_, Some(i)) = names.add(&h.name, Entry { name: String::new(), dir, size: if dir { 0 } else { size }, packed: 0, time: h.time, locked: false, link })? {
                    twins.push(first);
                    if matches!(h.what, What::File) { firsts.insert(plain(&h.name), i); }
                }
                Ok(true)
            })?;
            Inner::Rest(way, twins)
        };
        let mut entries = names.list;
        entries.append(&mut names.made);
        Ok(Pack { path: p.to_path_buf(), file, inner, entries })
    }
    /// Everything in it, in the archive's order. Folders that the archive only mentions as part of a name follow at the end.
    pub fn entries(&self) -> &[Entry] { &self.entries }
    /// What is in one file, at most the first `most` bytes. Only a file read to its end can be checked for damage.
    pub fn read(&self, i: usize, most: usize) -> Res<Vec<u8>> { self.take(i, most, &Halt { stop: &NEVER, by: Some(Instant::now() + LOOK) }) }
    fn take(&self, i: usize, most: usize, halt: &Halt) -> Res<Vec<u8>> {
        let e = self.entries.get(i).ok_or("That is not in the archive")?;
        if e.dir { return Err("That is a folder".into()); }
        if e.locked { return Err(LOCKED.into()); }
        let mut out = Vec::new();
        match &self.inner {
            Inner::Zip(list, recs) => pour(&self.file, list, &recs[i], e, &|| halt.ok(), &mut |b| {
                let n = b.len().min(most - out.len());
                out.extend_from_slice(&b[..n]);
                Ok(n == b.len() && (out.len() < most || most as u64 == e.size))
            })?,
            Inner::Rest(way, twins) => {
                let i = twins.get(i).copied().flatten().unwrap_or(i);
                let (mut names, mut hit) = (Names::default(), false);
                stream(&self.path, &self.file, *way, halt, &AtomicU64::new(0), &mut |h, body| {
                    if names.add(&h.name, Entry { name: String::new(), dir: matches!(h.what, What::Dir), size: 0, packed: 0, time: 0, locked: false, link: false })?.1 != Some(i) { return Ok(true); }
                    hit = true;
                    body.take(most as u64).read_to_end(&mut out).map_err(said)?;
                    Ok(false)
                })?;
                if !hit { return Err("The archive has changed since it was opened".into()); }
            }
        }
        Ok(out)
    }
}
fn count(r: &mut dyn Read) -> Res<u64> {
    let (mut b, mut n) = (vec![0; CHUNK], 0u64);
    loop { match r.read(&mut b).map_err(said)? { 0 => return Ok(n), k => n += k as u64 } }
}
/// A sentence for something that went wrong with a file.
fn said(e: io::Error) -> String {
    match e.raw_os_error() {
        Some(5) => "Windows gives no permission for this".into(),
        Some(32 | 33) => "Another program is using this file".into(),
        Some(39 | 112) => "The drive is full".into(),
        Some(206) => "The path would be too long for Windows".into(),
        Some(21 | 1117 | 1167) => "The drive did not answer".into(),
        Some(n) => format!("Windows could not do this (error {n})"),
        None if e.kind() == io::ErrorKind::UnexpectedEof => BROKEN.into(),
        None => e.to_string(),
    }
}

// ---- Names

/// One part of a path as Windows can keep it, whatever somebody wrote into an archive. Doing it twice changes nothing. Fast.
pub fn safe(part: &str) -> String {
    // Signs that turn the reading direction round are left out as well: they make `exe.gpj` out of `jpg.exe`.
    let mut s: String = part.chars().map(|c| if c.is_control() || crate::kind::turns(c) || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c }).collect();
    if s.encode_utf16().count() > 240 {
        let x = crate::kind::ext(&s).to_string();
        let x = if x.is_empty() || x.chars().count() > 20 { String::new() } else { format!(".{x}") };
        let (mut n, mut cut) = (0, String::new());
        for c in s[..s.len() - x.len()].chars() { n += c.len_utf16(); if n > 180 { break; } cut.push(c); }
        s = cut.trim_end_matches(['.', ' ']).to_string() + &x;
    }
    s.truncate(s.trim_end_matches(['.', ' ']).len());
    if s.is_empty() { return "_".into(); }
    let stem = s.split('.').next().unwrap_or("").trim_end().to_lowercase();
    let port = |r: &str| stem.strip_prefix(r).is_some_and(|n| matches!(n, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"));
    if matches!(stem.as_str(), "con" | "prn" | "aux" | "nul" | "conin$" | "conout$" | "clock$") || port("com") || port("lpt") { s.insert(0, '_'); }
    s
}
/// The same name with a number, before the ending unless it is a folder.
fn numbered(name: &str, n: usize, folder: bool) -> String {
    let low = name.to_lowercase();
    let x = if folder { 0 } else if [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst"].iter().any(|t| low.ends_with(t) && low.len() == name.len()) { crate::kind::ext(name).len() + 5 } else { match crate::kind::ext(name).len() { 0 => 0, n => n + 1 } };
    let (stem, end) = name.split_at(name.len() - x.min(name.len()));
    let end = format!(" ({n}){end}");
    // A long one gives up some of its own letters, or it would be too long for Windows with the number.
    let mut room = 240usize.saturating_sub(end.encode_utf16().count());
    stem.chars().take_while(|c| { let k = c.len_utf16(); let ok = k <= room; room = room.saturating_sub(k); ok }).collect::<String>() + &end
}
fn free(d: &Path, name: &str, folder: bool) -> PathBuf {
    let p = d.join(name);
    if !dir::here(&p) { return p; }
    (2..100_000).map(|n| d.join(numbered(name, n, folder))).find(|p| !dir::here(p)).unwrap_or(p)
}
/// What the folder is called that an archive is unpacked into.
fn stem(p: &Path) -> String {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let cut = |s: &str| match crate::kind::ext(s).len() { 0 => s.to_string(), n => s[..s.len() - n - 1].to_string() };
    let s = cut(&name);
    safe(if s.to_lowercase().ends_with(".tar") { &s[..s.len() - 4] } else { &s })
}
/// How a second name in a tar speaks of the first.
fn plain(raw: &str) -> String { raw.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").collect::<Vec<_>>().join("\\") }

/// Makes the list of names, the same one each time an archive is read.
#[derive(Default)]
struct Names {
    list: Vec<Entry>,
    /// Folders nobody listed.
    made: Vec<Entry>,
    /// A folder as it was written, and what it is called here. The number is its place in `made`.
    dirs: HashMap<String, (String, usize)>,
    /// Names that are taken, and the last number that was given to one like it.
    used: HashMap<String, usize>,
    bytes: usize,
}
impl Names {
    fn take(&mut self, up: &str, part: &str, folder: bool) -> Res<String> {
        let full = |n: &str| if up.is_empty() { n.to_string() } else { format!("{up}\\{n}") };
        let first = full(part);
        let low = first.to_lowercase();
        let mut name = first;
        if let Some(&n) = self.used.get(&low) {
            let mut n = n + 1;
            loop { name = full(&numbered(part, n, folder)); if !self.used.contains_key(&name.to_lowercase()) { break; } n += 1; }
            self.used.insert(low, n);
        }
        self.bytes += name.len();
        if self.bytes > NAMES || self.used.len() >= ENTRIES * 2 { return Err("The archive holds more names than Tide can keep".into()); }
        self.used.insert(name.to_lowercase(), 1);
        Ok(name)
    }
    fn folder(&mut self, parts: &[&str]) -> Res<(String, String)> {
        let (mut at, mut key) = (String::new(), String::new());
        for p in parts {
            let s = safe(p);
            key.push('\\');
            key.push_str(&s.to_lowercase());
            if let Some((n, _)) = self.dirs.get(&key) { at.clone_from(n); continue; }
            at = self.take(&at, &s, true)?;
            self.dirs.insert(key.clone(), (at.clone(), self.made.len()));
            self.made.push(Entry { name: at.clone(), dir: true, size: 0, packed: 0, time: 0, locked: false, link: false });
            self.room()?;
        }
        Ok((at, key))
    }
    fn room(&self) -> Res<()> { if self.list.len() + self.made.len() > ENTRIES { Err("The archive holds more than 200 000 things, which is more than Tide opens".into()) } else { Ok(()) } }
    /// The name it gets here, and its place in the list. None for a folder that is there already.
    fn add(&mut self, raw: &str, mut e: Entry) -> Res<(String, Option<usize>)> {
        let parts: Vec<&str> = raw.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").collect();
        if raw.len() > NAME || parts.len() > DEEP { return Err("A name in the archive is longer than Windows can keep".into()); }
        let Some((last, up)) = parts.split_last() else { return Ok((String::new(), None)) };
        let (up, mut key) = self.folder(up)?;
        let s = safe(last);
        if e.dir {
            key.push('\\');
            key.push_str(&s.to_lowercase());
            // Some archives list a folder after what is in it.
            if let Some((n, i)) = self.dirs.get(&key) { if let Some(m) = self.made.get_mut(*i) { m.time = e.time; } return Ok((n.clone(), None)); }
        }
        e.name = self.take(&up, &s, e.dir)?;
        let name = e.name.clone();
        if e.dir { self.dirs.insert(key, (name.clone(), usize::MAX)); }
        self.list.push(e);
        self.room()?;
        Ok((name, Some(self.list.len() - 1)))
    }
}

// ---- Opening

fn begin(p: &Path) -> Res<(File, Way)> {
    let m = dir::itself(p).map_err(|_| "This archive can't be found")?;
    if dir::online(p) { return Err("This archive is only kept online. Open it once in its own program, so that it is on this PC".into()); }
    if dir::leads_out(p) { return Err("This is a link that leads away from this PC, or can't be followed".into()); }
    if m.is_dir() { return Err("This is a folder, not an archive".into()); }
    let f = File::open(dir::exact(p)).map_err(said)?;
    let mut b = [0u8; 512];
    let n = at_most(&f, 0, &mut b).map_err(said)?;
    let b = &b[..n];
    let way = match b {
        [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] => Way::Zip,
        [b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, ..] | [b'R', b'a', b'r', b'!', 0x1a, 7, ..] => Way::Whole,
        [0x1f, 0x8b, 8, ..] => Way::Gz,
        [b'B', b'Z', b'h', b'1'..=b'9', ..] => Way::Squeezed(BZ2.0, BZ2.1),
        [0xfd, b'7', b'z', b'X', b'Z', 0, ..] => Way::Squeezed(XZ.0, XZ.1),
        [0x28, 0xb5, 0x2f, 0xfd, ..] => Way::Squeezed(ZST.0, ZST.1),
        _ if n == 512 && summed(b) => Way::Tar,
        // A program with a zip at its end, or a zip with something put before it.
        _ if ends(&f).is_ok_and(|e| e.is_some()) => Way::Zip,
        [] => return Err("This file is empty".into()),
        _ => return Err("This is not an archive that Tide can read".into()),
    };
    Ok((f, way))
}
/// Reads at one place until `b` is full or the file ends.
fn at_most(f: &File, at: u64, b: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < b.len() { match f.seek_read(&mut b[n..], at + n as u64)? { 0 => break, k => n += k } }
    Ok(n)
}
fn le(b: &[u8], at: usize, n: usize) -> Res<u64> {
    let v = b.get(at..at + n).ok_or(BROKEN)?;
    Ok(v.iter().rev().fold(0, |a, &x| a << 8 | x as u64))
}
/// Checks a part of a file as zips do it.
pub(crate) fn crc(c: u32, b: &[u8]) -> u32 {
    const T: [[u32; 256]; 8] = {
        let mut t = [[0u32; 256]; 8];
        let mut i = 0;
        while i < 256 { let mut c = i as u32; let mut k = 0; while k < 8 { c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }; k += 1; } t[0][i] = c; i += 1; }
        i = 0;
        while i < 256 { let mut k = 1; while k < 8 { t[k][i] = (t[k - 1][i] >> 8) ^ t[0][(t[k - 1][i] & 255) as usize]; k += 1; } i += 1; }
        t
    };
    let mut c = !c;
    let mut w = b.chunks_exact(8);
    for x in &mut w {
        let a = c ^ u32::from_le_bytes([x[0], x[1], x[2], x[3]]);
        c = T[7][(a & 255) as usize] ^ T[6][(a >> 8 & 255) as usize] ^ T[5][(a >> 16 & 255) as usize] ^ T[4][(a >> 24) as usize] ^ T[3][x[4] as usize] ^ T[2][x[5] as usize] ^ T[1][x[6] as usize] ^ T[0][x[7] as usize];
    }
    for &x in w.remainder() { c = (c >> 8) ^ T[0][((c ^ x as u32) & 255) as usize]; }
    !c
}

// ---- Zip

/// The last record of a zip: where it is, and its 22 bytes.
fn ends(f: &File) -> Res<Option<(u64, [u8; 22])>> {
    let len = f.metadata().map_err(said)?.len();
    let from = len.saturating_sub(22 + 65_535);
    let mut t = vec![0; (len - from) as usize];
    let n = at_most(f, from, &mut t).map_err(said)?;
    t.truncate(n);
    let mut loose = None;
    for i in (0..(t.len() + 1).saturating_sub(22)).rev() {
        if t[i..i + 4] != *b"PK\x05\x06" { continue; }
        let end = i + 22 + le(&t, i + 20, 2)? as usize;
        let it = Some((from + i as u64, t[i..i + 22].try_into().unwrap_or([0; 22])));
        // The one whose note ends with the file. Something put behind a zip is allowed when there is no such one.
        if end == t.len() { return Ok(it); }
        if end < t.len() && loose.is_none() { loose = it; }
    }
    Ok(loose)
}
fn zip_list(f: &File, names: &mut Names, halt: &Halt) -> Res<(Vec<u8>, Vec<Rec>)> {
    const CUT: &str = "The zip is damaged or was not saved to its end";
    let (end, e) = ends(f)?.ok_or(CUT)?;
    let (mut count, mut size, mut off, mut stop) = (le(&e, 10, 2)?, le(&e, 12, 4)?, le(&e, 16, 4)?, end);
    if !matches!(le(&e, 4, 2)?, 0 | 0xffff) { return Err("This is one part of a zip that was cut into several".into()); }
    let mut big = false;
    if count == 0xffff || size == 0xffff_ffff || off == 0xffff_ffff {
        let mut l = [0; 20];
        if end >= 76 && at_most(f, end - 20, &mut l).map_err(said)? == 20 && l[..4] == *b"PK\x06\x07" {
            let mut b = [0; 56];
            let said_at = le(&l, 8, 8)?;
            let at = [said_at, end - 76].into_iter().find(|&a| a <= end - 76 && at_most(f, a, &mut b).is_ok_and(|n| n == 56) && b[..4] == *b"PK\x06\x06").ok_or(CUT)?;
            (count, size, off, stop, big) = (le(&b, 32, 8)?, le(&b, 40, 8)?, le(&b, 48, 8)?, at, true);
        }
    }
    if count > ENTRIES as u64 || size > LIST { return Err("The archive holds more than 200 000 things, which is more than Tide opens".into()); }
    // The list lies where it is said to, or right before the end when something was put before the zip.
    let mut sig = [0; 4];
    let there = off.checked_add(size).is_some_and(|x| x <= stop) && (size < 4 || at_most(f, off, &mut sig).is_ok_and(|_| sig == *b"PK\x01\x02"));
    let from = if there { off } else { stop.checked_sub(size).filter(|&s| s >= off).ok_or(CUT)? };
    let shift = from - off;
    let mut d = vec![0; size as usize];
    if at_most(f, from, &mut d).map_err(said)? != d.len() { return Err(CUT.into()); }
    let mut recs: Vec<Rec> = Vec::new();
    // Where each one begins, and the least it takes up.
    let mut spans: Vec<(u64, u64, usize)> = Vec::new();
    let mut hours: HashMap<(u32, u32), u32> = HashMap::new();
    let (mut p, mut n) = (0, 0u64);
    while d.len() - p >= 46 && d[p..p + 4] == *b"PK\x01\x02" {
        let (made_by, flags, how, sum) = (le(&d, p + 5, 1)?, le(&d, p + 8, 2)?, le(&d, p + 10, 2)? as u16, le(&d, p + 16, 4)? as u32);
        let (mut packed, mut size, nl, xl, cl) = (le(&d, p + 20, 4)?, le(&d, p + 24, 4)?, le(&d, p + 28, 2)? as usize, le(&d, p + 30, 2)? as usize, le(&d, p + 32, 2)? as usize);
        let (attr, mut at) = (le(&d, p + 38, 4)?, le(&d, p + 42, 4)?);
        let raw = d.get(p + 46..p + 46 + nl).ok_or(CUT)?;
        let extra = d.get(p + 46 + nl..p + 46 + nl + xl).ok_or(CUT)?;
        // Asking Windows about summer time takes longer than all the rest, so it is asked once for each hour.
        let (on, clock) = (le(&d, p + 14, 2)? as u32, le(&d, p + 12, 2)? as u32);
        let hour = *hours.entry((on, clock >> 11)).or_insert_with(|| dos(on, clock & !0x7ff));
        let mut time = if hour == 0 { 0 } else { hour.saturating_add((clock >> 5 & 63) * 60 + (clock & 31) * 2) };
        // The sum of the name is made once, however many second names there are.
        let (mut own, mut mine) = (None, None);
        let mut x = extra;
        while x.len() >= 4 {
            let (id, n) = (le(x, 0, 2)?, le(x, 2, 2)? as usize);
            let Some(v) = x.get(4..4 + n) else { break };
            match id {
                1 => { let mut o = 0; for w in [&mut size, &mut packed, &mut at] { if *w == 0xffff_ffff { *w = le(v, o, 8)?; o += 8; } } }
                // Exact and in no particular time zone, up to 2038.
                0x5455 if n >= 5 && v[0] & 1 != 0 && v[4] < 128 => time = le(v, 1, 4)? as u32,
                // A second name in UTF-8, valid as long as the first one has not been changed since.
                0x7075 if n > 5 && v[0] == 1 && le(v, 1, 4)? as u32 == *mine.get_or_insert_with(|| crc(0, raw)) => own = std::str::from_utf8(&v[5..]).ok(),
                _ => {}
            }
            x = &x[4 + n..];
        }
        // Many programs write UTF-8 without saying so, and old names hardly ever happen to be valid UTF-8.
        let name = match (own, std::str::from_utf8(raw)) { (Some(o), _) => o.to_string(), (_, Ok(s)) => s.to_string(), _ if flags & 0x800 != 0 => String::from_utf8_lossy(raw).into_owned(), _ => raw.iter().map(|&b| if b < 128 { b as char } else { CP437.chars().nth(b as usize - 128).unwrap_or('_') }).collect() };
        // Unix and the Mac say what it is in the upper half, everybody else in the lower one.
        let unix = matches!(made_by, 3 | 19);
        let is_dir = name.ends_with(['/', '\\']) || size == 0 && if unix { attr >> 28 == 4 } else { attr & 0x10 != 0 };
        let link = unix && attr >> 28 == 10;
        let at = at.checked_add(shift).ok_or(CUT)?;
        let end = at.checked_add(30 + nl as u64).and_then(|a| a.checked_add(packed)).ok_or(CUT)?;
        spans.push((at, end, usize::MAX));
        if names.add(&name, Entry { name: String::new(), dir: is_dir, size: if is_dir { 0 } else { size }, packed, time, locked: flags & 1 != 0 || how == 99, link })?.1.is_some() {
            if let Some(s) = spans.last_mut() { s.2 = recs.len(); }
            recs.push(Rec { at, until: 0, how, crc: sum, name: (p + 46, nl) });
        }
        n += 1;
        if n > ENTRIES as u64 { return Err(CUT.into()); }
        if n % 256 == 0 { halt.ok()?; }
        p += 46 + nl + xl + cl;
        if p > d.len() { return Err(CUT.into()); }
    }
    // Programs that don't know large zips let the count start again at 0.
    if n != count && (big || n % 65_536 != count) { return Err(CUT.into()); }
    // Many files that share the same bytes are how a small zip becomes petabytes.
    spans.sort_unstable();
    for i in 0..spans.len() {
        let next = spans.get(i + 1).map_or(from, |s| s.0);
        if spans[i].1 > next { return Err("The zip is damaged: two of its files lie in the same place".into()); }
        if let Some(r) = recs.get_mut(spans[i].2) { r.until = next; }
    }
    Ok((d, recs))
}
/// Hands over what is in one file of a zip, piece by piece, until `out` says that it is enough. What was read to the end is checked.
fn pour(f: &File, list: &[u8], r: &Rec, e: &Entry, go: &dyn Fn() -> Res<()>, out: &mut dyn FnMut(&[u8]) -> Res<bool>) -> Res<()> {
    let bad = || format!("{} is damaged", e.name);
    if e.locked { return Err(LOCKED.into()); }
    if !matches!(r.how, 0 | 8) { return Err(format!("{} is packed in a way Tide can't read", e.name)); }
    let raw = &list[r.name.0..r.name.0 + r.name.1];
    let mut h = vec![0; 30 + raw.len()];
    if at_most(f, r.at, &mut h).map_err(said)? != h.len() || h[..4] != *b"PK\x03\x04" || le(&h, 8, 2)? as u16 != r.how || le(&h, 26, 2)? as usize != raw.len() || &h[30..] != raw { return Err(bad()); }
    let mut at = r.at + h.len() as u64 + le(&h, 28, 2)?;
    let end = at + e.packed;
    if end > r.until || r.how == 0 && e.packed != e.size { return Err(bad()); }
    let (mut sum, mut made) = (0, 0u64);
    let mut inp = vec![0; if r.how == 0 { CHUNK } else { 64 << 10 }.min(e.packed.max(1) as usize)];
    let need = |at: &mut u64, inp: &mut [u8]| -> Res<usize> {
        go()?;
        let n = inp.len().min((end - *at) as usize);
        if at_most(f, *at, &mut inp[..n]).map_err(said)? != n { return Err(bad()); }
        *at += n as u64;
        Ok(n)
    };
    if r.how == 0 {
        while at < end {
            let n = need(&mut at, &mut inp)?;
            sum = crc(sum, &inp[..n]);
            made += n as u64;
            if !out(&inp[..n])? { if at < end { return Ok(()); } break; }
        }
    } else {
        let mut st = InflateState::new_boxed(DataFormat::Raw);
        let mut buf = vec![0; (128 << 10).min(e.size.saturating_add(1)) as usize];
        let (mut a, mut b) = (0, 0);
        loop {
            if a == b && at < end { (a, b) = (0, need(&mut at, &mut inp)?); }
            let s = inflate(&mut st, &inp[a..b], &mut buf, MZFlush::None);
            a += s.bytes_consumed;
            made += s.bytes_written as u64;
            // More than was said is as bad as less.
            if made > e.size { return Err(bad()); }
            sum = crc(sum, &buf[..s.bytes_written]);
            let done = matches!(s.status, Ok(MZStatus::StreamEnd));
            if s.bytes_written > 0 && !out(&buf[..s.bytes_written])? && !done && made < e.size { return Ok(()); }
            match s.status {
                Ok(MZStatus::StreamEnd) => break,
                Ok(_) | Err(MZError::Buf) if s.bytes_consumed + s.bytes_written > 0 || a == b && at < end => {}
                _ => return Err(bad()),
            }
        }
        if a != b || at != end { return Err(bad()); }
    }
    if made != e.size || sum != r.crc { return Err(bad()); }
    Ok(())
}
const CP437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

// ---- Dates

/// The day, counted from 1970, as year, month and day.
pub(crate) fn day(n: i64) -> (i64, u32, u32) {
    let z = n + 719_468;
    let era = z.div_euclid(146_097);
    let d = z.rem_euclid(146_097);
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let doy = d - (365 * y + y / 4 - y / 100);
    let m = (5 * doy + 2) / 153;
    (y + era * 400 + (m >= 10) as i64, (if m < 10 { m + 3 } else { m - 9 }) as u32, (doy - (153 * m + 2) / 5 + 1) as u32)
}
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = y - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let yoe = y.rem_euclid(400);
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
use windows_sys::Win32::Foundation::SYSTEMTIME;
fn civil(t: i64) -> SYSTEMTIME {
    let (y, m, d) = day(t.div_euclid(86_400));
    let s = t.rem_euclid(86_400);
    SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDayOfWeek: 0, wDay: d as u16, wHour: (s / 3600) as u16, wMinute: (s / 60 % 60) as u16, wSecond: (s % 60) as u16, wMilliseconds: 0 }
}
fn unix(s: &SYSTEMTIME) -> u32 { (days(s.wYear as i64, s.wMonth as i64, s.wDay as i64) * 86_400 + s.wHour as i64 * 3600 + s.wMinute as i64 * 60 + s.wSecond as i64).clamp(0, u32::MAX as i64) as u32 }
/// The date and time in a zip: the clock on the wall where it was made, in steps of two seconds.
fn dos(d: u32, t: u32) -> u32 {
    let s = SYSTEMTIME { wYear: (1980 + (d >> 9)) as u16, wMonth: (d >> 5 & 15) as u16, wDayOfWeek: 0, wDay: (d & 31) as u16, wHour: (t >> 11) as u16, wMinute: (t >> 5 & 63) as u16, wSecond: (t & 31) as u16 * 2, wMilliseconds: 0 };
    let mut u = civil(0);
    if unsafe { windows_sys::Win32::System::Time::TzSpecificLocalTimeToSystemTime(std::ptr::null(), &s, &mut u) } == 0 { return 0; }
    unix(&u)
}
fn to_dos(t: u32) -> (u16, u16) {
    let mut l = civil(t as i64);
    unsafe { windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime(std::ptr::null(), &civil(t as i64), &mut l) };
    if l.wYear < 1980 { return (0x21, 0); }
    ((l.wYear - 1980).min(127) << 9 | l.wMonth << 5 | l.wDay, l.wHour << 11 | l.wMinute << 5 | (l.wSecond / 2))
}

// ---- Everything that is read from the front

enum What { File, Dir, /// Leads somewhere else.
    Link, /// A second name for a file that came before.
    Twin(String), Other }
/// `size` is `u64::MAX` for one packed file, whose size shows only at its end.
struct Head { name: String, what: What, size: u64, time: u32 }
/// Something to read that may be able to leave a part out.
trait Run: Read { fn skip(&mut self, n: u64) -> io::Result<()> { skip(self, n) } }
fn skip<R: Read + ?Sized>(r: &mut R, mut n: u64) -> io::Result<()> {
    let mut b = [0u8; 32 << 10];
    while n > 0 { let k = n.min(b.len() as u64) as usize; match r.read(&mut b[..k])? { 0 => return Err(io::ErrorKind::UnexpectedEof.into()), k => n -= k as u64 } }
    Ok(())
}
struct Plain<'a> { f: &'a File, at: u64, len: u64, halt: &'a Halt<'a>, seen: &'a AtomicU64 }
impl Read for Plain<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.halt.ok().map_err(io::Error::other)?;
        let n = self.f.seek_read(b, self.at)?;
        self.at += n as u64;
        self.seen.store(self.at, Relaxed);
        Ok(n)
    }
}
impl Run for Plain<'_> {
    fn skip(&mut self, n: u64) -> io::Result<()> {
        self.at = self.at.checked_add(n).filter(|&a| a <= self.len).ok_or(io::ErrorKind::UnexpectedEof)?;
        Ok(())
    }
}
/// One gz, or several one behind the other, which counts as one.
struct Gz<'a> { r: BufReader<Plain<'a>>, st: Box<InflateState>, on: bool, any: bool, sum: u32, len: u32 }
impl Gz<'_> {
    /// Whether another one follows.
    fn head(&mut self) -> io::Result<bool> {
        let bad = || io::Error::other(BROKEN);
        let b = self.r.fill_buf()?;
        // Zeros or anything else behind the last one is left alone, as gzip does.
        if b.is_empty() || self.any && b[0] != 0x1f { return Ok(false); }
        let mut h = [0; 10];
        self.r.read_exact(&mut h)?;
        if h[..3] != [0x1f, 0x8b, 8] { return if self.any { Ok(false) } else { Err(bad()) }; }
        if h[3] & 4 != 0 { let mut n = [0; 2]; self.r.read_exact(&mut n)?; skip(&mut self.r, u16::from_le_bytes(n) as u64)?; }
        for _ in 0..(h[3] >> 3 & 1) + (h[3] >> 4 & 1) {
            let (mut n, mut b) = (0, [1]);
            while b[0] != 0 { self.r.read_exact(&mut b)?; n += 1; if n > 64 << 10 { return Err(bad()); } }
        }
        if h[3] & 2 != 0 { self.r.read_exact(&mut [0; 2])?; }
        self.st = InflateState::new_boxed(DataFormat::Raw);
        (self.sum, self.len, self.any) = (0, 0, true);
        Ok(true)
    }
}
impl Read for Gz<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let bad = || io::Error::other(BROKEN);
        if out.is_empty() { return Ok(0); }
        loop {
            if !self.on { if !self.head()? { return Ok(0); } self.on = true; }
            let b = self.r.fill_buf()?;
            let s = inflate(&mut self.st, b, out, MZFlush::None);
            self.r.consume(s.bytes_consumed);
            let n = s.bytes_written;
            self.sum = crc(self.sum, &out[..n]);
            self.len = self.len.wrapping_add(n as u32);
            match s.status {
                Ok(MZStatus::StreamEnd) => {
                    let mut t = [0; 8];
                    self.r.read_exact(&mut t)?;
                    if t[..4] != self.sum.to_le_bytes() || t[4..] != self.len.to_le_bytes() { return Err(bad()); }
                    self.on = false;
                }
                Ok(_) | Err(MZError::Buf) if s.bytes_consumed + n > 0 => {}
                _ => return Err(bad()),
            }
            if n > 0 { return Ok(n); }
        }
    }
}
impl Run for Gz<'_> {}

/// What goes before and after a packed file so that Windows' tar only takes the packing off. The first is the head of a
/// tar with one file in it that never ends, the second `ALL` and 40 KB of zeros, each packed the same way: such files may
/// be put one behind the other. So tar sees a tar whatever is inside, and can't be led to read other files, which it does
/// for lists in a form called mtree. And without `ALL` at the end, something is missing or damaged.
type Ends = (&'static [u8], &'static [u8]);
const ALL: &[u8] = b"tide: everything came through\n\0\0";
const XZ: Ends = (b"\xfd7zXZ\0\0\x04\xe6\xd6\xb4F\x02\0!\x01\x16\0\0\0t/\xe5\xa3\xe0\x01\xff\0/]\0<\x003P\x18h\x89\x83\x01\xdc\xe2n\x0f\xc6\xb9MG\x1d9\xd0\xfc\xc1\xab\xb1\x0c\x81\xa0\xd2\x992\xad\x0b\xb4GLt\x10R\xd9\x93p\xf6\xad\xb3i1\0\0\0\xa1\xf9\x96\x98\xa8\x916\x17\0\x01K\x80\x04\0\0\0\xb7\x09N\x98\xb1\xc4g\xfb\x02\0\0\0\0\x04YZ",
    b"\xfd7zXZ\0\0\x04\xe6\xd6\xb4F\x02\0!\x01\x16\0\0\0t/\xe5\xa3\xe0\xa0\x1f\0c]\0:\x1aH\xb0Tm\xd0\x9c\x9f\x0fs\x18\x0f$\x0e\xa3\xbb\xda\xa2c\xad\x06\xc3%\x0f\xe8\x8f\x95~\x03h\x9dD_g\xfay\x08|\xea\x8e\xd7\xb3\x8dn\x18\xcd\xc4\x0f\xc0N\xb7\x93n\x16\xe9tMn\xf7\xcf \xf7\xc5y\xa9^\x97\x17/'\xea0\xa2\xf1\x05\xc5\xef\x01I:\xa1\xa1\x93\x09\xc0M\xd5a\xb6\x86Kh,\xd8\x16W\xd3\0\0\0\xa9\xd5\xc6\x0c\xfe\xbf1\xd6\0\x01\x7f\xa0\xc0\x02\0\x007\xce\xcf<\xb1\xc4g\xfb\x02\0\0\0\0\x04YZ");
const BZ2: Ends = (b"BZh11AY&SY\x81]\x08\x92\0\0\x22\xdb\xc0\xdc\x80@\0o\0\0\0\xe0\0\x1e@@\0\x08\0 \0TP\0i\xa3M\xa9\x84\xa3R=G\xa4\xc9\xa0\xd1\x9d\x16w\x104\xf7i\xacAG\x10\xee\xfc&\x13\x81\x84Y\xe97\xe6\xb8\xd6\x1b\xdf\0?W0\xbb\x92)\xc2\x84\x84\x0a\xe8D\x90",
    b"BZh11AY&SY.[\x05]\0\x01OY\xa0\xc0\x10@\0\0\x10.\xe3\x97 \0\x01\0\x08 \0@\x92\xa6\x9ah~\xa9\xea\x07\xa9\xea\x14\x0d422bP\0\x8bY \x12M\xe1\x9b\xed\xc4D\xdf\xa9r\xa3\xc79\xf3\xf3\xaa\xbe%\0#\xf1w$S\x85\x09\x02\xe5\xb0U\xd0");
const ZST: Ends = (b"(\xb5/\xfd`\0\x01\xb5\x01\0\x22\xc2\x07\x0f\xc0k\x0c\x1ej\x1fQ\x15\xb6%\x9c\xd3\xbf5S\xbe\xa6\xa0\x93<h&\x06P]{G\xfeU\x01\x07\0s@\x1d\x80K<\x14\x0cG\xc1r5\0\xc3\xf9\x09`\x01",
    b"(\xb5/\xfd` \x9f=\x01\0\xf8tide: everything came through\x0a\0\x01\0\xfb\x7ft\xe0\x04");

/// Windows' tar at work. It gets the archive as an open file, never a name, writes nothing to the disk, and ends when this goes away.
struct Kid<'a> { kid: std::process::Child, job: isize, got: Option<mpsc::Receiver<io::Result<Vec<u8>>>>, now: Vec<u8>, at: usize, over: bool, strict: bool, place: Box<dyn Fn() -> u64>, threads: Vec<std::thread::JoinHandle<()>>, halt: &'a Halt<'a>, seen: &'a AtomicU64 }
impl<'a> Kid<'a> {
    fn start(f: &File, ends: Option<Ends>, halt: &'a Halt<'a>, seen: &'a AtomicU64) -> Res<Kid<'a>> {
        use std::os::windows::{io::AsRawHandle, process::CommandExt};
        use std::process::{Command, Stdio};
        use windows_sys::Win32::System::JobObjects::*;
        const NONE: &str = "Windows' own unpacker, tar.exe, could not be started";
        let mut w = [0u16; 260];
        let n = unsafe { windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(w.as_mut_ptr(), 260) } as usize;
        let sys = PathBuf::from(String::from_utf16_lossy(w.get(..n).ok_or(NONE)?));
        // The same file opened once more, so that two who read at once don't move each other's place in it.
        let mine = unsafe { windows_sys::Win32::Storage::FileSystem::ReOpenFile(f.as_raw_handle() as _, windows_sys::Win32::Foundation::GENERIC_READ, 7, 0) };
        if mine == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE { return Err(said(io::Error::last_os_error())); }
        let mut mine = unsafe { <File as std::os::windows::io::FromRawHandle>::from_raw_handle(mine as _) };
        // No settings and no places to look for programs come along: tar would start others for a few rare formats.
        let mut c = Command::new(sys.join("tar.exe"));
        c.args(["-c", "-b", "1", "-f", "-", "--format=pax", "@-"]).env_clear().env("SystemRoot", sys.parent().unwrap_or(&sys)).env("PATH", &sys).current_dir(&sys).creation_flags(0x0800_0000).stdout(Stdio::piped()).stderr(Stdio::null());
        c.stdin(if ends.is_some() { Stdio::piped() } else { Stdio::from(mine.try_clone().map_err(said)?) });
        let mut kid = c.spawn().map_err(|_| NONE)?;
        // One process, so much memory, and it can't outlive Tide.
        let job = unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut l: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            l.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
            l.BasicLimitInformation.ActiveProcessLimit = 1;
            l.ProcessMemoryLimit = MEMORY;
            let ok = !job.is_null() && SetInformationJobObject(job, JobObjectExtendedLimitInformation, &l as *const _ as _, std::mem::size_of_val(&l) as u32) != 0 && AssignProcessToJobObject(job, kid.as_raw_handle() as _) != 0;
            // It may have finished before it could be put there.
            if !ok && !matches!(kid.try_wait(), Ok(Some(_))) { let _ = kid.kill(); let _ = kid.wait(); if !job.is_null() { windows_sys::Win32::Foundation::CloseHandle(job); } return Err(NONE.into()); }
            job as isize
        };
        let (tx, got) = mpsc::sync_channel(4);
        let mut threads = vec![];
        let place: Box<dyn Fn() -> u64> = if let (Some((a, z)), Some(mut to)) = (ends, kid.stdin.take()) {
            let fed = Arc::new(AtomicU64::new(0));
            let n = fed.clone();
            threads.push(std::thread::spawn(move || {
                let mut b = vec![0; CHUNK];
                if to.write_all(a).is_err() { return; }
                loop { match mine.read(&mut b) { Ok(0) => break, Ok(n) => { if to.write_all(&b[..n]).is_err() { return; } fed.fetch_add(n as u64, Relaxed); } Err(_) => return } }
                let _ = to.write_all(z);
            }));
            Box::new(move || n.load(Relaxed))
        // Tar and this one share the place in the file, which tells how far it has come.
        } else { Box::new(move || (&mine).stream_position().unwrap_or(0)) };
        let mut from = kid.stdout.take().ok_or(NONE)?;
        threads.push(std::thread::spawn(move || loop {
            let mut b = vec![0; CHUNK];
            let r = from.read(&mut b);
            let last = !matches!(r, Ok(1..));
            if tx.send(r.map(|n| { b.truncate(n); b })).is_err() || last { return; }
        }));
        Ok(Kid { kid, job, got: Some(got), now: vec![], at: 0, over: false, strict: ends.is_none(), place, threads, halt, seen })
    }
}
impl Read for Kid<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        while self.at == self.now.len() {
            self.halt.ok().map_err(io::Error::other)?;
            if self.over { return Ok(0); }
            match self.got.as_ref().map(|g| g.recv_timeout(Duration::from_millis(50))) {
                Some(Ok(Ok(v))) if !v.is_empty() => { (self.now, self.at) = (v, 0); self.seen.fetch_max((self.place)(), Relaxed); }
                Some(Err(mpsc::RecvTimeoutError::Timeout)) => {}
                _ => { self.over = true; if self.strict && !self.kid.wait()?.success() { return Err(io::Error::other(ODD)); } }
            }
        }
        let n = b.len().min(self.now.len() - self.at);
        b[..n].copy_from_slice(&self.now[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
impl Run for Kid<'_> {}
impl Drop for Kid<'_> {
    fn drop(&mut self) {
        let _ = self.kid.kill();
        let _ = self.kid.wait();
        self.got = None;
        for t in self.threads.drain(..) { let _ = t.join(); }
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.job as _); }
    }
}
/// Reads up to `ALL`, which has to come. The last part is held back until it is clear whether that is it.
struct Held<R> { r: R, buf: Vec<u8>, at: usize, over: bool }
impl<R: Read> Read for Held<R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        const BACK: usize = 64 << 10;
        loop {
            let there = self.buf.len() - self.at;
            let n = b.len().min(if self.over { there } else { there.saturating_sub(BACK) });
            if n > 0 || self.over || b.is_empty() { b[..n].copy_from_slice(&self.buf[self.at..self.at + n]); self.at += n; return Ok(n); }
            self.buf.drain(..self.at);
            self.at = 0;
            let k = self.buf.len();
            self.buf.resize(k + CHUNK, 0);
            let n = self.r.read(&mut self.buf[k..])?;
            self.buf.truncate(k + n);
            if n == 0 {
                let i = memchr::memmem::rfind(&self.buf, ALL).filter(|&i| self.buf[i + ALL.len()..].iter().all(|&b| b == 0)).ok_or_else(|| io::Error::other(ODD))?;
                self.buf.truncate(i);
                self.over = true;
            }
        }
    }
}
impl<R: Read> Run for Held<R> {}
/// What was read already, and then the rest.
struct Again<'a> { first: Vec<u8>, at: usize, r: Box<dyn Run + 'a> }
impl Read for Again<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.at == self.first.len() { return self.r.read(b); }
        let n = b.len().min(self.first.len() - self.at);
        b[..n].copy_from_slice(&self.first[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
impl Run for Again<'_> {}
/// One file in a tar, or the one packed file, which ends where it ends.
struct Body<'a> { r: &'a mut dyn Run, left: u64 }
impl Read for Body<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = b.len().min(self.left.min(1 << 30) as usize);
        if n == 0 { return Ok(0); }
        let n = self.r.read(&mut b[..n])?;
        if self.left != u64::MAX { if n == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); } self.left -= n as u64; }
        Ok(n)
    }
}
/// Goes through everything in an archive that isn't a zip, until `each` says no. `seen`: how far it is in the file.
fn stream(p: &Path, f: &File, way: Way, halt: &Halt, seen: &AtomicU64, each: &mut dyn FnMut(Head, &mut dyn Read) -> Res<bool>) -> Res<()> {
    let len = f.metadata().map_err(said)?.len();
    let whole = Plain { f, at: 0, len, halt, seen };
    let mut r: Box<dyn Run> = match way {
        Way::Zip | Way::Tar => Box::new(whole),
        Way::Gz => Box::new(Gz { r: BufReader::with_capacity(CHUNK, whole), st: InflateState::new_boxed(DataFormat::Raw), on: false, any: false, sum: 0, len: 0 }),
        Way::Whole => Box::new(Kid::start(f, None, halt, seen)?),
        Way::Squeezed(a, z) => {
            let mut k = Kid::start(f, Some((a, z)), halt, seen)?;
            if head(&mut k).map_err(|e| if e == BROKEN { ODD.into() } else { e })?.is_none() { return Err(ODD.into()); }
            Box::new(Held { r: k, buf: vec![], at: 0, over: false })
        }
    };
    if let Way::Gz | Way::Squeezed(..) = way {
        let mut b = Vec::new();
        (&mut r).take(512).read_to_end(&mut b).map_err(said)?;
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let x = crate::kind::ext(&name);
        let one = !(b.len() == 512 && (summed(&b) || x.to_lowercase().starts_with('t') && b.iter().all(|&b| b == 0)));
        r = Box::new(Again { first: b, at: 0, r });
        if one {
            let name = if x.is_empty() { name } else { name[..name.len() - x.len() - 1].to_string() };
            each(Head { name, what: What::File, size: u64::MAX, time: 0 }, &mut Body { r: &mut *r, left: u64::MAX })?;
            return Ok(());
        }
    }
    while let Some(h) = head(&mut *r)? {
        halt.ok()?;
        let pad = h.size.next_multiple_of(512) - h.size;
        let mut b = Body { r: &mut *r, left: h.size };
        if !each(h, &mut b)? { return Ok(()); }
        let left = b.left.checked_add(pad).ok_or(BROKEN)?;
        r.skip(left).map_err(said)?;
    }
    // Damage may show only at the very end.
    if !matches!(way, Way::Tar) {
        let (mut b, mut n) = (vec![0; CHUNK], 0u64);
        loop { match r.read(&mut b).map_err(said)? { 0 => break, k => n += k as u64 } if n > FREE { return Err(BOMB.into()); } }
    }
    Ok(())
}
/// Whether 512 bytes are the head of a file in a tar.
fn summed(b: &[u8]) -> bool {
    if b.len() != 512 || b.iter().all(|&x| x == 0) { return false; }
    let mut n = 0u64;
    for (i, &x) in b.iter().enumerate() { n += if (148..156).contains(&i) { 32 } else { x as u64 }; }
    number(&b[148..156]) == Some(n)
}
fn number(b: &[u8]) -> Option<u64> {
    if b[0] & 0x80 != 0 { return b.iter().enumerate().try_fold(0u64, |a, (i, &x)| (a < 1 << 55).then_some(a << 8 | if i == 0 { x & 0x7f } else { x } as u64)); }
    let mut it = b.iter().skip_while(|&&x| x == b' ').peekable();
    let mut n = 0u64;
    while let Some(x) = it.next_if(|x| (b'0'..=b'7').contains(x)) { n = n.checked_mul(8)? + (x - b'0') as u64; }
    Some(n)
}
fn words(b: &[u8]) -> String {
    let b = &b[..b.iter().position(|&x| x == 0).unwrap_or(b.len())];
    std::str::from_utf8(b).map(str::to_string).unwrap_or_else(|_| b.iter().map(|&x| x as char).collect())
}
/// The next file in a tar, with everything that is said about it in the blocks before.
fn head(r: &mut dyn Run) -> Res<Option<Head>> {
    const HOLES: &str = "This archive holds a file with left-out parts, which Tide can't put together";
    let (mut name, mut target, mut size, mut time): (Option<String>, Option<String>, Option<u64>, Option<u32>) = (None, None, None, None);
    for _ in 0..16 {
        let mut b = [0; 512];
        let mut n = 0;
        while n < 512 { match r.read(&mut b[n..]).map_err(said)? { 0 => break, k => n += k } }
        if n == 0 || n == 512 && b.iter().all(|&x| x == 0) { return Ok(None); }
        if !summed(&b[..n]) { return Err(BROKEN.into()); }
        let own = number(&b[124..136]).ok_or(BROKEN)?;
        let kind = b[156];
        if matches!(kind, b'x' | b'X' | b'L' | b'K') {
            if own > 1 << 20 { return Err(BROKEN.into()); }
            let mut v = vec![0; own as usize];
            let mut n = 0;
            while n < v.len() { match r.read(&mut v[n..]).map_err(said)? { 0 => return Err(BROKEN.into()), k => n += k } }
            r.skip(own.next_multiple_of(512) - own).map_err(said)?;
            match kind { b'L' => name = Some(words(&v)), b'K' => target = Some(words(&v)), _ => {
                // Lines such as `27 path=some/where.txt`, each with its own length first.
                let mut v = &v[..];
                while let Some(s) = v.iter().position(|&x| x == b' ') {
                    let n: usize = std::str::from_utf8(&v[..s]).ok().and_then(|t| t.parse().ok()).filter(|&n| n > s + 1 && n <= v.len()).ok_or(BROKEN)?;
                    let line = &v[s + 1..n - 1];
                    let (k, x) = line.split_at(line.iter().position(|&x| x == b'=').ok_or(BROKEN)?);
                    let x = &x[1..];
                    match k { b"path" => name = Some(words(x)), b"linkpath" => target = Some(words(x)), b"size" => size = Some(words(x).parse().map_err(|_| BROKEN)?), b"mtime" => time = words(x).parse::<f64>().ok().map(|t| t as u32), _ if k.starts_with(b"GNU.sparse") => return Err(HOLES.into()), _ => {} }
                    v = &v[n..];
                }
            } }
            continue;
        }
        if matches!(kind, b'g' | b'V' | b'M' | b'N') { r.skip(own.checked_next_multiple_of(512).ok_or(BROKEN)?).map_err(said)?; continue; }
        if kind == b'S' { return Err(HOLES.into()); }
        let mut full = words(&b[..100]);
        if &b[257..263] == b"ustar\0" && b[345] != 0 { full = format!("{}/{full}", words(&b[345..500])); }
        let name = name.unwrap_or(full);
        let target = target.unwrap_or_else(|| words(&b[157..257]));
        let what = match kind { b'1' => What::Twin(target), b'2' => What::Link, b'3' | b'4' | b'6' => What::Other, b'5' | b'D' => What::Dir, _ if name.ends_with('/') => What::Dir, _ => What::File };
        // Only these two have something behind them.
        let size = if matches!(what, What::File) || kind == b'D' { size.unwrap_or(own) } else { 0 };
        if size > 1 << 60 { return Err(BROKEN.into()); }
        let time = time.unwrap_or_else(|| number(&b[136..148]).filter(|_| b[136] != 0xff).map_or(0, |t| t.min(u32::MAX as u64) as u32));
        return Ok(Some(Head { name, what, size, time }));
    }
    Err(BROKEN.into())
}

// ---- Unpacking

/// The hidden folder everything goes into first. It goes away with whatever is still in it.
struct Nest { at: PathBuf, root: PathBuf, zone: Option<Vec<u8>> }
static COUNT: AtomicUsize = AtomicUsize::new(0);
/// A name for something that isn't finished.
fn unfinished(d: &Path) -> PathBuf {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    d.join(format!(".tide-{}-{t:x}-{}", std::process::id(), COUNT.fetch_add(1, Relaxed)))
}
fn look_like(p: &Path, attrs: u32) { unsafe { windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(dir::wide(p, "").as_ptr(), attrs) }; }
/// Moves, and says no when something is there already.
fn put(from: &Path, to: &Path) -> io::Result<()> {
    if unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(dir::wide(from, "").as_ptr(), dir::wide(to, "").as_ptr(), 0) } != 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}
/// Virus scanners hold on to new files for a moment. Waits a little longer each time, about three seconds in all.
fn rest(n: u32) { std::thread::sleep(Duration::from_millis(2 << n.min(7))); }
const TRIES: u32 = 18;
fn zone_of(p: &Path) -> PathBuf { let mut s = p.as_os_str().to_owned(); s.push(":Zone.Identifier"); s.into() }
impl Nest {
    fn new(archive: &Path, into: &Path) -> Res<Nest> {
        let at = unfinished(&dir::exact(into));
        std::fs::create_dir(&at).map_err(said)?;
        look_like(&at, 2);
        let mut n = Nest { root: at.join("in"), at, zone: None };
        std::fs::create_dir(&n.root).map_err(said)?;
        // Where the archive came from, which makes Windows careful with what is in it.
        let mut b = Vec::new();
        if File::open(zone_of(&dir::exact(archive))).is_ok_and(|f| f.take(64 << 10).read_to_end(&mut b).is_ok()) && !b.is_empty() {
            // A memory stick keeps no such marks.
            let t = n.at.join("try");
            if File::create(&t).is_ok() && std::fs::write(zone_of(&t), b"x").is_ok() { n.zone = Some(b); }
        }
        Ok(n)
    }
    /// Where a name lies in here. It was made safe before; this makes sure of the very path that gets written.
    fn place(&self, rel: &str) -> Res<PathBuf> {
        if rel.split('\\').any(|p| p.is_empty() || safe(p) != p) { return Err(BROKEN.into()); }
        let p = self.root.join(rel);
        if p.starts_with(&self.root) && p.components().count() == self.root.components().count() + rel.split('\\').count() { Ok(p) } else { Err(BROKEN.into()) }
    }
    fn folder(&self, rel: &str) -> Res<PathBuf> { let p = self.place(rel)?; std::fs::create_dir_all(&p).map_err(said)?; Ok(p) }
    /// Makes one file. `fill` writes it.
    fn file(&self, rel: &str, time: u32, fill: &mut dyn FnMut(&mut File) -> Res<()>) -> Res<()> {
        let p = self.place(rel)?;
        if let Some(d) = p.parent() { if !d.is_dir() { std::fs::create_dir_all(d).map_err(said)?; } }
        let (d, name) = (p.parent().unwrap_or(&self.root), p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        let mut to = p.clone();
        let mut n = 1;
        let mut f = loop {
            match File::options().write(true).create_new(true).open(&to) {
                Ok(f) => break f,
                // Two names that differ for us and not for Windows.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 100 => { n += 1; to = d.join(numbered(&name, n, false)); }
                Err(e) => return Err(format!("{rel}: {}", said(e))),
            }
        };
        fill(&mut f)?;
        if let Some(z) = &self.zone { std::fs::write(zone_of(&to), z).map_err(said)?; }
        if time > 0 { f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(time as u64)).map_err(said)?; }
        Ok(())
    }
    /// Folders get their time when nothing is put into them any more.
    fn times(&self, v: &[(String, u32)]) {
        for (rel, t) in v { if let Ok(p) = self.place(rel) { if let Ok(f) = File::options().write(true).custom_flags(0x0200_0000).open(p) { let _ = f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(*t as u64)); } } }
    }
    /// Puts the one thing that came out beside the archive, or all of it in a folder called `name`.
    fn finish(self, into: &Path, name: &str) -> Res<PathBuf> {
        let mut top = vec![];
        dir::each(&self.root, |r| if top.len() < 2 { top.push((String::from_utf16_lossy(r.name), r.is_dir())) }).map_err(said)?;
        let (from, name, folder) = match &top[..] { [] => return Err("There is nothing in this archive that can be unpacked".into()), [(n, d)] => (self.root.join(n), n.as_str(), *d), _ => (self.root.clone(), name, true) };
        let mut tries = 0;
        loop {
            let to = free(into, name, folder);
            match put(&from, &dir::exact(&to)) {
                Ok(()) => return Ok(to),
                // Somebody was quicker, or a virus scanner is still reading.
                Err(e) if tries < TRIES && matches!(e.raw_os_error(), Some(5 | 32 | 80 | 183)) => { if matches!(e.raw_os_error(), Some(5 | 32)) { rest(tries); } tries += 1; }
                Err(e) => return Err(said(e)),
            }
        }
    }
}
impl Drop for Nest {
    fn drop(&mut self) { for n in 0..TRIES { if std::fs::remove_dir_all(&self.at).is_ok() || !dir::here(&self.at) { return; } rest(n); } }
}
/// How much room is left there.
fn room(p: &Path) -> Option<u64> {
    let mut n = 0;
    (unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(dir::wide(p, "").as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()) } != 0).then_some(n)
}
/// Refuses what was made to fill a drive, and what does not fit.
fn fits(into: &Path, out: u64, packed: u64, more: u64) -> Res<()> {
    if out > FREE && out / RATIO > packed { return Err(BOMB.into()); }
    if room(into).is_some_and(|r| r < more.saturating_add(ROOM)) { return Err("There is not enough room on the drive for what is in this archive".into()); }
    Ok(())
}
/// The chosen things, each by the name it gets outside. Without a choice everything keeps its place.
struct Pick(Option<HashMap<String, String>>);
impl Pick {
    fn new(p: &Pack, one: &[usize]) -> Res<Pick> {
        let all: HashSet<&str> = one.iter().map(|&i| p.entries.get(i).map(|e| e.name.as_str()).ok_or("That is not in the archive")).collect::<Result<_, _>>()?;
        if all.is_empty() { return Err("Nothing was chosen".into()); }
        let (mut out, mut names) = (HashMap::new(), Names::default());
        for &i in one {
            let e = &p.entries[i];
            // What lies in a chosen folder comes with it.
            if out.contains_key(&e.name) || above(&e.name).any(|a| all.contains(a)) { continue; }
            let top = names.take("", e.name.rsplit('\\').next().unwrap_or("_"), e.dir)?;
            out.insert(e.name.clone(), top);
        }
        Ok(Pick(Some(out)))
    }
    fn place(&self, name: &str) -> Option<String> {
        let Some(m) = &self.0 else { return Some(name.to_string()) };
        if let Some(t) = m.get(name) { return Some(t.clone()); }
        above(name).find_map(|a| m.get(a).map(|t| format!("{t}{}", &name[a.len()..])))
    }
}
/// The folders a name lies in, the nearest first.
fn above(name: &str) -> impl Iterator<Item = &str> { name.rmatch_indices('\\').map(|(i, _)| &name[..i]) }

/// Unpacks an archive into the folder `into`, and says what to show. One thing at its top is put there as it is; several
/// go into a folder with the archive's name. `one`: only these of `Pack::entries`, folders with all that is in them. Nothing is ever
/// written over: a name that is taken gets a number. When something goes wrong or is stopped, nothing is left. Links are left out.
///
/// `tell` hears how much is done and of how much: bytes of what comes out for a zip, of the archive for the others. It is
/// called by the thread that called this. The error is `STOPPED` after a stop.
pub fn unpack(archive: &Path, into: &Path, one: Option<&[usize]>, tell: &dyn Fn(u64, u64), stop: &AtomicBool) -> Res<PathBuf> {
    let halt = Halt { stop, by: None };
    let (file, way) = begin(archive)?;
    if !std::fs::metadata(dir::exact(into)).is_ok_and(|m| m.is_dir()) || dir::leads_out(into) { return Err("The folder to unpack into can't be used".into()); }
    let list = if matches!(way, Way::Zip) || one.is_some() { Some(Pack::look(archive, &halt)?) } else { None };
    let pick = match (&list, one) { (Some(p), Some(o)) => Pick::new(p, o)?, _ => Pick(None) };
    let nest = match &list {
        Some(p @ Pack { inner: Inner::Zip(raw, recs), .. }) => unzip(p, raw, recs, archive, into, &pick, tell, &halt)?,
        _ => {
            if let Some(p) = &list { apart(p, &pick)?; }
            unroll(archive, &file, way, into, &pick, tell, &halt)?
        }
    };
    halt.ok()?;
    nest.finish(into, &stem(archive))
}
/// In a tar, a file may be only a second name for one that came before.
fn apart(p: &Pack, pick: &Pick) -> Res<()> {
    let Inner::Rest(_, twins) = &p.inner else { return Ok(()) };
    for (i, t) in twins.iter().enumerate() {
        let Some(t) = t else { continue };
        if pick.place(&p.entries[i].name).is_some() && pick.place(&p.entries[*t].name).is_none() { return Err(format!("{} is the same file as {} in this archive. Please choose both", p.entries[i].name, p.entries[*t].name)); }
    }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
fn unzip(p: &Pack, raw: &[u8], recs: &[Rec], archive: &Path, into: &Path, pick: &Pick, tell: &dyn Fn(u64, u64), halt: &Halt) -> Res<Nest> {
    let (mut jobs, mut dirs, mut times) = (vec![], vec![], vec![]);
    let (mut out, mut packed) = (0u64, 0u64);
    for (i, e) in p.entries.iter().enumerate() {
        let Some(rel) = pick.place(&e.name) else { continue };
        if e.link { continue; }
        if e.dir { if e.time > 0 { times.push((rel.clone(), e.time)); } dirs.push(rel); continue; }
        if e.locked { return Err(LOCKED.into()); }
        if !matches!(recs[i].how, 0 | 8) { return Err(format!("{} is packed in a way Tide can't read", e.name)); }
        out = out.checked_add(e.size).ok_or(BOMB)?;
        packed += e.packed;
        jobs.push((i, rel));
    }
    fits(into, out, packed, out)?;
    tell(0, out);
    let nest = Nest::new(archive, into)?;
    for d in &dirs { halt.ok()?; nest.folder(d)?; }
    let (next, done, bad) = (AtomicUsize::new(0), AtomicU64::new(0), Mutex::new(None::<String>));
    let quit = AtomicBool::new(false);
    let go = || if quit.load(Relaxed) { Err(STOPPED.to_string()) } else { halt.ok() };
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::channel::<()>();
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8).min(jobs.len()) {
            let tx = tx.clone();
            let (jobs, nest, next, done, bad, quit, go) = (&jobs, &nest, &next, &done, &bad, &quit, &go);
            s.spawn(move || {
                let _over = tx;
                while let Some((i, rel)) = jobs.get(next.fetch_add(1, Relaxed)) {
                    let e = &p.entries[*i];
                    let r = go().and_then(|_| nest.file(rel, e.time, &mut |f| pour(&p.file, raw, &recs[*i], e, go, &mut |b| { f.write_all(b).map_err(said)?; done.fetch_add(b.len() as u64, Relaxed); Ok(true) })));
                    // The first one tells what happened; the others only stop because of it.
                    if let Err(e) = r { if !quit.swap(true, Relaxed) { if let Ok(mut b) = bad.lock() { *b = Some(e); } } return; }
                }
            });
        }
        drop(tx);
        while let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(Duration::from_millis(40)) { tell(done.load(Relaxed), out); }
    });
    if let Some(e) = bad.into_inner().ok().flatten() { return Err(e); }
    nest.times(&times);
    tell(out, out);
    Ok(nest)
}
fn unroll(archive: &Path, file: &File, way: Way, into: &Path, pick: &Pick, tell: &dyn Fn(u64, u64), halt: &Halt) -> Res<Nest> {
    let len = file.metadata().map_err(said)?.len();
    let seen = AtomicU64::new(0);
    let nest = Nest::new(archive, into)?;
    let (mut names, mut times) = (Names::default(), vec![]);
    let mut firsts: HashMap<String, String> = HashMap::new();
    let (mut out, mut asked, mut told) = (0u64, 0u64, Instant::now());
    let mut buf = vec![0; CHUNK];
    // Counts what is written, looks at the drive now and then, and says how far it is.
    let mut more = |n: u64| -> Res<()> {
        out = out.checked_add(n).ok_or(BOMB)?;
        if out > FREE && out / RATIO > len || out >= asked { fits(into, out, len, 0)?; asked = out.saturating_add(ROOM / 2); }
        if told.elapsed() > Duration::from_millis(40) { told = Instant::now(); tell(seen.load(Relaxed).min(len), len); }
        halt.ok()
    };
    stream(archive, file, way, halt, &seen, &mut |h, body| {
        let dir = matches!(h.what, What::Dir);
        let (name, new) = names.add(&h.name, Entry { name: String::new(), dir, size: 0, packed: 0, time: h.time, locked: false, link: false })?;
        // It has its place in the count of names, as when the archive was listed.
        if let What::Other = h.what { return Ok(true); }
        let Some(rel) = pick.place(&name).filter(|r| !r.is_empty()) else { return Ok(true) };
        more(0)?;
        match h.what {
            What::Dir => if new.is_some() { nest.folder(&rel)?; if h.time > 0 { times.push((rel, h.time)); } }
            What::File => {
                nest.file(&rel, h.time, &mut |f| loop {
                    let n = body.read(&mut buf).map_err(said)?;
                    if n == 0 { return Ok(()); }
                    more(n as u64)?;
                    f.write_all(&buf[..n]).map_err(said)?;
                })?;
                firsts.insert(plain(&h.name), rel);
            }
            What::Twin(t) => if let Some(from) = firsts.get(&plain(&t)) {
                let mut from = File::open(nest.place(from)?).map_err(said)?;
                nest.file(&rel, h.time, &mut |f| loop {
                    let n = from.read(&mut buf).map_err(said)?;
                    if n == 0 { return Ok(()); }
                    more(n as u64)?;
                    f.write_all(&buf[..n]).map_err(said)?;
                })?;
            },
            _ => {}
        }
        Ok(true)
    })?;
    nest.times(&times);
    tell(len, len);
    Ok(nest)
}

// ---- Making a zip

/// What is packed at once, by several threads.
const BLOCK: usize = 1 << 20;
const GANG: usize = 32 << 20;
struct One { path: PathBuf, name: String, dir: bool, size: u64, time: u32 }
/// Something for a thread: all of a small file, or a part of a large one.
struct Job { who: usize, data: Option<Vec<u8>>, first: bool, last: bool, squeeze: bool }
struct Part { sum: u32, raw: u64, out: Vec<u8>, how: u16 }

fn squeeze(b: &[u8], last: bool) -> Vec<u8> {
    let mut c = CompressorOxide::new(create_comp_flags_from_zip_params(6, -15, 0));
    let mut out = vec![0; b.len() + b.len() / 8 + 1024];
    let (mut i, mut n) = (0, 0);
    // Packed apart, and still one stream when put together: all but the last end at a whole byte and say that more follows.
    loop {
        let (s, a, k) = compress(&mut c, &b[i..], &mut out[n..], if last { TDEFLFlush::Finish } else { TDEFLFlush::Sync });
        i += a;
        n += k;
        if s != TDEFLStatus::Okay || !last && n < out.len() { break; }
        out.resize(out.len() * 2, 0);
    }
    out.truncate(n);
    out
}
/// The folder all of these lie in. None when they come from several drives.
fn common(files: &[PathBuf]) -> Option<usize> {
    let ups: Vec<Vec<String>> = files.iter().map(|f| f.parent().map(|p| p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect())).collect::<Option<_>>()?;
    let first = ups.first()?;
    Some((0..first.len()).take_while(|&i| ups.iter().all(|u| u.get(i) == first.get(i))).count()).filter(|&n| n > 0)
}
fn gather(files: &[PathBuf], halt: &Halt) -> Res<Vec<One>> {
    let base = common(files);
    let (mut out, mut tops): (Vec<One>, Names) = (vec![], Names::default());
    let mut todo: Vec<(PathBuf, String)> = vec![];
    const ONLINE: &str = "is only kept online. Open it once, so that it is on this PC, and try again";
    for f in files {
        let name = match base {
            Some(n) => f.components().skip(n).map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"),
            None => tops.take("", &f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| safe(f.to_string_lossy().trim_end_matches([':', '\\']))), false)?,
        };
        let m = dir::itself(f).map_err(|_| format!("{name} can't be found"))?;
        if m.file_type().is_symlink() { continue; }
        if dir::online(f) && !m.is_dir() { return Err(format!("{name} {ONLINE}")); }
        if m.is_dir() { todo.push((f.clone(), name)); continue; }
        let time = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs().min(u32::MAX as u64) as u32);
        out.push(One { path: f.clone(), name, dir: false, size: m.len(), time });
    }
    while let Some((p, name)) = todo.pop() {
        halt.ok()?;
        let time = std::fs::metadata(dir::exact(&p)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs().min(u32::MAX as u64) as u32);
        let mut bad = None;
        dir::each(&p, |r| {
            let path = p.join(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(r.name));
            let name = format!("{name}/{}", String::from_utf16_lossy(r.name));
            // A file of a cloud service looks like a link too, and isn't one.
            if r.is_link() && dir::is_link(&path) { return; }
            if r.is_dir() { todo.push((path, name)); return; }
            if r.attrs & (0x0040_0000 | 0x0004_0000 | 0x1000) != 0 { bad = Some(format!("{name} {ONLINE}")); }
            out.push(One { path, name, dir: false, size: r.size, time: r.written });
        }).map_err(|e| format!("{name}: {}", said(e)))?;
        if let Some(b) = bad { return Err(b); }
        out.push(One { path: p, name: name + "/", dir: true, size: 0, time });
    }
    // A folder and something in it may both have been chosen.
    let mut seen: HashSet<PathBuf> = HashSet::new();
    out.retain(|o| seen.insert(o.path.clone()));
    // Two files whose names only differ in a sign that can't be written both go in, the second with a number.
    let mut used: HashSet<String> = HashSet::new();
    for o in &mut out {
        let (up, last) = o.name.rsplit_once('/').filter(|_| !o.dir).map_or((String::new(), o.name.clone()), |(a, b)| (format!("{a}/"), b.to_string()));
        let mut n = 2;
        while !o.dir && used.contains(&o.name) { o.name = up.clone() + &numbered(&last, n, false); n += 1; }
        used.insert(o.name.clone());
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}
struct Fresh { at: PathBuf, f: Option<File>, pos: u64 }
impl Fresh {
    fn write(&mut self, b: &[u8]) -> Res<()> { self.patch(self.pos, b)?; self.pos += b.len() as u64; Ok(()) }
    fn patch(&self, mut at: u64, mut b: &[u8]) -> Res<()> {
        let f = self.f.as_ref().ok_or(BROKEN)?;
        while !b.is_empty() { match f.seek_write(b, at).map_err(said)? { 0 => return Err("The zip could not be written".into()), n => { b = &b[n..]; at += n as u64; } } }
        Ok(())
    }
}
impl Drop for Fresh { fn drop(&mut self) { self.f = None; if dir::here(&self.at) { let _ = std::fs::remove_file(&self.at); } } }

/// Packs files and folders into a new zip. Names start at the folder all of them lie in. Links are left out. An error leaves
/// no zip: also when a single file can't be read, as a zip that lacks something would be taken for complete.
///
/// `tell` hears the bytes read so far and all of them, from the thread that called this. The error is `STOPPED` after a stop.
pub fn pack(files: &[PathBuf], to: &Path, tell: &dyn Fn(u64, u64), stop: &AtomicBool) -> Res<()> {
    use rayon::prelude::*;
    let halt = Halt { stop, by: None };
    let taken = || format!("There is already something called {}", to.file_name().unwrap_or_default().to_string_lossy());
    let up = to.parent().filter(|d| std::fs::metadata(dir::exact(d)).is_ok_and(|m| m.is_dir())).ok_or("The folder for the zip can't be found")?;
    if dir::here(to) { return Err(taken()); }
    let all = gather(files, &halt)?;
    if all.is_empty() { return Err("There is nothing to pack".into()); }
    let sum: u64 = all.iter().map(|o| o.size).sum();
    tell(0, sum);
    let at = unfinished(&dir::exact(up));
    let f = File::options().write(true).create_new(true).attributes(2).open(&at).map_err(said)?;
    let mut z = Fresh { at, f: Some(f), pos: 0 };
    let mut list: Vec<u8> = Vec::new();
    let mut done = 0u64;
    let (mut i, mut open): (usize, Option<(File, u64, bool)>) = (0, None);
    // The file being written: where it starts, its check, its size, what it takes up, and how it is packed.
    let mut cur = (0u64, 0u32, 0u64, 0u64, 0u16);
    let unread = |o: &One, e: io::Error| format!("{}: {}. No zip was made", o.name, said(e));
    while i < all.len() || open.is_some() {
        halt.ok()?;
        let mut jobs: Vec<Job> = vec![];
        let mut held = 0;
        while held < GANG && jobs.len() < 512 && (i < all.len() || open.is_some()) {
            if let Some((f, left, sq)) = &mut open {
                let o = &all[i];
                let first = *left == o.size;
                let mut b = vec![0; BLOCK.min(*left as usize)];
                let mut n = 0;
                while n < b.len() { match f.read(&mut b[n..]).map_err(|e| unread(o, e))? { 0 => break, k => n += k } }
                // Shorter than it was a moment ago: somebody is writing it.
                let last = n < b.len() || n as u64 == *left;
                b.truncate(n);
                *left -= n as u64;
                // A look at the middle tells whether packing is worth it. Pictures and videos are packed already.
                if first { let m = &b[b.len() / 2..(b.len() / 2 + (64 << 10)).min(b.len())]; *sq = squeeze(m, true).len() < m.len() / 100 * 97; }
                jobs.push(Job { who: i, data: Some(b), first, last, squeeze: *sq });
                held += BLOCK;
                if last { open = None; i += 1; }
            } else if all[i].size > BLOCK as u64 {
                open = Some((File::open(dir::exact(&all[i].path)).map_err(|e| unread(&all[i], e))?, all[i].size, true));
            } else {
                jobs.push(Job { who: i, data: None, first: true, last: true, squeeze: true });
                held += all[i].size as usize;
                i += 1;
            }
        }
        let made: Vec<Res<Part>> = jobs.par_iter_mut().map(|j| {
            halt.ok()?;
            let o = &all[j.who];
            let b = match j.data.take() { Some(b) => b, None if o.dir || o.size == 0 => vec![], None => { let mut b = Vec::new(); File::open(dir::exact(&o.path)).and_then(|f| f.take(o.size).read_to_end(&mut b)).map_err(|e| unread(o, e))?; b } };
            let (sum, raw) = (crc(0, &b), b.len() as u64);
            if j.squeeze && !b.is_empty() { let out = squeeze(&b, j.last); if !(j.first && j.last) || out.len() < b.len() { return Ok(Part { sum, raw, out, how: 8 }); } }
            Ok(Part { sum, raw, out: b, how: 0 })
        }).collect();
        for (j, p) in jobs.iter().zip(made) {
            let p = p?;
            let o = &all[j.who];
            let name = o.name.as_bytes();
            if name.len() > 65_535 { return Err(format!("{} has a name that is too long for a zip", o.name)); }
            // Only a file near 4 GB needs the longer form, and that has to be known before it is packed.
            let big = o.size > 0xf000_0000;
            let (d, t) = to_dos(o.time);
            let ver: u16 = if big { 45 } else { 20 };
            if j.first {
                cur = (z.pos, 0, 0, 0, p.how);
                let mut h = Vec::with_capacity(64 + name.len());
                h.extend(b"PK\x03\x04");
                for v in [ver, 0x800, p.how, t, d] { h.extend(v.to_le_bytes()); }
                h.extend([0; 12]);
                h.extend((name.len() as u16).to_le_bytes());
                h.extend(((if big { 20 } else { 0 }) + if o.time <= i32::MAX as u32 { 9 } else { 0u16 }).to_le_bytes());
                h.extend(name);
                if big { h.extend([1, 0, 16, 0]); h.extend([0; 16]); }
                if o.time <= i32::MAX as u32 { h.extend(b"UT\x05\0\x01"); h.extend(o.time.to_le_bytes()); }
                z.write(&h)?;
            }
            cur.1 = join(cur.1, p.sum, p.raw);
            cur.2 += p.raw;
            cur.3 += p.out.len() as u64;
            z.write(&p.out)?;
            done += p.raw;
            if !j.last { continue; }
            let (at, sum, raw, packed, how) = cur;
            let short = |v: u64, big: bool| if big || v >= 0xffff_ffff { u32::MAX } else { v as u32 }.to_le_bytes();
            let mut h = sum.to_le_bytes().to_vec();
            h.extend(short(packed, big));
            h.extend(short(raw, big));
            z.patch(at + 14, &h)?;
            if big { let mut x = raw.to_le_bytes().to_vec(); x.extend(packed.to_le_bytes()); z.patch(at + 30 + name.len() as u64 + 4, &x)?; }
            let mut x = Vec::new();
            if big { x.extend(raw.to_le_bytes()); x.extend(packed.to_le_bytes()); }
            if at >= 0xffff_ffff { x.extend(at.to_le_bytes()); }
            if !x.is_empty() { let mut y = vec![1, 0, x.len() as u8, 0]; y.append(&mut x); x = y; }
            if o.time <= i32::MAX as u32 { x.extend(b"UT\x05\0\x01"); x.extend(o.time.to_le_bytes()); }
            list.extend(b"PK\x01\x02");
            for v in [45, ver, 0x800, how, t, d] { list.extend(v.to_le_bytes()); }
            list.extend(&h);
            for v in [name.len() as u16, x.len() as u16, 0, 0, 0] { list.extend(v.to_le_bytes()); }
            list.extend((if o.dir { 0x10u32 } else { 0x20 }).to_le_bytes());
            list.extend(short(at, false));
            list.extend(name);
            list.extend(&x);
        }
        tell(done, sum);
    }
    let (from, size, n) = (z.pos, list.len() as u64, all.len() as u64);
    z.write(&list)?;
    if n >= 0xffff || from >= 0xffff_ffff || size >= 0xffff_ffff {
        let at = z.pos;
        let mut e = b"PK\x06\x06".to_vec();
        e.extend(44u64.to_le_bytes());
        e.extend([45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        for v in [n, n, size, from] { e.extend(v.to_le_bytes()); }
        e.extend(b"PK\x06\x07\0\0\0\0");
        e.extend(at.to_le_bytes());
        e.extend(1u32.to_le_bytes());
        z.write(&e)?;
    }
    let mut e = b"PK\x05\x06\0\0\0\0".to_vec();
    for _ in 0..2 { e.extend((n.min(0xffff) as u16).to_le_bytes()); }
    for v in [size, from] { e.extend((v.min(0xffff_ffff) as u32).to_le_bytes()); }
    e.extend([0, 0]);
    z.write(&e)?;
    // Whoever deletes the files after this relies on the zip being on the disk.
    if let Some(f) = z.f.take() { f.sync_all().map_err(said)?; }
    look_like(&z.at, 0x80);
    halt.ok()?;
    for n in 0.. {
        match put(&z.at, &dir::exact(to)) {
            Ok(()) => break,
            Err(e) if matches!(e.raw_os_error(), Some(80 | 183)) => return Err(taken()),
            Err(e) if n < TRIES && matches!(e.raw_os_error(), Some(5 | 32)) => rest(n),
            Err(e) => return Err(said(e)),
        }
    }
    tell(sum, sum);
    Ok(())
}
/// The check of two parts put together, from the checks of each and how long the second is.
fn join(a: u32, b: u32, mut len: u64) -> u32 {
    if len == 0 { return a; }
    if a == 0 { return b; }
    // Adding a zero byte is a sum of bits, and doing it many times is the same sum with itself.
    let times = |m: &[u32; 32], v: u32| (0..32).filter(|i| v >> i & 1 != 0).fold(0, |a, i| a ^ m[i]);
    let twice = |m: &[u32; 32]| { let mut o = [0; 32]; for i in 0..32 { o[i] = times(m, m[i]); } o };
    let mut m = [0u32; 32];
    m[0] = 0xedb8_8320;
    for (i, x) in m.iter_mut().enumerate().skip(1) { *x = 1 << (i - 1); }
    for _ in 0..3 { m = twice(&m); }
    let mut a = a;
    while len > 0 { if len & 1 != 0 { a = times(&m, a); } len >>= 1; if len > 0 { m = twice(&m); } }
    a ^ b
}
