//! Notes written in Markdown, as blocks that can be drawn. Nothing in them is ever run, loaded or asked for: a
//! picture is only its description and its address, HTML is only the words in it.
use std::collections::HashMap;

/// Words that look the same. `text` may hold line breaks.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Run { pub text: String, pub strong: bool, pub slanted: bool, pub code: bool, pub struck: bool, /** The address as written. It came from a stranger. */ pub link: Option<String> }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark { Dot, Number(u32), Box(bool), /** No mark: goes on with the item above. */ On }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side { Left, Middle, Right }
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// From 1, the largest, to 6.
    Head(u8, Vec<Run>),
    Para(Vec<Run>),
    /// `depth` starts at 0.
    Item { depth: u8, mark: Mark, runs: Vec<Run> },
    /// `depth` starts at 1. Titles and lists in a quote are part of its words.
    Quote(u8, Vec<Run>),
    /// The word after the fence (see `code::tongue`), and the lines.
    Code(String, Vec<String>),
    /// The first row holds the titles. A row may be shorter than the first and is never longer.
    Table { rows: Vec<Vec<Vec<Run>>>, sides: Vec<Side> },
    Rule,
    /// What it shows, and the address as written. Never load it.
    Picture(String, String),
}

/// What comes after this many bytes is left out.
pub const MOST: usize = 1 << 20;
/// Longer paragraphs lose their looks after this, never their words.
const MOST_PARA: usize = 64 << 10;
const MOST_LINK: usize = 2000;
/// All addresses of links together. One link over many small pieces would otherwise be copied without end.
const MOST_LINKS: usize = 8 << 20;
const DEEP: usize = 16;
const COLUMNS: usize = 100;
/// Marks (`*`, `[`) that may be open at the same time.
const OPEN: usize = 32;

/// What the paragraph being read will become.
#[derive(Clone, Copy, PartialEq)]
enum Now { Para, Item(u8, Mark), Quote(u8) }
struct Reader { out: Vec<Block>, refs: HashMap<String, String>, now: Option<Now>, words: String, /** For each depth of a list: how far in, and the number it is at. */ levels: Vec<(usize, Option<u32>)>, room: usize }

