//! Every file name on one drive, packed tightly enough to look through all of them on each keystroke.
//!
//! Names are kept in lower case in one long string. One bit per byte remembers which letters were
//! capitals, so the original comes back without storing it twice.
use crate::ask::Ask;
use crate::kind::{self, Kind};
use memchr::memmem;
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const DIR: u8 = 1;
pub const HIDDEN: u8 = 2;
/// Inside a system, build or program folder.
pub const QUIET: u8 = 4;
pub const DEAD: u8 = 8;
pub const NONE: u32 = u32::MAX;

#[derive(Default)]
pub struct Volume {
    pub root: String,
    names: Vec<u8>,
    caps: Vec<u8>,
    ends: Vec<u32>,
    pub parent: Vec<u32>,
    size: Vec<u64>,
    pub landed: Vec<u32>,
    pub flags: Vec<u8>,
    pub scanned: u32,
    /// What was added after the drive was read, and what lies at its root. Everything else is found
    /// through its folder: a scan puts the contents of one folder side by side, and `size` of a
    /// folder holds where they start and how many there are.
    fresh: HashMap<u64, u32>,
    base: u32,
    building: bool,
}
fn key(parent: u32, lower: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64 ^ parent as u64;
    for &b in lower { h = (h ^ b as u64).wrapping_mul(0x100000001b3); }
    h ^ (h >> 29)
}
/// Lower-case form plus the positions that were capitals. Letters that change length stay as they are.
fn fold(name: &str) -> (Vec<u8>, Vec<usize>) {
    let mut out = Vec::with_capacity(name.len());
    let mut caps = Vec::new();
    for c in name.chars() {
        let mut l = c.to_lowercase();
        let one = l.next().unwrap_or(c);
        let mut b = [0u8; 4];
        // Only fold letters that can be turned back exactly.
        if one != c && l.next().is_none() && one.len_utf8() == c.len_utf8() && one.to_uppercase().eq(std::iter::once(c)) {
            caps.push(out.len());
            out.extend_from_slice(one.encode_utf8(&mut b).as_bytes());
        } else {
            out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
        }
    }
    (out, caps)
}
/// A path below the root, and what is there now.
pub type Seen = (String, Option<std::fs::Metadata>);
/// Asks the disk, which may be slow, so do it before taking hold of the volume.
pub fn seen(root: &str, rels: Vec<String>) -> Vec<Seen> { rels.into_iter().map(|r| { let m = crate::dir::itself(&Path::new(root).join(&r)).ok(); (r, m) }).collect() }
pub struct New<'a> { pub name: &'a str, pub flags: u8, pub size: u64, pub landed: u32 }

