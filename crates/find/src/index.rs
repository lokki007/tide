//! Every file name on one drive, packed tightly enough to look through all of them on each keystroke.
//!
//! Names are kept in lower case in one long string. One bit per byte remembers which letters were
//! capitals, so the original comes back without storing it twice.
use crate::ask::{like, Ask};
use crate::kind::{self, Kind};
use crate::walk;
use memchr::memmem;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, PoisonError, RwLock};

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
    /// folder holds where they start and how many there are. They stand in the order of their small letters.
    fresh: HashMap<u64, u32>,
    base: u32,
    building: bool,
    /// Those that read differently without the marks on their letters, so that "strasse" finds "Straße".
    odd: Vec<u32>,
    sums: OnceLock<Totals>,
    /// The number Windows gave this disk when it was formatted: another one may get the same letter.
    disk: u32,
    /// Everything that `walk::mark` had seen by then is in here.
    pub mark: (u64, u64),
    /// `QUIET` when all of it lies in such a folder.
    pub(crate) within: u8,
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
/// The letter without its marks: "é" is "e", "ß" is "ss". Only for names in small letters.
pub fn plain(name: &[u8]) -> Vec<u8> {
    const LIKE: [(&str, &str); 26] = [("a", "àáâãäåāăą"), ("ae", "æ"), ("c", "çćĉċč"), ("d", "ðďđ"), ("e", "èéêëēĕėęě"), ("g", "ĝğġģ"), ("h", "ĥħ"), ("i", "ìíîïĩīĭįı"), ("j", "ĵ"), ("k", "ķ"), ("l", "ĺļľŀł"), ("n", "ñńņňŉ"), ("o", "òóôõöøōŏőơ"), ("oe", "œ"), ("r", "ŕŗř"), ("s", "śŝşšș"), ("ss", "ß"), ("t", "ţťŧț"), ("th", "þ"), ("u", "ùúûüũūŭůűųư"), ("w", "ŵẁẃẅ"), ("y", "ýÿŷỳ"), ("z", "źżž"), ("i", "İ"), ("y", "Ÿ"), ("ss", "ẞ")];
    static BY: std::sync::LazyLock<HashMap<char, &'static str>> = std::sync::LazyLock::new(|| LIKE.iter().flat_map(|(p, v)| v.chars().map(move |c| (c, *p))).collect());
    let mut out = String::with_capacity(name.len());
    for c in String::from_utf8_lossy(name).chars() {
        // Some programs write the mark as a sign of its own behind the letter.
        if c.is_ascii() { out.push(c) } else if ('\u{300}'..='\u{36f}').contains(&c) { } else if let Some(p) = BY.get(&c) { out.push_str(p) } else { out.push(c) }
    }
    out.into_bytes()
}
/// Whether the word is in the name, or in what the name is without the marks on its letters.
fn has(name: &[u8], w: &memmem::Finder) -> bool { w.find(name).is_some() || !name.is_ascii() && w.find(&plain(name)).is_some() }
/// It is there now, and is spelled as on the disk.
pub const CAME: u8 = 1;
/// It was taken away. With `CAME`, what is there now is another one, and holds other things.
pub const WENT: u8 = 2;
/// A path below the root, what was said about it, what is there now, and all that is in it when that is not known yet.
pub struct Seen { rel: String, how: u8, now: Option<Now>, all: Option<Volume> }
struct Now { attrs: u32, size: u64, landed: u32,
    /// A folder to look into.
    open: bool }