/// Reads a whole text. Belongs on a worker: 1 MB takes some 20 ms.
pub fn read(text: &str) -> Vec<Block> {
    let mut end = text.len().min(MOST);
    while !text.is_char_boundary(end) { end -= 1; }
    let lines: Vec<&str> = text[..end].trim_start_matches('\u{feff}').lines().collect();
    let mut r = Reader { out: vec![], refs: HashMap::new(), now: None, words: String::new(), levels: vec![], room: MOST_LINKS };
    for l in &lines { if let Some((k, v)) = named(l) { r.refs.entry(k).or_insert(v); } }
    let mut i = 0;
    // Facts about the note, as many programs put them at the top.
    if lines.first().is_some_and(|l| l.trim_end() == "---") && lines.get(1).is_some_and(|l| l.contains(':')) {
        if let Some(k) = lines.iter().take(200).skip(1).position(|l| l.trim_end() == "---") { r.out.push(Block::Code("yaml".into(), lines[1..=k].iter().map(|l| l.to_string()).collect())); i = k + 2; }
    }
    while i < lines.len() { i = r.line(&lines, i); }
    r.flush();
    r.out
}
/// `[name]: address`
fn named(l: &str) -> Option<(String, String)> {
    let t = l.trim_start().strip_prefix('[')?;
    let (k, v) = t.split_once("]:")?;
    let v = v.split_whitespace().next()?.trim_matches(['<', '>']);
    (!k.is_empty() && !k.starts_with('^') && k.len() < 200 && v.len() <= MOST_LINK).then(|| (k.trim().to_lowercase(), v.to_string()))
}
/// How far in a line starts, with a tab going to the next fourth letter, and the line without that.
fn indent(l: &str) -> (usize, &str) {
    let mut n = 0;
    for (i, c) in l.char_indices() { match c { ' ' => n += 1, '\t' => n += 4 - n % 4, _ => return (n, &l[i..]) } }
    (n, "")
}
fn rule(t: &str) -> bool {
    let c = t.as_bytes()[0];
    matches!(c, b'-' | b'*' | b'_') && t.bytes().all(|x| x == c || x == b' ' || x == b'\t') && t.bytes().filter(|&x| x == c).count() >= 3
}
fn head(t: &str) -> Option<(u8, &str)> {
    let n = t.bytes().take_while(|&c| c == b'#').count();
    let r = &t[n..];
    if n == 0 || n > 6 || !(r.is_empty() || r.starts_with([' ', '\t'])) { return None; }
    let r = r.trim();
    let bare = r.trim_end_matches('#');
    Some((n as u8, if bare.is_empty() || bare.ends_with(' ') { bare.trim_end() } else { r }))
}
/// The mark of a list item, how wide it is, and its words.
fn item(t: &str) -> Option<(Mark, &str)> {
    let b = t.as_bytes();
    let (m, r) = if matches!(b[0], b'-' | b'*' | b'+') { (Mark::Dot, &t[1..]) } else {
        let n = b.iter().take(10).take_while(|c| c.is_ascii_digit()).count();
        if n == 0 || n > 9 || !matches!(b.get(n), Some(b'.' | b')')) { return None; }
        (Mark::Number(t[..n].parse().ok()?), &t[n + 1..])
    };
    if !(r.is_empty() || r.starts_with([' ', '\t'])) { return None; }
    let r = r.trim_start();
    for (w, on) in [("[ ]", false), ("[x]", true), ("[X]", true)] { if let Some(q) = r.strip_prefix(w) { if q.is_empty() || q.starts_with(' ') { return Some((Mark::Box(on), q.trim_start())); } } }
    Some((m, r))
}
fn fence(t: &str) -> Option<(u8, usize, &str)> {
    let c = *t.as_bytes().first()?;
    let n = t.bytes().take_while(|&x| x == c).count();
    (n >= 3 && (c == b'~' || c == b'`' && !t[n..].contains('`'))).then(|| (c, n, t[n..].trim()))
}
/// The cells of one row of a table.
fn cells(t: &str) -> Vec<&str> {
    let t = t.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let (mut out, mut from, mut skip) = (vec![], 0, false);
    for (i, c) in t.bytes().enumerate() {
        if skip { skip = false; continue; }
        match c { b'\\' => skip = true, b'|' => { out.push(t[from..i].trim()); from = i + 1; if out.len() == COLUMNS { return out; } } _ => {} }
    }
    if from < t.len() { out.push(t[from..].trim()); }
    out
}
fn sides(t: &str) -> Option<Vec<Side>> {
    if !t.bytes().all(|c| matches!(c, b'|' | b'-' | b':' | b' ' | b'\t')) || !t.contains('-') { return None; }
    cells(t).into_iter().map(|c| {
        let d = c.trim_matches(':');
        (!d.is_empty() && d.bytes().all(|c| c == b'-')).then(|| match (c.starts_with(':'), c.ends_with(':')) { (true, true) => Side::Middle, (_, true) => Side::Right, _ => Side::Left })
    }).collect()
}
fn starts(t: &str, w: &str) -> bool { t.len() >= w.len() && t.as_bytes()[..w.len()].eq_ignore_ascii_case(w.as_bytes()) }
/// Where `w`, in small letters, is, whatever its capitals.
fn seek(t: &str, w: &str) -> Option<usize> { t.as_bytes().windows(w.len()).position(|x| x.eq_ignore_ascii_case(w.as_bytes())) }

