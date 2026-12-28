//! What turned up lately, whoever made it.
use crate::dir::Item;
use crate::index::*;
use crate::kind;
use rayon::prelude::*;
use std::collections::HashMap;

/// Newest results first. A project, or a folder outside any project, shows its newest and a count.
/// Extra working copies are left out whole: checking one out rewrites every file with today's date.
pub fn find(vols: &[&Volume], days: u32, limit: usize, now: u32) -> Vec<Item> {
    let since = now.saturating_sub(days * 86_400);
    let mut all: Vec<(u32, usize, u32)> = Vec::new();
    // Folder that holds `.git`, and whether that is a file, as in an extra working copy.
    let mut roots: HashMap<(usize, u32), bool> = HashMap::new();
    for (n, v) in vols.iter().enumerate() {
        all.par_extend((0..v.len() as u32).into_par_iter().filter_map(|i| {
            let t = v.landed[i as usize];
            // A clock set wrong must not pin a file to the top for ever.
            (t >= since && t <= now + 3600 && v.flags[i as usize] & (DIR | QUIET | HIDDEN | DEAD) == 0).then_some((t, n, i))
        }));
        let git: Vec<_> = (0..v.len() as u32).into_par_iter().filter(|&i| v.lower(i) == b".git" && v.flags[i as usize] & DEAD == 0).map(|i| ((n, v.parent[i as usize]), v.flags[i as usize] & DIR == 0)).collect();
        roots.extend(git);
    }
    all.par_sort_unstable_by(|a, b| b.cmp(a));
    let mut out: Vec<Item> = Vec::new();
    let mut seen: HashMap<(usize, u32), (usize, usize, String)> = HashMap::new();
    let mut copy: HashMap<(usize, u32), bool> = HashMap::new();
    for (t, n, i) in all {
        let v = vols[n];
        let low = std::str::from_utf8(v.lower(i)).unwrap_or("");
        let k = kind::of(low);
        // Notes that agents and tools drop into every folder they set up.
        if !k.result() || low.starts_with("~$") || matches!(low, "agents.md" | "claude.md" | "gemini.md" | "skill.md" | "license.md" | "license.txt") || !v.alive(i) { continue; }
        let mut group = v.parent[i as usize];
        let mut up = group;
        while up != NONE && !roots.contains_key(&(n, up)) { up = v.parent[up as usize]; }
        if up != NONE {
            group = up;
            // A part kept in its own repository has such a file too, but is no copy.
            let extra = roots[&(n, up)] && *copy.entry((n, up)).or_insert_with(|| crate::dir::note(&v.path(up).join(".git")).is_some_and(|t| crate::projects::home_of(&t).is_some()));
            if extra { continue; }
        }
        if let Some(e) = seen.get_mut(&(n, group)) { e.1 += 1; continue; }
        let name = v.name(i);
        // Keep counting for the ones already shown, but only while it is cheap.
        // The same name written to many places at once is one thing that happened, not many.
        if out.iter().any(|o| o.landed - t < 900 && o.name == name) { continue; }
        if out.len() >= limit { if seen.values().map(|e| e.1).sum::<usize>() > 20_000 { break; } continue; }
        // A folder named by a machine says nothing, the one above it does.
        let mut told = group;
        while told != NONE && code(v.lower(told)) { told = v.parent[told as usize]; }
        let folder = if told == NONE { v.root.clone() } else { v.name(told) };
        seen.insert((n, group), (out.len(), 0, folder));
        out.push(Item { name, dir: false, hidden: false, size: v.size(i), time: t, landed: t, kind: k, note: String::new(), path: v.path(i) });
    }
    for (at, more, folder) in seen.into_values() { out[at].note = if more > 0 { format!("{folder}, {more} more") } else { folder }; }
    out
}
fn code(name: &[u8]) -> bool { name.len() >= 24 && name.iter().filter(|c| c.is_ascii_hexdigit() || **c == b'-').count() * 10 > name.len() * 9 }
