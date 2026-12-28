//! What a person noted about a file or a folder: tags and a star.
//! It lies in one small text file of Tide's own. The files themselves are never touched.
use crate::{dir, paths::percent};
use std::collections::BTreeMap;
use std::ops::Bound::*;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::Mutex;

/// The number at the top of the file. A newer Tide may write more: what this one does not know it keeps as it is.
const VERSION: u32 = 1;
/// Deleted files keep their marks this long, in case they come back.
pub const KEPT: u32 = 60 * 86_400;
const MOST: usize = 500_000;
const MOST_BYTES: u64 = 200 << 20;
const MOST_TAGS: usize = 1000;
const TAG: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Tag { pub name: String, pub colour: u32 }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark { pub tags: Vec<String>, pub star: bool }
impl Mark {
    pub fn empty(&self) -> bool { self.tags.is_empty() && !self.star }
    pub fn has(&self, tag: &str) -> bool { self.tags.iter().any(|t| low(t) == low(tag)) }
}
/// The number of a drive, and the number it gave a file. Both stay when the file gets another name or folder there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Id { pub drive: u64, pub file: u128 }
#[derive(Clone, Debug)]
struct Entry { path: PathBuf, mark: Mark, id: Option<Id>, /// When it was deleted; 0 while it is there.
    gone: u32, /// What a newer version wrote about it.
    more: Vec<String> }
/// Whether this is a place in the bin. What was deleted keeps its marks under the place it has there, so that nothing else
/// that gets its old name can have them. The path of what is gone altogether is made up, and looks like such a place.
fn in_bin(p: &Path) -> bool { low(&p.to_string_lossy()).get(3..).is_some_and(|r| r.starts_with("$recycle.bin\\")) }
fn made_up(p: &Path) -> bool { in_bin(p) && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("gone-")) }
/// All marks. One of these is shared by all windows, as a `Mutex<Marks>`; `get` is quick enough for the drawing thread.
#[derive(Default)]
pub struct Marks { file: PathBuf, all: BTreeMap<String, Entry>, tags: Vec<Tag>, version: u32, more: Vec<String>, changed: bool, /// The file was there but could not be made sense of: it is kept beside the new one.
    strange: bool, /// The file is there and could not be read yet. Until it is, nothing takes its place.
    blind: bool, /// What went elsewhere, or came back, while the file could not be read: what stands in it has yet to follow.
    waits: Vec<Step> }
#[derive(Clone, Debug)]
struct Step(Vec<(PathBuf, Option<PathBuf>)>, u32);

