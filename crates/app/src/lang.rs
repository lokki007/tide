//! The words of Tide in other languages. English stands in the program itself; every other language is one file of
//! lines `English = Translation`. What has no line stays English. `{}` stands for anything and is put in as it is,
//! `{w}` for words that are translated themselves, `{n}` for either "photo.jpg" or "3 files". Names of files never come through here.
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

macro_rules! file { ($l:literal) => { include_bytes!(concat!(env!("OUT_DIR"), "/", $l, ".txt")) } }
/// The code Windows uses, the name in the language itself, and the lines as `build.rs` packed them: English has the left
/// sides, every other language the right ones in the same order.
pub static LANGS: [(&str, &str, &[u8]); 7] = [("en", "English", file!("en")), ("de", "Deutsch", file!("de")), ("es", "Español", file!("es")), ("fr", "Français", file!("fr")), ("it", "Italiano", file!("it")), ("nl", "Nederlands", file!("nl")), ("pt", "Português", file!("pt"))];
fn lines(n: usize) -> String { String::from_utf8(tide_core::pack::unpacked(LANGS[n].2)).unwrap_or_default() }
/// What becomes of what stands in a gap: left as it is, translated, or translated only when it counts something, so that a
/// file with the name of a word of ours keeps it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Gap { Raw, Words, Count }
type Bits = Vec<(String, Gap)>;
struct Book { plain: HashMap<String, String>, bits: Vec<(Bits, Bits)> }
static NOW: AtomicUsize = AtomicUsize::new(0);
static BOOKS: [OnceLock<Book>; LANGS.len()] = [const { OnceLock::new() }; LANGS.len()];
thread_local! { static HAD: RefCell<(usize, HashMap<String, Option<String>>)> = Default::default(); static MISSED: RefCell<BTreeSet<String>> = Default::default(); }

