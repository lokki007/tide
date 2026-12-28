//! What is in a spreadsheet (xlsx, xlsm, ods), as plain text to look at. Nothing is worked out: results of formulas are the
//! ones that were saved. Links to other files are never followed.
//!
//! Both kinds are zips with XML in them, made by strangers. The XML is read once from front to back by a small reader of
//! its own, which knows no definitions and so can't be made to grow. All of it belongs on a worker: a large file takes a second or two.
use crate::{cal::ymd, pack::Pack};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// As many rows and columns are shown, as many letters in a cell, and as much memory altogether.
pub const ROWS: usize = 20_000;
pub const COLS: usize = 300;
const CELL: usize = 2000;
const TEXT: usize = 128 << 20;
/// How much of one part is unpacked: the rows, and the small parts that say how things belong together.
const PART: usize = 128 << 20;
const SMALL: usize = 16 << 20;
const STRINGS: usize = 2_000_000;

/// The same fields as a table read from a csv.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    pub rows: Vec<Vec<String>>,
    /// There is more than is shown here.
    pub cut: bool,
    pub sheet: String,
    pub sheets: Vec<String>,
}
type Res<T> = Result<T, String>;
const BROKEN: &str = "The spreadsheet is damaged";

/// One sheet, counted from 0 in the order of `Grid::sheets`, which leaves out the hidden ones. Numbers come out as they are, dates as 2025-03-14, with the time after it where there is one.
pub fn read(p: &Path, sheet: usize) -> Res<Grid> {
    let g = match open(p)? { Book::Xlsx(b) => xlsx(&b, sheet)?, Book::Ods(x) => ods(&x, sheet) };
    if sheet >= g.sheets.len() { return Err(if g.sheets.is_empty() { BROKEN } else { "There is no such sheet" }.into()); }
    Ok(g)
}
enum Book { Xlsx(Box<Xlsx>), Ods(String) }
struct Xlsx { pack: Pack, sheets: Vec<(String, usize)>, strings: Option<usize>, styles: Option<usize>, mac: bool }

