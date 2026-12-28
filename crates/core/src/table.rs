//! Tables kept as text (csv, tsv), as rows and cells.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// Rows may have different lengths. A cell may hold line breaks.
    pub rows: Vec<Vec<String>>,
    /// Something was left out: rows, columns, or the end of a long cell.
    pub cut: bool,
    pub sheet: String,
    pub sheets: Vec<String>,
}
pub const ROWS: usize = 20_000;
pub const COLUMNS: usize = 300;
/// All cells together, so that a file of nothing but commas can't fill the memory.
pub const CELLS: usize = 2_000_000;
/// Letters in one cell.
pub const LETTERS: usize = 2_000;
/// What comes after this many bytes is not read.
pub const BYTES: usize = 64 << 20;

/// The words in a file, whichever way they are written: UTF-8, UTF-16 with its mark, or the old Western one.
/// Takes everything; look with `texty` first. A letter cut in half at the end is dropped.
pub fn words(b: &[u8]) -> String {
    let two = |b: &[u8], f: fn([u8; 2]) -> u16| char::decode_utf16(b.chunks_exact(2).map(|c| f([c[0], c[1]]))).map(|c| c.unwrap_or('\u{fffd}')).collect();
    if let Some(r) = b.strip_prefix(&[0xff, 0xfe]) { return two(r, u16::from_le_bytes); }
    if let Some(r) = b.strip_prefix(&[0xfe, 0xff]) { return two(r, u16::from_be_bytes); }
    let b = b.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(b);
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(e) if e.error_len().is_none() && b.len() - e.valid_up_to() < 4 => String::from_utf8_lossy(&b[..e.valid_up_to()]).into_owned(),
        Err(_) => b.iter().map(|&c| if (0x80..0xa0).contains(&c) { WEST[c as usize - 0x80] } else { c as char }).collect(),
    }
}
/// Whether these bytes are words rather than a picture or a program.
pub fn texty(b: &[u8]) -> bool {
    if b.starts_with(&[0xff, 0xfe]) || b.starts_with(&[0xfe, 0xff]) {
        // Half of a sound file could begin like this as well: no letter may be an empty one.
        return b.len() % 2 == 0 && !b[2..].chunks_exact(2).any(|c| c == [0, 0]);
    }
    let odd = b.iter().filter(|&&c| c < 32 && !matches!(c, b'\n' | b'\r' | b'\t' | 12 | 27)).count();
    if memchr::memchr(0, b).is_some() { return false; }
    if std::str::from_utf8(b).is_ok() { odd * 100 <= b.len() } else { odd == 0 }
}
const WEST: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '\u{2013}', '\u{2014}', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ'];

