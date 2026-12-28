//! New names for many files at once, worked out before anything is touched.
use std::collections::{HashMap, HashSet};

/// Why this can't be a file name, in words for a person.
pub fn wrong(name: &str) -> Option<String> {
    if name.is_empty() { return Some("A name is needed".into()); }
    if name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || name.chars().any(|c| c.is_control()) { return Some("A name can't contain  \\ / : * ? \" < > |".into()); }
    // Names Windows keeps for devices: such a file can be made, but not opened or deleted again.
    let stem = name.split('.').next().unwrap_or("").trim_end().to_lowercase();
    if matches!(stem.as_str(), "con" | "prn" | "aux" | "nul") || stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")) && stem.ends_with(|c: char| c.is_ascii_digit()) { return Some(format!("Windows keeps the name {name} for itself")); }
    None
}
/// Windows drops spaces and dots at the end by itself, which would make a name nobody asked for.
pub fn tidy(name: &str) -> &str { name.trim_start().trim_end_matches([' ', '.']) }

/// `names`: the folder, the name, and whether it is a folder itself.
/// With something to find: that is swapped in every name. Without: `with` is the whole new name, where
/// `{n}` is a running number and `{name}` the old name; the ending stays. Every result is a name or a reason.
pub fn plan(names: &[(String, String, bool)], find: &str, with: &str) -> Vec<Result<String, String>> {
    let wide = names.len().to_string().len().max(2);
    let made: Vec<Result<String, String>> = names.iter().enumerate().map(|(i, (_, old, dir))| {
        let ext = if *dir { "" } else { crate::kind::ext(old) };
        let stem = if ext.is_empty() { old.as_str() } else { &old[..old.len() - ext.len() - 1] };
        let new = if !find.is_empty() { swap(old, find, with) } else if with.is_empty() { old.clone() } else {
            let n = format!("{:0wide$}", i + 1);
            // The old name goes in last, so that nothing inside it is taken for a sign.
            let mut s = with.replace("{n}", &n);
            // Many files can't share one name, so a number is added when none was asked for.
            if names.len() > 1 && !with.contains("{n}") && !with.contains("{name}") { s = format!("{s} {n}"); }
            let s = s.replace("{name}", stem);
            if ext.is_empty() { s } else { format!("{s}.{ext}") }
        };
        let new = tidy(&new).to_string();
        match wrong(&new) { Some(w) => Err(w), None => Ok(new) }
    }).collect();
    // In one folder. In two folders the same name is nothing special.
    let mut count: HashMap<(String, String), usize> = HashMap::new();
    let key = |i: usize, m: &str| (names[i].0.to_lowercase(), m.to_lowercase());
    for (i, m) in made.iter().enumerate() { if let Ok(m) = m { *count.entry(key(i, m)).or_default() += 1; } }
    made.into_iter().enumerate().map(|(i, m)| m.and_then(|m| if count[&key(i, &m)] > 1 { Err(format!("Two files would be called {m}")) } else { Ok(m) })).collect()
}
/// Capitals do not matter in what is looked for.
fn swap(s: &str, find: &str, with: &str) -> String {
    let (c, f): (Vec<char>, Vec<char>) = (s.chars().collect(), find.chars().collect());
    let same = |a: &char, b: &char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if i + f.len() <= c.len() && c[i..i + f.len()].iter().zip(&f).all(|(a, b)| same(a, b)) { out.push_str(with); i += f.len(); } else { out.push(c[i]); i += 1; }
    }
    out
}
/// The steps that lead to all new names without one file ever standing in another's way. Names are
/// compared as Windows does. A file whose new name another one of them still has goes aside first.
pub fn steps(moves: &[(String, String)]) -> Vec<(String, String)> {
    let low = |s: &str| s.to_lowercase();
    let old: HashSet<String> = moves.iter().map(|m| low(&m.0)).collect();
    let clash = |m: &(String, String)| low(&m.0) != low(&m.1) && old.contains(&low(&m.1));
    if !moves.iter().any(clash) { return moves.iter().filter(|m| m.0 != m.1).cloned().collect(); }
    let mut out = vec![];
    let mut then = vec![];
    for (i, m) in moves.iter().enumerate().filter(|(_, m)| m.0 != m.1) {
        let aside = format!("{}.tide-{i}", m.0);
        out.push((m.0.clone(), aside.clone()));
        then.push((aside, m.1.clone()));
    }
    out.extend(then);
    out
}