fn open(p: &Path) -> Res<Book> {
    let pack = Pack::open(p).map_err(|e| {
        // Before 2007 it was one file of another kind, and that is also how a password is put round a newer one.
        if crate::dir::note(p).is_some_and(|t| t.starts_with("\u{fffd}\u{fffd}\u{11}")) { "This spreadsheet is locked with a password, or in the old form from before 2007, which Tide can't read".into() } else { e }
    })?;
    let at: HashMap<String, usize> = pack.entries().iter().enumerate().filter(|(_, e)| !e.dir).map(|(i, e)| (e.name.to_lowercase(), i)).collect();
    if let Some(&i) = at.get("content.xml") {
        if at.get("meta-inf\\manifest.xml").and_then(|&i| part(&pack, i, SMALL).ok()).is_some_and(|m| Xml::new(&m).any(|e| matches!(e, Ev::Open("encryption-data", ..)))) { return Err("This spreadsheet is locked with a password, which Tide can't open".into()); }
        return Ok(Book::Ods(part(&pack, i, PART)?));
    }
    // Where the parts are is written down in small lists. They only ever lead to something in the same zip.
    let links = |of: &str| -> HashMap<String, (String, String)> {
        let (up, name) = of.rsplit_once('\\').unwrap_or(("", of));
        let list = if up.is_empty() { format!("_rels\\{name}.rels") } else { format!("{up}\\_rels\\{name}.rels") };
        let Some(x) = at.get(&list).and_then(|&i| part(&pack, i, SMALL).ok()) else { return HashMap::new() };
        Xml::new(&x).filter_map(|e| { let Ev::Open("Relationship", a, _) = e else { return None }; Some((attr(a, "Id")?, (attr(a, "Type")?.rsplit('/').next().unwrap_or("").to_string(), to(up, &attr(a, "Target")?)))) }).collect()
    };
    let main = links("").into_values().find(|l| l.0 == "officeDocument").map(|l| l.1).filter(|m| at.contains_key(m)).unwrap_or_else(|| "xl\\workbook.xml".into());
    let Some(&i) = at.get(&main) else { return Err("This is not a spreadsheet that Tide can read".into()) };
    if main.ends_with(".bin") { return Err("This spreadsheet is saved in Excel's binary form, which Tide can't read".into()); }
    let x = part(&pack, i, SMALL)?;
    let to = links(&main);
    let (mut all, mut mac) = (vec![], false);
    for e in Xml::new(&x) {
        match e {
            Ev::Open("workbookPr", a, _) => mac = attr(a, "date1904").is_some_and(|v| v == "1" || v == "true"),
            Ev::Open("sheet", a, _) if all.len() < 10_000 => {
                let Some((kind, target)) = attr(a, "id").and_then(|id| to.get(&id)) else { continue };
                if kind != "worksheet" { continue; }
                if let Some(&i) = at.get(target) { all.push((attr(a, "name").unwrap_or_default(), i, attr(a, "state").is_some_and(|s| s != "visible"))); }
            }
            _ => {}
        }
    }
    let every = all.iter().all(|s| s.2);
    let sheets: Vec<(String, usize)> = all.into_iter().filter(|s| every || !s.2).map(|s| (s.0, s.1)).collect();
    if sheets.is_empty() { return Err(BROKEN.into()); }
    let one = |kind: &str| to.values().find(|l| l.0 == kind).and_then(|l| at.get(&l.1)).copied();
    let (strings, styles) = (one("sharedStrings"), one("styles"));
    Ok(Book::Xlsx(Box::new(Xlsx { pack, sheets, strings, styles, mac })))
}
/// The place a link in the folder `up` means.
fn to(up: &str, target: &str) -> String {
    let mut v: Vec<&str> = if target.starts_with('/') { vec![] } else { up.split('\\').filter(|p| !p.is_empty()).collect() };
    for p in target.split(['/', '\\']) { match p { "" | "." => {} ".." => { v.pop(); } p => v.push(p) } }
    v.join("\\").to_lowercase()
}
fn part(p: &Pack, i: usize, most: usize) -> Res<String> {
    let mut b = p.read(i, most)?;
    let wide = |f: fn([u8; 2]) -> u16| char::decode_utf16(b[2..].chunks_exact(2).map(|c| f([c[0], c[1]]))).map(|c| c.unwrap_or('?')).collect();
    Ok(if b.starts_with(&[0xff, 0xfe]) { wide(u16::from_le_bytes) } else if b.starts_with(&[0xfe, 0xff]) { wide(u16::from_be_bytes) } else {
        // Broken letters are mended where they stand: a copy of a large part would take several times its memory.
        let mut at = 0;
        while let Err(e) = std::str::from_utf8(&b[at..]) { let i = at + e.valid_up_to(); let n = e.error_len().unwrap_or(b.len() - i); b[i..i + n].fill(b'?'); at = i + n; }
        String::from_utf8(b).map_err(|_| BROKEN)?
    })
}

// ---- XML

