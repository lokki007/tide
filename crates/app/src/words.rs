//! Reading the text inside screenshots, and finding out which agent made a file.
use crate::shell;
use tide_core::dir::Item;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

#[derive(Default)]
pub struct Words { map: RwLock<HashMap<PathBuf, (u32, String)>> }
fn file() -> PathBuf { crate::work::store().join("picture-words.txt") }
impl Words {
    pub fn load() -> Words {
        let mut m = HashMap::new();
        // Text from when reading was still on has no business here once it is off, whatever switched it off.
        match std::fs::read(crate::work::store().join("tide.txt")) {
            Ok(b) if crate::prefs::Prefs::read(&String::from_utf8_lossy(&b)).words => {}
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Words::default(),
            _ => { let _ = std::fs::remove_file(file()); return Words::default() }
        }
        for l in std::fs::read_to_string(file()).unwrap_or_default().lines() {
            let mut p = l.splitn(3, '\t');
            if let (Some(t), Some(f), Some(w)) = (p.next().and_then(|t| t.parse().ok()), p.next(), p.next()) { m.insert(PathBuf::from(f), (t, w.to_string())); }
        }
        Words { map: RwLock::new(m) }
    }
    pub fn forget(&self) { let mut m = self.map.write().unwrap(); m.clear(); let _ = std::fs::remove_file(file()); }
    /// The text of a picture that was deleted goes, too.
    pub fn tidy(&self) {
        let gone: Vec<PathBuf> = self.map.read().unwrap().keys().filter(|p| matches!(std::fs::symlink_metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound)).cloned().collect();
        if gone.is_empty() { return; }
        let mut m = self.map.write().unwrap();
        for p in gone { m.remove(&p); }
        Words::keep(&m);
    }
    fn keep(m: &HashMap<PathBuf, (u32, String)>) {
        let all: String = m.iter().map(|(p, (t, w))| format!("{t}\t{}\t{w}\n", p.display())).collect();
        if m.is_empty() { let _ = std::fs::remove_file(file()); } else if std::fs::write(file().with_extension("new"), all).is_ok() { let _ = std::fs::rename(file().with_extension("new"), file()); }
    }
    pub fn known(&self, i: &Item) -> bool { self.map.read().unwrap().get(&i.path).is_some_and(|w| w.0 == i.time) }
    /// Everything stays on this PC: this is the reader built into Windows.
    pub fn read(&self, engine: &OcrEngine, i: &Item, may: &std::sync::atomic::AtomicBool) {
        let t = see(engine, &i.path).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        // A name with a line break in it could pass for another line of the list.
        if i.path.to_string_lossy().chars().any(|c| c.is_control()) { return; }
        // It may have been switched off and forgotten while this picture was read.
        let mut m = self.map.write().unwrap();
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
        let mut out: Vec<Item> = self.map.read().unwrap().iter().filter_map(|(p, (_, t))| {
            let low = t.to_lowercase();
            if !w.iter().all(|w| low.contains(w.as_str())) { return None; }
            let mut i = Item::at(p.clone())?;
            let at = low[..low.find(&w[0])?].chars().count();
            let s: String = t.chars().skip(at.saturating_sub(18)).take(56).collect();
            i.note = format!("“{}”", s.trim());
            Some(i)
        }).collect();
        out.sort_by(|a, b| b.landed.cmp(&a.landed));
        out.truncate(60);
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
    let mut buf = Vec::new();
    for (_, size, f, who) in logs {
        if size > budget { break; }
        budget -= size;
        buf.clear();
        if std::fs::File::open(&f).and_then(|mut f| f.read_to_end(&mut buf)).is_err() { continue; }
        if find.iter().any(|x| x.find(&buf).is_some()) { return Some(who.to_string()); }
    }
    None
}
fn created(p: &Path) -> u32 { std::fs::symlink_metadata(p).and_then(|m| m.created()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as u32) }
