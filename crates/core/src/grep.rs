//! Words inside text files.
//!
//! Only looks at what plainly is text, on this computer: nothing is fetched from a cloud service or another PC.
use crate::dir;
use crate::index::{fold, small};
use memchr::{memchr, memchr_iter, memmem::Finder, memrchr};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc, Mutex};

/// The first place in a file, and how many there are.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit { pub path: PathBuf, pub line: u32, pub text: String, pub count: u32 }
/// A longer file is a store of something, not a text.
pub const MOST: u64 = 20 << 20;
/// Letters of the line that are shown.
pub const WIDE: usize = 200;
/// Files up to here are read side by side, larger ones one after the other, so that all of it takes some 80 MB at most.
const SMALL: u64 = 1 << 20;
const THREADS: usize = 8;
/// More words than this are a paste.
const WORDS: usize = 16;

/// Goes through the files on several threads and tells `found`, on this one, about each that holds all of the words,
/// in any order. Words in quotes have to stand together. Big and small letters are the same, as in names. Finds come as
/// they turn up, not in the order of the files. Takes as long as it takes: for a worker.
pub fn grep(files: impl Iterator<Item = PathBuf>, words: &str, stop: &AtomicBool, found: &mut dyn FnMut(Hit)) {
    let Some(find) = Find::new(words) else { return };
    let (tell, told) = mpsc::channel::<Hit>();
    let (give, take) = mpsc::sync_channel::<PathBuf>(256);
    let (take, big, ways) = (Mutex::new(take), Mutex::new(()), Mutex::new(HashMap::new()));
    std::thread::scope(|s| {
        // Owned here, so that the threads come to an end whatever happens in `found`.
        let (give, told) = (give, told);
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()).min(THREADS) {
            let (tell, take, big, ways, find) = (tell.clone(), &take, &big, &ways, &find);
            s.spawn(move || loop {
                let Ok(p) = take.lock().unwrap().recv() else { return };
                if stop.load(Relaxed) { return; }
                if !near_by(&p, ways) { continue; }
                if let Some(h) = look(p, find, big, stop) { if tell.send(h).is_err() { return; } }
            });
        }
        drop(tell);
        for p in files {
            let mut p = p;
            loop {
                if stop.load(Relaxed) { return; }
                for h in told.try_iter() { found(h); }
                match give.try_send(p) {
                    Ok(()) => break,
                    Err(mpsc::TrySendError::Full(back)) => { p = back; if let Ok(h) = told.recv_timeout(std::time::Duration::from_millis(5)) { found(h); } }
                    Err(_) => return,
                }
            }
        }
        drop(give);
        for h in told { if stop.load(Relaxed) { return; } found(h); }
    });
}
/// Whether it lies on this computer with no folder above it leading elsewhere. Folders are asked only once.
fn near_by(p: &Path, ways: &Mutex<HashMap<PathBuf, bool>>) -> bool {
    // Pipes and devices only look like files.
    if p.to_string_lossy().starts_with(r"\\.\") { return false; }
    let up: Vec<&Path> = p.ancestors().skip(1).collect();
    // From the drive down: past a folder that leads out, even asking would be a visit.
    for d in up.into_iter().rev().filter(|d| !d.as_os_str().is_empty()) {
        let known = ways.lock().unwrap().get(d).copied();
        let ok = known.unwrap_or_else(|| { let ok = !dir::leads_out(d); let mut w = ways.lock().unwrap(); if w.len() > 100_000 { w.clear(); } w.insert(d.to_path_buf(), ok); ok });
        if !ok { return false; }
    }
    !dir::leads_out(p) && !dir::online(p)
}
fn look(p: PathBuf, find: &Find, big: &Mutex<()>, stop: &AtomicBool) -> Option<Hit> {
    let f = std::fs::File::open(dir::exact(&p)).ok()?;
    let m = f.metadata().ok()?;
    if !m.is_file() || m.len() > MOST || m.len() < find.least() { return None; }
    // The beginning says whether it is worth reading the rest.
    let mut b = Vec::new();
    let mut f = f.take(MOST + 1);
    f.by_ref().take(8 << 10).read_to_end(&mut b).ok()?;
    if !texty(&b) { return None; }
    let _one = if m.len() > SMALL { Some(big.lock().unwrap_or_else(|e| e.into_inner())) } else { None };
    loop {
        if stop.load(Relaxed) { return None; }
        if f.by_ref().take(1 << 20).read_to_end(&mut b).ok()? == 0 { break; }
    }
    // It may have grown while it was read.
    if b.len() as u64 > MOST { return None; }
    let t = text(b);
    let (line, text, count) = find.first(&t)?;
    Some(Hit { path: p, line, text, count })
}
/// Whether this beginning of a file is one of a text.
fn texty(b: &[u8]) -> bool {
    if b.starts_with(&[0xff, 0xfe]) || b.starts_with(&[0xfe, 0xff]) { return true; }
    if b.starts_with(b"%PDF-") || memchr(0, b).is_some() { return false; }
    b.iter().filter(|&&c| c < 32 && !matches!(c, 9..=13 | 27)).count() * 20 <= b.len()
}
/// UTF-16 where it says so, UTF-8 where all of it is, and otherwise the old Western letters of Windows.
fn text(b: Vec<u8>) -> String {
    let wide = |f: fn([u8; 2]) -> u16| char::decode_utf16(b[2..].chunks_exact(2).map(|c| f([c[0], c[1]]))).map(|c| c.unwrap_or('\u{fffd}')).collect();
    if b.starts_with(&[0xff, 0xfe]) { return wide(u16::from_le_bytes); }
    if b.starts_with(&[0xfe, 0xff]) { return wide(u16::from_be_bytes); }
    const ODD: [u16; 32] = [0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152, 0x8d, 0x17d, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178];
    String::from_utf8(b).unwrap_or_else(|e| e.as_bytes().iter().map(|&c| match c { 0x80..=0x9f => char::from_u32(ODD[c as usize - 0x80] as u32).unwrap_or('?'), c => c as char }).collect())
}

struct Find { words: Vec<Finder<'static>>,
    /// All of them side by side, as they were typed.
    whole: Finder<'static>, ascii: bool }
impl Find {
    fn new(q: &str) -> Option<Find> {
        let mut w: Vec<String> = Vec::new();
        for (i, part) in q.split('"').enumerate() { if i % 2 == 1 { w.push(part.to_string()) } else { w.extend(part.split_whitespace().map(String::from)) } }
        w.retain(|w| !w.trim().is_empty());
        w.truncate(WORDS);
        if w.is_empty() { return None; }
        let f = |s: &str| Finder::new(&fold(s).0).into_owned();
        Some(Find { ascii: w.iter().all(|w| w.is_ascii()), whole: f(&w.join(" ")), words: w.iter().map(|w| f(w)).collect() })
    }
    /// A shorter file can't hold it.
    fn least(&self) -> u64 { self.words.iter().map(|w| w.needle().iter().filter(|b| b.is_ascii()).count()).max().unwrap_or(1) as u64 }
    /// The line, its text and the number of places. Lower case has the same length here, so places are the same in both.
    fn first(&self, t: &str) -> Option<(u32, String, u32)> {
        let mut low = t.as_bytes().to_ascii_lowercase();
        if !self.ascii { for (i, c) in t.char_indices().filter(|x| !x.1.is_ascii()) { small(c).encode_utf8(&mut low[i..i + c.len_utf8()]); } }
        let mut at = Vec::with_capacity(self.words.len());
        for w in &self.words { at.push(w.find(&low)?); }
        // Side by side is what was meant. Else a line that has them all, and else the first place of any.
        let (pos, long, count) = match self.whole.find(&low) {
            Some(p) => (p, self.whole.needle().len(), self.whole.find_iter(&low).count()),
            None => {
                // The word that turns up last is the rarest guess there is.
                let r = (0..at.len()).max_by_key(|&i| at[i])?;
                let mut lines = (0, None);
                let mut from = at[r];
                while let Some(p) = low.get(from..).and_then(|l| self.words[r].find(l)).map(|p| p + from) {
                    let (a, b) = (memrchr(b'\n', &low[..p]).map_or(0, |i| i + 1), memchr(b'\n', &low[p..]).map_or(low.len(), |i| p + i));
                    if let Some(first) = self.words.iter().map(|w| w.find(&low[a..b])).collect::<Option<Vec<_>>>().and_then(|v| v.into_iter().min()) { lines.0 += 1; lines.1.get_or_insert(a + first); }
                    from = b;
                    if from >= low.len() { break; }
                }
                match lines { (n, Some(p)) => (p, 1, n), _ => (*at.iter().min()?, 1, 1) }
            }
        };
        Some((memchr_iter(b'\n', &low[..pos]).count() as u32 + 1, cut(t, pos, long), count.min(u32::MAX as usize) as u32))
    }
}
/// The line round this place, on one line and not too long. Signs that turn the direction of writing would
/// make it read as something else, so they go.
fn cut(t: &str, pos: usize, long: usize) -> String {
    let odd = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}');
    let line = |c: &char| !matches!(c, '\n' | '\r');
    let end = |c: char| if c.is_control() { ' ' } else { c };
    let need = t[pos..].char_indices().take_while(|&(i, c)| i < long && line(&c)).count().min(WIDE);
    // A third of what is left goes before it.
    let mut back: Vec<char> = t[..pos].chars().rev().take(4 * WIDE).take_while(line).filter(|&c| !odd(c)).map(end).collect();
    let mut on: Vec<char> = t[pos..].chars().take(4 * WIDE).take_while(line).filter(|&c| !odd(c)).map(end).collect();
    while back.last() == Some(&' ') { back.pop(); }
    while on.last() == Some(&' ') { on.pop(); }
    let spare = WIDE - need;
    let b = back.len().min((spare / 3).max(spare.saturating_sub(on.len().saturating_sub(need))));
    let (cut_a, cut_b) = (b < back.len(), on.len() > WIDE - b);
    back.truncate(b);
    on.truncate(WIDE - b);
    if cut_a { if let Some(c) = back.last_mut() { *c = '\u{2026}'; } }
    if cut_b { if let Some(c) = on.last_mut() { *c = '\u{2026}'; } }
    back.into_iter().rev().chain(on).collect()
}