fn split(rel: &str) -> (&str, &str) { match rel.rfind('\\') { Some(i) => (&rel[..i], &rel[i + 1..]), None => ("", rel) } }
/// Asks the disk about each of these.
pub fn ask(root: &str, rels: impl IntoIterator<Item = (String, u8)>) -> Vec<Seen> {
    use std::os::windows::fs::MetadataExt;
    let u = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as u32).unwrap_or(0);
    let mut out: Vec<Seen> = rels.into_iter().filter_map(|(rel, how)| {
        let now = match crate::dir::itself(&Path::new(root).join(&rel)) {
            Ok(m) => Some(Now { attrs: m.file_attributes(), size: m.len(), landed: u(m.modified()).max(u(m.created())), open: walk::enters(m.file_attributes(), || m.file_type().is_symlink()) }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            // Nobody may look just now, which says nothing.
            Err(_) => return None,
        };
        Some(Seen { rel, how, now, all: None })
    }).collect();
    // One file reported under two spellings, because its name got other capitals a moment later: the disk knows which one holds.
    let mut same: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, s) in out.iter().enumerate() { if s.now.is_some() { same.entry(s.rel.to_lowercase()).or_default().push(i); } }
    let mut less = HashSet::new();
    for v in same.into_values().filter(|v| v.len() > 1) {
        let Some(n) = crate::dir::called(&Path::new(root).join(&out[v[0]].rel)) else { continue };
        let Some(&keep) = v.iter().find(|&&i| split(&out[i].rel).1 == n) else { continue };
        for i in v { if i != keep { out[keep].how |= out[i].how; less.insert(i); } }
    }
    if !less.is_empty() { let mut i = 0; out.retain(|_| { i += 1; !less.contains(&(i - 1)) }); }
    // Everything is missing from a drive that was pulled out, and yet nothing was deleted.
    if out.iter().any(|s| s.now.is_none()) && !crate::dir::here(Path::new(root)) { out.clear(); }
    out
}
/// What became of all that is in these folders. `came`: folders that were somewhere else before.
fn listed(list: &RwLock<Option<Volume>>, root: &str, folders: Vec<String>, came: &HashSet<String>) -> Vec<Seen> {
    let read = || list.read().unwrap_or_else(PoisonError::into_inner);
    let at: Vec<(u32, String)> = read().iter().flat_map(|v| folders.iter().filter_map(|f| Some((v.dir(f).filter(|&d| d == NONE || !v.shut(d))?, f.clone())))).collect();
    let (mut out, mut there) = (Vec::new(), HashMap::new());
    // Never with the list in hand: somebody may wait for it.
    walk::quietly(|| for (id, f) in at {
        let (from, full, mut names) = (out.len(), Path::new(root).join(&f), HashSet::new());
        let r = crate::dir::each(&full, |r| {
            let name = String::from_utf16_lossy(r.name);
            names.insert(fold(&name).0);
            let rel = if f.is_empty() { name.clone() } else { format!("{f}\\{name}") };
            out.push(Seen { how: if came.contains(&rel) { CAME | WENT } else { CAME }, rel, now: Some(Now { attrs: r.attrs, size: r.size, landed: r.written.max(r.created), open: walk::enters(r.attrs, || crate::dir::is_link(&full.join(&name))) }), all: None });
        });
        // One that can't be listed stays as it is.
        if r.is_ok() { there.insert(id, (f, names)); } else { out.truncate(from); }
    });
    let gone: Vec<(String, u8)> = read().iter().flat_map(|v| (0..v.len() as u32).filter_map(|i| {
        let (f, names) = there.get(&v.parent[i as usize])?;
        (v.flags[i as usize] & DEAD == 0 && !names.contains(v.lower(i))).then(|| (if f.is_empty() { v.name(i) } else { format!("{f}\\{}", v.name(i)) }, WENT))
    })).collect();
    out.extend(ask(root, gone));
    out
}
/// A folder that was moved here arrives as one name, so its insides are read now, before anybody has to wait for the list.
/// `haste`: a person does.
pub fn deepen(list: &RwLock<Option<Volume>>, root: &str, mut seen: Vec<Seen>, haste: bool, stop: &std::sync::atomic::AtomicBool) -> Vec<Seen> {
    // A folder comes before what is in it.
    seen.sort_by(|a, b| a.rel.cmp(&b.rel));
    let lacks: Vec<Option<u8>> = { let g = list.read().unwrap_or_else(PoisonError::into_inner); let Some(v) = g.as_ref() else { return vec![] }; seen.iter().map(|s| v.lacks(s)).collect() };
    let mut whole: HashSet<String> = HashSet::new();
    seen.into_iter().zip(lacks).filter_map(|(mut s, lacks)| {
        // Read along with the folder above it a moment ago.
        if !whole.is_empty() && s.rel.match_indices('\\').any(|(i, _)| whole.contains(&s.rel[..i])) { return None; }
        if let Some(q) = lacks { s.all = walk::read(&Path::new(root).join(&s.rel).to_string_lossy(), q, if haste { 4 } else { 1 }, &Default::default(), stop); if s.all.is_some() { whole.insert(s.rel.clone()); } }
        Some(s)
    }).collect()
}
/// What changed on the drive since the list was last in line with it, by Windows' own record of changes, and up to where
/// that goes. `None`: nobody can say, so the drive has to be read again.
pub fn missed(list: &RwLock<Option<Volume>>, root: &str, stop: &std::sync::atomic::AtomicBool) -> Option<(Vec<Seen>, (u64, u64))> {
    let old = list.read().unwrap_or_else(PoisonError::into_inner).as_ref().filter(|v| !v.tired())?.mark;
    let (now, folders, came) = walk::quietly(|| walk::since(root, old))?;
    let seen = deepen(list, root, listed(list, root, folders, &came), false, stop);
    // Pulled out or told to stop meanwhile, not everything was asked.
    (crate::dir::here(Path::new(root)) && !stop.load(std::sync::atomic::Ordering::Relaxed)).then_some((seen, now))
}
pub struct New<'a> { pub name: &'a str, pub flags: u8, pub size: u64, pub landed: u32 }