/// The words between the gaps. The flag says whether what stands in the gap after them is translated.
fn bits(s: &str) -> Bits {
    let mut v: Bits = vec![];
    let mut rest = s;
    while let Some((at, mark, gap)) = [("{}", Gap::Raw), ("{w}", Gap::Words), ("{n}", Gap::Count)].into_iter().filter_map(|(m, g)| Some((rest.find(m)?, m, g))).min_by_key(|x| x.0) {
        v.push((rest[..at].into(), gap));
        rest = &rest[at + mark.len()..];
    }
    v.push((rest.into(), Gap::Raw));
    v
}
/// What stood in the gaps, when `s` is made like this.
fn fits<'a>(b: &Bits, s: &'a str) -> Option<Vec<&'a str>> {
    let mut rest = s.strip_prefix(b[0].0.as_str())?;
    let mut got = vec![];
    for (n, (t, _)) in b.iter().enumerate().skip(1) {
        let at = if n + 1 == b.len() { rest.len().checked_sub(t.len()).filter(|&i| rest.is_char_boundary(i) && rest[i..] == **t)? } else { rest.find(t.as_str())? };
        got.push(&rest[..at]);
        rest = &rest[at + t.len()..];
    }
    rest.is_empty().then_some(got).filter(|g| g.iter().all(|g| !g.is_empty()))
}
fn book(n: usize) -> &'static Book {
    BOOKS[n].get_or_init(|| {
        let mut b = Book { plain: HashMap::new(), bits: vec![] };
        for (e, t) in lines(0).lines().zip(lines(n).lines()).filter(|l| !l.1.is_empty()) {
            if ["{}", "{w}", "{n}"].iter().any(|g| e.contains(g)) { let (e, t) = (bits(e), bits(t)); if e.len() == t.len() { b.bits.push((e, t)) } } else { b.plain.insert(e.into(), t.into()); }
        }
        // The longest ones know best what is meant.
        b.bits.sort_by_key(|b| std::cmp::Reverse(b.0.iter().map(|x| x.0.len()).sum::<usize>()));
        b
    })
}
fn find(b: &Book, s: &str) -> Option<String> {
    if let Some(t) = b.plain.get(s) { return Some(t.clone()); }
    b.bits.iter().find_map(|(e, t)| {
        let got = fits(e, s)?;
        let mut o = t[0].0.clone();
        for (n, g) in got.iter().enumerate() { if e[n].1 == Gap::Words || e[n].1 == Gap::Count && g.starts_with(|c: char| c.is_ascii_digit()) { o += &find(b, g).unwrap_or_else(|| g.to_string()) } else { o += g } o += &t[n + 1].0; }
        Some(o)
    })
}
/// Words for a person, in their language.
pub fn tr(s: &str) -> Cow<'_, str> {
    let n = NOW.load(Relaxed);
    if n == 0 || s.is_empty() || !s.chars().any(char::is_alphabetic) { return Cow::Borrowed(s); }
    HAD.with(|h| {
        let mut h = h.borrow_mut();
        if h.0 != n || h.1.len() > 6000 { *h = (n, HashMap::new()); }
        if !h.1.contains_key(s) { let t = find(book(n), s); if t.is_none() { MISSED.with(|m| m.borrow_mut().insert(s.into())); } h.1.insert(s.into(), t); }
        h.1[s].clone().map_or(Cow::Borrowed(s), Cow::Owned)
    })
}
/// What had no translation since the start. For checks.
pub fn missed() -> Vec<String> { MISSED.with(|m| m.borrow().iter().cloned().collect()) }
/// `auto` is the language Windows itself speaks, or English when Tide does not know it.
pub fn set(code: &str) {
    let want = if code == "auto" { windows_speaks() } else { code.into() };
    NOW.store(LANGS.iter().position(|l| l.0 == want).unwrap_or(0), Relaxed);
    tide_core::dir::POINT.store(marks().0 as u8, Relaxed);
}
fn windows_speaks() -> String {
    use windows::Win32::Globalization::*;
    let mut b = [0u16; 85];
    let n = unsafe { LCIDToLocaleName(GetUserDefaultUILanguage() as u32, Some(&mut b), 0) }.max(1) as usize;
    String::from_utf16_lossy(&b[..n - 1]).split('-').next().unwrap_or("en").to_lowercase()
}
/// What stands before the tenths of a number, and between its thousands.
pub fn marks() -> (char, char) { match now() { "en" => ('.', ','), "fr" => (',', '\u{202F}'), _ => (',', '.') } }
pub fn now() -> &'static str { LANGS[NOW.load(Relaxed)].0 }

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    fn made(l: &[(&str, &str)]) -> Book { let mut b = Book { plain: HashMap::new(), bits: vec![] }; for (e, t) in l { if e.contains('{') { b.bits.push((bits(e), bits(t))) } else { b.plain.insert((*e).into(), (*t).into()); } } b }
    #[test]
    fn gaps_are_filled() {
        let b = made(&[("Name", "Nom"), ("{} selected", "{} choisis"), ("{} in {w}", "{} dans {w}"), ("Renamed {} to {}", "{} s'appelle {}"), ("Moved {n}", "{n} \u{2192}"), ("{} files", "{} fichiers")]);
        assert_eq!(find(&b, "Moved 3 files").unwrap(), "3 fichiers \u{2192}");
        assert_eq!(find(&b, "Moved Name").unwrap(), "Name \u{2192}");
        assert_eq!(find(&b, "3 selected").unwrap(), "3 choisis");
        assert_eq!(find(&b, "Name").unwrap(), "Nom");
        assert_eq!(find(&b, "4 in Name").unwrap(), "4 dans Nom");
        assert_eq!(find(&b, "Renamed Name to b").unwrap(), "Name s'appelle b", "a file that is called like a word of ours keeps its name");
        assert!(find(&b, "Other").is_none() && find(&b, " selected").is_none());
    }
    #[test]
    fn every_line_of_every_language_is_whole() {
        let read = |l: &str| std::fs::read_to_string(format!("{}/lang/{l}.txt", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let en = read("en");
        for (n, l) in LANGS.iter().enumerate().skip(1) {
            let mut had = HashSet::new();
            let raw = read(l.0);
            for (i, line) in raw.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#')) {
                let (e, t) = line.split_once(" = ").unwrap_or_else(|| panic!("{} line {}: {line}", l.0, i + 1));
                let gaps = |s: &str| bits(s).iter().rev().skip(1).rev().map(|b| b.1).collect::<Vec<_>>();
                assert_eq!(gaps(e), gaps(t), "{} line {}: {line}", l.0, i + 1);
                assert!(had.insert(e.to_string()), "{} line {} is there twice: {e}", l.0, i + 1);
            }
            let all: HashSet<String> = en.lines().filter(|l| !l.trim().is_empty()).map(|l| l.to_string()).collect();
            let (without, unknown): (Vec<_>, Vec<_>) = (all.difference(&had).collect(), had.difference(&all).collect());
            assert!(without.is_empty() && unknown.is_empty(), "{}: without {without:?}, unknown {unknown:?}", l.0);
            // In the program is what is in the file.
            assert_eq!(lines(0).lines().zip(lines(n).lines()).map(|(e, t)| format!("{e} = {t}")).collect::<HashSet<_>>(), raw.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).map(String::from).collect(), "{}", l.0);
            assert_eq!((book(n).plain.len() + book(n).bits.len(), book(n).plain.get("Name").is_some()), (all.len(), true), "{}", l.0);
        }
    }
}
