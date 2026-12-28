//! Rules that put new files where they belong. Here it is only worked out; nothing is moved.
use crate::dir::{self, Item};
use crate::kind::{self, Kind};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Files that lie directly in `folder` and fit all that is asked go to `to`. An empty `name` and `None` ask for nothing.
/// `name` may be several patterns with ; between them. `bigger` and `smaller` are in bytes.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rule { pub on: bool, pub folder: PathBuf, pub name: String, pub kind: Option<Kind>, pub bigger: Option<u64>, pub smaller: Option<u64>, pub to: PathBuf }
impl Rule {
    pub fn fits(&self, it: &Item) -> bool {
        (self.name.trim().is_empty() || self.name.split(';').map(str::trim).any(|p| !p.is_empty() && like(p, &it.name)))
            && self.kind.is_none_or(|k| k == it.kind) && self.bigger.is_none_or(|b| it.size > b) && self.smaller.is_none_or(|s| it.size < s)
    }
}
/// `*` stands for anything, `?` for one letter; capitals do not matter. A word without either has to be somewhere in the name.
/// Takes no longer than both lengths multiplied, whatever the pattern.
pub fn like(pattern: &str, name: &str) -> bool {
    let c = |s: &str| s.chars().flat_map(char::to_lowercase).collect::<Vec<char>>();
    if !pattern.contains(['*', '?']) { return name.to_lowercase().contains(&pattern.to_lowercase()); }
    let (p, n) = (c(pattern), c(name));
    let (mut i, mut j, mut star) = (0, 0, None);
    while j < n.len() {
        if i < p.len() && p[i] == '*' { star = Some((i, j)); i += 1; }
        else if i < p.len() && (p[i] == '?' || p[i] == n[j]) { i += 1; j += 1; }
        else if let Some((s, at)) = star { i = s + 1; j = at + 1; star = Some((s, at + 1)); }
        else { return false; }
    }
    p[i..].iter().all(|c| *c == '*')
}
fn key(p: &Path) -> String { p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase() }
/// Whether `p` is `d` or lies in it.
fn inside(p: &str, d: &str) -> bool { p.strip_prefix(d).is_some_and(|r| r.is_empty() || r.starts_with('\\')) }
/// What is not done yet, or only half of it: a browser and others give it such an ending until it is whole.
fn half(name: &str, all: &HashSet<String>) -> bool {
    const HALF: [&str; 14] = ["crdownload", "part", "partial", "download", "opdownload", "filepart", "tmp", "temp", "aria2", "!ut", "!qb", "bc!", "dlm", "crswap"];
    let low = name.to_lowercase();
    // Firefox makes the real name at once and empty, and fills "name.part" beside it.
    HALF.contains(&kind::ext(&low)) || low.starts_with("~$") || HALF.iter().any(|h| all.contains(&format!("{low}.{h}")))
}
/// Whether some program has it open in a way that a move would fail, or is still writing it.
fn busy(p: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    // Reading and deleting, while others may read and delete but not write. It is closed again at once, and nothing is read.
    std::fs::OpenOptions::new().access_mode(0x8000_0000 | 0x0001_0000).share_mode(1 | 4).custom_flags(0x0020_0000 | 0x0010_0000).open(dir::exact(p)).is_err()
}
struct Plan { taken: HashSet<String>, names: HashSet<String>, out: Vec<(PathBuf, PathBuf, usize)> }
impl Plan {
    fn new(items: &[Item]) -> Plan { Plan { taken: HashSet::new(), names: items.iter().map(|i| i.name.to_lowercase()).collect(), out: vec![] } }
    /// Only whole files that nobody uses, that are on this PC, and that are no links.
    fn may(&self, it: &Item) -> bool { !it.dir && !it.hidden && !half(&it.name, &self.names) && !dir::is_link(&it.path) && !dir::online(&it.path) && !busy(&it.path) }
    fn add(&mut self, it: &Item, to: &Path, n: usize) {
        // A file where the folder should be, or a place that can't be asked for: this one stays.
        // Nor is anything taken to another computer by a link that lies here.
        if dir::strays(to) || dir::itself(to).is_ok_and(|m| !m.is_dir() && !m.file_type().is_symlink()) { return; }
        let taken = &self.taken;
        let at = crate::rename::free(to, &it.name, false, &|p| dir::here(p) || taken.contains(&key(p)));
        self.taken.insert(key(&at));
        self.out.push((it.path.clone(), at, n));
    }
}
/// Where the files go: from, to, and by which rule. The first rule that fits counts. A name that is taken gets a number,
/// so nothing is ever written over. Asks the disk about every file that fits: for a worker.
///
/// A rule never moves what a rule put somewhere: what lies in a folder that some rule fills is left alone, so files can't
/// go round in circles. `trouble` says so to the person who writes such a rule.
pub fn plan(rules: &[Rule], items: &[Item]) -> Vec<(PathBuf, PathBuf, usize)> {
    let on: Vec<(usize, &Rule, String)> = rules.iter().enumerate().filter(|(_, r)| usable(r)).map(|(i, r)| (i, r, key(&r.folder))).collect();
    let filled: Vec<String> = on.iter().map(|r| key(&r.1.to)).collect();
    let mut plan = Plan::new(items);
    for it in items {
        let Some(d) = it.path.parent().map(key) else { continue };
        let Some((n, r, _)) = on.iter().find(|(_, r, f)| *f == d && r.fits(it)) else { continue };
        if filled.iter().any(|f| inside(&d, f)) || !plan.may(it) { continue; }
        plan.add(it, &r.to, *n);
    }
    plan.out
}
fn usable(r: &Rule) -> bool { r.on && r.folder.is_absolute() && r.to.is_absolute() && key(&r.folder) != key(&r.to) }
/// Why a rule will do nothing, in words for the person who wrote it. Fast: no disk is asked.
pub fn trouble(rules: &[Rule], n: usize) -> Option<String> {
    let r = rules.get(n)?;
    if !r.folder.is_absolute() { return Some("Choose the folder to look in".into()); }
    if !r.to.is_absolute() { return Some("Choose where the files go".into()); }
    if key(&r.folder) == key(&r.to) { return Some("The files are there already".into()); }
    let by = |o: &Rule| usable(o) && inside(&key(&r.folder), &key(&o.to));
    rules.iter().any(by).then(|| "A rule puts files into this folder, so they are not moved on from there".into())
}
/// The folders for "Sort by kind", as they are called on the disk.
pub const NAMES: [&str; 7] = ["Pictures", "Videos", "Documents", "Music", "Programs", "Zips", "Other"];
/// Every file into a folder for its kind, beside where it lies now. The number says which of `NAMES`.
/// What lies in such a folder already stays there. For a worker, like `plan`.
pub fn by_kind(items: &[Item]) -> Vec<(PathBuf, PathBuf, usize)> {
    let mut plan = Plan::new(items);
    for it in items {
        let Some(d) = it.path.parent() else { continue };
        let n = match it.kind { Kind::Picture => 0, Kind::Video => 1, Kind::Pdf | Kind::Document | Kind::Sheet | Kind::Slides | Kind::Page => 2, Kind::Audio => 3, Kind::Program => 4, Kind::Archive => 5, _ => 6 };
        if plan.may(it) { plan.add(it, &d.join(NAMES[n]), n); }
    }
    plan.out
}