/// The names are without what stands before a `:`. A start holds what stands behind its name, and whether it ends itself.
#[derive(Debug)]
enum Ev<'a> { Open(&'a str, &'a str, bool), Close(&'a str), /// As it is written, and whether signs like `&amp;` mean something in it.
    Text(&'a str, bool) }
struct Xml<'a> { s: &'a str, at: usize }
impl<'a> Xml<'a> { fn new(s: &'a str) -> Self { Xml { s, at: 0 } } }
fn local(s: &str) -> &str { s.rsplit(':').next().unwrap_or(s) }
impl<'a> Iterator for Xml<'a> {
    type Item = Ev<'a>;
    fn next(&mut self) -> Option<Ev<'a>> {
        loop {
            let s = &self.s[self.at..];
            if s.is_empty() { return None; }
            if !s.starts_with('<') {
                let n = memchr::memchr(b'<', s.as_bytes()).unwrap_or(s.len());
                self.at += n;
                return Some(Ev::Text(&s[..n], true));
            }
            // What is not finished is the end: the part was cut off, or is broken.
            let until = |from: usize, end: &str| memchr::memmem::find(&s.as_bytes()[from..], end.as_bytes()).map(|i| from + i);
            if s.starts_with("<!--") { self.at += until(4, "-->")? + 3; continue; }
            if s.starts_with("<?") { self.at += until(2, "?>")? + 2; continue; }
            if s.starts_with("<![CDATA[") { let n = until(9, "]]>")?; self.at += n + 3; return Some(Ev::Text(&s[9..n], false)); }
            let (mut quote, mut deep, mut end) = (0u8, 0usize, None);
            for (i, &b) in s.as_bytes().iter().enumerate().skip(1) {
                match b {
                    _ if quote != 0 => if b == quote { quote = 0 },
                    b'"' | b'\'' => quote = b,
                    b'[' => deep += 1,
                    b']' => deep = deep.saturating_sub(1),
                    b'>' if deep == 0 || !s.starts_with("<!") => { end = Some(i); break }
                    _ => {}
                }
            }
            let end = end?;
            self.at += end + 1;
            if s.starts_with("<!") { continue; }
            let t = &s[1..end];
            if let Some(n) = t.strip_prefix('/') { return Some(Ev::Close(local(n.trim_end()))); }
            let (t, own) = match t.strip_suffix('/') { Some(t) => (t, true), None => (t, false) };
            let (name, rest) = t.split_at(t.find(|c: char| c.is_ascii_whitespace()).unwrap_or(t.len()));
            return Some(Ev::Open(local(name), rest, own));
        }
    }
}
fn raw<'a>(mut a: &'a str, key: &str) -> Option<&'a str> {
    loop {
        let (name, rest) = a.split_once('=')?;
        let rest = rest.trim_start();
        let q = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (v, after) = rest[1..].split_once(q)?;
        if local(name.trim()) == key { return Some(v); }
        a = after;
    }
}
fn attr(a: &str, key: &str) -> Option<String> { let mut s = String::new(); clear(raw(a, key)?, &mut s); Some(s) }
fn number(a: &str, key: &str) -> Option<usize> { raw(a, key)?.trim().parse().ok() }
/// Puts the five signs XML writes in words, and those written as numbers, back in. Everything else stays as it is.
fn clear(mut s: &str, out: &mut String) {
    while let Some(i) = s.find('&') {
        out.push_str(&s[..i]);
        s = &s[i..];
        let end = s.bytes().take(12).position(|b| b == b';');
        let c = end.and_then(|e| match &s[1..e] {
            "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" => Some('\''),
            n => n.strip_prefix('#').and_then(|n| match n.strip_prefix(['x', 'X']) { Some(h) => u32::from_str_radix(h, 16).ok(), None => n.parse().ok() }).and_then(char::from_u32),
        });
        match (c, end) { (Some(c), Some(e)) => { if c >= ' ' || matches!(c, '\n' | '\t') { out.push(c); } s = &s[e + 1..]; } _ => { out.push('&'); s = &s[1..]; } }
    }
    out.push_str(s);
}

// ---- The table that comes out

impl Grid {
    /// Puts text in its place. False when no more fits, and reading on makes no sense.
    fn set(&mut self, row: usize, col: usize, s: &str, text: &mut usize) -> bool {
        if s.is_empty() { return true; }
        let end = s.char_indices().nth(CELL).map(|(i, _)| i);
        let s = &s[..end.unwrap_or(s.len())];
        self.cut |= end.is_some() || col >= COLS;
        let size = s.len() + 32;
        if row >= ROWS || *text + size > TEXT { self.cut = true; return false; }
        if col >= COLS { return true; }
        if self.rows.len() <= row { self.rows.resize_with(row + 1, Vec::new); }
        let r = &mut self.rows[row];
        if r.len() <= col { r.resize_with(col + 1, String::new); }
        *text += size;
        r[col] = s.to_string();
        true
    }
}

// ---- xlsx

/// How a number is meant.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Show { Plain, Date, Both, Time, /// Hours that may go past 24.
    Long, /// With so many places after the point.
    Percent(usize) }