impl Volume {
    pub fn new(root: &str) -> Volume {
        Volume { root: root.to_string(), disk: walk::serial(root), ..Default::default() }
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
        self.sums.take();
        let start = self.names.len();
        if start + l.len() > u32::MAX as usize || self.parent.len() >= NONE as usize - 1 { return NONE; }
        self.names.extend_from_slice(&l);
        self.caps.resize(self.names.len().div_ceil(8), 0);
        for c in caps { let p = start + c; self.caps[p / 8] |= 1 << (p % 8); }
        let id = self.parent.len() as u32;
        if !l.is_ascii() && plain(&l) != l { self.odd.push(id); }
        let up = if parent == NONE { self.within } else { self.flags[parent as usize] & QUIET };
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
        let (mut at, mut end) = (from, from + n);
        while at < end { let mid = at + (end - at) / 2; if self.lower(mid) < l { at = mid + 1 } else { end = mid } }
        // Some folders tell capitals apart, so there may be more than one.
        (at..from + n).take_while(|&i| self.lower(i) == l).find(|&i| here(i))
    }
    pub fn size(&self, i: u32) -> u64 { if self.flags[i as usize] & DIR != 0 { 0 } else { self.size[i as usize] } }
    /// Folders that are listed but not looked into.
    pub fn shut(&self, i: u32) -> bool { closed(&String::from_utf8_lossy(self.lower(i)), self.flags[i as usize]) }
    /// Whether this folder has to be read because it is not in the list, or is another one now. With what `within` is for it.
    fn lacks(&self, s: &Seen) -> Option<u8> {
        let n = s.now.as_ref().filter(|n| n.open)?;
        let (up, name) = split(&s.rel);
        let p = self.dir(up).filter(|&p| p == NONE || !self.shut(p))?;
        let l = fold(name).0;
        let q = flags_for(name, true, n.attrs) & QUIET | if p == NONE { 0 } else { self.flags[p as usize] & QUIET };
        if closed(&String::from_utf8_lossy(&l), q) || s.how != CAME | WENT && self.child(p, &l).is_some_and(|i| self.flags[i as usize] & DIR != 0) { return None; }
        Some(q)
    }
    pub fn begin(&mut self) { self.building = true; }
    /// The last `n` names added are everything in `folder`.
    pub fn holds(&mut self, folder: u32, n: u32) { if folder != NONE { self.size[folder as usize] = (self.len() as u32 - n) as u64 | (n as u64) << 32; } }
    pub fn finish(&mut self) { self.building = false; self.base = self.len() as u32; self.scanned = crate::now(); }
    /// Bring one path in line with what is on disk now. Returns false when nothing had to change.
    pub fn refresh(&mut self, rel: &str) -> bool {
        let root = self.root.clone();
        let list = RwLock::new(Some(std::mem::take(self)));
        let seen = deepen(&list, &root, ask(&root, [(rel.to_string(), CAME)]), true, &Default::default());
        *self = list.into_inner().unwrap_or_else(PoisonError::into_inner).unwrap_or_default();
        self.refresh_all(&seen) > 0
    }
    /// Takes in what `deepen` gave. Returns how much that changed.
    pub fn refresh_all(&mut self, seen: &[Seen]) -> usize {
        let mut done = 0;
        for s in seen {
            let (up, name) = split(&s.rel);
            let Some(parent) = self.dir(up) else { continue };
            if parent != NONE && self.shut(parent) { continue; }
            let had = self.child(parent, &fold(name).0);
            let Some(n) = &s.now else { if let Some(i) = had { self.kill(i); done += 1; } continue };
            let dir = n.attrs & 0x10 != 0;
            if let Some(i) = had {
                let k = i as usize;
                if (self.flags[k] & DIR != 0) == dir && (s.all.is_none() || s.how != CAME | WENT) {
                    let (size, hid) = (if dir { self.size[k] } else { n.size }, flags_for("", false, n.attrs));
                    let new = self.size[k] != size;
                    if new { self.sums.take(); }
                    if new || self.landed[k] != n.landed || self.flags[k] & HIDDEN != hid { done += 1; }
                    (self.size[k], self.landed[k], self.flags[k]) = (size, n.landed, self.flags[k] & !HIDDEN | hid);
                    if s.how & CAME != 0 && self.name(i) != name { self.spell(i, name); done += 1; }
                    continue;
                }
                self.kill(i);
            }
            done += 1;
            let id = self.add(parent, New { name, flags: flags_for(name, dir, n.attrs), size: if dir { 0 } else { n.size }, landed: n.landed });
            if let (Some(all), true) = (&s.all, id != NONE) { self.graft(id, all); }
        }
        done
    }
    fn kill(&mut self, i: u32) { self.flags[i as usize] |= DEAD; self.sums.take(); }
    /// Only the capitals are others.
    fn spell(&mut self, i: u32, name: &str) {
        let (a, b) = self.span(i);
        for p in a..b { self.caps[p / 8] &= !(1 << (p % 8)); }
        for c in fold(name).1 { let p = a + c; self.caps[p / 8] |= 1 << (p % 8); }
    }
    /// Takes in a folder that was read by itself, as it was laid out there.
    fn graft(&mut self, id: u32, all: &Volume) {
        let from = self.len() as u32;
        if self.names.len() + all.names.len() > u32::MAX as usize || self.len() + all.len() >= NONE as usize - 1 { return; }
        self.building = true;
        for i in 0..all.len() {
            let p = all.parent[i];
            let me = self.add(if p == NONE { id } else { from + p }, New { name: &all.name(i as u32), flags: all.flags[i], size: all.size(i as u32), landed: all.landed[i] });
            let (a, n) = block(all.size[i]);
            if all.flags[i] & DIR != 0 && n > 0 { self.size[me as usize] = (from + a) as u64 | (n as u64) << 32; }
        }
        self.building = false;
        self.size[id as usize] = from as u64 | (all.parent.iter().take_while(|&&p| p == NONE).count() as u64) << 32;
    }
    /// So many names were added since the drive was read, or so much time went by, that it is better read again: names
    /// that are gone stay until then.
    pub fn tired(&self) -> bool { self.len() > self.base as usize / 4 * 5 + 20_000 || crate::now().abs_diff(self.scanned) > 7 * 86_400 }
    /// When it turned up, or nothing for a clock that was set wrong: that must not hold a file at the top for ever.
    fn when(&self, i: u32, now: u32) -> u32 { let t = self.landed[i as usize]; if t > now.saturating_add(3600) { 0 } else { t } }
    /// Files below a deleted folder keep their entry, so ask the whole chain.
    pub fn alive(&self, mut i: u32) -> bool {
        while i != NONE { if self.flags[i as usize] & DEAD != 0 { return false; } i = self.parent[i as usize]; }
        true
    }
    /// The best `limit` names for what was asked, as (score, id), best first. Every reading of the words gets its
    /// share. A few milliseconds, so for a thread of its own. Drives are better asked together: `find`.
    pub fn search(&self, ask: &Ask, limit: usize, now: u32) -> Vec<(i32, u32)> {
        let (up, low) = self.tiers(ask, limit, now);
        share(up, low, limit)
    }
    /// What the readings find: those that stand above, and those below.
    fn tiers(&self, ask: &Ask, limit: usize, now: u32) -> (Tier<u32>, Tier<u32>) {
        let (mut up, mut low) = (vec![], vec![]);
        if self.is_empty() || limit == 0 { return (up, low); }
        let top = std::iter::once(ask).chain(&ask.also).map(|a| a.rank).max().unwrap_or(0);
        for a in std::iter::once(ask).chain(&ask.also) {
            let Some(p) = Plan::new(self, ask, a) else { break };
            (if a.rank == top { &mut up } else { &mut low }).extend(self.hits(&p, limit, now).into_iter().map(|(s, i)| (s.saturating_add(a.rank), i)));
        }
        (up, low)
    }
    /// The best of one reading. No order, and a name may come more than once.
    fn hits(&self, p: &Plan, limit: usize, now: u32) -> Vec<(i32, u32)> {
        // Every find has to fit the patterns, so the longest piece of one is the quickest way to them.
        if let Some(l) = &p.piece { return self.pass(l, None, p, limit, now); }
        if !p.words.is_empty() && p.like.is_empty() {
            // Any of the words may be the one in the name while the others name folders above it.
            let mut out: Vec<(i32, u32)> = (0..p.words.len()).flat_map(|n| self.pass(&p.words[n], Some(n), p, limit, now)).collect();
            // Typed without marks, it also means those with. There are few of them, so each is looked at.
            let odd = self.odd.par_iter().copied().filter(|&i| { let l = self.lower(i); p.words.iter().any(|w| w.needle().is_ascii() && w.find(l).is_none() && has(l, w)) && self.fits(i, p) }).filter_map(|i| self.score(i, p, None, now).map(|s| (s, i))).collect();
            out.extend(self.best(odd, limit, p));
            return out;
        }
        // Only a kind, a size or a time was named: the newest of those.
        let bare = p.words.is_empty() && p.like.is_empty();
        self.chunks(|lo, hi| {
            let out = (lo as u32..hi as u32).filter(|&i| { let f = self.flags[i as usize]; f & DEAD == 0 && (!bare || f & (QUIET | HIDDEN) == 0) && self.fits(i, p) })
                .filter_map(|i| if bare { Some(((self.when(i, now) / 2) as i32, i)) } else { self.score(i, p, None, now).map(|s| (s, i)) }).collect();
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
            if self.flags[up as usize] & DEAD != 0 || p.skip.contains(&up) || p.not.iter().any(|w| has(self.lower(up), w)) { return false; }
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
        let now = crate::now();
        let mut v: Vec<(u32, u32)> = (0..self.len() as u32).into_par_iter().filter(|&i| self.flags[i as usize] & (DIR | DEAD | HIDDEN) == 0 && self.inside(i, at) && self.alive(i) && (g == kind::Group::All || g.has(kind::of(&String::from_utf8_lossy(self.lower(i)))))).map(|i| (self.when(i, now), i)).collect();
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
        if a.inside.is_some() && (d || std::str::from_utf8(self.lower(i)).is_ok_and(kind::sealed)) { return false; }
        if p.at != NONE && !self.inside(i, p.at) { return false; }
        let kind = || if d { Kind::Folder } else { std::str::from_utf8(self.lower(i)).map_or(Kind::Other, kind::of) };
        if p.group != kind::Group::All && !p.group.has(kind()) { return false; }
        if !match a.kind { None => a.since == 0 || !d || p.group == kind::Group::Folders, Some(Kind::Folder) => d, Some(k) => !d && kind() == k } { return false; }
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
        let bare = OnceLock::new();
        for (i, w) in p.words.iter().enumerate() {
            let mut name = name;
            let mut at = match lead { Some((l, pos)) if l == i => Some(pos), _ => w.find(name) };
            if at.is_none() && !name.is_ascii() { let b = bare.get_or_init(|| plain(name)); at = w.find(b); name = b; }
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
                None => { if !self.above(id, |up| has(up, w)) { return None; } s += 40; }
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
        let days = now.saturating_sub(self.when(id, now)) / 86_400;
        s + match days { 0 => 40, 1..=6 => 28, 7..=30 => 16, 31..=180 => 6, _ => 0 }
    }
    /// What every folder holds, with all that is below it. A fraction of a second, so for a thread of its own, and kept
    /// until something changes. Something with two names on the drive counts twice, as it does in Explorer.
    pub fn totals(&self) -> &Totals { self.sums.get_or_init(|| self.add_up()) }
    fn add_up(&self) -> Totals {
        let n = self.len();
        let mut all: Vec<Total> = vec![Total::default(); n];
        let mut root = Total::default();
        let own = |i: usize| -> Option<Total> {
            let f = self.flags[i];
            if f & DEAD != 0 { None } else if f & DIR == 0 { Some(Total { bytes: self.size[i], files: 1, part: false }) } else { Some(Total { part: self.shut(i as u32), ..Default::default() }) }
        };
        // A folder always stands before what is in it. From the end, each is complete when its turn comes.
        for i in (0..n).rev() {
            let Some(t) = own(i) else { all[i] = Total::default(); continue };
            let t = Total { bytes: t.bytes.saturating_add(all[i].bytes), files: t.files + all[i].files, part: t.part | all[i].part };
            let u = match self.parent[i] { NONE => &mut root, up => &mut all[up as usize] };
            (u.bytes, u.files, u.part) = (u.bytes.saturating_add(t.bytes), u.files + t.files, u.part | t.part);
            if self.flags[i] & DIR != 0 { all[i] = t; }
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

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        crate::store::save_with(file, |f| {
        let mut w = std::io::BufWriter::with_capacity(1 << 20, f);
        w.write_all(MAGIC)?;
        for v in [self.root.len() as u64, self.names.len() as u64, self.len() as u64, self.scanned as u64, self.base as u64, self.disk as u64, self.mark.0, self.mark.1] { w.write_all(&v.to_le_bytes())?; }
        w.write_all(self.root.as_bytes())?;
        w.write_all(&self.names)?;
        w.write_all(&self.caps)?;
        w.write_all(&self.flags)?;
        for a in [&self.ends, &self.parent, &self.landed] { w.write_all(raw(a))?; }
        w.write_all(raw(&self.size))?;
        w.write_all(MAGIC)?;
        w.flush()
        })
    }
    /// Anything that does not add up means the file is thrown away and the drive is read again.
    pub fn load(file: &Path, root: &str) -> Option<Volume> {
        let mut f = std::fs::File::open(crate::dir::exact(file)).ok()?;
        let all = f.metadata().ok()?.len();
        let head: Vec<u64> = part(&mut f, 9)?;
        let &[magic, r, n, c, scanned, base, disk, m0, m1] = &head[..] else { return None };
        // Nothing is set aside for numbers that the file can't hold.
        let need = r.checked_add(n)?.checked_add(n.div_ceil(8))?.checked_add(c.checked_mul(21)?)?.checked_add(80)?;
        if magic.to_le_bytes() != *MAGIC || need != all || disk != walk::serial(root) as u64 { return None; }
        let (n, c) = (n as usize, c as usize);
        // Each part goes straight to where it stays.
        let mut v = Volume { root: String::from_utf8(part(&mut f, r as usize)?).ok()?, names: part(&mut f, n)?, caps: part(&mut f, n.div_ceil(8))?, flags: part(&mut f, c)?, ends: part(&mut f, c)?, parent: part(&mut f, c)?, landed: part(&mut f, c)?, size: part(&mut f, c)?, scanned: scanned as u32, base: base as u32, disk: disk as u32, mark: (m0, m1), ..Default::default() };
        if part::<u8>(&mut f, 8)? != MAGIC || v.ends.last().map_or(0, |&e| e as usize) != n || !v.ends.is_sorted() || v.parent.iter().enumerate().any(|(i, &p)| p != NONE && p as usize >= i) { return None; }
        // Names are cut out by these ends, so each has to fall between two letters.
        let t = std::str::from_utf8(&v.names).ok()?;
        if v.ends.iter().any(|&e| !t.is_char_boundary(e as usize)) { return None; }
        // They become paths, so each has to be a name and nothing more, on the drive this is about.
        if !v.root.eq_ignore_ascii_case(root) || memchr::memchr3(b'\\', b'/', 0, &v.names).is_some() || (0..c as u32).any(|i| matches!(v.lower(i), b"." | b"..")) { return None; }
        for i in 0..c as u32 {
            if v.flags[i as usize] & DIR != 0 { let (a, n) = block(v.size[i as usize]); if a as u64 + n as u64 > c as u64 { return None; } }
            if !v.lower(i).is_ascii() && plain(v.lower(i)) != v.lower(i) { v.odd.push(i); }
            if i >= v.base || v.parent[i as usize] == NONE { let k = key(v.parent[i as usize], v.lower(i)); v.fresh.insert(k, i); }
        }
        Some(v)
    }
    pub fn bytes(&self) -> usize { self.names.len() + self.caps.len() + self.len() * (4 + 4 + 8 + 4 + 1) + self.odd.capacity() * 4 + self.fresh.capacity() * 17 }
}
/// What lies in a folder and below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Total { pub bytes: u64, pub files: u32,
    /// Some folder below is only listed and was not looked into, so it is really more.
    pub part: bool }
/// 20 bytes for each folder of the drive, so 15 MB when there are 5 million names. While it is worked out, 16 for every name.
#[derive(Debug)]
pub struct Totals { ids: Vec<u32>, each: Vec<Total>, root: Total }
impl Totals {
    /// `NONE` is the whole drive. A file, or a folder that is gone, holds nothing.
    pub fn of(&self, id: u32) -> Total { if id == NONE { self.root } else { self.ids.binary_search(&id).map_or(Total::default(), |i| self.each[i]) } }
}

type Tier<T> = Vec<(i32, T)>;
/// The best `limit` of both, those from `up` first, and each place once, whichever reading it came from. When there are too many, `low` still gets a quarter, or
/// nobody would ever see that a word can be meant another way.
fn share<T: std::hash::Hash + Copy + Ord + Send>(mut up: Tier<T>, mut low: Tier<T>, limit: usize) -> Tier<T> {
    let mut have = HashSet::new();
    for v in [&mut up, &mut low] {
        v.par_sort_unstable_by(|a, b| b.cmp(a));
        let mut n = 0;
        v.retain(|x| n < limit && have.insert(x.1) && { n += 1; true });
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
    /// Not what was typed, but close to it.
    pub guess: bool }
/// Everything at once, best first: all readings of each question, on all drives, and names with a slip of the
/// finger when there are fewer than five others. `asks` is one question, once for each folder it is asked in.
/// Milliseconds, or some 100 for slips on a very full PC. For a thread of its own.
pub fn find(vols: &[&Volume], asks: &[Ask], limit: usize, now: u32) -> Vec<Match> {
    let (mut up, mut low) = (vec![], vec![]);
    for a in asks { for (n, v) in vols.iter().enumerate() {
        let (u, l) = v.tiers(a, limit, now);
        up.extend(u.into_iter().map(|(s, i)| (s, (n, i))));
        low.extend(l.into_iter().map(|(s, i)| (s, (n, i))));
    } }
    let found = |(score, (vol, id)): (i32, (usize, u32)), guess| Match { score, vol, id, guess };
    let mut out: Vec<Match> = share(up, low, limit).into_iter().map(|x| found(x, false)).collect();
    if out.len() < 5 {
        let mut more = vec![];
        for a in asks { for (n, v) in vols.iter().enumerate() { more.extend(v.slips(a, limit, now).into_iter().map(|(s, i)| (s, (n, i)))); } }
        // Asked in several folders, one may have found what is near for another.
        let have: HashSet<(usize, u32)> = out.iter().map(|f| (f.vol, f.id)).collect();
        more.retain(|x| !have.contains(&x.1));
        out.extend(share(more, vec![], limit - out.len().min(limit)).into_iter().map(|x| found(x, true)));
    }
    out
}
/// A question made ready for one drive.
pub(crate) struct Plan<'a> { pub ask: &'a Ask, group: kind::Group, pub at: u32, skip: Vec<u32>, pub words: Vec<memmem::Finder<'static>>,
    like: Vec<Vec<u8>>, piece: Option<memmem::Finder<'static>>, not: Vec<memmem::Finder<'static>>, not_like: Vec<Vec<u8>>, totals: Option<&'a Totals> }
impl<'a> Plan<'a> {
    /// `whole` says where to look, `a` is one reading of it. `None` when that place is not on this drive.
    pub fn new(v: &'a Volume, whole: &Ask, a: &'a Ask) -> Option<Plan<'a>> {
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
const MAGIC: &[u8; 8] = b"TIDEid04";
/// Numbers as they lie in memory, which is how they are kept: there is no Windows that turns them round.
fn raw<T: Copy>(v: &[T]) -> &[u8] { unsafe { std::slice::from_raw_parts(v.as_ptr() as _, size_of_val(v)) } }
fn part<T: Copy + Default>(f: &mut std::fs::File, n: usize) -> Option<Vec<T>> {
    let mut v = vec![T::default(); n];
    f.read_exact(unsafe { std::slice::from_raw_parts_mut(v.as_mut_ptr() as _, size_of_val(&v[..])) }).ok()?;
    Some(v)
}
fn block(size: u64) -> (u32, u32) { (size as u32, (size >> 32) as u32) }

fn closed(lower: &str, flags: u8) -> bool { kind::pruned(lower) || flags & QUIET != 0 && kind::cache(lower) }
pub fn flags_for(name: &str, dir: bool, attrs: u32) -> u8 {
    let mut f = if dir { DIR } else { 0 };
    if attrs & 6 != 0 { f |= HIDDEN }
    if dir { let l = name.to_lowercase(); if kind::quiet(&l) || kind::pruned(&l) { f |= QUIET } }
    f
}
