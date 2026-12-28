//! Things that could go. This only ever makes a list; deleting stays a person's own act.
use crate::dir::{self, Item};
use crate::{kind::Kind, Sorted};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

pub fn installers(downloads: &[PathBuf], now: u32) -> Vec<Item> {
    downloads.iter().flat_map(|d| dir::list(d).unwrap_or_default()).filter(|i| !i.dir && matches!(crate::kind::ext(&i.name).to_lowercase().as_str(), "exe" | "msi" | "msix") && now.saturating_sub(i.landed) > 30 * 86_400).collect()
}
pub fn logs(places: &[PathBuf], now: u32) -> Vec<Item> {
    places.iter().flat_map(|d| dir::list(d).unwrap_or_default()).filter(|i| !i.dir && !i.hidden && i.kind == Kind::Log && now.saturating_sub(i.time) > 2 * 86_400).collect()
}
/// Second and later copies of the same bytes. The oldest is taken for the original and left out.
pub fn twins(downloads: &[PathBuf]) -> Vec<Item> {
    let mut by: HashMap<u64, Vec<Item>> = HashMap::new();
    for i in downloads.iter().flat_map(|d| dir::list(d).unwrap_or_default()) { if !i.dir && i.size > 0 && i.size < 300_000_000 { by.entry(i.size).or_default().push(i); } }
    let mut out = Vec::new();
    for (_, mut v) in by {
        if v.len() < 2 { continue; }
        v.order(&mut |a, b| a.landed.cmp(&b.landed).then_with(|| a.path.cmp(&b.path)));
        let mut firsts: Vec<Item> = Vec::new();
        for mut i in v {
            match firsts.iter().find(|f| same(&f.path, &i.path)) {
                Some(f) => { i.note = format!("same as {}", if f.path.parent() == i.path.parent() { f.name.clone() } else { f.path.to_string_lossy().into_owned() }); out.push(i) }
                None => firsts.push(i),
            }
        }
    }
    out
}
fn same(a: &Path, b: &Path) -> bool {
    // Reading a file that is only kept online would fetch all of it.
    if dir::online(a) || dir::online(b) || dir::leads_out(a) || dir::leads_out(b) { return false; }
    let (Ok(mut x), Ok(mut y)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    // One file reached by two ways is no copy: deleting "the copy" would delete the only one there is.
    match (which(&x), which(&y)) { (Some(p), Some(q)) if p != q => {} _ => return false }
    let (mut p, mut q) = (vec![0u8; 1 << 18], vec![0u8; 1 << 18]);
    let fill = |f: &mut std::fs::File, b: &mut [u8]| -> Option<usize> { let mut n = 0; while n < b.len() { match f.read(&mut b[n..]).ok()? { 0 => break, k => n += k } } Some(n) };
    loop {
        let (Some(n), Some(m)) = (fill(&mut x, &mut p), fill(&mut y, &mut q)) else { return false };
        if n != m || p[..n] != q[..m] { return false; }
        if n < p.len() { return true; }
    }
}
/// The drive and the number a file has on it, the same whatever way led there.
fn which(f: &std::fs::File) -> Option<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    unsafe { let mut i: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed(); (GetFileInformationByHandle(f.as_raw_handle() as _, &mut i) != 0).then(|| (i.dwVolumeSerialNumber, (i.nFileIndexHigh as u64) << 32 | i.nFileIndexLow as u64)) }
}
/// Where a browser says a file came from.
pub fn source(p: &Path) -> Option<String> {
    if dir::leads_out(p) { return None; }
    let mut s = p.as_os_str().to_owned();
    s.push(":Zone.Identifier");
    let mut b = Vec::new();
    std::fs::File::open(s).ok()?.take(64 << 10).read_to_end(&mut b).ok()?;
    let t = String::from_utf8_lossy(&b).into_owned();
    let line = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).filter(|u| u.starts_with("http"));
    let u = line("ReferrerUrl=").or_else(|| line("HostUrl="))?;
    let h = u.split("//").nth(1)?.split(['/', '?', ':']).next()?.trim_start_matches("www.");
    (!h.is_empty()).then(|| h.to_string())
}
