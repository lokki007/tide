//! Reading the text inside screenshots, and finding out which agent made a file.
use crate::{shell, work::Open};
use tide_core::{dir::Item, Sorted};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

/// The text of each picture, and when the picture was changed last. Read from the disk when it is first needed.
#[derive(Default)]
pub struct Words { map: OnceLock<RwLock<Texts>> }
type Texts = HashMap<PathBuf, (u32, String)>;
fn file() -> PathBuf { crate::work::store().join("picture-words.txt") }
impl Words {
    fn map(&self) -> &RwLock<Texts> {
        self.map.get_or_init(|| RwLock::new(std::fs::read_to_string(file()).unwrap_or_default().lines().filter_map(|l| {
            let mut p = l.splitn(3, '\t');
            Some((p.next()?.parse().ok()?, p.next()?, p.next()?)).map(|(t, f, w)| (PathBuf::from(f), (t, w.to_string())))
        }).collect()))
    }
    /// Says so when it is still on the disk.
    pub fn forget(&self) -> std::io::Result<()> { let m = self.map.get().map(|m| m.change()); if let Some(mut m) = m { m.clear(); } match std::fs::remove_file(file()) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e), _ => Ok(()) } }
    /// The text of a picture that was deleted goes, too.
    pub fn tidy(&self) {
        let gone: Vec<PathBuf> = self.map().look().keys().filter(|p| matches!(tide_core::dir::itself(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound)).cloned().collect();
        if gone.is_empty() { return; }
        let mut m = self.map().change();
        for p in gone { m.remove(&p); }
        Words::keep(&m);
    }
    fn keep(m: &Texts) {
        let all: String = m.iter().map(|(p, (t, w))| format!("{t}\t{}\t{w}\n", p.display())).collect();
        let _ = if m.is_empty() { std::fs::remove_file(file()) } else { tide_core::store::save(&file(), all.as_bytes()) };
    }
    pub fn known(&self, i: &Item) -> bool { self.map().look().get(&i.path).is_some_and(|w| w.0 == i.time) }
    /// Everything stays on this PC: this is the reader built into Windows.
    pub fn read(&self, engine: &OcrEngine, i: &Item, may: &std::sync::atomic::AtomicBool) {
        let t = see(engine, &i.path).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        // A name with a line break in it could pass for another line of the list.
        if i.path.to_string_lossy().chars().any(|c| c.is_control()) { return; }
        // It may have been switched off and forgotten while this picture was read.
        let mut m = self.map().change();
        if !may.load(std::sync::atomic::Ordering::SeqCst) { return; }
        let line = format!("{}\t{}\t{}", i.time, i.path.display(), t);
        // A picture that was changed, perhaps to hide something, must not leave its old text behind.
        if m.insert(i.path.clone(), (i.time, t)).is_some() { Words::keep(&m); }
        else if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file()) { let _ = writeln!(f, "{line}"); }
    }
    pub fn find(&self, words: &[String]) -> Vec<Item> {
        let w: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
        // One or two letters turn up in every picture.
        if w.iter().map(|w| w.len()).max().unwrap_or(0) < 3 { return vec![]; }
        let mut fits: Vec<(u32, PathBuf, String)> = self.map().look().iter().filter_map(|(p, (time, t))| {
            let low = t.to_lowercase();
            if !w.iter().all(|w| low.contains(w.as_str())) { return None; }
            let at = low[..low.find(&w[0])?].chars().count();
            let s: String = t.chars().skip(at.saturating_sub(18)).take(56).collect();
            Some((*time, p.clone(), format!("“{}”", s.trim())))
        }).collect();
        // The disk is asked about the newest ones only, and with nothing in hand that others wait for.
        fits.sort_by(|a, b| b.cmp(a));
        let mut out: Vec<Item> = fits.into_iter().filter_map(|(_, p, note)| Some(Item { note, ..Item::at(p)? })).take(60).collect();
        out.order_by(&mut |i| std::cmp::Reverse(i.landed));
        out
    }
}
pub fn engine() -> Option<OcrEngine> { OcrEngine::TryCreateFromUserProfileLanguages().ok() }
fn see(e: &OcrEngine, p: &Path) -> Option<String> {
    let max = OcrEngine::MaxImageDimension().unwrap_or(2600) as i32;
    let px = shell::picture(p, max.min(2600), true)?;
    if px.w as i32 > max || px.h as i32 > max { return None; }
    let w = DataWriter::new().ok()?;
    w.WriteBytes(&px.data).ok()?;
    let b = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer().ok()?, BitmapPixelFormat::Bgra8, px.w as i32, px.h as i32).ok()?;
    Some(e.RecognizeAsync(&b).ok()?.join().ok()?.Text().ok()?.to_string())
}