/// Reads a table and finds out by itself what stands between the cells. Belongs on a worker: 10 MB take about 50 ms.
pub fn csv(bytes: &[u8]) -> Table {
    let short = bytes.len() > BYTES;
    // Even, for the letters of two bytes.
    let text = words(&bytes[..bytes.len().min(BYTES)]);
    let mut t = text.as_str();
    // Excel writes the sign into the first line.
    let told = t.get(..5).filter(|h| h.to_ascii_lowercase().starts_with("sep=") && t[5..].starts_with(['\r', '\n'])).map(|h| h.as_bytes()[4]);
    if told.is_some() { t = t[5..].trim_start_matches('\r'); t = t.strip_prefix('\n').unwrap_or(t); }
    let sep = told.unwrap_or_else(|| guess(t));
    let mut out = Table { cut: short, ..Default::default() };
    let mut cells = 0;
    let mut p = Cells { b: t.as_bytes(), i: 0, sep, quotes: true };
    while p.i < p.b.len() {
        if out.rows.len() == ROWS || cells >= CELLS { out.cut = true; break; }
        let mut row = vec![];
        loop {
            let (a, z, quoted, more) = p.next();
            if row.len() < COLUMNS { let (s, cut) = cell(&t[a..z], quoted); out.cut |= cut; row.push(s); } else { out.cut = true; }
            if !more { break; }
        }
        cells += row.len();
        out.rows.push(row);
    }
    out
}
/// Goes from cell to cell. `next` gives where it begins and ends, whether it was in quotes, and whether the row goes on.
struct Cells<'a> { b: &'a [u8], i: usize, sep: u8, quotes: bool }
impl Cells<'_> {
    fn next(&mut self) -> (usize, usize, bool, bool) {
        let b = self.b;
        let from = self.i;
        let mut k = from;
        let mut quoted = false;
        if self.quotes && b.get(from) == Some(&b'"') {
            k += 1;
            loop {
                match memchr::memchr(b'"', &b[k..]) {
                    // It never ends, so it was only a sign, and the same goes for the few that may follow.
                    None => { k = from; self.quotes = false; break; }
                    Some(j) => { k += j + 1; if b.get(k) == Some(&b'"') { k += 1; } else { quoted = true; break; } }
                }
            }
        }
        k += memchr::memchr3(self.sep, b'\n', b'\r', &b[k..]).unwrap_or(b.len() - k);
        let more = b.get(k) == Some(&self.sep);
        self.i = if b.get(k) == Some(&b'\r') && b.get(k + 1) == Some(&b'\n') { k + 2 } else { (k + 1).min(b.len()) };
        (from, k, quoted, more)
    }
}
fn cell(s: &str, quoted: bool) -> (String, bool) {
    // Enough bytes for all the letters that are kept, with every quote written twice.
    let mut end = s.len().min(LETTERS * 8);
    while !s.is_char_boundary(end) { end -= 1; }
    let r = &s[..end];
    let full = if quoted {
        let mut o = String::with_capacity(r.len().min(LETTERS));
        let mut it = r[1..].chars().peekable();
        let mut inside = true;
        while let Some(c) = it.next() { if c == '"' && inside { if it.peek() == Some(&'"') { it.next(); o.push('"'); } else { inside = false; } } else { o.push(c); } }
        o
    } else { r.trim().to_string() };
    match full.char_indices().nth(LETTERS) { Some((k, _)) => (full[..k].to_string(), true), None => (full, end < s.len()) }
}
/// The sign that splits the first rows into the same number of cells most often.
fn guess(t: &str) -> u8 {
    let mut end = t.len().min(64 << 10);
    while !t.is_char_boundary(end) { end -= 1; }
    let whole = end == t.len();
    let b = &t.as_bytes()[..end];
    let mut best = (0.0, b',');
    // Where two do equally well, a comma is more likely part of a number or a sentence.
    for sep in [b'\t', b';', b'|', b','] {
        if memchr::memchr(sep, b).is_none() { continue; }
        let mut p = Cells { b, i: 0, sep, quotes: true };
        let mut n: Vec<usize> = vec![];
        while p.i < b.len() && n.len() < 200 {
            let (a, mut k) = (p.i, 1);
            loop { let (_, _, _, more) = p.next(); if !more { break; } k += 1; }
            // Neither an empty line nor one cut in the middle says anything.
            if !(k == 1 && b[a..p.i].iter().all(u8::is_ascii_whitespace)) && (whole || p.i < b.len()) { n.push(k); }
        }
        if n.is_empty() { n.push(2); }
        let mut s = n.clone();
        s.sort_unstable();
        // The commonest width of more than one.
        let (mut run, mut most, mut wide) = (0, 0, 0);
        for (i, &k) in s.iter().enumerate() { run = if i > 0 && s[i - 1] == k { run + 1 } else { 1 }; if k > 1 && run >= most { most = run; wide = k; } }
        let share = most as f64 / n.len() as f64;
        // A sign that is there once in every line loses against one that makes real columns only when lines differ.
        if wide > 1 && share > best.0 + 0.001 { best = (share, sep); }
    }
    best.1
}
/// How many letters the widest cell of each column has, in the first `first` rows. Fast for some hundred rows.
pub fn widths(t: &Table, first: usize) -> Vec<usize> {
    let mut w = vec![];
    for r in t.rows.iter().take(first) {
        if r.len() > w.len() { w.resize(r.len(), 0); }
        for (i, c) in r.iter().enumerate() { w[i] = w[i].max(c.lines().map(|l| l.chars().count()).max().unwrap_or(0)); }
    }
    w
}
