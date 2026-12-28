//! New names for many files at once, worked out before anything is touched.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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

/// One thing that is to get a new name. Times are seconds since 1970 as a clock on the wall here shows them
/// (`local` makes them from what files keep). `None`: not known, and a name that asks for it gets a reason instead.
#[derive(Clone, Debug, Default)]
pub struct Old { pub folder: String, pub name: String, pub dir: bool, pub changed: Option<u32>, pub taken: Option<u32> }
/// What all of them get. In `with` there may be `{name}`, `{n}`, `{n:12}` (counts from 12) or `{n:001}` (at least three
/// digits), `{date}` and `{taken}`, both also with a form: `{taken:yyyy-mm-dd hh.mi}`.
#[derive(Clone, Debug)]
pub struct Way { pub find: String, pub with: String, /// Where `{n}` begins.
    pub start: usize }
impl Default for Way { fn default() -> Way { Way { find: String::new(), with: String::new(), start: 1 } } }

/// `names`: the folder, the name, and whether it is a folder itself.
/// With something to find: that is swapped in every name. Without: `with` is the whole new name, where
/// `{n}` is a running number and `{name}` the old name; the ending stays. Every result is a name or a reason.
pub fn plan(names: &[(String, String, bool)], find: &str, with: &str) -> Vec<Result<String, String>> {
    let old: Vec<Old> = names.iter().map(|(f, n, d)| Old { folder: f.clone(), name: n.clone(), dir: *d, ..Default::default() }).collect();
    plan_all(&old, &Way { find: find.into(), with: with.into(), ..Default::default() })
}
/// The same with dates, letters and a first number. Fast: 10 000 names take a few milliseconds.
pub fn plan_all(names: &[Old], way: &Way) -> Vec<Result<String, String>> {
    let (find, with) = (way.find.as_str(), way.with.as_str());
    let signs = signs(with);
    let has = |f: fn(&Sign) -> bool| signs.iter().any(f);
    let made: Vec<Result<String, String>> = names.iter().enumerate().map(|(i, o)| {
        let old = o.name.as_str();
        let ext = if o.dir { "" } else { crate::kind::ext(old) };
        let stem = if ext.is_empty() { old } else { &old[..old.len() - ext.len() - 1] };
        let new = if !find.is_empty() { swap(old, find, with) } else if with.is_empty() { old.to_string() } else {
            // Piece by piece, so that nothing inside an old name is taken for a sign.
            let mut s = String::new();
            let count = |from: usize, digits: usize| { let last = from.saturating_add(names.len() - 1); let wide = if digits > 0 { digits } else { last.to_string().len().max(2) }; format!("{:0wide$}", from.saturating_add(i)) };
            for x in &signs {
                match x {
                    Sign::Text(t) => s.push_str(t), Sign::Name => s.push_str(stem),
                    Sign::Count(from, digits) => s.push_str(&count(from.unwrap_or(way.start), *digits)),
                    Sign::Date(f) => s.push_str(&dated(o.changed.ok_or("There is no date for it")?, f)),
                    Sign::Taken(f) => s.push_str(&dated(o.taken.ok_or("Nothing in it says when it was taken")?, f)),
                }
            }
            // Many files can't share one name, so a number is added when none was asked for. Dates may be the same for several.
            if names.len() > 1 && !has(|s| matches!(s, Sign::Count(..) | Sign::Name)) { s = format!("{s} {}", count(way.start, 0)); }
            if ext.is_empty() { s } else { format!("{s}.{ext}") }
        };
        let new = tidy(&new).to_string();
        match wrong(&new) { Some(w) => Err(w), None => Ok(new) }
    }).collect();
    // In one folder. In two folders the same name is nothing special.
    let mut count: HashMap<(String, String), usize> = HashMap::new();
    let key = |i: usize, m: &str| (names[i].folder.to_lowercase(), m.to_lowercase());
    for (i, m) in made.iter().enumerate() { if let Ok(m) = m { *count.entry(key(i, m)).or_default() += 1; } }
    made.into_iter().enumerate().map(|(i, m)| m.and_then(|m| if count[&key(i, &m)] > 1 { Err(format!("Two files would be called {m}")) } else { Ok(m) })).collect()
}
enum Sign { Text(String), Name, Count(Option<usize>, usize), Date(String), Taken(String) }
/// Takes a new name apart. What is no sign stays as it was typed.
fn signs(with: &str) -> Vec<Sign> {
    const FORM: &str = "yyyy-mm-dd";
    let mut out = vec![];
    let mut rest = with;
    while let Some(a) = rest.find('{') {
        let Some(z) = rest[a..].find('}').map(|z| a + z) else { break };
        let inner = &rest[a + 1..z];
        let (k, form) = inner.split_once(':').map_or((inner, None), |(k, f)| (k, Some(f)));
        let form_or = || form.filter(|f| !f.is_empty()).unwrap_or(FORM).to_string();
        let sign = match (k, form) {
            ("name", None) => Some(Sign::Name),
            ("n", None) => Some(Sign::Count(None, 0)),
            ("n", Some(f)) if !f.is_empty() && f.len() <= 9 && f.bytes().all(|c| c.is_ascii_digit()) => Some(Sign::Count(f.parse().ok(), f.len())),
            ("date", _) => Some(Sign::Date(form_or())),
            ("taken", _) => Some(Sign::Taken(form_or())),
            _ => None,
        };
        match sign {
            Some(s) => { if a > 0 { out.push(Sign::Text(rest[..a].into())) } out.push(s); rest = &rest[z + 1..]; }
            // A bracket that means nothing: the next one may.
            None => { out.push(Sign::Text(rest[..=a].into())); rest = &rest[a + 1..]; }
        }
    }
    if !rest.is_empty() { out.push(Sign::Text(rest.into())); }
    out
}
/// `t`: seconds since 1970 by the clock on the wall. `form`: yyyy yy, mmmm (March) mmm (Mar) mm, dd, hh, mi, ss.
/// `mm` right after `hh` and one more sign means minutes, as people write it.
pub fn dated(t: u32, form: &str) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (y, m, d) = civil((t / 86_400) as i64);
    let (h, mi, s) = (t / 3600 % 24, t / 60 % 60, t % 60);
    let mut out = String::new();
    let mut rest = form;
    let mut hours = 0;
    while let Some(c) = rest.chars().next() {
        let low = |k: &str| rest.get(..k.len()).is_some_and(|r| r.eq_ignore_ascii_case(k));
        let (n, w) = if low("yyyy") { (4, format!("{y:04}")) } else if low("yy") { (2, format!("{:02}", y % 100)) }
            else if low("mmmm") { (4, MONTHS[m as usize - 1].into()) } else if low("mmm") { (3, MONTHS[m as usize - 1][..3].into()) }
            else if low("mm") { (2, if hours > 0 { format!("{mi:02}") } else { format!("{m:02}") }) }
            else if low("dd") { (2, format!("{d:02}")) } else if low("hh") { hours = 3; (2, format!("{h:02}")) } else if low("mi") { (2, format!("{mi:02}")) } else if low("ss") { (2, format!("{s:02}")) }
            else { (c.len_utf8(), c.to_string()) };
        hours -= (hours > 0) as i32;
        out.push_str(&w);
        rest = &rest[n..];
    }
    out
}
/// Year, month and day of a number of days since 1970.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = ((doy - (153 * mp + 2) / 5 + 1) as u32, if mp < 10 { mp + 3 } else { mp - 9 } as u32);
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}
/// What the clock on the wall showed at that moment, summer time of that day included. Fast.
pub fn local(t: u32) -> u32 {
    use windows_sys::Win32::{Foundation::{FILETIME, SYSTEMTIME}, System::Time::*};
    let v = (t as u64 + 11_644_473_600) * 10_000_000;
    unsafe {
        let (mut u, mut l, mut f): (SYSTEMTIME, SYSTEMTIME, FILETIME) = std::mem::zeroed();
        if FileTimeToSystemTime(&FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 }, &mut u) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &u, &mut l) == 0 || SystemTimeToFileTime(&l, &mut f) == 0 { return t; }
        ((((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64) / 10_000_000).saturating_sub(11_644_473_600).min(u32::MAX as u64) as u32
    }
}
/// `dir\name`, or "name (2).txt" and so on when `taken` says that it is there already. A folder's name has no ending.
/// Asks once per try, so on a worker when `taken` looks at the disk.
pub fn free(dir: &Path, name: &str, folder: bool, taken: &dyn Fn(&Path) -> bool) -> PathBuf {
    let ext = if folder { "" } else { crate::kind::ext(name) };
    let stem = if ext.is_empty() { name } else { &name[..name.len() - ext.len() - 1] };
    (1u32..).map(|i| dir.join(match (i, ext) { (1, _) => name.to_string(), (_, "") => format!("{stem} ({i})"), _ => format!("{stem} ({i}).{ext}") })).find(|p| !taken(p)).unwrap()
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
/// The steps that lead to all new names without one file ever standing in another's way. Names are compared as Windows
/// does. Of files that change places in a circle one goes aside first; every other one goes straight to its new name.
pub fn steps(moves: &[(PathBuf, PathBuf)]) -> Vec<(PathBuf, PathBuf)> {
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    let held: HashMap<String, usize> = moves.iter().enumerate().map(|(i, m)| (low(&m.0), i)).collect();
    let (mut out, mut done) = (vec![], vec![false; moves.len()]);
    for first in 0..moves.len() {
        // Whoever has the name that is wanted goes before, and before that whoever has theirs.
        let (mut line, mut at) = (vec![], Some(first).filter(|&i| !done[i]));
        while let Some(i) = at { done[i] = true; line.push(i); at = held.get(&low(&moves[i].1)).copied().filter(|&n| !done[n]); }
        let Some(&last) = line.last() else { continue };
        let round = line.len() > 1 && low(&moves[last].1) == low(&moves[first].0);
        let aside = round.then(|| aside(&moves[first].0, first));
        if let Some(a) = &aside { out.push((moves[first].0.clone(), a.clone())); }
        for &i in line.iter().rev() {
            let from = if i == first { aside.clone().unwrap_or_else(|| moves[i].0.clone()) } else { moves[i].0.clone() };
            if from != moves[i].1 { out.push((from, moves[i].1.clone())); }
        }
    }
    out
}
/// A name for a moment, beside the old one and still like it, should the power fail right then. Never longer than Windows allows.
fn aside(p: &Path, i: usize) -> PathBuf { let n: String = p.file_name().unwrap_or_default().to_string_lossy().chars().take(100).collect(); p.with_file_name(format!("{}.tide-{}-{i}", n.trim_end_matches([' ', '.']), std::process::id())) }
/// Where each of them ends up when folders among them get a new name as well, the deepest first.
pub fn settled(v: &[(PathBuf, PathBuf)]) -> Vec<(PathBuf, PathBuf)> {
    let new: HashMap<&Path, &Path> = v.iter().map(|m| (m.0.as_path(), m.1.as_path())).collect();
    let mut out: Vec<(PathBuf, PathBuf)> = v.iter().map(|(from, _)| {
        let (mut old, mut now) = (PathBuf::new(), PathBuf::new());
        for c in from.components() { old.push(c); now.push(new.get(old.as_path()).and_then(|n| n.file_name()).unwrap_or(c.as_os_str())); }
        (from.clone(), now)
    }).collect();
    out.sort_by_key(|m| std::cmp::Reverse(m.0.components().count()));
    out
}
