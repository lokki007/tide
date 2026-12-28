//! "the signed pdf from last week", "over 1 GB march 2025 -draft": what a person types, taken from plain speech.
//!
//! Some words may be meant two ways: "march" is a month and a name. Those give a second reading in `also`, so
//! that understanding a word never hides the files that are called that.
use crate::kind::{Group, Kind};
use std::path::PathBuf;

/// How big a picture has to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Dims { pub min_w: u32, pub min_h: u32,
    /// Exactly this size, and not at least.
    pub exact: bool,
    /// An upright picture counts as well: 4K is 4K on a phone held upright.
    pub turned: bool }
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mark { Tag(String), Star, Note(String) }

#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// Parts of the name, or of a folder above. One with a space in it was written in quotes.
    pub words: Vec<String>, pub kind: Option<Kind>, pub since: u32, pub until: u32, pub group: Group,
    /// Only what lies in this folder, however deep.
    pub within: Option<PathBuf>,
    /// Folders left out with all that is in them. One that `within` itself lies in does not count.
    pub skip: Vec<PathBuf>,
    /// Bytes, both ends included.
    pub min: u64, pub max: u64,
    /// `*` and `?` against the whole name.
    pub like: Vec<String>,
    /// Left out. With `*` or `?` it is about the whole name, otherwise whatever the same word would have found.
    pub not: Vec<String>,
    /// The list of names knows no sizes of pictures: `search` only leaves out what is neither picture nor video.
    pub dims: Option<Dims>,
    /// For `grep`. Words that belong together keep their quotes.
    pub inside: Option<String>,
    /// All of them have to be there. `search` does not know them.
    pub marks: Vec<Mark>,
    /// Other ways to read the same words. `group`, `within` and `skip` of this one hold for them too.
    pub also: Vec<Ask>,
    /// Added to what each find is worth, so that one reading stands above another.
    pub rank: i32,
    pub heard: Vec<String> }
impl Default for Ask {
    fn default() -> Ask { Ask { words: vec![], kind: None, since: 0, until: u32::MAX, group: Group::All, within: None, skip: vec![], min: 0, max: u64::MAX, like: vec![], not: vec![], dims: None, inside: None, marks: vec![], also: vec![], rank: 0, heard: vec![] } }
}
/// More letters and words than this are a paste, and looking for the first ones finds all that the rest would.
const LETTERS: usize = 1000;
const WORDS: usize = 16;
/// Further apart than any two finds of one reading can be.
pub(crate) const TIER: i32 = 10_000;
const DAY: u32 = 86_400;

/// One word as it was typed.
#[derive(Clone)]
struct Bit { text: String, minus: bool,
    /// Where the first quoted part begins.
    quote: Option<usize> }
impl Bit {
    /// The word if it may mean something, which a quoted one never does.
    fn low(&self) -> String { if self.minus || self.quote.is_some() { String::new() } else { self.text.to_lowercase() } }
    /// `tag:red` is ("tag", "red", not in quotes).
    fn head(&self) -> Option<(&'static str, &str, bool)> {
        let i = self.text.find(':').filter(|&i| !self.minus && self.quote.is_none_or(|q| q > i))?;
        let h = ["tag", "note", "inside"].into_iter().find(|h| self.text[..i].eq_ignore_ascii_case(h))?;
        Some((h, &self.text[i + 1..], self.quote == Some(i + 1)))
    }
    fn wild(&self) -> bool { self.text.contains(['*', '?']) }
}
fn bits(q: &str) -> Vec<Bit> {
    let c: Vec<char> = q.chars().take(LETTERS).collect();
    let mark = |c: char| matches!(c, '"' | '\u{201c}' | '\u{201d}' | '\u{201e}');
    let gap = |c: char| c.is_whitespace() || c == ',';
    let (mut out, mut i) = (Vec::new(), 0);
    while i < c.len() {
        if gap(c[i]) { i += 1; continue; }
        let mut b = Bit { text: String::new(), minus: c[i] == '-' && c.get(i + 1).is_some_and(|&n| !gap(n) && n != '-'), quote: None };
        if b.minus { i += 1; }
        while i < c.len() {
            if mark(c[i]) {
                b.quote.get_or_insert(b.text.len());
                i += 1;
                while i < c.len() && !mark(c[i]) { b.text.push(c[i]); i += 1; }
                i += 1;
                continue;
            }
            // "1,5 GB" is one number.
            let number = c[i] == ',' && i > 0 && c[i - 1].is_ascii_digit() && c.get(i + 1).is_some_and(|n| n.is_ascii_digit());
            if gap(c[i]) && !number { break; }
            b.text.push(c[i]);
            i += 1;
        }
        if !b.text.trim().is_empty() { out.push(b); }
    }
    out
}