/// Looks through the agents' own records from the time the file appeared. A mention by its full
/// path in a session that was running then is strong evidence, but not proof, hence "probably".
pub fn agent(p: &Path, landed: u32) -> Option<String> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    let plain = p.to_string_lossy().into_owned();
    // Records are JSON, where every backslash is written twice; some tools write forward slashes.
    let forms = [plain.replace('\\', "\\\\"), plain.replace('\\', "/")];
    let find: Vec<_> = forms.iter().map(|f| memchr::memmem::Finder::new(f.as_bytes())).collect();
    let mut logs: Vec<(u32, u64, PathBuf, &str)> = Vec::new();
    fn gather<'a>(d: &Path, depth: u32, who: &'a str, landed: u32, out: &mut Vec<(u32, u64, PathBuf, &'a str)>) {
        for i in tide_core::dir::list(d).unwrap_or_default() {
            if tide_core::dir::leads_out(&i.path) { continue; }
            if i.dir { if depth > 0 { gather(&i.path, depth - 1, who, landed, out) } }
            else if i.name.ends_with(".jsonl") && i.time + 60 >= landed && (i.landed == i.time || created(&i.path) <= landed) { out.push((i.time, i.size, i.path, who)) }
        }
    }
    gather(&home.join(".claude\\projects"), 3, "Claude Code", landed, &mut logs);
    gather(&home.join(".codex\\sessions"), 4, "Codex", landed, &mut logs);
    // The session that went quiet soonest after the file appeared is the likeliest.
    logs.sort();
    let mut budget = 1_200_000_000u64;
    let lap = forms.iter().map(|f| f.len()).max().unwrap_or(0);
    for (_, size, f, who) in logs {
        if size > budget { break; }
        budget -= size;
        let mut told = false;
        pieces(&f, 8 << 20, lap, &mut |b| { told = find.iter().any(|x| x.find(b).is_some()); !told });
        if told { return Some(who.to_string()); }
    }
    None
}
/// Hands over a file a piece at a time, until `f` has had enough. `lap`: so much of the end of a piece comes again with the
/// next one, because what is looked for may be cut in two there.
fn pieces(p: &Path, size: usize, lap: usize, f: &mut dyn FnMut(&[u8]) -> bool) {
    let Ok(mut r) = std::fs::File::open(p) else { return };
    let (mut buf, mut had) = (vec![0u8; size.max(lap * 2)], 0);
    while let Ok(n) = r.read(&mut buf[had..]) {
        if n == 0 { return; }
        let end = had + n;
        if !f(&buf[..end]) { return; }
        had = end.min(lap);
        buf.copy_within(end - had..end, 0);
    }
}
fn created(p: &Path) -> u32 { tide_core::dir::itself(p).and_then(|m| m.created()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as u32) }
/// The files of today that the agents' own records of today name, each with the agent.
pub fn today(files: &HashMap<String, usize>, since: u32, stop: &dyn Fn() -> bool) -> HashMap<usize, &'static str> {
    let mut out = HashMap::new();
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else { return out };
    let mut budget = 3_000_000_000u64;
    for (dir, depth, who) in [(".claude\\projects", 3, "Claude Code"), (".codex\\sessions", 4, "Codex")] {
        let mut todo = vec![(home.join(dir), depth)];
        let mut logs = vec![];
        while let Some((d, n)) = todo.pop() {
            for i in tide_core::dir::list(&d).unwrap_or_default() {
                if tide_core::dir::leads_out(&i.path) { continue; }
                if i.dir { if n > 0 { todo.push((i.path, n - 1)) } } else if i.name.ends_with(".jsonl") && i.time >= since { logs.push(i) }
            }
        }
        logs.order_by(&mut |i| std::cmp::Reverse(i.time));
        for l in logs {
            if stop() || l.size > budget { return out; }
            budget -= l.size;
            pieces(&l.path, 8 << 20, 2048, &mut |b| { named(b, &mut |p| if let Some(i) = files.get(p) { out.entry(*i).or_insert(who); }); !stop() });
        }
    }
    out
}
/// Every way a path could end, for each place in these records where one begins: `C:\\a`, `C:/a` and `/c/a`.
fn named(b: &[u8], f: &mut dyn FnMut(&str)) {
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    for i in memchr::memchr2_iter(b':', b'/', b) {
        let (drive, from) = if b[i] == b':' {
            if i == 0 || !b[i - 1].is_ascii_alphabetic() || i > 1 && word(b[i - 2]) { continue; }
            match b.get(i + 1) { Some(b'\\') => (b[i - 1], i + 1), Some(b'/') if b.get(i + 2) != Some(&b'/') => (b[i - 1], i + 1), _ => continue }
        } else {
            if i > 0 && (word(b[i - 1]) || matches!(b[i - 1], b'/' | b'.' | b':' | b'-' | b'\\' | b'~')) || b.get(i + 2) != Some(&b'/') || !b.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic()) { continue; }
            (b[i + 1], i + 2)
        };
        let mut s: Vec<u8> = vec![drive.to_ascii_lowercase(), b':'];
        let mut k = from;
        while k < b.len() && s.len() < 400 {
            let c = b[k];
            let slash = c == b'/' || c == b'\\';
            if c == b'\\' && !matches!(b.get(k + 1), Some(b'\\')) { break; }
            if c < b' ' || matches!(c, b'"' | b'<' | b'>' | b'|' | b'*' | b'?') { break; }
            if matches!(c, b' ' | b')' | b'\'' | b'`' | b',' | b':' | b';' | b']') && s.len() > 4 { if let Ok(t) = std::str::from_utf8(&s) { f(&t.to_lowercase()) } }
            // After the drive no name can hold one: something else begins here.
            if c == b':' { break; }
            if slash { if s.last() != Some(&b'\\') { s.push(b'\\') } } else { s.push(c) }
            k += if c == b'\\' { 2 } else { 1 };
        }
        if let Ok(t) = std::str::from_utf8(&s) { f(&t.trim_end_matches('.').to_lowercase()) }
    }
}
#[cfg(test)]
mod said {
    #[test]
    fn paths_are_seen_in_records() {
        let mut v = vec![];
        super::named(br#"{"file_path":"C:\\Work\\My File.txt","cmd":"cat /g/tide/a.rs, and D:/x/y.png) http://a.b/c E:\\last."}"#, &mut |p| v.push(p.to_string()));
        for p in [r"c:\work\my file.txt", r"g:\tide\a.rs", r"d:\x\y.png", r"e:\last"] { assert!(v.iter().any(|x| x == p), "{p} in {v:?}"); }
        assert!(!v.iter().any(|x| x.contains("a.b")), "{v:?}");
    }
    /// Wherever the pieces end, a word is found whole.
    #[test]
    fn nothing_is_lost_between_two_pieces() {
        let p = std::env::temp_dir().join(format!("tide-pieces-{}", std::process::id()));
        for n in 0..64 {
            std::fs::write(&p, format!("{}needle{}", "x".repeat(n), "y".repeat(90))).unwrap();
            let (mut hit, mut most) = (0, 0);
            super::pieces(&p, 32, 6, &mut |b| { most = most.max(b.len()); hit += b.windows(6).any(|w| w == b"needle") as usize; hit == 0 });
            assert!(hit == 1 && most <= 32, "at {n}");
        }
        std::fs::remove_file(&p).unwrap();
    }
}