impl Reader {
    /// Reads from line `i` on, and says where to go on.
    fn line(&mut self, all: &[&str], mut i: usize) -> usize {
        let mut l = all[i];
        // What is quoted, and how deep.
        let mut deep = 0;
        while deep < DEEP { let (n, t) = indent(l); match t.strip_prefix('>') { Some(r) if n < 4 => { deep += 1; l = r.strip_prefix(' ').unwrap_or(r); } _ => break } }
        let (n, mut t) = indent(l);
        t = t.trim_end();
        if t.is_empty() { self.flush(); return i + 1; }
        let quoted = matches!(self.now, Some(Now::Quote(d)) if d as usize != deep);
        // The end of a quote may leave out the sign as long as it is the same sentence.
        if quoted && (deep > 0 || item(t).is_some() || head(t).is_some() || rule(t) || fence(t).is_some()) { self.flush(); }
        if deep > 0 && !matches!(self.now, None | Some(Now::Quote(_))) { self.flush(); }
        if deep > 0 { self.levels.clear(); }
        let list = !self.levels.is_empty();
        // Remarks and the insides of scripts are nobody's words.
        for (a, z) in [("<!--", "-->"), ("<script", "</script>"), ("<style", "</style>")] {
            if !starts(t, a) || n >= 4 && !list && self.now.is_none() { continue; }
            let mut r = &t[a.len()..];
            loop {
                if let Some(k) = seek(r, z) { let rest = r[k + z.len()..].trim(); if !rest.is_empty() { self.add(rest, false, if deep > 0 { Now::Quote(deep as u8) } else { Now::Para }); } return i + 1; }
                i += 1;
                match all.get(i) { Some(l) => r = l, None => return i }
            }
        }
        if n < 4 || list {
            if let Some((c, len, word)) = fence(t) {
                self.flush();
                let mut code = vec![];
                i += 1;
                while let Some(&l) = all.get(i) {
                    let mut l = l;
                    let mut d = 0;
                    while d < deep { let Some(r) = l.trim_start().strip_prefix('>') else { break }; d += 1; l = r.strip_prefix(' ').unwrap_or(r); }
                    if d < deep { break; }
                    i += 1;
                    let e = l.trim();
                    if e.len() >= len && e.bytes().all(|x| x == c) { break; }
                    let cut = l.bytes().take(n).take_while(|&c| c == b' ').count();
                    code.push(l[cut..].to_string());
                }
                self.out.push(Block::Code(word.chars().take(100).collect(), code));
                return i;
            }
        }
        if n >= 4 && !list && self.now.is_none() && deep == 0 {
            let mut code = vec![];
            while let Some(l) = all.get(i) {
                let (m, r) = indent(l);
                if !r.trim_end().is_empty() && m < 4 { break; }
                code.push(l.strip_prefix('\t').or_else(|| l.get(4..).filter(|_| l.starts_with("    "))).unwrap_or(r).to_string());
                i += 1;
            }
            while code.last().is_some_and(|l| l.trim().is_empty()) { code.pop(); }
            self.out.push(Block::Code(String::new(), code));
            return i;
        }
        if self.now == Some(Now::Para) && (t.bytes().all(|c| c == b'=') || t.len() > 1 && t.bytes().all(|c| c == b'-')) {
            let w = std::mem::take(&mut self.words);
            self.now = None;
            let runs = self.runs(&w);
            self.out.push(Block::Head(if t.starts_with('=') { 1 } else { 2 }, runs));
            return i + 1;
        }
        if let Some((k, w)) = head(t) {
            self.flush();
            let mut runs = self.runs(w);
            if deep > 0 { for r in &mut runs { r.strong = true; } self.out.push(Block::Quote(deep as u8, runs)); } else { self.levels.clear(); self.out.push(Block::Head(k, runs)); }
            return i + 1;
        }
        if rule(t) { self.flush(); self.levels.clear(); self.out.push(Block::Rule); return i + 1; }
        if deep == 0 && t.contains('|') {
            if let Some(s) = all.get(i + 1).and_then(|l| sides(l)).filter(|s| s.len() == cells(t).len()) {
                self.flush();
                let mut rows = vec![];
                while let Some(l) = all.get(i) {
                    if l.trim().is_empty() || !l.contains('|') && fence(l.trim_start()).is_some() || head(l).is_some() { break; }
                    let row = cells(l).into_iter().take(s.len()).map(|c| self.runs(&c.replace("\\|", "|"))).collect();
                    rows.push(row);
                    i += if rows.len() == 1 { 2 } else { 1 };
                }
                self.out.push(Block::Table { rows, sides: s });
                return i;
            }
        }
        if let Some((mark, w)) = item(t).filter(|m| match self.now { Some(Now::Para) => !m.1.is_empty() && !matches!(m.0, Mark::Number(n) if n != 1), _ => true }) {
            self.flush();
            if deep > 0 {
                let w = match mark { Mark::Number(n) => format!("{n}. {w}"), Mark::Box(b) => format!("{} {w}", if b { "☑" } else { "☐" }), _ => format!("• {w}") };
                self.add(&w, false, Now::Quote(deep as u8));
                self.flush();
                return i + 1;
            }
            // A little further in than the item above is one deeper; people are not exact about it.
            while self.levels.last().is_some_and(|l| l.0 > n) { self.levels.pop(); }
            if self.levels.last().is_none_or(|l| n >= l.0 + 2) && self.levels.len() < DEEP { self.levels.push((n, None)); }
            let d = self.levels.len() - 1;
            let was = self.levels[d].1;
            // The first number counts and the others follow, however they are written.
            let mark = match mark { Mark::Number(x) => Mark::Number(was.map_or(x, |w| w.saturating_add(1))), m => m };
            self.levels[d].1 = if let Mark::Number(x) = mark { Some(x) } else { None };
            self.add(w, false, Now::Item(d as u8, mark));
            return i + 1;
        }
        if self.now.is_none() && deep == 0 && named(t).is_some() { return i + 1; }
        // Two spaces or a slash at the end keep the line break.
        let hard = l.ends_with("  ") || t.ends_with('\\');
        let t = t.strip_suffix('\\').unwrap_or(t);
        if self.now.is_none() {
            if let Some(w) = t.strip_prefix("[!").and_then(|w| w.strip_suffix(']')).filter(|w| deep > 0 && matches!(w.to_ascii_lowercase().as_str(), "note" | "tip" | "important" | "warning" | "caution")) {
                let w = w.to_lowercase();
                self.out.push(Block::Quote(deep as u8, vec![Run { text: w[..1].to_uppercase() + &w[1..], strong: true, ..Default::default() }]));
                return i + 1;
            }
            // After an empty line, only what is further in still belongs to the item.
            while self.levels.last().is_some_and(|l| n < l.0 + 2) { self.levels.pop(); }
        }
        let new = if deep > 0 { Now::Quote(deep as u8) } else if self.levels.is_empty() { Now::Para } else { Now::Item(self.levels.len() as u8 - 1, Mark::On) };
        self.add(t, hard, new);
        i + 1
    }
    fn add(&mut self, t: &str, hard: bool, new: Now) {
        if self.now.is_none() { self.now = Some(new); }
        if !self.words.is_empty() && !self.words.ends_with('\n') { self.words.push(' '); }
        self.words.push_str(t);
        if hard { self.words.push('\n'); }
    }
    fn flush(&mut self) {
        let Some(now) = self.now.take() else { return };
        let w = std::mem::take(&mut self.words);
        let bits = self.bits(&w);
        if now == Now::Para {
            // A line of nothing but pictures.
            if bits.iter().any(|b| b.picture.is_some()) && bits.iter().all(|b| b.picture.is_some() || b.text.trim().is_empty()) {
                for b in bits { if let Some(a) = b.picture { let a = if a.len() <= self.room { self.room -= a.len(); a } else { String::new() }; self.out.push(Block::Picture(b.text, a)); } }
                return;
            }
        }
        let runs = self.join(bits);
        match now {
            Now::Para => if !runs.is_empty() { self.out.push(Block::Para(runs)) },
            Now::Item(depth, mark) => self.out.push(Block::Item { depth, mark, runs }),
            Now::Quote(d) => if !runs.is_empty() { self.out.push(Block::Quote(d, runs)) },
        }
    }
    fn runs(&mut self, s: &str) -> Vec<Run> { let b = self.bits(s); self.join(b) }
    /// Neighbours that look the same become one, and the ends lose their spaces.
    fn join(&mut self, bits: Vec<Bit>) -> Vec<Run> {
        let mut out: Vec<Run> = vec![];
        let mut at = None;
        for b in bits {
            if b.text.is_empty() { continue; }
            let key = (b.look, b.link.as_ref().map(|l| std::rc::Rc::as_ptr(l) as *const u8));
            if at == Some(key) { if let Some(l) = out.last_mut() { l.text.push_str(&b.text); continue; } }
            at = Some(key);
            let link = b.link.filter(|l| l.len() <= self.room).map(|l| { self.room -= l.len(); l.to_string() });
            out.push(Run { text: b.text, strong: b.look & STRONG != 0, slanted: b.look & SLANT != 0, code: b.look & CODE != 0, struck: b.look & STRUCK != 0, link });
        }
        while let Some(f) = out.first_mut() { if f.code { break; } let t = f.text.trim_start(); if t.is_empty() { out.remove(0); } else { if t.len() < f.text.len() { f.text = t.to_string(); } break; } }
        while let Some(f) = out.last_mut() { if f.code { break; } let n = f.text.trim_end().len(); if n == 0 { out.pop(); } else { f.text.truncate(n); break; } }
        out
    }
    /// The pieces of a paragraph with their looks. Every sign is looked at a limited number of times: what was
    /// not found once is not looked for again, and only so many marks may be open.
    fn bits(&self, s: &str) -> Vec<Bit> {
        let mut end = s.len().min(MOST_PARA);
        while !s.is_char_boundary(end) { end -= 1; }
        let (s, rest) = s.split_at(end);
        let b = s.as_bytes();
        let mut p = Pieces { bits: vec![], cur: String::new() };
        // Open `*`, `_`, `~`: piece, sign, how many, whether it could close as well.
        let mut open: Vec<(usize, u8, usize, bool)> = vec![];
        // Open `[`: piece, where its words begin, and whether it is a picture.
        let mut brackets: Vec<(usize, usize, bool)> = vec![];
        let mut dead: Vec<usize> = vec![];
        let mut remark = false;
        let mut i = 0;
        while i < b.len() {
            let c = b[i];
            match c {
                b'\\' if b.get(i + 1).is_some_and(u8::is_ascii_punctuation) => { p.cur.push(b[i + 1] as char); i += 2; }
                b'`' => {
                    let n = b[i..].iter().take_while(|&&c| c == b'`').count();
                    let mut k = i + n;
                    let mut found = None;
                    if !dead.contains(&n) {
                        while let Some(j) = memchr::memchr(b'`', &b[k..]) {
                            let a = k + j;
                            let m = b[a..].iter().take_while(|&&c| c == b'`').count();
                            if m == n { found = Some(a); break; }
                            k = a + m;
                        }
                    }
                    match found {
                        Some(a) => {
                            let w = s[i + n..a].replace('\n', " ");
                            let w = match w.strip_prefix(' ').and_then(|w| w.strip_suffix(' ')) { Some(x) if !x.trim().is_empty() => x.to_string(), _ => w };
                            p.end();
                            p.bits.push(Bit { text: w, look: CODE, ..Default::default() });
                            i = a + n;
                        }
                        None => { if dead.len() < 200 { dead.push(n); } p.cur.push_str(&s[i..i + n]); i += n; }
                    }
                }
                b'*' | b'_' | b'~' => {
                    let mut n = b[i..].iter().take_while(|&&x| x == c).count();
                    let (prev, next) = (s[..i].chars().next_back().unwrap_or(' '), s[i + n..].chars().next().unwrap_or(' '));
                    let from = i;
                    i += n;
                    let punct = |c: char| !c.is_alphanumeric() && !c.is_whitespace();
                    let left = !next.is_whitespace() && (!punct(next) || prev.is_whitespace() || punct(prev));
                    let right = !prev.is_whitespace() && (!punct(prev) || next.is_whitespace() || punct(next));
                    let (opens, shuts) = if c == b'_' { (left && (!right || punct(prev)), right && (!left || punct(next))) } else { (left, right) };
                    if n > 6 || (!opens && !shuts) || (c == b'~' && n > 2) { p.cur.push_str(&s[from..i]); continue; }
                    p.end();
                    while n > 0 && shuts {
                        let Some(k) = open.iter().rposition(|o| o.1 == c && if c == b'~' { o.2 == n } else { !((o.3 || opens) && (o.2 + n) % 3 == 0 && (o.2 % 3 != 0 || n % 3 != 0)) }) else { break };
                        open.truncate(k + 1);
                        let o = &mut open[k];
                        let (use_, look) = if c == b'~' { (n, STRUCK) } else if o.2 >= 2 && n >= 2 { (2, STRONG) } else { (1, SLANT) };
                        for x in &mut p.bits[o.0 + 1..] { x.look |= look; }
                        o.2 -= use_;
                        n -= use_;
                        let left = o.2;
                        p.bits[o.0].text.truncate(left);
                        if left == 0 { open.pop(); }
                    }
                    if n > 0 {
                        p.bits.push(Bit { text: s[from..from + n].to_string(), ..Default::default() });
                        if opens { if open.len() == OPEN { open.remove(0); } open.push((p.bits.len() - 1, c, n, shuts)); }
                    }
                }
                b'!' if b.get(i + 1) == Some(&b'[') => { p.end(); p.bits.push(Bit { text: "![".into(), ..Default::default() }); i += 2; if brackets.len() == OPEN { brackets.remove(0); } brackets.push((p.bits.len() - 1, i, true)); }
                b'[' => { p.end(); p.bits.push(Bit { text: "[".into(), ..Default::default() }); i += 1; if brackets.len() == OPEN { brackets.remove(0); } brackets.push((p.bits.len() - 1, i, false)); }
                b']' => {
                    let here = i;
                    i += 1;
                    let Some((k, from, picture)) = brackets.pop() else { p.cur.push(']'); continue };
                    let words = &s[from..here];
                    let to = if b.get(i) == Some(&b'(') { address(&s[i..]).map(|(a, n)| (a, i + n)) } else { None }.or_else(|| {
                        let (name, e) = match b.get(i) { Some(b'[') => { let e = b[i + 1..].iter().take(200).position(|&c| c == b']')?; (&s[i + 1..i + 1 + e], i + e + 2) } _ => (words, i) };
                        let name = if name.is_empty() { words } else { name };
                        if name.len() > 200 { return None; }
                        self.refs.get(&name.trim().to_lowercase()).map(|a| (a.clone(), e))
                    });
                    let Some((to, e)) = to else { p.cur.push(']'); continue };
                    p.end();
                    i = e;
                    open.retain(|o| o.0 < k);
                    if picture {
                        let alt: String = p.bits.drain(k..).skip(1).map(|b| b.text).collect();
                        p.bits.push(Bit { text: alt, picture: Some(to), ..Default::default() });
                    } else {
                        p.bits[k].text.clear();
                        let to: std::rc::Rc<str> = to.into();
                        for x in &mut p.bits[k + 1..] { x.link = Some(to.clone()); }
                        // No link lies in another one.
                        brackets.retain(|b| b.2);
                    }
                }
                b'<' => {
                    match tag(&s[i..], &mut remark) {
                        Some((n, what)) => {
                            i += n;
                            match what {
                                Tag::Link(a) => p.link(a),
                                Tag::Words(w) => p.cur.push_str(&w),
                                Tag::Break(c) => { let last = p.cur.chars().next_back().or_else(|| p.bits.last().and_then(|b| b.text.chars().next_back())); if last.is_some_and(|c| c != '\n') { while p.cur.ends_with(' ') { p.cur.pop(); } p.cur.push(c); if b.get(i) == Some(&b' ') { i += 1; } } }
                                Tag::Nothing => {}
                            }
                        }
                        None => { p.cur.push('<'); i += 1; }
                    }
                }
                b'&' => match entity(&s[i..]) { Some((c, n)) => { p.cur.push(c); i += n; } None => { p.cur.push('&'); i += 1; } },
                b'h' if (s[i..].starts_with("https://") || s[i..].starts_with("http://")) && !s[..i].chars().next_back().is_some_and(char::is_alphanumeric) && brackets.is_empty() => { let a = bare(&s[i..]); i += a.len(); p.link(a); }
                _ => {
                    let from = i;
                    i += 1;
                    while i < b.len() && !matches!(b[i], b'\\' | b'`' | b'*' | b'_' | b'~' | b'!' | b'[' | b']' | b'<' | b'&' | b'h') { i += 1; }
                    let w = &s[from..i];
                    if w.bytes().any(|c| c < b' ' && c != b'\n') { p.cur.extend(w.chars().map(|c| if c < ' ' && c != '\n' { ' ' } else { c })); } else { p.cur.push_str(w); }
                }
            }
        }
        p.cur.push_str(rest);
        p.end();
        p.bits
    }
}
const STRONG: u8 = 1;
const SLANT: u8 = 2;
const CODE: u8 = 4;
const STRUCK: u8 = 8;
#[derive(Default)]
struct Bit { text: String, look: u8, link: Option<std::rc::Rc<str>>, picture: Option<String> }
struct Pieces { bits: Vec<Bit>, cur: String }
impl Pieces {
    fn end(&mut self) { if !self.cur.is_empty() { self.bits.push(Bit { text: std::mem::take(&mut self.cur), ..Default::default() }); } }
    fn link(&mut self, a: &str) { self.end(); self.bits.push(Bit { text: a.to_string(), link: Some(a.into()), ..Default::default() }); }
}
/// `(address "title")`, and how long all of it is.
fn address(s: &str) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let mut i = 1;
    let space = |mut i: usize| { while matches!(b.get(i), Some(b' ' | b'\n')) { i += 1 } i };
    i = space(i);
    let from = i;
    let a;
    if b.get(i) == Some(&b'<') {
        while !matches!(b.get(i + 1)?, b'>' | b'<' | b'\n') { i += 1; if i > MOST_LINK { return None; } }
        if b[i + 1] != b'>' { return None; }
        a = &s[from + 1..i + 1];
        i += 2;
    } else {
        let mut deep = 0;
        loop {
            match b.get(i)? { b' ' | b'\n' | b'<' => break, b'(' => { deep += 1; if deep > 8 { return None; } } b')' => { if deep == 0 { break; } deep -= 1; } b'\\' => i += 1, _ => {} }
            i += 1;
            if i > MOST_LINK { return None; }
        }
        a = s.get(from..i)?;
    }
    i = space(i);
    if let Some(&q) = b.get(i).filter(|c| matches!(c, b'"' | b'\'')) { i += 1 + b[i + 1..].iter().take(MOST_LINK).position(|&c| c == q)?; i = space(i + 1); }
    (b.get(i) == Some(&b')')).then(|| (a.to_string(), i + 1))
}
/// An address in the middle of a sentence, without the dot or bracket after it.
fn bare(s: &str) -> &str {
    let mut n = s.bytes().take(MOST_LINK).take_while(|c| !c.is_ascii_whitespace() && !matches!(c, b'<' | b'>' | b'"' | b'`' | b'|')).count();
    while !s.is_char_boundary(n) { n -= 1; }
    let mut more = s[..n].bytes().filter(|&c| c == b')').count() as i32 - s[..n].bytes().filter(|&c| c == b'(').count() as i32;
    while n > 0 {
        match s.as_bytes()[n - 1] { b')' if more > 0 => more -= 1, b'.' | b',' | b':' | b';' | b'!' | b'?' | b'\'' | b'*' | b'_' | b'~' | b']' => {} _ => break }
        n -= 1;
    }
    &s[..n]
}
enum Tag<'a> { Link(&'a str), Words(String), Break(char), Nothing }
/// Something in `<...>`: how long it is, and what is left of it. `open`: a remark began that never ends.
fn tag<'a>(s: &'a str, open: &mut bool) -> Option<(usize, Tag<'a>)> {
    if s.starts_with("<!--") {
        if *open { return None; }
        let end = s.find("-->").map(|k| (k + 3, Tag::Nothing));
        *open = end.is_none();
        return end;
    }
    let b = s.as_bytes();
    let first = *b.get(1)?;
    if !(first.is_ascii_alphabetic() || matches!(first, b'/' | b'!' | b'?')) { return None; }
    let (mut i, mut q) = (1, 0u8);
    loop {
        let c = *b.get(i)?;
        if q != 0 { if c == q { q = 0; } } else if (c == b'"' || c == b'\'') && b[i - 1] == b'=' { q = c; } else if c == b'>' { break; } else if c == b'<' { return None; }
        i += 1;
        if i > 4 * MOST_LINK { return None; }
    }
    let t = &s[1..i];
    if !t.contains(char::is_whitespace) && (starts(t, "http://") || starts(t, "https://") || t.contains('@') && t.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'@' | b'.' | b'-' | b'_' | b'+'))) { return Some((i + 1, Tag::Link(t))); }
    let name = t.trim_start_matches('/');
    let name = name[..name.bytes().take_while(u8::is_ascii_alphanumeric).count()].to_ascii_lowercase();
    // `Vec<String>` and `<your name>` are words, not tags.
    if !matches!(first, b'!' | b'?') && (!HTML.split(' ').any(|h| h == name) || !matches!(t.trim_start_matches('/').as_bytes().get(name.len()), None | Some(b' ' | b'\n' | b'/'))) { return None; }
    Some((i + 1, match name.as_str() {
        "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "summary" | "details" | "table" | "ul" | "ol" | "pre" | "blockquote" | "hr" => Tag::Break('\n'),
        "td" | "th" => Tag::Break(' '),
        // What a picture shows is words as well.
        "img" => seek(t, "alt=").and_then(|k| { let r = &t[k + 4..]; let q = r.chars().next().filter(|c| matches!(c, '"' | '\''))?; r[1..].split(q).next().map(|w| Tag::Words(w.to_string())) }).unwrap_or(Tag::Nothing),
        _ => Tag::Nothing,
    }))
}
const HTML: &str = "a abbr address article aside audio b bdi bdo big blockquote body br button caption center cite code col colgroup dd del details dfn div dl dt em embed fieldset figcaption figure font footer form g h1 h2 h3 h4 h5 h6 head header hr html i iframe img input ins kbd label legend li link main map mark meta nav noscript object ol optgroup option p param path picture pre q rp rt ruby s samp script section select small source span strike strong style sub summary sup svg table tbody td template textarea tfoot th thead time title tr track tt u ul var video wbr";
fn entity(s: &str) -> Option<(char, usize)> {
    let n = s.bytes().take(12).position(|c| c == b';')?;
    let w = &s[1..n];
    let c = if let Some(d) = w.strip_prefix('#') {
        let v = match d.strip_prefix(['x', 'X']) { Some(h) => u32::from_str_radix(h, 16), None => d.parse() }.ok()?;
        char::from_u32(v).filter(|c| !c.is_control())?
    } else {
        match w { "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', "nbsp" => '\u{a0}', "copy" => '©', "reg" => '®', "trade" => '™', "hellip" => '…', "mdash" => '\u{2014}', "ndash" => '\u{2013}', "lsquo" => '‘', "rsquo" => '’', "ldquo" => '“', "rdquo" => '”', "bull" => '•', "middot" => '·', "times" => '×', "deg" => '°', "larr" => '←', "rarr" => '→', "uarr" => '↑', "darr" => '↓', "check" => '✓', "euro" => '€', _ => return None }
    };
    Some((c, n + 1))
}
