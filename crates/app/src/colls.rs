//! Collections: several folders shown as one, each folder with a colour of its own.
use crate::gfx::Col;
use std::path::{Path, PathBuf};
use tide_core::kind::Group;

#[derive(Clone, Debug, PartialEq)]
pub struct Source { pub path: PathBuf, pub colour: u32 }
#[derive(Clone, Debug, PartialEq)]
pub struct Coll { pub id: String, pub name: String, pub icon: usize, pub only: Group, pub deep: bool, pub from: Vec<Source>, /// A search that is asked again each time, instead of folders.
    pub ask: String }

pub const COLOURS: [u32; 10] = [0x6fc3b2, 0xe3aa5c, 0x7db3e0, 0xe08585, 0xa9c76b, 0xd890b8, 0xd9c98a, 0x8fd0d8, 0xe28f5f, 0xb7b9b4];
pub const ICONS: [&str; 12] = ["\u{E896}", "\u{E91B}", "\u{E8B9}", "\u{E714}", "\u{E8D6}", "\u{E8A5}", "\u{E8B7}", "\u{E734}", "\u{E8EC}", "\u{E7B8}", "\u{E821}", "\u{E943}"];

pub fn same(a: &Path, b: &Path) -> bool { let l = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase(); l(a) == l(b) }
impl Coll {
    pub fn new(id: String, name: &str, icon: usize) -> Coll { Coll { id, name: name.into(), icon, only: Group::All, deep: false, from: vec![], ask: String::new() } }
    /// Adds a folder with the first colour nobody has yet. False when it was there already.
    pub fn add(&mut self, p: PathBuf) -> bool {
        if self.from.iter().any(|s| same(&s.path, &p)) { return false; }
        let used = |c: u32| self.from.iter().filter(|s| s.colour == c).count();
        let colour = COLOURS.into_iter().min_by_key(|&c| used(c)).unwrap_or(COLOURS[0]);
        self.from.push(Source { path: p, colour });
        true
    }
    /// The folder of this collection that a file comes from: the innermost, when one lies in another.
    pub fn source(&self, p: &Path) -> Option<usize> {
        let low = p.to_string_lossy().to_lowercase();
        let inside = |s: &Source| { let d = s.path.to_string_lossy().to_lowercase(); let d = d.trim_end_matches('\\'); low.strip_prefix(d).is_some_and(|r| r.starts_with('\\')) };
        self.from.iter().enumerate().filter(|(_, s)| inside(s)).max_by_key(|(_, s)| s.path.as_os_str().len()).map(|(i, _)| i)
    }
    /// What to call one of its folders: its name, with the drive or the folder above when two are called the same.
    pub fn label(&self, i: usize) -> String {
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().trim_end_matches('\\').to_string());
        let Some(s) = self.from.get(i) else { return String::new() };
        let n = name(&s.path);
        let twins: Vec<&Source> = self.from.iter().filter(|o| name(&o.path).eq_ignore_ascii_case(&n)).collect();
        if twins.len() < 2 { return n; }
        let drive = |p: &Path| p.to_string_lossy().chars().take(2).collect::<String>();
        if twins.iter().filter(|o| drive(&o.path) == drive(&s.path)).count() < 2 { return format!("{} {n}", drive(&s.path)); }
        s.path.parent().map_or(n.clone(), |u| format!("{} \u{203A} {n}", name(u)))
    }
    pub fn paths(&self) -> Vec<PathBuf> { self.from.iter().map(|s| s.path.clone()).collect() }
    pub fn takes(&self, k: tide_core::kind::Kind) -> bool { self.only.has(k) || self.only == Group::Pictures && k == tide_core::kind::Kind::Video }
    pub fn tint(&self, p: &Path) -> Option<Col> { if self.from.len() < 2 { return None; } self.source(p).map(|i| Col(self.from[i].colour, 1.0)) }
}
/// The collection that stands on the first screen for downloads, and the one for pictures.
pub fn downloads(v: &[Coll]) -> Option<&Coll> { v.iter().find(|c| c.id == "downloads").or_else(|| v.iter().find(|c| c.only == Group::All)) }
pub fn shots(v: &[Coll]) -> Option<&Coll> { v.iter().find(|c| c.id == "shots").or_else(|| v.iter().find(|c| c.only == Group::Pictures)) }

/// What a PC starts with: the folders Windows keeps for these, wherever they were moved to, and folders
/// with the same name at the top of other drives.
pub fn found() -> Vec<Coll> {
    use windows::Win32::UI::Shell::*;
    // A check with a place of its own never gets to know the folders of the person at this PC.
    let checked = std::env::var_os("TIDE_STORE").is_some();
    let known = |id: &windows::core::GUID| unsafe {
        if checked { return None; }
        let s = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let t = s.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(s.0 as _));
        t.map(PathBuf::from)
    };
    let drives: Vec<PathBuf> = tide_core::walk::drives().into_iter().filter(|d| d.fixed && !checked).map(|d| d.root.into()).collect();
    let make = |id: &str, name: &str, icon: usize, only: Group, deep: bool, first: Vec<Option<PathBuf>>, also: &str| {
        let mut c = Coll { only, deep, ..Coll::new(id.into(), name, icon) };
        for p in first.into_iter().flatten().chain(drives.iter().map(|d| d.join(also))) { if p.is_dir() { c.add(p); } }
        c
    };
    let docs = known(&FOLDERID_Documents);
    let pictures = known(&FOLDERID_Pictures);
    let v = vec![
        make("downloads", "Downloads", 0, Group::All, false, vec![known(&FOLDERID_Downloads)], "Downloads"),
        make("shots", "Screenshots", 1, Group::Pictures, false, vec![docs.map(|d| d.join(r"ShareX\Screenshots")), known(&FOLDERID_Screenshots), pictures.as_ref().map(|p| p.join("Screenshots"))], r"Documents\Screenshots"),
        make("pictures", "Pictures", 2, Group::Pictures, true, vec![pictures], "Pictures"),
    ];
    v.into_iter().filter(|c| !c.from.is_empty()).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folders_keep_their_colours_and_names_apart() {
        let mut c = Coll::new("x".into(), "Everything", 0);
        assert!(c.add(r"C:\u\Downloads".into()) && c.add(r"E:\Downloads".into()) && c.add(r"E:\Downloads\Films".into()));
        assert!(!c.add(r"e:\downloads\".into()), "the same folder is taken once");
        assert_ne!(c.from[0].colour, c.from[1].colour);
        assert_eq!((c.label(0).as_str(), c.label(1).as_str(), c.label(2).as_str()), ("C: Downloads", "E: Downloads", "Films"));
        assert_eq!(c.source(Path::new(r"E:\Downloads\Films\a.mkv")), Some(2), "the innermost one counts");
        assert_eq!(c.source(Path::new(r"E:\Downloads\a.zip")), Some(1));
        assert_eq!(c.source(Path::new(r"E:\Downloads2\a.zip")), None, "a longer name is another folder");
        assert!(c.add(r"C:\w\Downloads".into()));
        assert_eq!(c.label(3), "w \u{203A} Downloads");
        for i in 0..30 { c.add(format!(r"D:\{i}").into()); }
        assert!(COLOURS.iter().all(|k| c.from.iter().any(|s| s.colour == *k)));
    }
}