fn low(s: &str) -> String { s.to_lowercase() }
/// How a path is looked up: capitals, slashes and a slash at the end make no difference. A name that is no proper text has no key.
fn key(p: &Path) -> Option<String> { let k = low(&p.to_str()?.replace('/', "\\")); let k = k.strip_prefix(r"\\?\").unwrap_or(&k); Some(if k.len() > 3 { k.trim_end_matches('\\').to_string() } else { k.to_string() }) }
/// One line, one field: the few signs that would break that are written as %XX.
fn hide(s: &str) -> String { let mut o = String::with_capacity(s.len()); for c in s.chars() { if c == '%' || c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') { let mut b = [0; 4]; for x in c.encode_utf8(&mut b).bytes() { o.push_str(&format!("%{x:02X}")); } } else { o.push(c) } } o }
fn cut(s: &str, most: usize) -> String { s.chars().take(most).collect() }
/// A tag as it is kept: no space around it, nothing that would break a search for it.
fn tag_name(s: &str) -> Option<String> { let t = cut(s.split(|c: char| c.is_control() || matches!(c, ',' | '"')).collect::<Vec<_>>().join(" ").trim().trim_start_matches('#').trim(), TAG); (!t.is_empty()).then_some(t) }

impl Marks {
    /// Reads the file. A worker's job, though 100 000 entries take about 0.1 s. Never fails: what makes no sense is left out,
    /// and a file that is no such file at all is kept beside the new one.
    pub fn load(file: &Path) -> Marks {
        let mut m = Marks::read(file);
        if m.blind { return m; }
        // What the last Tide could only write beside it.
        let more = beside(file);
        if dir::here(&more) { let n = Marks::read(&more); if n.blind { m.blind = true; return m; } m.join(n); m.changed = true; }
        m
    }
    fn read(file: &Path) -> Marks {
        use std::io::Read;
        let mut m = Marks { file: file.into(), version: VERSION, ..Default::default() };
        let mut b = vec![];
        match std::fs::File::open(crate::store::newest(file)) {
            Err(e) => { m.blind = e.kind() != std::io::ErrorKind::NotFound; return m; }
            Ok(f) => match f.take(MOST_BYTES).read_to_end(&mut b) { Err(_) => { m.blind = true; return m; } Ok(n) => if n as u64 == MOST_BYTES { m.strange = true; return m; } }
        }
        m.take_in(&String::from_utf8_lossy(&b));
        m
    }
    fn take_in(&mut self, t: &str) {
        let m = self;
        let mut lines = t.lines();
        match lines.next().and_then(|l| l.trim().strip_prefix("tide-marks ")).and_then(|n| n.parse::<u32>().ok()) { Some(v) => m.version = v.max(VERSION), None => { m.strange = !t.is_empty(); return; } }
        for l in lines.filter(|l| !l.is_empty()) {
            if let Some(r) = l.strip_prefix("tag=") {
                let Some((c, n)) = r.split_once('\t') else { continue };
                if let (Ok(colour), Some(name)) = (u32::from_str_radix(c, 16), tag_name(&percent(n))) { if m.tags.len() < MOST_TAGS && !m.tags.iter().any(|t| low(&t.name) == low(&name)) { m.tags.push(Tag { name, colour: colour & 0xff_ffff }) } }
            } else if let Some(r) = l.strip_prefix("at=") {
                if m.all.len() >= MOST { m.strange = true; break; }
                let mut f = r.split('\t');
                let path = PathBuf::from(percent(f.next().unwrap_or("")));
                let mut e = Entry { path, mark: Mark::default(), id: None, gone: 0, more: vec![] };
                for x in f {
                    let (k, v) = x.split_once('=').unwrap_or((x, ""));
                    match k {
                        "star" => e.mark.star = true,
                        "tag" => if let Some(t) = tag_name(&percent(v)) { if !e.mark.has(&t) && e.mark.tags.len() < 100 { e.mark.tags.push(t) } },
                        "id" => e.id = v.split_once(':').and_then(|(d, f)| Some(Id { drive: u64::from_str_radix(d, 16).ok()?, file: u128::from_str_radix(f, 16).ok()? })),
                        "gone" => e.gone = v.parse().unwrap_or(0),
                        _ => e.more.push(x.into()),
                    }
                }
                if !e.path.is_absolute() || e.mark.empty() && e.more.is_empty() { continue; }
                for t in &e.mark.tags { if m.tags.len() < MOST_TAGS && !m.tags.iter().any(|x| low(&x.name) == low(t)) { m.tags.push(Tag { name: t.clone(), colour: colour_of(t) }) } }
                if let Some(k) = key(&e.path) { m.all.insert(k, e); }
            } else if let Some(r) = l.strip_prefix("went=") {
                let v: Vec<&str> = r.split('\t').collect();
                let p = |s: &str| Some(PathBuf::from(percent(s))).filter(|p| p.is_absolute());
                if let (Some(from), Some(now)) = (p(v[0]), v.get(2).and_then(|n| n.parse().ok())) { m.waits.push(Step(vec![(from, p(v[1]))], now)) }
            } else { m.more.push(l.into()) }
        }
    }
    fn text(&self) -> String {
        use std::fmt::Write;
        let mut o = format!("tide-marks {}\n", self.version);
        for t in &self.tags { let _ = writeln!(o, "tag={:06x}\t{}", t.colour, hide(&t.name)); }
        for e in self.all.values() {
            let _ = write!(o, "at={}", hide(&e.path.to_string_lossy()));
            let m = &e.mark;
            if m.star { o.push_str("\tstar"); }
            for t in &m.tags { let _ = write!(o, "\ttag={}", hide(t)); }
            if let Some(i) = e.id { let _ = write!(o, "\tid={:x}:{:x}", i.drive, i.file); }
            if e.gone > 0 { let _ = write!(o, "\tgone={}", e.gone); }
            for x in &e.more { o.push('\t'); o.push_str(x); }
            o.push('\n');
        }
        for x in &self.more { o.push_str(x); o.push('\n'); }
        let p = |p: &Path| hide(&p.to_string_lossy());
        for Step(v, now) in &self.waits { for (a, b) in v { let _ = writeln!(o, "went={}\t{}\t{now}", p(a), b.as_deref().map(p).unwrap_or_default()); } }
        o
    }
    /// What was marked elsewhere comes to what is known here about the same thing: nobody could take away what they did not see.
    fn join(&mut self, mut m: Marks) {
        for Step(v, now) in std::mem::take(&mut m.waits) { self.moved(&v, now) }
        for t in m.tags { if !self.tags.iter().any(|x| low(&x.name) == low(&t.name)) { self.tags.push(t) } }
        for (k, e) in m.all {
            match self.all.get_mut(&k).filter(|o| o.gone == 0) {
                Some(o) => { for t in e.mark.tags { if !o.mark.has(&t) { o.mark.tags.push(t) } } o.mark.star |= e.mark.star; o.id = e.id.or(o.id); o.gone = e.gone; }
                None => { self.all.insert(k, e); }
            }
        }
    }
    /// What is noted about it, if anything. Fast.
    pub fn get(&self, p: &Path) -> Option<&Mark> { self.all.get(&key(p)?).filter(|e| e.gone == 0 && !e.mark.empty()).map(|e| &e.mark) }
    /// Changes what is noted about it. Fast; nothing is written until `save`. False when this path can't have marks.
    pub fn set(&mut self, p: &Path, f: impl FnOnce(&mut Mark)) -> bool {
        let Some(k) = key(p).filter(|_| p.is_absolute()) else { return false };
        // Marks of something that was deleted here belong to that, not to what is here now.
        let old = self.all.get(&k).filter(|e| e.gone == 0).cloned();
        if old.is_none() && self.all.len() >= MOST { return false; }
        let mut e = old.unwrap_or(Entry { path: p.into(), mark: Mark::default(), id: None, gone: 0, more: vec![] });
        let was = e.mark.clone();
        f(&mut e.mark);
        let mut tags: Vec<String> = vec![];
        for t in e.mark.tags.iter().filter_map(|t| tag_name(t)) {
            // The way it was written first counts for everybody.
            let t = match self.tags.iter().find(|x| low(&x.name) == low(&t)) { Some(x) => x.name.clone(), None if self.tags.len() < MOST_TAGS => { self.tags.push(Tag { name: t.clone(), colour: colour_of(&t) }); t } None => continue };
            if !tags.contains(&t) && tags.len() < 100 { tags.push(t) }
        }
        e.mark.tags = tags;
        if e.mark == was { return true; }
        self.changed = true;
        if e.mark.empty() && e.more.is_empty() { self.all.remove(&k); } else { self.all.insert(k, e); }
        true
    }
    pub fn star(&mut self, p: &Path, on: bool) -> bool { self.set(p, |m| m.star = on) }
    pub fn tag(&mut self, p: &Path, tag: &str, on: bool) -> bool { self.set(p, |m| if on { if !m.has(tag) { m.tags.push(tag.into()) } } else { m.tags.retain(|t| low(t) != low(tag)) }) }
    /// All tags there are, also those no file has.
    pub fn tags(&self) -> &[Tag] { &self.tags }
    /// Makes a tag, or gives it another colour. False when it has no name that can be used.
    pub fn colour(&mut self, name: &str, colour: u32) -> bool {
        let Some(n) = tag_name(name) else { return false };
        match self.tags.iter().position(|t| low(&t.name) == low(&n)) { Some(i) => self.tags[i].colour = colour & 0xff_ffff, None if self.tags.len() < MOST_TAGS => self.tags.push(Tag { name: n, colour: colour & 0xff_ffff }), None => return false }
        self.changed = true;
        true
    }
    /// Another name for a tag, in every file that has it. When there is one of that name already the two become one.
    pub fn rename_tag(&mut self, from: &str, to: &str) -> bool {
        let Some(to) = tag_name(to) else { return false };
        let Some(i) = self.tags.iter().position(|t| low(&t.name) == low(from)) else { return false };
        match self.tags.iter().position(|t| low(&t.name) == low(&to)).filter(|&j| j != i) { Some(_) => { self.tags.remove(i); } None => self.tags[i].name = to.clone() }
        for e in self.all.values_mut() { if e.mark.has(from) { let had = low(from) != low(&to) && e.mark.has(&to); e.mark.tags.retain_mut(|t| if low(t) == low(from) { *t = to.clone(); !had } else { true }); } }
        self.changed = true;
        true
    }
    /// Whether anything has a star. Fast.
    pub fn starred(&self) -> bool { self.all.values().any(|e| e.gone == 0 && e.mark.star) }
    /// Whether something is noted that is not written down yet.
    pub fn unsaved(&self) -> bool { self.changed }
    /// Something was marked, and its file can't be read yet.
    pub fn waiting(&self) -> bool { self.blind && self.changed }
    /// Takes a tag away from everything, also from what lies in the bin. Gives back the files that had it, so that it can be undone with `colour` and `tag`.
    pub fn drop_tag(&mut self, name: &str) -> Vec<PathBuf> {
        let v = self.with(|m| m.has(name));
        self.tags.retain(|t| low(&t.name) != low(name));
        self.all.retain(|_, e| { e.mark.tags.retain(|t| low(t) != low(name)); !e.mark.empty() || !e.more.is_empty() });
        self.changed = true;
        v
    }
    /// Everything whose marks fit, by path. About 5 ms for 100 000.
    pub fn with(&self, f: impl Fn(&Mark) -> bool) -> Vec<PathBuf> { self.all.values().filter(|e| e.gone == 0 && !e.mark.empty() && f(&e.mark)).map(|e| e.path.clone()).collect() }
    pub fn len(&self) -> usize { self.all.len() }
    pub fn is_empty(&self) -> bool { self.all.is_empty() }

    /// The keys of this path and of everything below it.
    fn below(&self, k: &str) -> Vec<String> {
        let deep = format!("{}\\", k.trim_end_matches('\\'));
        self.all.contains_key(k).then(|| k.to_string()).into_iter().chain(self.all.range::<str, _>((Included(deep.as_str()), Unbounded)).take_while(|x| x.0.starts_with(&deep)).filter(|x| x.0 != k).map(|x| x.0.clone())).collect()
    }
    /// Files that have another name or place now, or none: the marks go along, also those of everything below a folder, into
    /// the bin and out of it as well.
    /// All of it counts as happening at once, so two files may change places. Fast for a few thousand moves.
    pub fn moved(&mut self, v: &[(PathBuf, Option<PathBuf>)], now: u32) {
        if self.blind && !v.is_empty() { self.waits.push(Step(v.to_vec(), now)); self.changed = true; }
        let mut on: Vec<(PathBuf, Entry)> = vec![];
        for (from, to) in v {
            let Some(k) = key(from) else { continue };
            // Deleted by another program, so nothing is known of its place in the bin. Its number says whether it is that one.
            if let (true, Some(k)) = (in_bin(from), to.as_deref().filter(|t| !in_bin(t)).and_then(key)) {
                for i in self.below(&k) { if let Some(e) = self.all.get_mut(&i).filter(|e| e.gone > 0 && e.id.is_some() && id_of(&e.path) == e.id) { e.gone = 0; self.changed = true } }
            }
            for i in self.below(&k) {
                match to {
                    None => { if let Some(e) = self.all.get_mut(&i) { if e.gone == 0 { e.gone = now.max(1); self.changed = true } } }
                    // What was deleted there before stays where it was: it did not move.
                    Some(to) => {
                        if self.all[&i].gone > 0 && !in_bin(from) { continue; }
                        let Some(mut e) = self.all.remove(&i) else { continue };
                        e.gone = if in_bin(to) { now.max(1) } else { 0 };
                        // What took its place can have got its number.
                        if made_up(to) { e.id = None }
                        let p = under(from, to, &e.path);
                        on.push((p, e))
                    }
                }
            }
        }
        for (p, mut e) in on { self.changed = true; if let Some(k) = key(&p) { e.path = p; self.all.insert(k, e); } }
    }
}
fn under(from: &Path, to: &Path, p: &Path) -> PathBuf { let n = from.components().count(); let rest: PathBuf = p.components().skip(n).collect(); if rest.as_os_str().is_empty() { to.into() } else { to.join(rest) } }
/// A colour for a tag nobody chose one for: the plain word when it is one, else one that is always the same for this name.
pub fn colour_of(tag: &str) -> u32 {
    const C: [u32; 8] = [0x6fc3b2, 0xe3aa5c, 0x7db3e0, 0xe08585, 0xa9c76b, 0xd890b8, 0xd9c98a, 0xb7b9b4];
    match low(tag).as_str() { "red" => 0xe08585, "orange" => 0xe3aa5c, "yellow" => 0xd9c98a, "green" => 0xa9c76b, "blue" => 0x7db3e0, "purple" | "violet" => 0xb39ddb, "pink" => 0xd890b8, "grey" | "gray" => 0xb7b9b4, t => C[t.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as usize % C.len()] }
}

static ONE: Mutex<()> = Mutex::new(());
/// Another program had the file open when Tide began: this reads it after all. Whether something came of it. A worker's job.
pub fn late(m: &Mutex<Marks>) -> bool { let _one = ONE.lock().unwrap_or_else(|e| e.into_inner()); hold(m).blind && see(m) }
fn see(m: &Mutex<Marks>) -> bool {
    let file = hold(m).file.clone();
    let mut n = Marks::load(&file);
    if n.blind { return false; }
    let mut m = hold(m);
    n.changed |= m.changed;
    n.join(std::mem::take(&mut *m));
    *m = n;
    true
}
fn beside(file: &Path) -> PathBuf { file.with_file_name("marks-more.txt") }
/// Tide ends, and the file still can't be read: what was marked is written beside it, and the next Tide puts the two together.
pub fn aside(m: &Mutex<Marks>) -> std::io::Result<()> {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (file, text) = { let m = hold(m); if !m.waiting() { return Ok(()); } (beside(&m.file), m.text()) };
    // The one before may have ended the same way.
    let mut n = Marks::read(&file);
    let mut own = Marks::default();
    own.take_in(&text);
    let waits = own.waits.clone();
    let before = std::mem::take(&mut n.waits);
    n.join(own);
    n.waits = before.into_iter().chain(waits).collect();
    crate::store::save(&file, n.text().as_bytes())
}
/// Writes the marks if something changed: first beside the old file, then in its place, so that a power cut leaves one of
/// the two whole. A worker's job. The marks are only held for the moment it takes to write them down in memory.
pub fn save(m: &Mutex<Marks>) -> std::io::Result<()> {
    // One at a time, or an older state could be written over a newer one.
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if hold(m).blind && hold(m).changed && !see(m) { return Err(std::io::Error::from_raw_os_error(32)); }
    let (file, text, strange) = { let mut m = hold(m); if !m.changed { return Ok(()); } m.changed = false; (m.file.clone(), m.text(), std::mem::take(&mut m.strange)) };
    let r = (|| {
        if strange && dir::here(&file) { std::fs::rename(&file, crate::rename::free(file.parent().unwrap_or(Path::new("")), "marks-not-read.txt", false, &dir::here))?; }
        crate::store::keep(&file, text.as_bytes())?;
        let more = beside(&file);
        if dir::here(&more) { std::fs::remove_file(more)?; }
        Ok(())
    })();
    r.inspect_err(|_| { let mut m = hold(m); m.changed = true; m.strange |= strange; })
}
fn hold(m: &Mutex<Marks>) -> std::sync::MutexGuard<'_, Marks> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// Looks after the marks: notes the numbers of files, finds those that went elsewhere on their drive while Tide did not
/// see it, and forgets what has been deleted for 60 days. A worker's job, a few seconds for 100 000; the marks are only held for moments.
/// Gives back what moved, for the lists on screen. Never asks another computer or a drive that is not there.
pub fn heal(m: &Mutex<Marks>, now: u32, stop: &AtomicBool) -> Vec<(PathBuf, Option<PathBuf>)> {
    let ask: Vec<(PathBuf, Option<Id>, bool)> = hold(m).all.values().map(|e| (e.path.clone(), e.id, e.gone > 0)).collect();
    let mut drives: std::collections::HashMap<String, Option<Drive>> = Default::default();
    // Folders, and whether the way to them stays on this PC.
    let mut near: std::collections::HashMap<PathBuf, bool> = Default::default();
    let (mut ids, mut moves, mut back) = (vec![], vec![], vec![]);
    for (p, id, gone) in ask {
        if stop.load(Relaxed) { return vec![]; }
        let Some(root) = p.ancestors().last().filter(|r| r.components().count() == 2) else { continue };
        let Some(d) = drives.entry(low(&root.to_string_lossy())).or_insert_with(|| Drive::at(root)) else { continue };
        let up = p.parent().unwrap_or(root);
        if !*near.entry(up.into()).or_insert_with(|| !dir::strays(up)) { continue; }
        let at = id_of(&p);
        // Where the bin keeps it. What is somewhere else again was put back by another program.
        if gone && in_bin(&p) { match (id, at) { (Some(i), None) if i.drive == d.no => if let Some(n) = d.find(i.file).filter(|n| !in_bin(n)) { moves.push((p, Some(n), true)) }, (None, Some(a)) => ids.push((p, a)), _ => {} } continue; }
        match (at, id) {
            // Another one with the same name is not the one that was deleted.
            (Some(a), i) if gone => if i == Some(a) { back.push(p) },
            // A program that saves by writing a new file: the marks belong to the name then, and the number is a new one.
            // Unless the old one lies in the bin: then another program deleted it, and this is a new one.
            (Some(a), i) => if i != Some(a) { match i.filter(|i| i.drive == d.no).and_then(|i| d.find(i.file)).filter(|n| in_bin(n)) { Some(n) => moves.push((p, Some(n), false)), None => ids.push((p, a)) } },
            (None, _) if dir::here(&p) => {}
            (None, Some(i)) if i.drive == d.no => match d.find(i.file) { Some(n) => if !(gone && in_bin(&n)) { moves.push((p, Some(n), gone)) }, None => if !gone { moves.push((p, None, false)) } },
            // Known on another drive that had this letter: that one is not here.
            (None, Some(_)) => {}
            (None, None) => if !gone { moves.push((p, None, false)) },
        }
    }
    let mut m = hold(m);
    for (p, i) in ids { if let Some(e) = key(&p).and_then(|k| m.all.get_mut(&k)) { e.id = Some(i); m.changed = true; } }
    // One by one, not with everything below: each was found by its own number.
    for p in &back { if let Some(e) = key(p).and_then(|k| m.all.get_mut(&k)) { if e.gone > 0 { e.gone = 0; m.changed = true } } }
    let mut out = vec![];
    for (p, to, _) in moves {
        let Some(k) = key(&p) else { continue };
        match &to {
            None => { if let Some(e) = m.all.get_mut(&k) { if e.gone == 0 { e.gone = now.max(1); m.changed = true } } }
            Some(n) => { let Some(kn) = key(n) else { continue }; if m.all.get(&kn).is_some_and(|e| e.gone == 0) { continue; } if let Some(mut e) = m.all.remove(&k) { e.gone = if in_bin(n) { now.max(1) } else { 0 }; e.path = n.clone(); m.all.insert(kn, e); m.changed = true; } }
        }
        out.push((p, to.filter(|n| !in_bin(n))));
    }
    let n = m.all.len();
    m.all.retain(|_, e| e.gone == 0 || now.saturating_sub(e.gone) < KEPT);
    if m.all.len() != n { m.changed = true }
    out
}
struct Drive { no: u64, h: std::fs::File }
impl Drive {
    /// Only a drive of this PC whose numbers for files are never given to another one.
    fn at(root: &Path) -> Option<Drive> {
        use windows_sys::Win32::Storage::FileSystem::*;
        if !dir::own_drive(root) { return None; }
        let h = look(root)?;
        let (mut name, mut flags) = ([0u16; 32], 0);
        if unsafe { GetVolumeInformationByHandleW(h.as_raw_handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(), std::ptr::null_mut(), &mut flags, name.as_mut_ptr(), 32) } == 0 || flags & 0x0100_0000 == 0 { return None; }
        let name = String::from_utf16_lossy(&name);
        if !matches!(name.trim_end_matches('\0'), "NTFS" | "ReFS") { return None; }
        Some(Drive { no: number(&h)?.drive, h })
    }
    /// Where the file with this number is now, unless that is the place where Windows keeps a deleted file until the last program lets go of it.
    fn find(&self, file: u128) -> Option<PathBuf> {
        use windows_sys::Win32::{Foundation::INVALID_HANDLE_VALUE, Storage::FileSystem::*};
        use std::os::windows::io::FromRawHandle;
        unsafe {
            let mut d: FILE_ID_DESCRIPTOR = std::mem::zeroed();
            d.dwSize = size_of::<FILE_ID_DESCRIPTOR>() as u32;
            d.Type = ExtendedFileIdType;
            d.Anonymous.ExtendedFileId = FILE_ID_128 { Identifier: file.to_le_bytes() };
            let h = OpenFileById(self.h.as_raw_handle(), &d, FILE_READ_ATTRIBUTES, 7, std::ptr::null(), FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
            if h == INVALID_HANDLE_VALUE { return None; }
            let h = std::fs::File::from_raw_handle(h);
            let mut b = vec![0u16; 33_000];
            let n = GetFinalPathNameByHandleW(h.as_raw_handle(), b.as_mut_ptr(), b.len() as u32, 0) as usize;
            if n == 0 || n >= b.len() { return None; }
            let p = String::from_utf16(&b[..n]).ok()?;
            let p = p.strip_prefix(r"\\?\")?;
            (p.as_bytes().get(1) == Some(&b':') && !low(p).get(3..).is_some_and(|r| r.starts_with("$extend\\"))).then(|| p.into())
        }
    }
}
/// Opens it for a look at its number only: nothing is read, a link counts as itself, and nobody else is kept from using it.
pub(crate) fn look(p: &Path) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().access_mode(0x80).share_mode(7).custom_flags(0x0200_0000 | 0x0020_0000).open(dir::exact(p)).ok()
}
pub(crate) fn number(f: &std::fs::File) -> Option<Id> {
    use windows_sys::Win32::Storage::FileSystem::*;
    unsafe {
        let mut i: FILE_ID_INFO = std::mem::zeroed();
        (GetFileInformationByHandleEx(f.as_raw_handle(), FileIdInfo, &mut i as *mut _ as _, size_of::<FILE_ID_INFO>() as u32) != 0).then(|| Id { drive: i.VolumeSerialNumber, file: u128::from_le_bytes(i.FileId.Identifier) })
    }
}
/// The number of a file on a drive of this PC.
pub fn id_of(p: &Path) -> Option<Id> { number(&look(p)?) }