impl Volume {
    pub fn new(root: &str) -> Volume {
        Volume { root: root.to_string(), ..Default::default() }
    }
    pub fn len(&self) -> usize { self.parent.len() }
    pub fn is_empty(&self) -> bool { self.parent.is_empty() }
    fn span(&self, i: u32) -> (usize, usize) {
        let i = i as usize;
        (if i == 0 { 0 } else { self.ends[i - 1] as usize }, self.ends[i] as usize)
    }
    pub fn lower(&self, i: u32) -> &[u8] {
        let (a, b) = self.span(i);
        &self.names[a..b]
    }
    pub fn name(&self, i: u32) -> String {
        let (a, b) = self.span(i);
        let s = String::from_utf8_lossy(&self.names[a..b]);
        let mut out = String::with_capacity(s.len());
        for (o, c) in s.char_indices() {
            let p = a + o;
            if self.caps[p / 8] >> (p % 8) & 1 == 1 { out.extend(c.to_uppercase()) } else { out.push(c) }
        }
        out
    }
    pub fn path(&self, mut i: u32) -> PathBuf {
        let mut parts = Vec::new();
        while i != NONE { parts.push(self.name(i)); i = self.parent[i as usize]; }
        let mut p = PathBuf::from(&self.root);
        p.extend(parts.iter().rev());
        p
    }
    pub fn add(&mut self, parent: u32, n: New) -> u32 {
        let (l, caps) = fold(n.name);
        let start = self.names.len();
        if start + l.len() > u32::MAX as usize || self.parent.len() >= NONE as usize - 1 { return NONE; }
        self.names.extend_from_slice(&l);
        self.caps.resize(self.names.len().div_ceil(8), 0);
        for c in caps { let p = start + c; self.caps[p / 8] |= 1 << (p % 8); }
        let id = self.parent.len() as u32;
        let up = if parent == NONE { 0 } else { self.flags[parent as usize] & QUIET };
        self.ends.push(self.names.len() as u32);
        self.parent.push(parent);
        self.size.push(n.size);
        self.landed.push(n.landed);
        self.flags.push(n.flags | up);
        if !self.building || parent == NONE { self.fresh.insert(key(parent, &l), id); }
        id
    }
    /// The folder at `rel`, below the root of the drive.
    pub fn dir(&self, rel: &str) -> Option<u32> {
        let mut at = NONE;
        for part in rel.split(['\\', '/']).filter(|p| !p.is_empty()) {
            let l = fold(part).0;
            at = self.child(at, &l).filter(|&i| self.flags[i as usize] & DIR != 0)?;
        }
        Some(at)
    }
    /// One entry of a folder, looked up without touching the rest of the drive.
    pub(crate) fn child(&self, parent: u32, l: &[u8]) -> Option<u32> {
        let here = |i: u32| self.parent[i as usize] == parent && self.flags[i as usize] & DEAD == 0 && self.lower(i) == l;
        if let Some(&i) = self.fresh.get(&key(parent, l)) { if here(i) { return Some(i); } }
        if parent == NONE { return None; }
        let (from, n) = block(self.size[parent as usize]);
        (from..from + n).find(|&i| here(i))
    }
    pub fn size(&self, i: u32) -> u64 { if self.flags[i as usize] & DIR != 0 { 0 } else { self.size[i as usize] } }
    /// Folders that are listed but not looked into.
    pub fn shut(&self, i: u32) -> bool {
        let l = String::from_utf8_lossy(self.lower(i));
        kind::pruned(&l) || self.flags[i as usize] & QUIET != 0 && kind::cache(&l)
    }
    pub fn begin(&mut self) { self.building = true; }
    /// The last `n` names added are everything in `folder`.
    pub fn holds(&mut self, folder: u32, n: u32) { if folder != NONE { self.size[folder as usize] = (self.len() as u32 - n) as u64 | (n as u64) << 32; } }
    pub fn finish(&mut self) { self.building = false; self.base = self.len() as u32; self.scanned = crate::now(); }
    /// Bring one path in line with what is on disk now. Returns false when nothing had to change.
    pub fn refresh(&mut self, rel: &str) -> bool { let s = seen(&self.root, vec![rel.to_string()]); self.refresh_all(s) > 0 }
    pub fn refresh_all(&mut self, mut seen: Vec<Seen>) -> usize {
        // A folder comes before what is in it.
        seen.sort_by(|a, b| a.0.cmp(&b.0));
        fn split(rel: &str) -> (&str, &str) { match rel.rfind('\\') { Some(i) => (&rel[..i], &rel[i + 1..]), None => ("", rel) } }
        let mut done = 0;
        for (rel, m) in &seen {
            let (up, name) = split(rel);
            let Some(parent) = self.dir(up) else { continue };
            if parent != NONE && self.shut(parent) { continue; }
            let had = self.child(parent, &fold(name).0);
            let Some(m) = m else { if let Some(i) = had { self.flags[i as usize] |= DEAD; done += 1; } continue };
            done += 1;
            let u = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as u32).unwrap_or(0);
            let landed = u(m.modified()).max(u(m.created()));
            let size = if m.is_dir() { 0 } else { m.len() };
            if let Some(i) = had {
                if (self.flags[i as usize] & DIR != 0) == m.is_dir() { if !m.is_dir() { self.size[i as usize] = size; } self.landed[i as usize] = landed; continue; }
                self.flags[i as usize] |= DEAD;
            }
            let id = self.add(parent, New { name, flags: flags_for(name, m.is_dir(), std::os::windows::fs::MetadataExt::file_attributes(m)), size, landed });
            if m.is_dir() && !m.file_type().is_symlink() && id != NONE { let full = Path::new(&self.root).join(rel); self.fill(id, &full, 0); }
        }
        done
    }
    /// A folder that was moved in arrives as one event, so its insides have to be read here.
    fn fill(&mut self, id: u32, p: &Path, depth: u32) {
        if depth > 40 || self.shut(id) { return; }
        let Ok(items) = crate::dir::list(p) else { return };
        for it in items {
            let child = self.add(id, New { name: &it.name, flags: flags_for(&it.name, it.dir, if it.hidden { 2 } else { 0 }), size: it.size, landed: it.landed });
            if it.dir && child != NONE && !crate::dir::is_link(&it.path) { self.fill(child, &it.path, depth + 1); }
        }
    }
    /// Files below a deleted folder keep their entry, so ask the whole chain.
    pub fn alive(&self, mut i: u32) -> bool {
        while i != NONE { if self.flags[i as usize] & DEAD != 0 { return false; } i = self.parent[i as usize]; }
        true
    }
    /// The best `limit` names for these words, as (score, id).
    pub fn search(&self, ask: &Ask, limit: usize, now: u32) -> Vec<(i32, u32)> {
        if self.is_empty() { return vec![]; }
        let at = match &ask.within { Some(p) => match self.folder(p) { Some(i) => i, None => return vec![] }, None => NONE };
        if ask.words.is_empty() {
            // Only a kind or a time was named: the newest of those.
            let mut v: Vec<(i32, u32)> = (0..self.len() as u32).into_par_iter().filter(|&i| self.flags[i as usize] & (DEAD | QUIET | HIDDEN) == 0 && self.fits(i, ask, at)).map(|i| (self.landed[i as usize] as i32, i)).collect();
            v.par_sort_unstable_by(|x, y| y.cmp(x));
            return v.into_iter().filter(|&(_, i)| self.alive(i)).take(limit).collect();
        }
        let folded: Vec<Vec<u8>> = ask.words.iter().map(|w| fold(w).0).collect();
        // Any of the words may be the one in the name while the others name folders above it.
        let mut hits: Vec<(i32, u32)> = (0..folded.len()).flat_map(|lead| self.pass(&folded, lead, ask, at, limit, now)).collect();
        hits.par_sort_unstable_by(|x, y| y.cmp(x));
        let mut seen = std::collections::HashSet::new();
        hits.into_iter().filter(|&(_, i)| seen.insert(i) && self.alive(i)).take(limit).collect()
    }
    /// Whether `i` lies in the folder `at`, however deep.
    fn inside(&self, i: u32, at: u32) -> bool { let mut up = self.parent[i as usize]; while up != NONE { if up == at { return true; } up = self.parent[up as usize]; } at == NONE }
    /// The folder at this full path, when it is on this drive.
    pub fn folder(&self, p: &Path) -> Option<u32> {
        let s = p.to_string_lossy();
        let r = s.get(..self.root.len()).filter(|r| r.eq_ignore_ascii_case(&self.root))?.len();
        self.dir(&s[r..])
    }
    /// The newest `limit` files of a group in a folder and all folders in it.
    pub fn under(&self, at: u32, g: kind::Group, limit: usize) -> Vec<u32> {
        let mut v: Vec<(u32, u32)> = (0..self.len() as u32).into_par_iter().filter(|&i| self.flags[i as usize] & (DIR | DEAD | HIDDEN) == 0 && self.inside(i, at) && self.alive(i) && (g == kind::Group::All || g.has(kind::of(&String::from_utf8_lossy(self.lower(i)))))).map(|i| (self.landed[i as usize], i)).collect();
        v.par_sort_unstable_by(|a, b| b.cmp(a));
        v.truncate(limit);
        v.into_iter().map(|x| x.1).collect()
    }
    fn fits(&self, i: u32, a: &Ask, at: u32) -> bool {
        let t = self.landed[i as usize];
        if t < a.since || t >= a.until { return false; }
        if at != NONE && !self.inside(i, at) { return false; }
        let d = self.flags[i as usize] & DIR != 0;
        if a.group != kind::Group::All && !a.group.has(if d { Kind::Folder } else { kind::of(&String::from_utf8_lossy(self.lower(i))) }) { return false; }
        match a.kind { None => a.since == 0 || !d, Some(Kind::Folder) => d, Some(k) => !d && std::str::from_utf8(self.lower(i)).is_ok_and(|n| kind::of(n) == k) }
    }
    fn pass(&self, folded: &[Vec<u8>], lead: usize, ask: &Ask, within: u32, limit: usize, now: u32) -> Vec<(i32, u32)> {
        let finder = memmem::Finder::new(&folded[lead]);
        let n = self.len();
        let step = 65_536;
        (0..n.div_ceil(step)).into_par_iter().flat_map_iter(|c| {
            let (lo, hi) = (c * step, ((c + 1) * step).min(n));
            let (a, b) = (self.span(lo as u32).0, self.ends[hi - 1] as usize);
            let hay = &self.names[a..b];
            let mut out = Vec::new();
            let mut at = 0;
            let mut id = lo;
            while let Some(p) = finder.find(&hay[at..]) {
                let pos = a + at + p;
                id += self.ends[id..hi].partition_point(|&e| e as usize <= pos);
                let (s, e) = self.span(id as u32);
                // A match may not run over into the next name.
                if pos + folded[lead].len() <= e {
                    if let Some(sc) = self.fits(id as u32, ask, within).then(|| self.score(id as u32, folded, lead, pos - s, now)).flatten() { out.push((sc, id as u32)); }
                    at = e - a;
                    id += 1;
                    if id >= hi { break; }
                } else {
                    at = pos + 1 - a;
                }
            }
            if out.len() > limit * 4 { out.select_nth_unstable_by(limit * 4, |x, y| y.cmp(x)); out.truncate(limit * 4); }
            out
        }).collect()
    }
    fn score(&self, id: u32, words: &[Vec<u8>], lead: usize, pos: usize, now: u32) -> Option<i32> {
        let name = self.lower(id);
        let f = self.flags[id as usize];
        if f & DEAD != 0 { return None; }
        let mut s = 0;
        for (i, w) in words.iter().enumerate() {
            let at = if i == lead { Some(pos) } else { memmem::find(name, w) };
            match at {
                Some(p) => {
                    s += 100;
                    if p == 0 { s += 60 } else if !name[p - 1].is_ascii_alphanumeric() && name[p - 1] < 128 { s += 35 }
                    if p == 0 && w.len() == name.len() { s += 120 }
                    // The whole name but for the extension.
                    else if p == 0 && name.get(w.len()) == Some(&b'.') { s += 70 }
                }
                // A word may also name one of the folders above.
                None => {
                    let mut up = self.parent[id as usize];
                    loop {
                        if up == NONE { return None; }
                        if memmem::find(self.lower(up), w).is_some() { s += 40; break; }
                        up = self.parent[up as usize];
                    }
                }
            }
        }
        s -= (name.len() as i32 / 4).min(25);
        if f & DIR != 0 { s += 25 }
        if f & QUIET != 0 { s -= 110 }
        if f & HIDDEN != 0 { s -= 30 }
        if self.parent[id as usize] == NONE { s += 25 }
        let days = now.saturating_sub(self.landed[id as usize]) / 86_400;
        s += match days { 0 => 40, 1..=6 => 28, 7..=30 => 16, 31..=180 => 6, _ => 0 };
        Some(s)
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let tmp = file.with_extension("tmp");
        let mut w = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&tmp)?);
        w.write_all(MAGIC)?;
        for v in [self.root.len() as u64, self.names.len() as u64, self.len() as u64, self.scanned as u64, self.base as u64] { w.write_all(&v.to_le_bytes())?; }
        w.write_all(self.root.as_bytes())?;
        w.write_all(&self.names)?;
        w.write_all(&self.caps)?;
        w.write_all(&self.flags)?;
        for a in [&self.ends, &self.parent, &self.landed] { for c in a.chunks(8192) { w.write_all(&c.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>())?; } }
        for c in self.size.chunks(8192) { w.write_all(&c.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>())?; }
        w.write_all(MAGIC)?;
        w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(tmp, file)
    }
    /// Anything that does not add up means the file is thrown away and the drive is read again.
    pub fn load(file: &Path) -> Option<Volume> {
        let mut b = Vec::new();
        std::fs::File::open(file).ok()?.read_to_end(&mut b).ok()?;
        let mut at = 0usize;
        let mut take = |n: usize| -> Option<&[u8]> { let s = b.get(at..at.checked_add(n)?)?; at += n; Some(s) };
        if take(8)? != MAGIC { return None; }
        let mut num = || -> Option<usize> { Some(u64::from_le_bytes(take(8)?.try_into().ok()?) as usize) };
        let (r, n, c, scanned, base) = (num()?, num()?, num()?, num()?, num()?);
        let u32s = |s: &[u8]| s.chunks_exact(4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).collect::<Vec<_>>();
        let mut v = Volume { root: String::from_utf8(take(r)?.to_vec()).ok()?, names: take(n)?.to_vec(), caps: take(n.div_ceil(8))?.to_vec(), flags: take(c)?.to_vec(), scanned: scanned as u32, base: base as u32, ..Default::default() };
        v.ends = u32s(take(c.checked_mul(4)?)?);
        v.parent = u32s(take(c * 4)?);
        v.landed = u32s(take(c * 4)?);
        v.size = take(c.checked_mul(8)?)?.chunks_exact(8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).collect();
        if take(8)? != MAGIC || v.ends.last().map_or(0, |&e| e as usize) != n || !v.ends.is_sorted() || v.parent.iter().enumerate().any(|(i, &p)| p != NONE && p as usize >= i) { return None; }
        // Names are cut out by these ends, so each has to fall between two letters.
        let t = std::str::from_utf8(&v.names).ok()?;
        if v.ends.iter().any(|&e| !t.is_char_boundary(e as usize)) { return None; }
        for i in 0..c as u32 {
            if v.flags[i as usize] & DIR != 0 { let (a, n) = block(v.size[i as usize]); if a as u64 + n as u64 > c as u64 { return None; } }
            if i >= v.base || v.parent[i as usize] == NONE { let k = key(v.parent[i as usize], v.lower(i)); v.fresh.insert(k, i); }
        }
        Some(v)
    }
    pub fn bytes(&self) -> usize { self.names.len() + self.caps.len() + self.len() * (4 + 4 + 8 + 4 + 1) + self.fresh.capacity() * 17 }
}
const MAGIC: &[u8; 8] = b"TIDEid03";
fn block(size: u64) -> (u32, u32) { (size as u32, (size >> 32) as u32) }

pub fn flags_for(name: &str, dir: bool, attrs: u32) -> u8 {
    let mut f = if dir { DIR } else { 0 };
    if attrs & 6 != 0 { f |= HIDDEN }
    if dir { let l = name.to_lowercase(); if kind::quiet(&l) || kind::pruned(&l) { f |= QUIET } }
    f
}