fn built_in(id: usize) -> Show {
    match id { 9 => Show::Percent(0), 10 => Show::Percent(2), 14..=17 | 27..=31 | 36 | 50..=54 | 57 | 58 => Show::Date, 18..=21 | 32..=35 | 45 | 47 | 55 | 56 => Show::Time, 22 => Show::Both, 46 => Show::Long, _ => Show::Plain }
}
/// Reads a format such as `yyyy-mm-dd hh:mm` or `0.0%`, only as far as to know what kind it is.
fn show(code: &str) -> Show {
    let (mut c, mut has, mut long, mut dot, mut places) = (code.chars(), String::new(), false, false, 0);
    while let Some(x) = c.next() {
        match x {
            '"' => { c.by_ref().find(|&x| x == '"'); }
            '\\' | '_' | '*' => { c.next(); }
            '[' => { let b: String = c.by_ref().take_while(|&x| x != ']').collect::<String>().to_lowercase(); if !b.is_empty() && b.chars().all(|x| matches!(x, 'h' | 'm' | 's')) { long = true; } }
            ';' => break,
            '.' => dot = true,
            '0' | '#' | '?' => places += dot as usize,
            x => has.push(x.to_ascii_lowercase()),
        }
    }
    let h = |x| has.contains(x);
    let clock = h('h') || h('s');
    let date = h('y') || h('d') || h('m') && !clock;
    if long { Show::Long } else if h('%') { Show::Percent(places.min(10)) } else if date && clock { Show::Both } else if date { Show::Date } else if clock { Show::Time } else { Show::Plain }
}
/// A number with the 15 places Excel shows, so that 0.1 + 0.2 is 0.3.
fn plain(v: f64) -> String {
    let v: f64 = format!("{v:.14e}").parse().unwrap_or(v);
    if v == 0.0 { "0".into() } else if v.abs() >= 1e21 || v.abs() < 1e-9 { format!("{v:e}") } else { format!("{v}") }
}
/// `mac`: days are counted from 1904, as Excel on the Mac did.
fn said(v: &str, how: Show, mac: bool) -> String {
    let Some(n) = v.trim().parse::<f64>().ok().filter(|n| n.is_finite()) else { return v.trim().to_string() };
    let clock = |s: i64| if s % 60 == 0 { format!("{:02}:{:02}", s / 3600, s / 60 % 60) } else { format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) };
    if let Show::Percent(p) = how { return format!("{:.p$}%", n * 100.0); }
    // Excel's calendar ends with the year 9999.
    if how == Show::Plain || !(0.0..2_958_466.0).contains(&n) { return plain(n); }
    let secs = (n * 86_400.0).round() as i64;
    let (d, s) = (secs / 86_400, secs % 86_400);
    let date = || {
        // It believes that 1900 had a 29th of February, so the days before are one off.
        let d = if mac { d + 1462 } else if d < 60 { d + 1 } else { d };
        let (y, m, d) = ymd(d - 25_569);
        format!("{y:04}-{m:02}-{d:02}")
    };
    match how { Show::Date => date(), Show::Both => format!("{} {}", date(), clock(s)), Show::Long => clock(secs), _ => clock(s) }
}
/// The column in a name like AB12.
fn column(s: &str) -> Option<usize> {
    let n = s.bytes().take(4).take_while(|b| b.is_ascii_alphabetic()).fold(0, |a, b| a * 26 + (b.to_ascii_uppercase() - b'A') as usize + 1);
    n.checked_sub(1)
}
fn xlsx(b: &Xlsx, sheet: usize) -> Res<Grid> {
    let mut g = Grid { sheets: b.sheets.iter().map(|s| s.0.clone()).collect(), ..Default::default() };
    let Some((name, i)) = b.sheets.get(sheet) else { return Ok(g) };
    g.sheet = name.clone();
    // All texts one behind the other, and where each of them ends.
    let (mut all, mut ends) = (String::new(), vec![]);
    if let Some(i) = b.strings {
        let x = part(&b.pack, i, PART)?;
        let (mut on, mut aside) = (false, false);
        for e in Xml::new(&x) {
            match e {
                // How it is spoken, which stands beside Japanese texts.
                Ev::Open("rPh", _, own) => aside = !own,
                Ev::Close("rPh") => aside = false,
                Ev::Open("t", _, own) => on = !own && !aside,
                Ev::Close("t") => on = false,
                Ev::Open("si", _, true) | Ev::Close("si") => { ends.push(all.len()); if ends.len() >= STRINGS { break; } }
                Ev::Text(t, signs) if on => if signs { clear(t, &mut all) } else { all.push_str(t) },
                _ => {}
            }
        }
    }
    let mut looks: Vec<Show> = vec![];
    if let Some(x) = b.styles.and_then(|i| part(&b.pack, i, SMALL).ok()) {
        let (mut own, mut on): (HashMap<usize, Show>, bool) = (HashMap::new(), false);
        for e in Xml::new(&x) {
            match e {
                Ev::Open("numFmt", a, _) => if let (Some(i), Some(c)) = (number(a, "numFmtId"), attr(a, "formatCode")) { own.insert(i, show(&c)); },
                Ev::Open("cellXfs", _, o) => on = !o,
                Ev::Close("cellXfs") => break,
                Ev::Open("xf", a, _) if on => { let i = number(a, "numFmtId").unwrap_or(0); looks.push(own.get(&i).copied().unwrap_or_else(|| built_in(i))); }
                _ => {}
            }
        }
    }
    let x = part(&b.pack, *i, PART)?;
    let whole = b.pack.entries()[*i].size <= PART as u64;
    let (mut row, mut col, mut next, mut text) = (0usize, 0usize, 0usize, 0usize);
    let (mut kind, mut look) = (String::new(), Show::Plain);
    let (mut val, mut on, mut aside) = (String::new(), false, false);
    for e in Xml::new(&x) {
        match e {
            Ev::Open("row", a, _) => { row = number(a, "r").and_then(|r| r.checked_sub(1)).unwrap_or(next); next = row.saturating_add(1); col = 0; }
            Ev::Open("c", a, own) => {
                if let Some(c) = raw(a, "r").and_then(column) { col = c; }
                if own { col += 1; continue; }
                kind = raw(a, "t").unwrap_or("n").to_string();
                look = number(a, "s").and_then(|s| looks.get(s)).copied().unwrap_or(Show::Plain);
                val.clear();
            }
            Ev::Open("rPh", _, own) => aside = !own,
            Ev::Close("rPh") => aside = false,
            Ev::Open("v" | "t", _, own) => on = !own && !aside,
            Ev::Close("v" | "t") => on = false,
            Ev::Text(t, signs) if on => if signs { clear(t, &mut val) } else { val.push_str(t) },
            Ev::Close("c") => {
                let s: std::borrow::Cow<str> = match kind.as_str() {
                    "s" => {
                        let i = val.trim().parse::<usize>().ok();
                        match i.and_then(|i| Some((i.checked_sub(1).map_or(Some(0), |j| ends.get(j).copied())?, *ends.get(i)?))) { Some((a, b)) => all[a..b].into(), None => { g.cut = true; "".into() } }
                    }
                    "b" => if val.trim() == "1" { "TRUE".into() } else { "FALSE".into() },
                    "n" if !val.is_empty() => said(&val, look, b.mac).into(),
                    _ => val.as_str().into(),
                };
                if !g.set(row, col, &s, &mut text) { break; }
                col += 1;
            }
            Ev::Close("sheetData") => break,
            _ => {}
        }
    }
    g.cut |= !whole;
    Ok(g)
}

