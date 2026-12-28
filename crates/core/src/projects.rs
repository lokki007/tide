//! Real projects, with their extra working copies folded underneath.
use crate::index::*;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Project { pub name: String, pub path: PathBuf, pub touched: u32, pub copies: Vec<PathBuf> }

pub fn find(vols: &[&Volume]) -> Vec<Project> {
    let mut real: Vec<Project> = Vec::new();
    let mut copies: Vec<(PathBuf, PathBuf, u32)> = Vec::new();
    for v in vols {
        for i in 0..v.len() as u32 {
            if v.lower(i) != b".git" { continue; }
            let up = v.parent[i as usize];
            if up == NONE || v.flags[up as usize] & QUIET != 0 || !v.alive(i) { continue; }
            let path = v.path(up);
            let mut touched = v.landed[i as usize].max(v.landed[up as usize]);
            if v.flags[i as usize] & DIR != 0 {
                for f in ["index", "HEAD", "logs\\HEAD"] {
                    if let Some(it) = crate::dir::within(&path, &std::path::Path::new(".git").join(f)).and_then(crate::dir::Item::at) { touched = touched.max(it.time); }
                }
                real.push(Project { name: v.name(up), path, touched, copies: vec![] });
            } else if let Some(main) = crate::dir::note(&path.join(".git")).and_then(|t| home_of(&t)) {
                copies.push((path, main, touched));
            }
        }
    }
    let low = |p: &PathBuf| p.to_string_lossy().to_lowercase().replace('/', "\\");
    let at: HashMap<String, usize> = real.iter().enumerate().map(|(i, p)| (low(&p.path), i)).collect();
    for (path, main, touched) in copies {
        match at.get(&low(&main)) {
            Some(&i) => { real[i].touched = real[i].touched.max(touched); real[i].copies.push(path) }
            // Its project was moved or deleted: show it on its own rather than lose it.
            None => real.push(Project { name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(), path, touched, copies: vec![] }),
        }
    }
    real.sort_by(|a, b| b.touched.cmp(&a.touched));
    real
}
/// The newest `n` files of each project, build output and lock files left out, and what lies in another
/// project inside it as well. Work done in an extra copy counts, with the copy's name as the note; what
/// only came with setting that copy up does not.
pub fn newest(vols: &[&Volume], projects: &[Project], n: usize, now: u32) -> Vec<Vec<crate::dir::Item>> {
    use rayon::prelude::*;
    let mut out = vec![vec![]; projects.len()];
    for v in vols {
        let root = v.root.to_lowercase();
        // 0: nobody's. 1: some repository that was not asked about. From 2: the one asked about, less 2.
        let mut owner: Vec<u32> = vec![0; v.len()];
        // For a folder that is an extra copy: when it was set up.
        let mut since: HashMap<u32, u32> = HashMap::new();
        for i in 0..v.len() as u32 { if v.lower(i) == b".git" && v.flags[i as usize] & DEAD == 0 { let up = v.parent[i as usize]; if up != NONE { owner[up as usize] = 1; } } }
        for (k, p) in projects.iter().enumerate() {
            for (c, p) in std::iter::once(&p.path).chain(&p.copies).enumerate() {
                let p = p.to_string_lossy();
                if !p.to_lowercase().starts_with(&root) { continue; }
                let Some(d) = v.dir(p.get(root.len()..).unwrap_or("")).filter(|&d| d != NONE) else { continue };
                owner[d as usize] = k as u32 + 2;
                if c > 0 { since.insert(d, v.child(d, b".git").map_or(now, |g| v.landed[g as usize].saturating_add(180))); }
            }
        }
        let add = |m: &mut HashMap<u32, Vec<(u32, u32)>>, k: u32, e: (u32, u32)| { let l = m.entry(k).or_default(); let at = l.partition_point(|x| x > &e); if at < n { l.insert(at, e); l.truncate(n); } };
        let best = (0..v.len() as u32).into_par_iter().fold(HashMap::new, |mut m, i| {
            let t = v.landed[i as usize];
            if t == 0 || t > now + 3600 || v.flags[i as usize] & (DIR | QUIET | HIDDEN | DEAD) != 0 { return m; }
            let mut up = v.parent[i as usize];
            while up != NONE && owner[up as usize] == 0 { up = v.parent[up as usize]; }
            if up == NONE || owner[up as usize] < 2 || since.get(&up).is_some_and(|&s| t < s) { return m; }
            let name = v.lower(i);
            if name.starts_with(b".") || name.ends_with(b".lock") || name.ends_with(b".log") || name.ends_with(b".tmp") || name.ends_with(b".tsbuildinfo") || matches!(name, b"package-lock.json" | b"pnpm-lock.yaml") || !v.alive(i) { return m; }
            add(&mut m, owner[up as usize] - 2, (t, i));
            m
        }).reduce(HashMap::new, |mut a, b| { for (k, l) in b { for e in l { add(&mut a, k, e); } } a });
        for (k, l) in best {
            let p = &projects[k as usize];
            out[k as usize].extend(l.into_iter().map(|(t, i)| {
                let (name, path) = (v.name(i), v.path(i));
                let note = p.copies.iter().filter(|c| path.starts_with(c)).max_by_key(|c| c.as_os_str().len()).and_then(|c| c.file_name()).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
                crate::dir::Item { kind: crate::kind::of(&name), name, path, dir: false, hidden: false, size: v.size(i), time: t, landed: t, note }
            }));
        }
    }
    // Copies may lie on another drive.
    for l in &mut out { l.sort_by(|a: &crate::dir::Item, b| b.landed.cmp(&a.landed)); l.truncate(n); }
    out
}
/// `gitdir: D:/boat/.git/worktrees/boat-2` belongs to `D:/boat`.
pub fn home_of(text: &str) -> Option<PathBuf> {
    let t = text.lines().next()?.strip_prefix("gitdir:")?.trim().replace('\\', "/");
    let i = t.rfind("/.git/worktrees/")?;
    Some(PathBuf::from(t[..i].replace('/', "\\")))
}
