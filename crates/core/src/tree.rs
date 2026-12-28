//! Files and folders as text for somebody else: the shape of a folder, the words of some files, and paths as
//! Linux writes them.
use crate::dir;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Names kept of one folder. The rest is only counted.
const NAMES: usize = 200_000;
/// Even a folder that gets a small share of the lines shows so many.
const FEW: usize = 10;

struct Node { name: String, dir: bool, link: bool, inside: Vec<usize>, more: usize }
/// `true`: something was left out because of `most` or because it was stopped. What is hidden, or full of parts
/// nobody looks for, is only counted and does not make it `true`.
///
/// Reads the disk, so it belongs on a worker. Every folder gets its share of the lines before any goes deeper, so
/// one full folder does not push its neighbours out. Links are named and never followed, and folders that lie
/// online are named and not opened.
pub fn layout(root: &Path, depth: u32, most: usize, stop: &AtomicBool) -> (String, bool) {
    let name = root.file_name().map(|n| tidy(&n.to_string_lossy())).unwrap_or_else(|| root.to_string_lossy().into_owned());
    let mut all = vec![Node { name, dir: true, link: false, inside: vec![], more: 0 }];
    let mut cut = false;
    // With the folder itself.
    let room = most.saturating_add(1);
    let mut level = VecDeque::new();
    if !dir::leads_out(root) { level.push_back((0, root.to_path_buf())); }
    for _ in 0..depth {
        let mut next = VecDeque::new();
        while let Some((at, p)) = level.pop_front() {
            if stop.load(Relaxed) { cut = true; break; }
            let share = (room.saturating_sub(all.len()) / (level.len() + 1)).max(FEW.min(room.saturating_sub(all.len())));
            let mut v: Vec<(String, std::ffi::OsString, bool, bool)> = vec![];
            let mut more = 0;
            let mut over = false;
            let _ = dir::each(&p, |r| {
                let name = String::from_utf16_lossy(r.name);
                if r.hidden() || r.is_dir() && crate::kind::pruned(&name.to_lowercase()) { more += 1; return; }
                if v.len() == NAMES { more += 1; over = true; return; }
                v.push((name, <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(r.name), r.is_dir(), r.is_link()));
            });
            v.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| dir::natural(&a.0, &b.0)));
            if v.len() > share { over = true; more += v.len() - share; v.truncate(share); }
            cut |= over;
            for (name, raw, d, mark) in v {
                let full = p.join(raw);
                // Folders kept by a cloud service carry the same mark as links without being any.
                let link = mark && dir::is_link(&full);
                let id = all.len();
                all.push(Node { name: tidy(&name), dir: d, link, inside: vec![], more: 0 });
                all[at].inside.push(id);
                if d && !link && !dir::online(&full) { next.push_back((id, full)); }
            }
            all[at].more = more;
        }
        level = next;
        if cut && stop.load(Relaxed) { break; }
    }
    let mut out = format!("{}\n", all[0].name);
    // Deep folders need no deep calls: where we are is a list.
    let mut way: Vec<(usize, usize)> = vec![(0, 0)];
    while let Some(&mut (at, ref mut k)) = way.last_mut() {
        let n = &all[at];
        let i = *k;
        *k += 1;
        let lines = n.inside.len() + (n.more > 0) as usize;
        if i >= lines { way.pop(); continue; }
        let depth = way.len();
        for &(a, k) in &way[..depth - 1] { let n = &all[a]; out.push_str(if k < n.inside.len() + (n.more > 0) as usize { "│   " } else { "    " }); }
        out.push_str(if i + 1 == lines { "└── " } else { "├── " });
        if i == n.inside.len() { out.push_str(&format!("… {} more\n", n.more)); continue; }
        let c = &all[n.inside[i]];
        out.push_str(&c.name);
        if c.dir { out.push('/'); }
        if c.link { out.push_str(" (link)"); }
        out.push('\n');
        if !c.inside.is_empty() || c.more > 0 { way.push((n.inside[i], 0)); }
    }
    (out, cut)
}
/// A name can't start a new line of its own.
fn tidy(s: &str) -> String { s.chars().map(|c| if c.is_control() { '?' } else { c }).collect() }

/// The words of some files in one text, each under its path, and the files that were left out: folders, what is
/// not text, what does not lie on this PC, and what did not fit into `most_bytes`. A file is there as a whole or
/// not at all. Reads the files, so it belongs on a worker.
pub fn bundle(files: &[PathBuf], most_bytes: usize) -> (String, Vec<PathBuf>) {
    let (mut out, mut not) = (String::new(), vec![]);
    for p in files {
        let one = whole(p, most_bytes.saturating_sub(out.len())).map(|t| {
            let t = t.replace("\r\n", "\n");
            let (mut run, mut most) = (0, 2);
            for c in t.bytes() { run = if c == b'`' { run + 1 } else { 0 }; most = most.max(run); }
            let fence = "`".repeat(most + 1);
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            let word = crate::kind::ext(&name);
            let word = if word.len() < 12 && word.bytes().all(|c| c.is_ascii_alphanumeric()) { word } else { "" };
            format!("{}{}\n{fence}{word}\n{t}{}{fence}\n", if out.is_empty() { "" } else { "\n" }, tidy(&p.to_string_lossy()), if t.is_empty() || t.ends_with('\n') { "" } else { "\n" })
        });
        match one { Some(t) if out.len() + t.len() <= most_bytes => out.push_str(&t), _ => not.push(p.clone()) }
    }
    (out, not)
}
/// All the words of a file that is text, lies on this PC and has at most `most` bytes.
pub fn whole(p: &Path, most: usize) -> Option<String> {
    use std::io::Read;
    if dir::leads_out(p) || dir::online(p) { return None; }
    // A link inside this PC may still end at a folder or at something that is no file at all.
    let full = dir::exact(p);
    let m = std::fs::metadata(&full).ok().filter(|m| m.is_file())?;
    if m.len() > most as u64 { return None; }
    let mut b = Vec::with_capacity(m.len() as usize);
    std::fs::File::open(&full).ok()?.take((most as u64).saturating_add(1)).read_to_end(&mut b).ok()?;
    (b.len() <= most && crate::table::texty(&b)).then(|| crate::table::words(&b))
}

/// The path as Linux on this PC writes it (`/mnt/c/...` with `wsl`), or as Git Bash does (`/c/...`), ready to be
/// pasted after a command. Folders of other computers become `//pc/share`. Fast.
pub fn linux(p: &Path, wsl: bool) -> String {
    let s = p.to_string_lossy();
    let t = if let Some(r) = s.strip_prefix(r"\\?\UNC\") { format!("//{r}") } else { s.strip_prefix(r"\\?\").unwrap_or(&s).to_string() }.replace('\\', "/");
    let b = t.as_bytes();
    let t = if b.len() > 1 && b[1] == b':' && b[0].is_ascii_alphabetic() { format!("{}/{}/{}", if wsl { "/mnt" } else { "" }, b[0].to_ascii_lowercase() as char, t[2..].trim_start_matches('/')) } else if t.starts_with('-') { format!("./{t}") } else { t };
    // Everything a shell could read something into goes between quotes. Letters of any language are fine.
    if !t.is_empty() && t.chars().all(|c| c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '+' | ',' | ':' | '@' | '%' | '=')) { t } else { format!("'{}'", t.replace('\'', r"'\''")) }
}
