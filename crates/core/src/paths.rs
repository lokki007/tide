//! Making sense of whatever was pasted: quotes, links, line numbers, other systems' ways of writing
//! a path, and folders that have moved since.
use crate::index::*;
use std::path::{Path, PathBuf};

const FOLDERS: [&str; 20] = ["USERPROFILE", "HOMEDRIVE", "HOMEPATH", "HOME", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "SystemRoot", "WINDIR", "SystemDrive", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "CommonProgramFiles", "ProgramData", "ALLUSERSPROFILE", "PUBLIC", "OneDrive", "OneDriveCommercial"];
/// The path meant by `s`, whether or not it exists. `None` when it does not look like a path.
pub fn read(s: &str) -> Option<PathBuf> {
    let mut t = s.trim().lines().next()?.trim().to_string();
    // [title](path)
    if let (true, Some(i)) = (t.starts_with('['), t.find("](")) { t = t[i + 2..].trim_end_matches(')').to_string(); }
    t = t.trim_matches(|c| matches!(c, '"' | '\'' | '`' | '<' | '>' | '“' | '”' | '‘' | '’')).trim().to_string();
    for w in ["cd /d ", "cd ", "explorer "] { if let Some(r) = t.strip_prefix(w) { t = r.trim_matches(['"', '\'']).to_string(); } }
    if t.to_ascii_lowercase().starts_with("file:") { t = percent(t[5..].trim_start_matches('/')); }
    if t.len() < 2 { return None; }
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    if t == "~" || t.starts_with("~/") || t.starts_with("~\\") { t = format!("{home}{}", &t[1..]); }
    // Two slashes are a comment or half a web address far more often than another computer, and what is on
    // this PC has no business in the address of one.
    if t.starts_with("//") { return None; }
    let remote = |t: &str| t.bytes().take(2).filter(|c| matches!(c, b'/' | b'\\')).count() == 2;
    let mut from = if remote(&t) { t.len() } else { 0 };
    let mut filled = false;
    while let Some(a) = t[from..].find('%').map(|a| a + from) {
        let Some(b) = t[a + 1..].find('%').map(|b| b + a + 1) else { break };
        // Only the names of folders. A program may keep a password in another one, and that has no business in a path.
        let Some(v) = FOLDERS.iter().find(|n| n.eq_ignore_ascii_case(&t[a + 1..b])).and_then(|n| std::env::var(n).ok()) else { from = b; continue };
        t.replace_range(a..=b, &v);
        filled = true;
        // Past what was put in: it may hold such a sign itself.
        from = a + v.len();
    }
    if filled && remote(&t) { return None; }
    // "/G:/x", as links write it.
    if t.starts_with('/') && t.as_bytes().get(2) == Some(&b':') { t.remove(0); }
    let low = t.to_ascii_lowercase();
    for pre in ["/mnt/", "/cygdrive/", "/"] {
        let Some(r) = low.strip_prefix(pre) else { continue };
        let b = r.as_bytes();
        if !b.is_empty() && b[0].is_ascii_alphabetic() && (b.len() == 1 || b[1] == b'/') {
            t = format!("{}:/{}", (b[0] as char).to_ascii_uppercase(), t.get(pre.len() + 2..).unwrap_or(""));
            break;
        }
    }
    t = t.replace('/', "\\");
    let b = t.as_bytes();
    let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    if !drive && !t.starts_with("\\\\") { return None; }
    if t.len() == 2 { t.push('\\') }
    // file.ts:120 or file.ts:120:8
    while let Some(i) = t.rfind(':') {
        if i > 2 && !t[i + 1..].is_empty() && t[i + 1..].bytes().all(|c| c.is_ascii_digit()) { t.truncate(i) } else { break }
    }
    if t.len() > 3 { t = t.trim_end_matches(['\\', '.', ',', ';']).to_string(); }
    if t.len() == 2 { t.push('\\') }
    Some(PathBuf::from(t))
}
/// `%41` is an A, as links and our own lists write it.
pub(crate) fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        match hex { Some(v) => { out.push(v); i += 3 } None => { out.push(b[i]); i += 1 } }
    }
    String::from_utf8_lossy(&out).into_owned()
}
#[derive(Debug, PartialEq)]
pub enum Found { Here(PathBuf), Moved(PathBuf), Gone }

/// Where a path leads today. A folder that moved is recognised by the longest run of names it
/// still shares with something on disk.
pub fn locate(p: &Path, vols: &[&Volume]) -> Found {
    if p.exists() { return Found::Here(p.to_path_buf()); }
    let parts: Vec<String> = p.components().filter_map(|c| match c { std::path::Component::Normal(s) => Some(s.to_string_lossy().to_lowercase()), _ => None }).collect();
    if parts.is_empty() { return Found::Gone; }
    let same_drive = p.to_string_lossy().chars().next().map(|c| c.to_ascii_uppercase());
    // The thing itself first. After that the deepest folder that was moved, with the rest looked up inside it.
    for take in (1..=parts.len()).rev() {
        let want = parts[take - 1].as_bytes();
        let mut best: Option<(i32, PathBuf)> = None;
        for v in vols {
            for i in 0..v.len() as u32 {
                let f = v.flags[i as usize];
                if v.lower(i) != want || f & DEAD != 0 || (take < parts.len() && f & DIR == 0) || !v.alive(i) { continue; }
                let mut run = 1;
                let mut up = v.parent[i as usize];
                while up != NONE && run < take && v.lower(up) == parts[take - 1 - run].as_bytes() { run += 1; up = v.parent[up as usize]; }
                let depth = std::iter::successors(Some(v.parent[i as usize]), |&u| (u != NONE).then(|| v.parent[u as usize])).count() as i32;
                let mut s = run as i32 * 100 - depth * 4;
                if f & QUIET != 0 { s -= 60 }
                if v.root.chars().next() == same_drive { s += 30 }
                // One shared, very common name proves nothing.
                if run == 1 && take > 1 && COMMON.contains(&parts[take - 1].as_str()) { continue; }
                if best.as_ref().is_none_or(|b| s > b.0) {
                    if let Some(full) = crate::dir::within(&v.path(i), &parts[take..].iter().collect::<PathBuf>()) { best = Some((s, full)); }
                }
            }
        }
        if let Some((_, b)) = best { return Found::Moved(b); }
    }
    Found::Gone
}
const COMMON: &[&str] = &["src", "app", "docs", "assets", "images", "output", "out", "data", "index.html", "readme.md", "package.json", "icons", "public", "lib", "scripts", "test", "tests", "ext", "store", "release", "core", "main.rs", "index.ts", "index.js"];
