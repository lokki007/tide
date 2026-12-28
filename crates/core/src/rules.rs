//! Files put into folders by their kind. Here it is only worked out; nothing is moved.
use crate::dir::{self, Item};
use crate::kind::{self, Kind};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn key(p: &Path) -> String { p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase() }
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