fn unit(s: &str) -> Option<(u32, &'static str)> {
    Some(match s { "b" | "byte" | "bytes" => (0, "bytes"), "k" | "kb" | "kib" | "kilobyte" | "kilobytes" => (10, "KB"), "m" | "mb" | "mib" | "meg" | "megs" | "megabyte" | "megabytes" => (20, "MB"), "g" | "gb" | "gib" | "gig" | "gigs" | "gigabyte" | "gigabytes" => (30, "GB"), "t" | "tb" | "tib" | "terabyte" | "terabytes" => (40, "TB"), _ => return None })
}
struct Much { n: f64, text: String, unit: Option<(u32, &'static str)>, used: usize }
impl Much {
    fn bytes(&self) -> u64 { (self.n * (1u64 << self.unit.map_or(0, |u| u.0)) as f64) as u64 }
    fn said(&self) -> String { format!("{} {}", self.text, self.unit.map_or("bytes", |u| u.1)) }
}
/// "1gb", "1 GB" or only "1", from the word `s` and the one after it.
fn much(s: &str, next: &str) -> Option<Much> {
    let end = s.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(s.len());
    let (num, tail) = s.split_at(end);
    // "1,000" is a thousand, "1,5" is one and a half.
    let num = match num.split_once(',') { Some((_, b)) if num.matches(',').count() > 1 || b.len() == 3 => num.replace(',', ""), _ => num.replace(',', ".") };
    if num.len() > 15 || !num.starts_with(|c: char| c.is_ascii_digit()) { return None; }
    let n: f64 = num.parse().ok()?;
    let text = num.trim_end_matches('.').to_string();
    if !tail.is_empty() { return Some(Much { n, text, unit: Some(unit(tail)?), used: 1 }); }
    // One letter alone is a word, not a unit.
    let u = unit(next).filter(|_| next.len() > 1);
    Some(Much { n, text, unit: u, used: 1 + u.is_some() as usize })
}
/// A size at the start of these words: least, most, how it is said, and how many words that took.
fn size(w: &[String]) -> Option<(u64, u64, String, usize)> {
    let at = |i: usize| w.get(i).map_or("", |s| s.as_str());
    if let Some(sign) = at(0).chars().next().filter(|c| matches!(c, '<' | '>')) {
        let rest = &at(0)[1..];
        let (rest, same) = rest.strip_prefix('=').map_or((rest, false), |r| (r, true));
        let (m, skip) = if rest.is_empty() { (much(at(1), at(2))?, 1) } else { (much(rest, at(1))?, 0) };
        let b = m.bytes();
        return Some(if sign == '>' { (if same { b } else { b.saturating_add(1) }, u64::MAX, format!("over {}", m.said()), m.used + skip) } else { (0, if same { b } else { b.saturating_sub(1) }, format!("under {}", m.said()), m.used + skip) });
    }
    if at(0) == "between" {
        let mut a = much(at(1), at(2))?;
        let i = 1 + a.used;
        if !matches!(at(i), "and" | "to" | "-") { return None; }
        let b = much(at(i + 1), at(i + 2)).filter(|b| b.unit.is_some())?;
        let said = if a.unit.is_none() || a.unit == b.unit { format!("{} to {}", a.text, b.said()) } else { format!("{} to {}", a.said(), b.said()) };
        a.unit = a.unit.or(b.unit);
        return Some((a.bytes().min(b.bytes()), a.bytes().max(b.bytes()), said, i + 1 + b.used));
    }
    let (more, same, i) = match (at(0), at(1)) {
        ("bigger" | "larger" | "greater" | "more", "than") => (true, false, 2),
        ("smaller" | "less", "than") => (false, false, 2),
        ("at", "least") => (true, true, 2),
        ("at", "most") | ("up", "to") => (false, true, 2),
        ("over" | "above" | "bigger" | "larger", _) => (true, false, 1),
        ("under" | "below" | "smaller", _) => (false, false, 1),
        _ => return None,
    };
    // Without a unit, "over 50" is part of a name.
    let m = much(at(i), at(i + 1)).filter(|m| m.unit.is_some())?;
    let b = m.bytes();
    Some(if more { (if same { b } else { b.saturating_add(1) }, u64::MAX, format!("{} {}", if same { "at least" } else { "over" }, m.said()), i + m.used) } else { (0, if same { b } else { b.saturating_sub(1) }, format!("{} {}", if same { "at most" } else { "under" }, m.said()), i + m.used) })
}
/// "wider than 1920 pixels"
fn side(w: &[String]) -> Option<(Dims, String, usize)> {
    let at = |i: usize| w.get(i).map_or("", |s| s.as_str());
    let wide = match at(0) { "wider" => true, "taller" => false, _ => return None };
    let i = 1 + (at(1) == "than") as usize;
    let n: u32 = at(i).trim_end_matches("px").parse().ok().filter(|&n| n < 1_000_000)?;
    let d = Dims { min_w: if wide { n + 1 } else { 0 }, min_h: if wide { 0 } else { n + 1 }, ..Default::default() };
    Some((d, format!("{} than {n}", at(0)), i + 1 + matches!(at(i + 1), "px" | "pixel" | "pixels") as usize))
}
/// "4k", "1920x1080", "1920 x 1080"
fn frame(w: &[String]) -> Option<(Dims, String, usize)> {
    let at = |i: usize| w.get(i).map_or("", |s| s.as_str());
    if at(0) == "4k" { return Some((Dims { min_w: 3840, min_h: 2160, exact: false, turned: true }, "4K".into(), 1)); }
    let n = |s: &str| s.parse::<u32>().ok().filter(|n| (100..100_000).contains(n) && s.len() < 6);
    let (a, b, used) = match at(0).split_once(['x', '\u{d7}']) { Some((a, b)) => (n(a)?, n(b.trim_end_matches("px"))?, 1), None if matches!(at(1), "x" | "\u{d7}") => (n(at(0))?, n(at(2))?, 3), None => return None };
    Some((Dims { min_w: a, min_h: b, exact: true, turned: false }, format!("{a} x {b}"), used))
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
/// The month, and whether the word says so by itself. "may" and "dec" need a year or an "in" beside them.
fn month(s: &str) -> Option<(u32, bool)> {
    if let Some(i) = MONTHS.iter().position(|m| m.eq_ignore_ascii_case(s)) { return Some((i as u32 + 1, i != 4)); }
    let s = if s == "sept" { "sep" } else { s };
    MONTHS.iter().position(|m| s.len() == 3 && m[..3].eq_ignore_ascii_case(s)).map(|i| (i as u32 + 1, false))
}
fn leap(y: i64) -> bool { y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) }
fn long(y: i64, m: u32) -> i64 { match m { 2 => 28 + leap(y) as i64, 4 | 6 | 9 | 11 => 30, _ => 31 } }
/// Days from 1970 to this one. Years before that are never asked for.
fn day(y: i64, m: u32, d: i64) -> i64 { (1970..y).map(|y| 365 + leap(y) as i64).sum::<i64>() + (1..m).map(|m| long(y, m)).sum::<i64>() + d - 1 }
fn date(mut days: i64) -> (i64, u32, i64) {
    let (mut y, mut m) = (1970, 1);
    while days >= 365 + leap(y) as i64 { days -= 365 + leap(y) as i64; y += 1; }
    while days >= long(y, m) { days -= long(y, m); m += 1; }
    (y, m, days + 1)
}
/// What this PC's clock calls midnight on that day. Summer time makes it differ from today's by an hour.
fn windows(y: i64, m: u32, d: i64) -> Option<u32> {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::Time::TzSpecificLocalTimeToSystemTimeEx};
    let mut l: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut u = l;
    (l.wYear, l.wMonth, l.wDay) = (y as u16, m as u16, d as u16);
    if unsafe { TzSpecificLocalTimeToSystemTimeEx(std::ptr::null(), &l, &mut u) } == 0 || u.wYear < 1970 || !(1..=12).contains(&u.wMonth) { return None; }
    u32::try_from(day(u.wYear as i64, u.wMonth as u32, u.wDay as i64) * DAY as i64 + u.wHour as i64 * 3600 + u.wMinute as i64 * 60).ok()
}
/// Where days begin here.
struct Clock<'a> { today: (i64, u32, i64), ahead: i64, zone: Option<&'a dyn Fn(i64, u32, i64) -> Option<u32>> }
impl<'a> Clock<'a> {
    fn new(midnight: u32, zone: &'a dyn Fn(i64, u32, i64) -> Option<u32>) -> Clock<'a> {
        // Midnight at 5:00 in London is New York, at 15:00 it is Tokyo. From ten hours on it is the far side of the Pacific.
        let r = (midnight % DAY) as i64;
        let ahead = if r <= 36_000 { -r } else { DAY as i64 - r };
        // The middle of the day, so that an hour of summer time more or less does not matter.
        let today = date((midnight as i64 + ahead + DAY as i64 / 2) / DAY as i64);
        // Only believed when it agrees about today.
        let same = zone(today.0, today.1, today.2).is_some_and(|z| z.abs_diff(midnight) <= 3600);
        Clock { today, ahead, zone: same.then_some(zone) }
    }
    fn begins(&self, y: i64, m: u32) -> u32 {
        let (y, m) = if m > 12 { (y + 1, 1) } else { (y, m) };
        self.zone.and_then(|z| z(y, m, 1)).unwrap_or_else(|| (day(y, m, 1) * DAY as i64 - self.ahead).clamp(0, u32::MAX as i64) as u32)
    }
    /// A month, a year, or both, at `i`: from, until, how it is said, and how many words that took.
    fn when(&self, w: &[String], i: usize) -> Option<(u32, u32, String, usize)> {
        let at = |i: usize| w.get(i).map_or("", |s| s.as_str());
        let four = |s: &str| s.parse::<i64>().ok().filter(|y| s.len() == 4 && (1980..2100).contains(y));
        let (next, asked) = (at(i + 1), i > 0 && matches!(at(i - 1), "in" | "from"));
        if let Some(y) = four(at(i)) {
            if y > self.today.0 { return None; }
            if let Some((m, _)) = month(next) { return Some((self.begins(y, m), self.begins(y, m + 1), format!("{} {y}", MONTHS[m as usize - 1]), 2)); }
            return Some((self.begins(y, 1), self.begins(y + 1, 1), y.to_string(), 1));
        }
        let (m, sure) = month(at(i))?;
        if let Some(y) = four(next) { return (y <= self.today.0).then(|| (self.begins(y, m), self.begins(y, m + 1), format!("{} {y}", MONTHS[m as usize - 1]), 2)); }
        if !sure && !asked { return None; }
        let y = self.today.0 - (m > self.today.1) as i64;
        Some((self.begins(y, m), self.begins(y, m + 1), format!("{} {y}", MONTHS[m as usize - 1]), 1))
    }
}
/// "today", "last week": from, until, and how many words that took.
fn lately(a: &str, b: &str, midnight: u32) -> Option<(u32, u32, usize)> {
    let ago = |d: u32| midnight.saturating_sub(d * DAY);
    Some(match (a, b) {
        ("today", _) => (midnight, u32::MAX, 1),
        ("yesterday", _) => (ago(1), midnight, 1),
        ("this", "week") | ("past", "week") => (ago(6), u32::MAX, 2),
        // Said on a Tuesday, "last week" may mean anything from a day to two weeks ago.
        ("last", "week") => (ago(13), midnight, 2),
        ("this", "month") | ("past", "month") => (ago(30), u32::MAX, 2),
        ("last", "month") => (ago(61), ago(7), 2),
        ("this", "year") => (ago(365), u32::MAX, 2),
        ("last", "year") => (ago(730), ago(90), 2),
        _ => return None,
    })
}
fn kind(s: &str) -> Option<Kind> {
    Some(match s {
        "pdf" | "pdfs" => Kind::Pdf,
        "video" | "videos" | "movie" | "clip" | "clips" => Kind::Video,
        "picture" | "pictures" | "photo" | "photos" | "image" | "images" | "screenshot" | "screenshots" => Kind::Picture,
        "song" | "songs" | "audio" | "recording" | "recordings" => Kind::Audio,
        "document" | "documents" | "doc" | "docs" => Kind::Document,
        "spreadsheet" | "spreadsheets" | "sheet" | "sheets" | "excel" => Kind::Sheet,
        "presentation" | "presentations" | "slides" | "deck" => Kind::Slides,
        "folder" | "folders" => Kind::Folder,
        "zip" | "zips" | "archive" | "archives" => Kind::Archive,
        "installer" | "installers" | "program" | "programs" => Kind::Program,
        "page" | "pages" | "webpage" | "html" => Kind::Page,
        _ => return None,
    })
}
fn small(s: &str) -> bool { matches!(s, "the" | "a" | "an" | "and" | "my" | "that" | "from" | "of" | "with" | "in" | "i" | "made" | "about" | "called" | "all" | "any" | "file" | "files" | "new") }

/// What became of a word that could be part of a name.
#[derive(Clone, Copy, PartialEq)]
enum Role { Name, Meant, Kind, Small }

impl Ask {
    /// Nothing but names.
    pub fn plain(q: &str) -> Ask { Ask { words: q.split_whitespace().map(String::from).collect(), ..Default::default() } }
    /// As `parse`, but `None` when there is nothing but names in it.
    pub fn speech(q: &str, midnight: u32) -> Option<Ask> { Some(Ask::parse(q, midnight, midnight)).filter(|a| !a.heard.is_empty()) }
    /// Everything that was typed. `midnight`: when today began here. Fast.
    pub fn parse(q: &str, midnight: u32, now: u32) -> Ask { Ask::parse_in(q, midnight, now, &windows) }
    /// `zone` says when a day (year, month, day) begins here, for a clock other than that of this PC.
    pub fn parse_in(q: &str, midnight: u32, now: u32, zone: &dyn Fn(i64, u32, i64) -> Option<u32>) -> Ask {
        // A program that runs for days may still hold an old midnight.
        let midnight = midnight + now.saturating_sub(midnight) / DAY * DAY;
        let b = bits(q);
        let low: Vec<String> = b.iter().map(Bit::low).collect();
        let mut a = Ask::default();
        let mut heard: Vec<(usize, String)> = Vec::new();
        // First what can only be meant one way.
        let mut left: Vec<usize> = Vec::new();
        let quote = |s: &str| if s.contains(char::is_whitespace) { format!("\"{s}\"") } else { s.to_string() };
        let (mut speech, mut i) = (false, 0);
        while i < b.len() {
            let t = &b[i];
            let from = i;
            i += 1;
            if t.minus { a.not.push(t.text.clone()); heard.push((from, format!("not {}", quote(&t.text)))); continue; }
            if let Some((h, v, quoted)) = t.head() {
                let mut v = v.to_string();
                if h == "inside" {
                    let mut all = if v.is_empty() { vec![] } else { vec![quote(&v)] };
                    // The rest belongs to it, up to something that is plainly about the file again.
                    while !quoted && i < b.len() && !b[i].minus && b[i].head().is_none() && !b[i].text.contains('*') && size(&low[i..]).is_none() { all.push(if b[i].quote.is_some() { quote(&b[i].text) } else { b[i].text.clone() }); i += 1; }
                    if !all.is_empty() { let v = all.join(" "); heard.push((from, format!("inside: {v}"))); a.inside = Some(v); speech = true; }
                    continue;
                }
                if v.is_empty() && i < b.len() && !b[i].minus { v = b[i].text.clone(); i += 1; }
                if v.is_empty() { continue; }
                heard.push((from, if h == "tag" { format!("tagged {v}") } else { format!("note: {v}") }));
                a.marks.push(if h == "tag" { Mark::Tag(v) } else { Mark::Note(v) });
                speech = true;
                continue;
            }
            if t.wild() { if t.text != "?" { a.like.push(t.text.clone()); heard.push((from, t.text.clone())); } continue; }
            if let Some((min, max, said, used)) = size(&low[from..]) { a.min = a.min.max(min); a.max = a.max.min(max); heard.push((from, said)); speech = true; i = from + used; continue; }
            if let Some((d, said, used)) = side(&low[from..]) {
                let o = a.dims.unwrap_or_default();
                a.dims = Some(Dims { min_w: o.min_w.max(d.min_w), min_h: o.min_h.max(d.min_h), ..d });
                heard.push((from, said));
                speech = true;
                i = from + used;
                continue;
            }
            if t.quote.is_some() { heard.push((from, format!("\"{}\"", t.text))); }
            left.push(from);
        }
        // Then what may also be part of a name.
        let sure = a.clone();
        let w: Vec<String> = left.iter().map(|&i| low[i].clone()).collect();
        let mut role = vec![Role::Name; w.len()];
        let clock = Clock::new(midnight, zone);
        let (mut time, mut i) = (false, 0);
        while i < w.len() {
            let mut used = 0;
            let next = w.get(i + 1).map_or("", |s| s.as_str());
            if !time {
                let t = lately(&w[i], next, midnight).map(|(s, u, n)| (s, u, w[i..i + n].join(" "), n)).or_else(|| clock.when(&w, i));
                if let Some((s, u, said, n)) = t { (a.since, a.until, time, used) = (s, u, true, n); heard.push((left[i], said)); }
            }
            if used == 0 && a.dims.is_none() { if let Some((d, said, n)) = frame(&w[i..]) { a.dims = Some(d); heard.push((left[i], said)); used = n; } }
            if used == 0 {
                let m = if w[i] == "starred" { Some((Mark::Star, "starred".to_string())) } else { w[i].strip_prefix('#').filter(|t| !t.is_empty()).map(|_| { let t = b[left[i]].text[1..].to_string(); (Mark::Tag(t.clone()), format!("tagged {t}")) }) };
                if let Some((m, said)) = m { a.marks.push(m); heard.push((left[i], said)); used = 1; }
            }
            role[i..i + used].fill(Role::Meant);
            i += used.max(1);
        }
        let meant = role.contains(&Role::Meant);
        // "music" alone is a name; "beach video" is a wish for a video.
        if speech || meant || w.len() > 1 {
            if let Some(p) = (0..w.len()).rposition(|i| role[i] == Role::Name && kind(&w[i]).is_some()) { a.kind = kind(&w[p]); role[p] = Role::Kind; heard.push((left[p], a.kind.unwrap().word().to_string())); }
        }
        speech |= meant || a.kind.is_some();
        if speech { for i in 0..w.len() { if role[i] == Role::Name && small(&w[i]) { role[i] = Role::Small; } } }
        let words = |f: &dyn Fn(Role) -> bool| -> Vec<String> { (0..w.len()).filter(|&i| f(role[i])).map(|i| b[left[i]].text.clone()).take(WORDS).collect() };
        a.words = words(&|r| r == Role::Name);
        // Without a word everything is in the order of time, and that is not to be mixed with names.
        let above = !meant && !a.words.is_empty();
        let rank = if above { TIER } else { -TIER };
        let mut also = Vec::new();
        if meant { also.push(Ask { words: words(&|r| matches!(r, Role::Name | Role::Meant)), kind: a.kind, rank, ..sure.clone() }); }
        if meant || a.kind.is_some() { also.push(Ask { words: words(&|_| true), rank, ..sure }); }
        also.dedup();
        a.also = also;
        heard.sort_by_key(|h| h.0);
        a.heard = heard.into_iter().map(|h| h.1).collect();
        a
    }
    /// Short words for what was understood, in the order it was typed: "over 1 GB", "March 2025", "not draft".
    pub fn said(&self) -> Vec<String> { self.heard.clone() }
    /// Whether a picture of this size is wanted. The sides as a person sees them.
    pub fn dims_ok(&self, w: u32, h: u32) -> bool {
        self.dims.is_none_or(|d| { let ok = |w, h| if d.exact { w == d.min_w && h == d.min_h } else { w >= d.min_w && h >= d.min_h }; ok(w, h) || d.turned && ok(h, w) })
    }
    /// The reading a find belongs to: 0 is this one, the rest are in `also`.
    pub fn reading(&self, n: usize) -> &Ask { if n == 0 { self } else { self.also.get(n - 1).unwrap_or(self) } }
}

/// `*` stands for anything, `?` for one letter, and the whole name has to fit. Both in the lower case of the list.
pub(crate) fn like(p: &[u8], n: &[u8]) -> bool {
    let (mut i, mut j) = (0, 0);
    // Where to go on when it does not fit: only the last star ever has to give way.
    let mut back: Option<(usize, usize)> = None;
    let step = |j: usize| { let mut k = j + 1; while k < n.len() && n[k] & 0xc0 == 0x80 { k += 1; } k };
    while j < n.len() {
        if i < p.len() && p[i] == b'*' { i += 1; back = Some((i, j)); }
        else if i < p.len() && p[i] == b'?' { i += 1; j = step(j); }
        else if i < p.len() && p[i] == n[j] { i += 1; j += 1; }
        else if let Some((bi, bj)) = back { let bj = step(bj); back = Some((bi, bj)); (i, j) = (bi, bj); }
        else { return false; }
    }
    p[i..].iter().all(|&c| c == b'*')
}
