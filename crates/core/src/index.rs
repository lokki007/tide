//! Every file name on one drive, packed tightly enough to look through all of them on each keystroke.
//!
//! Names are kept in lower case in one long string. One bit per byte remembers which letters were
//! capitals, so the original comes back without storing it twice.
use crate::ask::{like, Ask};
use crate::kind::{self, Kind};
use memchr::memmem;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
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
/// The small form of a letter, if it takes as many bytes and can be turned back exactly.
pub(crate) fn small(c: char) -> char {
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) { (Some(one), None) if one != c && one.len_utf8() == c.len_utf8() && one.to_uppercase().eq(std::iter::once(c)) => one, _ => c }
}
/// Lower-case form plus the positions that were capitals. Letters that change length stay as they are.
pub(crate) fn fold(name: &str) -> (Vec<u8>, Vec<usize>) {
    let mut out = Vec::with_capacity(name.len());
    let mut caps = Vec::new();
    for c in name.chars() {
        let mut b = [0u8; 4];
        let one = small(c);
        if one != c { caps.push(out.len()); }
        out.extend_from_slice(one.encode_utf8(&mut b).as_bytes());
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
    pub(crate) fn span(&self, i: u32) -> (usize, usize) {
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
        // Looked into, and nothing side by side: a folder that still has 0 here was never read.
        self.size[id as usize] = self.len() as u64;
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
    /// The best `limit` names for what was asked, as (score, id), best first. Every reading of the words gets its
    /// share. A few milliseconds, so for a thread of its own. Drives are better asked together: `find`.
    pub fn search(&self, ask: &Ask, limit: usize, now: u32) -> Vec<(i32, u32)> {
        let (up, low) = self.tiers(ask, limit, now);
        share(up, low, limit).into_iter().map(|(s, (i, _))| (s, i)).collect()
    }
    /// What the readings find: those that stand above, and those below. With each id the number of its reading.
    fn tiers(&self, ask: &Ask, limit: usize, now: u32) -> (Tier<(u32, u8)>, Tier<(u32, u8)>) {
        let (mut up, mut low) = (vec![], vec![]);
        if self.is_empty() || limit == 0 { return (up, low); }
        let top = std::iter::once(ask).chain(&ask.also).map(|a| a.rank).max().unwrap_or(0);
        for (n, a) in std::iter::once(ask).chain(&ask.also).take(u8::MAX as usize).enumerate() {
            let Some(p) = Plan::new(self, ask, a) else { break };
            (if a.rank == top { &mut up } else { &mut low }).extend(self.hits(&p, limit, now).into_iter().map(|(s, i)| (s.saturating_add(a.rank), (i, n as u8))));
        }
        (up, low)
    }
    /// The best of one reading. No order, and a name may come more than once.
    fn hits(&self, p: &Plan, limit: usize, now: u32) -> Vec<(i32, u32)> {
        // Every find has to fit the patterns, so the longest piece of one is the quickest way to them.
        if let Some(l) = &p.piece { return self.pass(l, None, p, limit, now); }
        if !p.words.is_empty() && p.like.is_empty() {
            // Any of the words may be the one in the name while the others name folders above it.
            return (0..p.words.len()).flat_map(|n| self.pass(&p.words[n], Some(n), p, limit, now)).collect();
        }
        // Only a kind, a size or a time was named: the newest of those.
        let bare = p.words.is_empty() && p.like.is_empty();
        self.chunks(|lo, hi| {
            let out = (lo as u32..hi as u32).filter(|&i| { let f = self.flags[i as usize]; f & DEAD == 0 && (!bare || f & (QUIET | HIDDEN) == 0) && self.fits(i, p) })
                .filter_map(|i| if bare { Some(((self.landed[i as usize] / 2) as i32, i)) } else { self.score(i, p, None, now).map(|s| (s, i)) }).collect();
            self.best(out, limit, p)
        })
    }
    /// The whole list in pieces, on all processors.
    pub(crate) fn chunks<T: Send>(&self, f: impl Fn(usize, usize) -> Vec<T> + Sync) -> Vec<T> {
        let n = self.len();
        let step = 65_536;
        (0..n.div_ceil(step)).into_par_iter().flat_map_iter(|c| f(c * step, ((c + 1) * step).min(n))).collect()
    }
    /// The `want` best of these that are really there and not left out. That takes a walk up the folders, so only
    /// those that get that far are looked at.
    pub(crate) fn best(&self, mut v: Vec<(i32, u32)>, want: usize, p: &Plan) -> Vec<(i32, u32)> {
        let (mut out, mut from, mut n) = (Vec::new(), 0, want);
        while from < v.len() && out.len() < want {
            let rest = &mut v[from..];
            n = n.min(rest.len());
            if n < rest.len() { rest.select_nth_unstable_by(n - 1, |a, b| b.cmp(a)); }
            rest[..n].sort_unstable_by(|a, b| b.cmp(a));
            out.extend(rest[..n].iter().copied().filter(|&(_, i)| self.stays(i, p)));
            from += n;
            n = n.saturating_mul(2);
        }
        out.truncate(want);
        out
    }
    /// Whether it and all folders above it are there, and nothing among them was left out. Goes up to the folder
    /// that is searched and no further: that one was chosen on purpose.
    fn stays(&self, i: u32, p: &Plan) -> bool {
        if p.not_like.iter().any(|l| like(l, self.lower(i))) { return false; }
        let mut up = i;
        while up != NONE && up != p.at {
            if self.flags[up as usize] & DEAD != 0 || p.skip.contains(&up) || p.not.iter().any(|w| w.find(self.lower(up)).is_some()) { return false; }
            up = self.parent[up as usize];
        }
        true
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
    pub(crate) fn fits(&self, i: u32, p: &Plan) -> bool {
        let (a, t) = (p.ask, self.landed[i as usize]);
        if t < a.since || t >= a.until { return false; }
        let d = self.flags[i as usize] & DIR != 0;
        if a.min > 0 || a.max < u64::MAX {
            // A folder is as large as what is in it, but only somebody who asks for folders wants to know.
            let n = if d { match &p.totals { Some(t) => t.of(i).bytes, None => return false } } else { self.size[i as usize] };
            if n < a.min || n > a.max { return false; }
        }
        if d && (a.dims.is_some() || a.inside.is_some()) { return false; }
        if p.at != NONE && !self.inside(i, p.at) { return false; }
        let kind = || if d { Kind::Folder } else { std::str::from_utf8(self.lower(i)).map_or(Kind::Other, kind::of) };
        if p.group != kind::Group::All && !p.group.has(kind()) { return false; }
        if !match a.kind { None => a.since == 0 || !d || p.group == kind::Group::Folders, Some(Kind::Folder) => d, Some(k) => !d && kind() == k } { return false; }
        if a.dims.is_some() && !matches!(kind(), Kind::Picture | Kind::Video) { return false; }
        p.like.iter().all(|l| like(l, self.lower(i)))
    }
    /// Every name with `find` in it. `lead`: which of the words that is, if it is one.
    fn pass(&self, find: &memmem::Finder, lead: Option<usize>, p: &Plan, limit: usize, now: u32) -> Vec<(i32, u32)> {
        let long = find.needle().len();
        self.chunks(|lo, hi| {
            let (a, b) = (self.span(lo as u32).0, self.ends[hi - 1] as usize);
            let hay = &self.names[a..b];
            let mut out = Vec::new();
            let mut at = 0;
            let mut id = lo;
            while let Some(f) = find.find(&hay[at..]) {
                let pos = a + at + f;
                id += self.ends[id..hi].partition_point(|&e| e as usize <= pos);
                let (s, e) = self.span(id as u32);
                // A match may not run over into the next name.
                if pos + long <= e {
                    if let Some(sc) = self.fits(id as u32, p).then(|| self.score(id as u32, p, lead.map(|n| (n, pos - s)), now)).flatten() { out.push((sc, id as u32)); }
                    at = e - a;
                    id += 1;
                    if id >= hi { break; }
                } else {
                    at = pos + 1 - a;
                }
            }
            self.best(out, limit, p)
        })
    }
    /// `lead`: a word whose place in the name is known.
    fn score(&self, id: u32, p: &Plan, lead: Option<(usize, usize)>, now: u32) -> Option<i32> {
        let name = self.lower(id);
        if self.flags[id as usize] & DEAD != 0 { return None; }
        let mut s = if p.like.is_empty() { 0 } else { 160 };
        for (i, w) in p.words.iter().enumerate() {
            let at = match lead { Some((l, pos)) if l == i => Some(pos), _ => w.find(name) };
            let long = w.needle().len();
            match at {
                Some(p) => {
                    s += 100;
                    if p == 0 { s += 60 } else if !name[p - 1].is_ascii_alphanumeric() && name[p - 1] < 128 { s += 35 }
                    if p == 0 && long == name.len() { s += 120 }
                    // The whole name but for the extension.
                    else if p == 0 && name.get(long) == Some(&b'.') { s += 70 }
                }
                // A word may also name one of the folders above.
                None => { if !self.above(id, |up| w.find(up).is_some()) { return None; } s += 40; }
            }
        }
        Some(s + self.weight(id, now))
    }
    /// Whether a folder above it has such a name.
    pub(crate) fn above(&self, id: u32, f: impl Fn(&[u8]) -> bool) -> bool {
        let mut up = self.parent[id as usize];
        while up != NONE { if f(self.lower(up)) { return true; } up = self.parent[up as usize]; }
        false
    }
    /// What speaks for a file whatever was asked: a short name, a good place, and that it is new.
    pub(crate) fn weight(&self, id: u32, now: u32) -> i32 {
        let f = self.flags[id as usize];
        let mut s = -(self.lower(id).len() as i32 / 4).min(25);
        if f & DIR != 0 { s += 25 }
        if f & QUIET != 0 { s -= 110 }
        if f & HIDDEN != 0 { s -= 30 }
        if self.parent[id as usize] == NONE { s += 25 }
        let days = now.saturating_sub(self.landed[id as usize]) / 86_400;
        s + match days { 0 => 40, 1..=6 => 28, 7..=30 => 16, 31..=180 => 6, _ => 0 }
    }
    /// What every folder holds, with all that is below it. A fraction of a second, so for a thread of its own.
    /// Something with two names on the drive counts twice, as it does in Explorer.
    pub fn totals(&self) -> Totals {
        let n = self.len();
        let mut all: Vec<Total> = vec![Total::default(); n];
        let mut root = Total::default();
        let own = |i: usize| -> Option<Total> {
            let f = self.flags[i];
            if f & DEAD != 0 { None } else if f & DIR == 0 { Some(Total { bytes: self.size[i], files: 1, part: false }) } else { Some(Total { part: self.shut(i as u32), ..Default::default() }) }
        };
        // Whatever stands in the list, what lies beyond it is nobody's folder.
        let put = |all: &mut [Total], root: &mut Total, i: usize, t: Total| {
            let up = self.parent[i];
            if let Some(u) = if up == NONE { Some(root) } else { all.get_mut(up as usize) } { u.bytes = u.bytes.saturating_add(t.bytes); u.files = u.files.saturating_add(t.files); u.part |= t.part; }
        };
        if self.parent.par_iter().enumerate().all(|(i, &p)| p == NONE || (p as usize) < i) {
            // A folder is always listed before what is in it. From the end, each is complete when its turn comes.
            for i in (0..n).rev() {
                let Some(t) = own(i) else { all[i] = Total::default(); continue };
                let t = Total { bytes: t.bytes.saturating_add(all[i].bytes), files: t.files + all[i].files, part: t.part | all[i].part };
                put(&mut all, &mut root, i, t);
                if self.flags[i] & DIR != 0 { all[i] = t; }
            }
        } else {
            // Any other order: a folder is done when all that is in it is.
            let mut open = vec![0u32; n];
            for &p in &self.parent { if let Some(o) = open.get_mut(p as usize) { *o += 1; } }
            let mut todo: Vec<u32> = (0..n as u32).filter(|&i| open[i as usize] == 0).collect();
            while let Some(i) = todo.pop() {
                let i = i as usize;
                let t = own(i).map(|t| Total { bytes: t.bytes.saturating_add(all[i].bytes), files: t.files.saturating_add(all[i].files), part: t.part | all[i].part });
                if let Some(t) = t { put(&mut all, &mut root, i, t); }
                all[i] = t.filter(|_| self.flags[i] & DIR != 0).unwrap_or_default();
                if let Some(o) = open.get_mut(self.parent[i] as usize) { *o -= 1; if *o == 0 { todo.push(self.parent[i]); } }
            }
        }
        // Only folders are kept, which are few beside the files.
        let ids: Vec<u32> = (0..n as u32).into_par_iter().filter(|&i| self.flags[i as usize] & (DIR | DEAD) == DIR).collect();
        let each = ids.iter().map(|&i| all[i as usize]).collect();
        Totals { ids, each, root }
    }
    /// What nobody should be told to tidy up: whatever is hidden or belongs to Windows, a program or a project,
    /// with all that is in it. `repos`: from `repos`.
    fn others(&self, i: u32, repos: &HashSet<u32>) -> bool {
        let mut up = i;
        while up != NONE {
            if self.flags[up as usize] & (DEAD | HIDDEN | QUIET) != 0 || repos.contains(&up) { return true; }
            up = self.parent[up as usize];
        }
        false
    }
    /// Folders that somebody keeps the history of.
    fn repos(&self) -> HashSet<u32> {
        self.chunks(|lo, hi| (lo as u32..hi as u32).filter(|&i| matches!(self.lower(i), b".git" | b".hg" | b".svn") && self.flags[i as usize] & DEAD == 0).map(|i| self.parent[i as usize]).filter(|&p| p != NONE).collect()).into_iter().collect()
    }
    /// The largest files of at least `min_bytes` that came before `before`, largest first. What is hidden or belongs
    /// to Windows, a program or a project is left out. Some milliseconds, so for a thread of its own.
    pub fn large_old(&self, min_bytes: u64, before: u32, limit: usize) -> Vec<u32> {
        let repos = self.repos();
        let mut v = self.chunks(|lo, hi| (lo..hi).filter(|&i| self.flags[i] & (DIR | DEAD | HIDDEN | QUIET) == 0 && self.size[i] >= min_bytes && self.landed[i] < before && !self.others(i as u32, &repos)).map(|i| (self.size[i], i as u32)).collect());
        v.par_sort_unstable_by(|a, b| b.cmp(a));
        v.truncate(limit);
        v.into_iter().map(|x| x.1).collect()
    }
    /// Folders with no file anywhere below, only the topmost of each. What is hidden, belongs to Windows, a program
    /// or a project, or was not looked into is left out, and so are the folders every user has. A fraction of a second.
    /// The list can be behind, and does not know which folders may not be read: ask `still_empty` before showing one.
    pub fn empty_dirs(&self, limit: usize) -> Vec<u32> {
        if self.is_empty() { return vec![]; }
        let t = self.totals();
        // Not looked into: a link, or one of those nobody wants to see. A list made by hand can't say.
        let blind: Vec<u32> = t.ids.par_iter().copied().filter(|&i| self.shut(i) || self.scanned != 0 && self.size[i as usize] == 0).collect();
        let mut full: HashSet<u32> = HashSet::new();
        for i in blind { let mut up = i; while up != NONE && full.insert(up) { up = self.parent[up as usize]; } }
        let repos = self.repos();
        let bare = |i: u32| t.of(i).files == 0 && !full.contains(&i) && !self.others(i, &repos) && !self.given(i);
        let mut v: Vec<u32> = t.ids.par_iter().copied().filter(|&i| t.of(i).files == 0 && bare(i) && { let up = self.parent[i as usize]; up == NONE || !bare(up) }).collect();
        v.truncate(limit);
        v
    }
    /// Folders that Windows makes for everybody and misses when they are gone.
    fn given(&self, i: u32) -> bool {
        let up = self.parent[i as usize];
        if up == NONE { return matches!(self.lower(i), b"users" | b"perflogs" | b"inetpub"); }
        let top = self.parent[up as usize];
        if top == NONE { return self.lower(up) == b"users"; }
        self.parent[top as usize] == NONE && self.lower(top) == b"users" && matches!(self.lower(i), b"music" | b"videos" | b"pictures" | b"documents" | b"downloads" | b"desktop" | b"contacts" | b"favorites" | b"links" | b"searches" | b"saved games" | b"3d objects" | b"onedrive")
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
/// What lies in a folder and below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Total { pub bytes: u64, pub files: u32,
    /// Some folder below is only listed and was not looked into, so it is really more.
    pub part: bool }
/// 20 bytes for each folder of the drive, so 15 MB when there are 5 million names. While it is worked out, 16 for every name.
pub struct Totals { ids: Vec<u32>, each: Vec<Total>, root: Total }
impl Totals {
    /// `NONE` is the whole drive. A file, or a folder that is gone, holds nothing.
    pub fn of(&self, id: u32) -> Total { if id == NONE { self.root } else { self.ids.binary_search(&id).map_or(Total::default(), |i| self.each[i]) } }
}
/// Whether there is still no file in this folder or below, asked of the disk. Anything that can't be read, leads
/// somewhere else or takes too long to look through counts as something. For a worker.
pub fn still_empty(p: &Path, stop: &std::sync::atomic::AtomicBool) -> bool {
    if crate::dir::leads_out(p) || crate::dir::is_link(p) { return false; }
    let mut todo = vec![p.to_path_buf()];
    let mut left = 10_000;
    while let Some(d) = todo.pop() {
        if stop.load(std::sync::atomic::Ordering::Relaxed) || left == 0 { return false; }
        left -= 1;
        let mut bare = true;
        let ok = crate::dir::each(&d, |r| {
            if !r.is_dir() || r.is_link() { bare = false; } else { todo.push(d.join(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(r.name))); }
        });
        if ok.is_err() || !bare { return false; }
    }
    true
}

type Tier<T> = Vec<(i32, T)>;
/// Something that can be found twice: the same place counts once, whichever reading it came from.
trait Place { type Id: Eq + std::hash::Hash; fn id(&self) -> Self::Id; }
impl Place for (u32, u8) { type Id = u32; fn id(&self) -> u32 { self.0 } }
impl Place for (usize, u32, u8) { type Id = (usize, u32); fn id(&self) -> (usize, u32) { (self.0, self.1) } }
/// The best `limit` of both, those from `up` first. When there are too many, `low` still gets a quarter, or
/// nobody would ever see that a word can be meant another way.
fn share<T: Place + Copy + Ord + Send>(mut up: Tier<T>, mut low: Tier<T>, limit: usize) -> Tier<T> {
    let mut have = HashSet::new();
    for v in [&mut up, &mut low] {
        v.par_sort_unstable_by(|a, b| b.cmp(a));
        let mut n = 0;
        v.retain(|x| n < limit && have.insert(x.1.id()) && { n += 1; true });
    }
    let l = low.len().min((limit / 4).max(limit.saturating_sub(up.len())));
    up.truncate(limit - l);
    up.extend_from_slice(&low[..l]);
    up
}
/// One find on one of several drives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match { pub score: i32,
    /// Which of the drives, and which name there.
    pub vol: usize, pub id: u32,
    /// Which reading found it, for `Ask::reading`: only that one's `dims` and `marks` are about it.
    pub reading: usize,
    /// Not what was typed, but close to it.
    pub guess: bool }
/// Everything at once, best first: all readings of each question, on all drives, and names with a slip of the
/// finger when there are fewer than five others. `asks` is one question, once for each folder it is asked in.
/// Milliseconds, or some 100 for slips on a very full PC. For a thread of its own.
pub fn find(vols: &[&Volume], asks: &[Ask], limit: usize, now: u32) -> Vec<Match> {
    let (mut up, mut low) = (vec![], vec![]);
    for a in asks { for (n, v) in vols.iter().enumerate() {
        let (u, l) = v.tiers(a, limit, now);
        up.extend(u.into_iter().map(|(s, (i, r))| (s, (n, i, r))));
        low.extend(l.into_iter().map(|(s, (i, r))| (s, (n, i, r))));
    } }
    let found = |(score, (vol, id, r)): (i32, (usize, u32, u8)), guess| Match { score, vol, id, reading: r as usize, guess };
    let mut out: Vec<Match> = share(up, low, limit).into_iter().map(|x| found(x, false)).collect();
    if out.len() < 5 {
        let mut more = vec![];
        for a in asks { for (n, v) in vols.iter().enumerate() { more.extend(v.slips(a, limit, now).into_iter().map(|(s, (i, r))| (s, (n, i, r)))); } }
        // Asked in several folders, one may have found what is near for another.
        let have: HashSet<(usize, u32)> = out.iter().map(|f| (f.vol, f.id)).collect();
        more.retain(|x| !have.contains(&x.1.id()));
        out.extend(share(more, vec![], limit - out.len().min(limit)).into_iter().map(|x| found(x, true)));
    }
    out
}
/// A question made ready for one drive.
pub(crate) struct Plan<'a> { pub ask: &'a Ask, group: kind::Group, pub at: u32, skip: Vec<u32>, pub words: Vec<memmem::Finder<'static>>,
    like: Vec<Vec<u8>>, piece: Option<memmem::Finder<'static>>, not: Vec<memmem::Finder<'static>>, not_like: Vec<Vec<u8>>, totals: Option<Totals> }
impl<'a> Plan<'a> {
    /// `whole` says where to look, `a` is one reading of it. `None` when that place is not on this drive.
    pub fn new(v: &Volume, whole: &Ask, a: &'a Ask) -> Option<Plan<'a>> {
        let at = match &whole.within { Some(p) => v.folder(p)?, None => NONE };
        let mut skip = Vec::new();
        for p in &whole.skip { match v.folder(p) { Some(NONE) if at == NONE => return None, Some(i) if i != NONE => skip.push(i), _ => {} } }
        let finder = |w: &[u8]| memmem::Finder::new(w).into_owned();
        let folded = |w: &[String], wild: bool| -> Vec<Vec<u8>> { w.iter().filter(|w| !w.is_empty() && w.contains(['*', '?']) == wild).map(|w| fold(w).0).collect() };
        let like: Vec<Vec<u8>> = a.like.iter().filter(|w| !w.is_empty()).map(|w| fold(w).0).collect();
        let piece = like.iter().flat_map(|l| l.split(|&c| c == b'*' || c == b'?')).max_by_key(|p| p.len()).filter(|p| !p.is_empty()).map(finder);
        let folders = a.kind == Some(Kind::Folder) || whole.group == kind::Group::Folders;
        Some(Plan { ask: a, group: whole.group, at, skip, words: a.words.iter().filter(|w| !w.is_empty()).map(|w| finder(&fold(w).0)).collect(), piece,
            not: folded(&a.not, false).iter().map(|w| finder(w)).collect(), not_like: folded(&a.not, true), like,
            totals: (folders && (a.min > 0 || a.max < u64::MAX)).then(|| v.totals()) })
    }
}
const MAGIC: &[u8; 8] = b"TIDEid03";
fn block(size: u64) -> (u32, u32) { (size as u32, (size >> 32) as u32) }

pub fn flags_for(name: &str, dir: bool, attrs: u32) -> u8 {
    let mut f = if dir { DIR } else { 0 };
    if attrs & 6 != 0 { f |= HIDDEN }
    if dir { let l = name.to_lowercase(); if kind::quiet(&l) || kind::pruned(&l) { f |= QUIET } }
    f
}