// ---- ods

/// A cell of the row at hand, so many times. One that lies past the last column is not kept.
fn put(line: &mut Vec<(usize, usize, String)>, cut: &mut bool, col: usize, cols: usize, s: String) { if col >= COLS { *cut = true; } else if cols > 0 { line.push((col, cols, s)); } }
/// Reads the names of all sheets, and what is in one of them.
fn ods(x: &str, sheet: usize) -> Grid {
    let mut g = Grid { cut: x.len() >= PART, ..Default::default() };
    // How deep in tables, and in parts that are not shown: notes, and what was changed.
    let (mut deep, mut aside, mut text) = (0usize, 0usize, 0usize);
    let (mut row, mut rows, mut line): (usize, usize, Vec<(usize, usize, String)>) = (0, 1, vec![]);
    let (mut col, mut cols, mut val, mut own, mut on, mut full) = (0usize, 1usize, String::new(), None::<String>, false, false);
    // A sheet is hidden by its style, and those stand before the sheets.
    let (mut style, mut hidden, mut gone) = (String::new(), HashSet::new(), false);
    for e in Xml::new(x) {
        let mine = deep == 1 && aside == 0 && !full && !gone && g.sheets.len() == sheet.saturating_add(1);
        match e {
            Ev::Open("annotation" | "tracked-changes" | "shapes" | "dde-links", _, false) => aside += 1,
            Ev::Close("annotation" | "tracked-changes" | "shapes" | "dde-links") => aside = aside.saturating_sub(1),
            Ev::Open("style", a, _) if deep == 0 => style = attr(a, "name").unwrap_or_default(),
            Ev::Open("table-properties", a, _) if deep == 0 && raw(a, "display") == Some("false") => { hidden.insert(style.clone()); }
            Ev::Open("table", a, own) if aside == 0 => {
                if deep == 0 {
                    gone = g.sheets.len() >= 10_000 || attr(a, "style-name").is_some_and(|s| hidden.contains(&s));
                    if !gone { g.sheets.push(attr(a, "name").unwrap_or_default()); (row, rows) = (0, 1); }
                }
                deep += !own as usize;
            }
            Ev::Close("table") if aside == 0 => deep = deep.saturating_sub(1),
            _ if !mine => {}
            Ev::Open("table-row", a, own) => {
                rows = number(a, "number-rows-repeated").unwrap_or(1);
                col = 0;
                line.clear();
                if own { row = row.saturating_add(rows); }
            }
            Ev::Close("table-row") => {
                // Empty rows are often repeated a million times to fill the sheet. Only what holds something is written.
                if !line.is_empty() { 'all: for r in row..row.saturating_add(rows).min(ROWS + 1) { for (c, n, s) in &line { for c in *c..c.saturating_add(*n).min(COLS + 1) { if !g.set(r, c, s, &mut text) { full = true; break 'all; } } } } }
                row = row.saturating_add(rows);
            }
            Ev::Open("table-cell" | "covered-table-cell", a, end) => {
                cols = number(a, "number-columns-repeated").unwrap_or(1);
                val.clear();
                on = false;
                // Used when the text that is shown was not saved.
                own = attr(a, "value").or_else(|| attr(a, "date-value").map(|d| d.replace('T', " "))).or_else(|| attr(a, "time-value")).or_else(|| attr(a, "boolean-value").map(|b| b.to_uppercase()));
                if end { if let Some(v) = own.take() { put(&mut line, &mut g.cut, col, cols, v); } col = col.saturating_add(cols); }
            }
            Ev::Close("table-cell" | "covered-table-cell") => {
                let s = if val.is_empty() { own.take().unwrap_or_default() } else { std::mem::take(&mut val) };
                if !s.is_empty() { put(&mut line, &mut g.cut, col, cols, s); }
                col = col.saturating_add(cols);
            }
            // A few signs may ask for very many: what no cell shows is not gathered.
            Ev::Open("s" | "tab" | "line-break" | "p", ..) if val.len() > CELL * 4 => {}
            Ev::Text(..) if val.len() > CELL * 4 => {}
            Ev::Open("p", _, end) => { if !val.is_empty() { val.push('\n'); } on = !end; }
            Ev::Close("p") => on = false,
            Ev::Open("s", a, _) if on => for _ in 0..number(a, "c").unwrap_or(1).min(CELL) { val.push(' '); },
            Ev::Open("tab", ..) if on => val.push('\t'),
            Ev::Open("line-break", ..) if on => val.push('\n'),
            Ev::Text(t, signs) if on => if signs { clear(t, &mut val) } else { val.push_str(t) },
            _ => {}
        }
    }
    g.sheet = g.sheets.get(sheet).cloned().unwrap_or_default();
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A small file may ask for a million million cells, or for one of many gigabytes.
    #[test]
    fn repeats_have_an_end() {
        let sheet = |rows: &str| format!("<table name='a'>{rows}</table>");
        let t = std::time::Instant::now();
        let far = "<table-row number-rows-repeated='99999999999'><table-cell number-columns-repeated='400'/><table-cell value='1'/></table-row>".repeat(500);
        let g = ods(&sheet(&far), 0);
        assert!(g.cut && g.rows.is_empty());
        let none = format!("<table-row number-rows-repeated='99999999999'>{}</table-row>", "<table-cell number-columns-repeated='0' value='1'/>".repeat(50_000));
        assert!(ods(&sheet(&none), 0).rows.is_empty());
        let wide = format!("<table-row><table-cell><p>{}</p></table-cell></table-row>", "<s c='2000'/>".repeat(200_000));
        assert_eq!(ods(&sheet(&wide), 0).rows[0][0].len(), CELL);
        let g = ods(&sheet("<table-row number-rows-repeated='3'><table-cell number-columns-repeated='2'><p>x</p><p>y</p></table-cell></table-row>"), 0);
        assert_eq!(g.rows, vec![vec!["x\ny".to_string(); 2]; 3]);
        assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
    }
}
