//! The inside of a file, beside the list: what is read for it, how it is shown, and what can be done there.
use crate::app::*;
use crate::gfx::*;
use crate::lang::tr;
use crate::pdf::Pdf;
use crate::play::Player;
use crate::prefs::{blend, contrast, Theme};
use crate::shell;
use crate::view::V;
use crate::work::Job;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;
use tide_core::code::{self, Lang};
use tide_core::dir::{self, size_words, Item};
use tide_core::kind::{ext, Kind};
use tide_core::notes::{self, Block, Mark, Run};
use tide_core::pack::{self, Entry, Pack};
use tide_core::pics::{self, Facts};
use tide_core::{table::{self, Table}, Sorted};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

/// The words of a file, as a worker read them.
#[derive(Default)]
pub struct Page { pub lines: Vec<String>, /// For each line, how many bytes are what. Empty for plain words.
    pub inks: Vec<Vec<(usize, code::Ink)>>, /// Only for notes.
    pub blocks: Vec<Block>, /// Only for tables.
    pub table: Option<Table> }
pub enum Look { Picture(Pixels, Option<Facts>), Moving(Vec<(Pixels, u32)>, Option<Facts>), Text(Page), Folder(Vec<Item>, usize), Pack(Vec<Entry>), Pdf(Arc<Pdf>), Media(Option<Pixels>), /// It could not be read, and why.
    Sorry(String, Option<Pixels>), Nothing }
pub enum Seen { Wait, Picture(ID2D1Bitmap1), Moving(Vec<(ID2D1Bitmap1, u32)>, Instant), Text(Page), Folder(Vec<Item>, usize), Pack(Vec<Entry>), Pdf(Arc<Pdf>), Media(Option<ID2D1Bitmap1>, Option<Player>), Sorry(String, Option<ID2D1Bitmap1>), Nothing }

const LINES: usize = 20_000;
static NEVER: AtomicBool = AtomicBool::new(false);
/// Reads what there is to see of a file. For a worker.
pub fn fetch(p: &Path, k: Kind, px: i32) -> Look {
    use std::io::Read;
    // Looking at a link must not call the computer it leads to. Opening it may.
    if dir::leads_out(p) && !p.to_string_lossy().starts_with(r"\\") { return Look::Nothing; }
    if k == Kind::Folder {
        let Ok(mut v) = dir::list(p) else { return Look::Nothing };
        v.retain(|i| !i.hidden);
        dir::sort(&mut v, dir::Sort::Name);
        let n = v.len();
        v.truncate(60);
        return Look::Folder(v, n);
    }
    let picture = || shell::picture(p, px, true);
    // Reading a file that lies online would fetch it.
    if dir::online(p) { return picture().map_or(Look::Nothing, |p| Look::Picture(p, None)); }
    let e = ext(&p.to_string_lossy()).to_lowercase();
    let sorry = |t: String| Look::Sorry(t, picture());
    match e.as_str() {
        "xlsx" | "xlsm" | "ods" => return match tide_core::sheet::read(p, 0) { Ok(g) => Look::Text(Page { table: Some(g), ..Default::default() }), Err(t) => sorry(t) },
        "pdf" => return match Pdf::open(p) { Ok(d) => Look::Pdf(Arc::new(d)), Err(t) => sorry(t) },
        n if pack::opens(&format!("x.{n}")) => return match Pack::open(p) { Ok(z) => Look::Pack(z.entries().to_vec()), Err(t) => sorry(t) },
        _ => {}
    }
    if matches!(k, Kind::Video | Kind::Audio) { return Look::Media(if k == Kind::Video { picture() } else { None }); }
    if k == Kind::Picture {
        let f = pics::facts(p);
        if f.as_ref().is_some_and(|f| f.frames) { let v = crate::pics_win::frames(p, 160 << 20, &NEVER); if v.len() > 1 { return Look::Moving(v, f); } }
        return picture().map_or(Look::Nothing, |p| Look::Picture(p, f));
    }
    let texty = matches!(k, Kind::Code | Kind::Data | Kind::Log | Kind::Other) || matches!(e.as_str(), "txt" | "md" | "csv" | "tsv" | "html" | "htm" | "svg" | "url" | "bat" | "cmd");
    if texty {
        let most: usize = if matches!(e.as_str(), "csv" | "tsv") { 16 << 20 } else { 2 << 20 };
        let mut b = Vec::new();
        if std::fs::File::open(p).and_then(|f| f.take(most as u64).read_to_end(&mut b)).is_ok() && !b.is_empty() && table::texty(&b) {
            let mut cut = b.len() == most;
            if matches!(e.as_str(), "csv" | "tsv") { let mut t = table::csv(&b); t.cut |= cut; if t.rows.iter().any(|r| r.len() > 1) { return Look::Text(Page { table: Some(t), ..Default::default() }); } }
            let t = table::words(&b);
            let mut lines: Vec<String> = vec![];
            for (i, l) in t.trim_start_matches('\u{feff}').lines().enumerate() {
                if i == LINES { cut = true; break; }
                let l = l.replace('\t', "    ");
                match l.char_indices().nth(20_000) { Some((at, _)) => { cut = true; lines.push(format!("{}…", &l[..at])) } None => lines.push(l) }
            }
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let lang = Lang::of(&name);
            let mut inks = vec![];
            if lang != Lang::Plain { let mut s = Default::default(); for l in &lines { let (v, n) = code::colour(lang, l, s); s = n; inks.push(v); } }
            let blocks = if lang == Lang::Md { notes::read(&t) } else { vec![] };
            if cut { for l in [String::new(), tr("The file goes on. Open it to see the rest.").into_owned()] { if !inks.is_empty() { inks.push(vec![(l.len(), code::Ink::Plain)]); } lines.push(l); } }
            return Look::Text(Page { lines, inks, blocks, table: None });
        }
    }
    picture().map_or(Look::Nothing, |p| Look::Picture(p, None))
}

/// One piece of text on the page: a line, a part of a long line, or a paragraph.
#[derive(Clone, Default)]
pub struct Para { pub text: String, inks: Vec<Ink>, font: Option<Font>, k: f32, x: f32, pub y: f32, h: f32, w: Option<f32>, /// It goes on from the one before, so no line break lies between them.
    joined: bool, sign: Option<String>, bar: u8, back: bool, links: Vec<(u32, u32, String)>, rule: bool }
type At = (usize, u32);
/// One folder of an archive in order, and what all of it unpacks to: bytes and files.
pub struct Held { rows: Vec<(String, Option<usize>, bool, u64)>, bytes: u64, files: u64 }
/// How far one is with reading the file that is shown.
#[derive(Default)]
pub struct Read {
    pub key: (PathBuf, u32, u32, bool, u32), pub paras: Vec<Para>, rich: HashMap<usize, Rich>, tall: f32,
    pub sel: Option<(At, At)>, pub find: Option<Edit>, found: Vec<(usize, u32, u32)>, pub at: usize, asked: String,
    pub y: Spring, pub room: f32, pub x: f32, wide: f32,
    pub cell: Option<(usize, usize)>, cols: Vec<f32>, nums: Vec<bool>,
    /// The folder inside an archive, and what is chosen there.
    pub inner: String, rows: Option<Rc<Held>>, pub picked: BTreeSet<usize>,
    pub page: u32, pages: HashMap<u32, (u32, ID2D1Bitmap1)>, asks: Option<(u32, u32)>, turn: f32,
    /// A place in the film the slider was put on, until the film is there.
    pub facts: Option<Facts>,
}
/// Things that can be pointed at inside the preview.
#[derive(Clone, Debug, PartialEq)]
pub enum Peek { Text, Cell(usize, usize), Row(usize), Dir(String), Sheet(usize), Side }

fn units(s: &str) -> u32 { s.encode_utf16().count() as u32 }
fn slice(s: &str, from: u32, to: u32) -> String { let u: Vec<u16> = s.encode_utf16().skip(from as usize).take(to.saturating_sub(from) as usize).collect(); String::from_utf16_lossy(&u) }
/// The colours of code, taken from the theme's own light or dark and made readable on it.
fn inks(th: &Theme) -> [Col; 8] {
    let back = blend(th.tint.0, th.well.0, th.well.1.min(1.0));
    let c = if th.light { [0x8a3fa0, 0x1f5f9e, 0x3d7a2a, 0x9a5b10, 0, 0, 0x12756a] } else { [0xd2a8e8, 0x8fc7e8, 0xa9cf8f, 0xe8b880, 0, 0, 0x7fd0c0] };
    let ok = |c: u32| Col((0..=20).map(|n| blend(c, th.text.0, n as f32 / 20.0)).find(|c| contrast(*c, back) >= 4.6).unwrap_or(th.text.0), 1.0);
    [th.text.a(0.92), ok(c[0]), ok(c[1]), ok(c[2]), ok(c[3]), Col(blend(th.text.0, back, 0.38), 1.0), th.text.a(0.75), ok(c[6])]
}
/// Breaks a line where a word ends, or in the middle of a word that is too long, and says where each piece begins.
/// Letters of the Far East are twice as wide.
fn fold(l: &str, cols: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let (mut from, mut w, mut gap) = (0, 0, None::<(usize, usize)>);
    for (at, c) in l.char_indices() {
        let n = if (c as u32) >= 0x1100 { 2 } else { 1 };
        if w + n > cols && at > from {
            // Up to the last space, unless that is far back.
            let cut = gap.filter(|g| (g.0 - from) * 2 > at - from).map_or((at, 0), |g| (g.0, w - g.1));
            out.push((from, cut.0));
            (from, w, gap) = (cut.0, cut.1, None);
        }
        w += n;
        if c == ' ' { gap = Some((at + 1, w)); }
    }
    out.push((from, l.len()));
    out
}
fn lined(p: &Page, k: f32, cols: usize, col: &[Col; 8]) -> Vec<Para> {
    let h = 19.0 * k;
    let mut out = vec![];
    let mut y = 0.0;
    for (n, l) in p.lines.iter().enumerate() {
        for (i, (a, b)) in fold(l, cols).into_iter().enumerate() {
            let mut ink = vec![];
            if let Some(v) = p.inks.get(n) {
                let mut at = 0;
                for (len, what) in v {
                    let (s, e) = (at.max(a), (at + len).min(b));
                    at += len;
                    if e > s && *what != code::Ink::Plain && l.is_char_boundary(s) && l.is_char_boundary(e) { ink.push(Ink { from: units(&l[a..s]), len: units(&l[s..e]), col: Some(col[*what as usize]), slant: *what == code::Ink::Note, ..Default::default() }) }
                    if at >= b { break; }
                }
            }
            out.push(Para { text: l[a..b].into(), inks: ink, font: Some(Font::Mono), k, y, h, joined: i > 0, ..Default::default() });
            y += h;
        }
    }
    out
}
/// Notes, set like a page.
fn noted(g: &Gfx, b: &[Block], k: f32, wide: f32, th: &Theme, col: &[Col; 8], rich: &mut HashMap<usize, Rich>) -> Vec<Para> {
    let mut out: Vec<Para> = vec![];
    let mut y = 0.0;
    let runs = |v: &[Run], bold: bool| {
        let (mut t, mut ink, mut links) = (String::new(), vec![], vec![]);
        for r in v {
            let (from, len) = (units(&t), units(&r.text));
            t.push_str(&r.text);
            ink.push(Ink { from, len, col: if r.link.is_some() { Some(th.accent) } else if r.code { Some(col[3]) } else { None }, bold: bold || r.strong, slant: r.slanted, under: r.link.is_some(), struck: r.struck, mono: r.code });
            if let Some(l) = &r.link { links.push((from, len, l.clone())) }
        }
        (t, ink, links)
    };
    let mut put = |mut p: Para, gap: f32, y: &mut f32| {
        *y += gap * k;
        p.y = *y;
        p.w = p.w.or(Some((wide - p.x).max(60.0)));
        if !p.rule { if let Some(r) = g.rich(&p.text, p.font.unwrap_or(Font::Text), p.k, p.w, &p.inks) { p.h = r.h; rich.insert(out.len(), r); } } else { p.h = 2.0; }
        *y += p.h;
        out.push(p);
    };
    for (n, b) in b.iter().enumerate() {
        if n > 2500 { put(Para { text: tr("The file goes on. Open it to see the rest.").into_owned(), k, ..Default::default() }, 14.0, &mut y); break; }
        let first = if n == 0 { 0.0 } else { 1.0 };
        match b {
            Block::Head(l, r) => { let (text, inks, links) = runs(r, true); let s = [1.75, 1.45, 1.22, 1.08, 1.0, 0.95][(*l as usize - 1).min(5)]; put(Para { text, inks, links, k: k * s, ..Default::default() }, 20.0 * first, &mut y); if *l < 3 { put(Para { rule: true, ..Default::default() }, 5.0, &mut y); } }
            Block::Para(r) => { let (text, inks, links) = runs(r, false); put(Para { text, inks, links, k, ..Default::default() }, 11.0 * first, &mut y) }
            Block::Item { depth, mark, runs: r } => { let (text, inks, links) = runs(r, false); let sign = match mark { Mark::Dot => "\u{2022}".into(), Mark::Number(n) => format!("{n}."), Mark::Box(on) => if *on { "\u{2713}" } else { "\u{25CB}" }.into(), Mark::On => String::new() }; put(Para { text, inks, links, k, x: (26.0 + *depth as f32 * 22.0) * k, sign: Some(sign), ..Default::default() }, 5.0 * first, &mut y) }
            Block::Quote(d, r) => { let (text, inks, links) = runs(r, false); put(Para { text, inks, links, k, x: 16.0 * *d as f32 * k, bar: *d, ..Default::default() }, 9.0 * first, &mut y) }
            Block::Code(w, lines) => { let (lang, mut s) = (code::tongue(w), Default::default()); y += 10.0 * k; for l in lines.iter().take(4000) { let (v, n) = code::colour(lang, l, s); s = n; let mut at = 0; let ink = v.into_iter().map(|(len, w)| { let i = Ink { from: units(&l[..at]), len: units(&l[at..at + len]), col: Some(col[w as usize]), ..Default::default() }; at += len; i }).collect(); put(Para { text: l.clone(), inks: ink, font: Some(Font::Mono), k, x: 12.0 * k, back: true, ..Default::default() }, 0.0, &mut y); } y += 8.0 * k; }
            Block::Table { rows, sides } => {
                let cells: Vec<Vec<String>> = rows.iter().take(400).map(|r| r.iter().map(|c| c.iter().map(|r| r.text.as_str()).collect::<String>().replace('\n', " ")).collect()).collect();
                let mut w: Vec<usize> = vec![];
                for r in &cells { for (i, c) in r.iter().enumerate() { let n = c.chars().count().min(46); if i == w.len() { w.push(n) } else { w[i] = w[i].max(n) } } }
                y += 10.0 * k;
                for (n, r) in cells.iter().enumerate() {
                    let t = r.iter().enumerate().map(|(i, c)| { let c: String = if c.chars().count() > 46 { c.chars().take(45).collect::<String>() + "\u{2026}" } else { c.clone() }; let n = w[i]; match sides.get(i) { Some(notes::Side::Right) => format!("{c:>n$}"), Some(notes::Side::Middle) => format!("{c:^n$}"), _ => format!("{c:<n$}") } }).collect::<Vec<_>>().join("    ");
                    let u = units(&t);
                    put(Para { text: t, inks: vec![Ink { from: 0, len: u, bold: n == 0, ..Default::default() }], font: Some(Font::Mono), k, x: 12.0 * k, w: Some(20_000.0), back: true, ..Default::default() }, 0.0, &mut y);
                    if n == 0 { put(Para { rule: true, ..Default::default() }, 2.0, &mut y); y += 3.0 * k; }
                }
                y += 8.0 * k;
            }
            Block::Rule => put(Para { rule: true, ..Default::default() }, 14.0, &mut y),
            Block::Picture(alt, at) => put(Para { text: format!("[{}: {}]", tr("Picture"), if alt.is_empty() { at } else { alt }), inks: vec![Ink { from: 0, len: 100_000, col: Some(th.dim), slant: true, ..Default::default() }], k, ..Default::default() }, 10.0 * first, &mut y),
        }
    }
    out
}

impl Read {
    /// The card has forgotten every picture.
    pub fn anew(&mut self) { self.pages.clear(); self.asks = None; }
    /// Keeps a page. Only so many: large ones take more room than small ones, and the ones furthest from here go first.
    fn leaf(&mut self, page: u32, want: u32, b: ID2D1Bitmap1) {
        self.pages.insert(page, (want, b));
        let dots = |p: &HashMap<u32, (u32, ID2D1Bitmap1)>| p.values().map(|p| { let s = unsafe { p.1.GetPixelSize() }; s.width as u64 * s.height as u64 }).sum::<u64>();
        while self.pages.len() > 1 && dots(&self.pages) > 40_000_000 { let Some(far) = self.pages.keys().copied().max_by_key(|k| k.abs_diff(self.page)) else { return }; self.pages.remove(&far); }
    }
    pub fn fresh(&mut self) { let find = self.find.take(); *self = Read { find, ..Default::default() }; }
    /// The place in the text under this point of the page.
    fn spot(&self, x: f32, y: f32) -> Option<At> {
        if self.paras.is_empty() { return None; }
        let i = self.paras.partition_point(|p| p.y <= y).saturating_sub(1);
        let p = &self.paras[i];
        Some((i, self.rich.get(&i).map_or(0, |r| r.at(x - p.x, (y - p.y).clamp(0.0, p.h - 0.5)))))
    }
    pub fn span(&self) -> Option<(At, At)> { self.sel.map(|(a, b)| if a <= b { (a, b) } else { (b, a) }).filter(|(a, b)| a != b) }
    /// The words that are marked.
    pub fn chosen(&self) -> Option<String> {
        let (a, b) = self.span()?;
        let mut t = String::new();
        for i in a.0..=b.0.min(self.paras.len().saturating_sub(1)) {
            let p = &self.paras[i];
            if i > a.0 && !p.joined { t += "\r\n"; }
            t += &slice(&p.text, if i == a.0 { a.1 } else { 0 }, if i == b.0 { b.1 } else { u32::MAX });
        }
        Some(t).filter(|t| !t.is_empty())
    }
    pub fn all(&mut self) { if let Some(p) = self.paras.last() { self.sel = Some(((0, 0), (self.paras.len() - 1, units(&p.text)))) } }
    fn word(&mut self, at: At) {
        let u: Vec<u16> = self.paras[at.0].text.encode_utf16().collect();
        let ok = |c: u16| char::from_u32(c as u32).is_none_or(|c| c.is_alphanumeric() || c == '_');
        let i = (at.1 as usize).min(u.len().saturating_sub(1));
        if u.is_empty() { return; }
        let (mut a, mut b) = (i, i);
        while a > 0 && ok(u[a - 1]) && ok(u[i]) { a -= 1 }
        while b < u.len() && ok(u[b]) { b += 1 }
        self.sel = Some(((at.0, a as u32), (at.0, b.max(i + 1) as u32)));
    }
    /// Marks every place with these words, also across a line that was folded.
    fn look_for(&mut self, q: &str) {
        self.asked = q.into();
        self.found.clear();
        self.at = 0;
        let low = |s: &str| -> Vec<char> { s.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect() };
        let want = low(q);
        if want.is_empty() { return; }
        let mut i = 0;
        while i < self.paras.len() && self.found.len() < 5000 {
            let mut end = i + 1;
            while end < self.paras.len() && self.paras[end].joined { end += 1 }
            let whole: Vec<char> = self.paras[i..end].iter().flat_map(|p| p.text.chars()).map(|c| c.to_lowercase().next().unwrap_or(c)).collect();
            if whole.len() >= want.len() {
                // Where each letter stands: which piece, and how far in it.
                let mut place: Option<Vec<At>> = None;
                let mut n = 0;
                while n + want.len() <= whole.len() {
                    if whole[n] != want[0] || whole[n..n + want.len()] != want[..] { n += 1; continue; }
                    let pl = place.get_or_insert_with(|| self.paras[i..end].iter().enumerate().flat_map(|(k, p)| { let mut u = 0; p.text.chars().map(move |c| { let r = (i + k, u); u += c.len_utf16() as u32; r }).collect::<Vec<_>>() }).collect());
                    let (a, b) = (pl[n], pl[n + want.len() - 1]);
                    if a.0 == b.0 { self.found.push((a.0, a.1, b.1 + 1 - a.1)) } else { self.found.push((a.0, a.1, units(&self.paras[a.0].text) - a.1)) }
                    n += want.len();
                }
            }
            i = end;
        }
    }
    fn show(&mut self, para: usize, high: f32) { if let Some(p) = self.paras.get(para) { if p.y < self.y.to || p.y + p.h > self.y.to + high { self.y.to = (p.y - high * 0.35).clamp(0.0, self.room) } } }
}

/// What a file inside an archive's folder is: its number in the list, or only a folder that others lie in.
pub fn inside(v: &[Entry], at: &str) -> Vec<(String, Option<usize>, bool, u64)> {
    let mut dirs: std::collections::BTreeMap<String, (Option<usize>, u64)> = Default::default();
    let mut files = vec![];
    for (i, e) in v.iter().enumerate() {
        let Some(r) = (if at.is_empty() { Some(e.name.as_str()) } else { e.name.strip_prefix(at).and_then(|r| r.strip_prefix('\\')) }) else { continue };
        if r.is_empty() { continue; }
        match r.split_once('\\') { Some((d, _)) => { let x = dirs.entry(d.into()).or_default(); x.1 += e.size } None if e.dir => { dirs.entry(r.into()).or_default().0 = Some(i) } None => files.push((r.to_string(), Some(i), false, e.size)) }
    }
    files.order(&mut |a, b| dir::natural(&a.0, &b.0));
    let mut d: Vec<_> = dirs.into_iter().map(|(n, (i, s))| (n, i, true, s)).collect();
    d.order(&mut |a, b| dir::natural(&a.0, &b.0));
    d.into_iter().chain(files).collect()
}

impl App {
    /// What a worker found for the file that is looked at.
    pub fn looked(&mut self, p: PathBuf, l: Look) {
        let same = self.read_of.as_ref() == Some(&p);
        let Some(g) = &self.g else { return };
        let pic = |x: Pixels| g.bitmap(&x).ok();
        if !same { self.read.fresh(); self.read_of = Some(p.clone()); }
        if let Look::Picture(_, Some(f)) | Look::Moving(_, Some(f)) = &l { self.read.facts = Some(f.clone()) }
        // Rows worked out from what was here before point into a list that is gone.
        self.read.rows = None;
        self.read.picked.clear();
        let s = match l {
            Look::Picture(x, _) => pic(x).map_or(Seen::Nothing, Seen::Picture),
            Look::Moving(v, _) => { let v: Vec<_> = v.into_iter().filter_map(|(x, ms)| Some((pic(x)?, ms.max(20)))).collect(); if v.is_empty() { Seen::Nothing } else { Seen::Moving(v, Instant::now()) } }
            Look::Text(t) => Seen::Text(t),
            Look::Folder(v, n) => Seen::Folder(v, n),
            Look::Pack(v) => Seen::Pack(v),
            Look::Pdf(d) => Seen::Pdf(d),
            // A film that plays goes on when only its picture is fetched again.
            Look::Media(x) => { let was = match self.look.take() { Some((_, Seen::Media(_, p))) => p, _ => None }; Seen::Media(x.and_then(pic), was) }
            Look::Sorry(t, x) => Seen::Sorry(t, x.and_then(pic)),
            Look::Nothing => Seen::Nothing,
        };
        self.read.key = Default::default();
        self.read.pages.clear();
        self.read.asks = None;
        self.look = Some((p, s));
    }
    pub fn player(&self) -> Option<&Player> { match &self.look { Some((_, Seen::Media(_, p))) => p.as_ref(), _ => None } }
    /// Whether words can be found, marked and copied in what is shown.
    /// Whether what is typed goes to the find bar of the preview: it is in sight and the search bar was not asked for since.
    pub fn finding(&self) -> bool { self.read.find.is_some() && !self.field && (self.peeking || self.big) && self.wordy() }
    pub fn wordy(&self) -> bool { matches!(&self.look, Some((_, Seen::Text(p))) if p.table.is_none() || self.prefs.plain) }
    pub fn play(&mut self) {
        let (hwnd, loud) = (self.hwnd, self.prefs.loud / 100.0);
        let Some(g) = &self.g else { return };
        let mut wrong = None;
        if let Some((p, Seen::Media(_, pl))) = &mut self.look {
            match pl {
                Some(x) => { let s = x.state(); if s.wrong.is_some() { *pl = None; } else if s.playing { x.pause() } else { if s.ended { x.seek(0.0) } x.play() } }
                None => {
                    let wake = Box::new(move || if hwnd != 0 { unsafe { use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*}; let _ = PostMessageW(Some(HWND(hwnd as _)), WM_APP + 1, WPARAM(0), LPARAM(0)); } });
                    // Without a window this is a check, and a check makes no sound.
                    match if hwnd == 0 { Player::silent(p, g.device(), wake) } else { Player::open(p, g.device(), wake) } { Ok(x) => { x.loud(loud); x.play(); *pl = Some(x) } Err(e) => wrong = Some(e) }
                }
            }
        }
        if let Some(e) = wrong { self.say(&e) }
    }
    /// Quiet at once: the window goes away or something else is looked at.
    pub fn hush(&mut self) { if let Some(p) = self.player() { p.pause() } }
    pub fn peek(&mut self, p: Peek, double: bool) {
        match p {
            Peek::Text | Peek::Side => {}
            Peek::Cell(r, c) => self.read.cell = Some((r, c)),
            Peek::Row(i) => { if double { self.take_out(vec![i]) } else { self.read.picked = BTreeSet::from([i]) } }
            Peek::Dir(d) => { self.read.inner = d; self.read.rows = None; self.read.picked.clear(); self.read.y = Spring::default() }
            Peek::Sheet(n) => if let Some((p, _)) = &self.look { let p = p.clone(); let q = p.clone(); self.work.later(move |_| tide_core::sheet::read(&p, n), move |a, r| match r { Ok(g) => { if a.look.as_ref().is_some_and(|l| l.0 == q) { a.look = Some((q, Seen::Text(Page { table: Some(g), ..Default::default() }))); a.read.key = Default::default(); a.read.cell = None; (a.read.y, a.read.x) = (Spring::default(), 0.0); } } Err(e) => a.say(&e) }) }
        }
    }
    /// Single files out of an archive, put beside it.
    pub fn take_out(&mut self, v: Vec<usize>) {
        let Some((p, Seen::Pack(all))) = &self.look else { return };
        if v.iter().any(|i| all.get(*i).is_some_and(|e| e.locked)) { return self.say("That is locked with a password. Open the archive with the program it was made with"); }
        let (p, Some(into)) = (p.clone(), p.parent().map(Path::to_path_buf)) else { return };
        let hwnd = self.hwnd;
        self.work.later(move |_| {
            let stop = AtomicBool::new(false);
            let flow = shell::going(hwnd, format!("Taking {} out", if v.len() == 1 { "a file".to_string() } else { format!("{} files", v.len()) }), true);
            pack::unpack(&p, &into, Some(&v), &|a, b| { flow.at(a, b); if flow.stopped() { stop.store(true, std::sync::atomic::Ordering::SeqCst) } }, &stop)
        }, |a, r| match r { Ok(p) => a.work.push(Job::Op(shell::Op::Made(vec![p]))), Err(e) => a.say(&e) });
    }
    /// What is shown of the file that is looked at, in words, for checks.
    pub fn look_words(&self) -> String {
        let f = self.read.facts.as_ref().map(|f| format!(" {f:?}")).unwrap_or_default();
        match self.look.as_ref().map(|l| &l.1) {
            None => "none".into(),
            Some(s) => match s {
                Seen::Wait => "wait".into(), Seen::Nothing => "nothing".into(), Seen::Sorry(w, _) => format!("sorry {w}"),
                Seen::Picture(b) => format!("picture {:?}{f}", unsafe { b.GetPixelSize() }.width),
                Seen::Moving(v, _) => format!("moving {}{f}", v.len()),
                Seen::Text(p) => format!("text {} lines, {} coloured, {} blocks, table {:?}, found {} at {}, chosen {:?}, down {:.0}", p.lines.len(), p.inks.iter().filter(|i| !i.is_empty()).count(), p.blocks.len(), p.table.as_ref().map(|t| (t.rows.len(), t.sheet.clone(), t.sheets.clone())), self.read.found.len(), self.read.at, self.read.chosen(), self.read.y.to),
                Seen::Folder(v, n) => format!("folder {} of {n}", v.len()), Seen::Pack(v) => format!("pack {:?}", v.iter().map(|e| e.name.clone()).collect::<Vec<_>>()),
                Seen::Pdf(d) => format!("pdf page {} of {}", self.read.page + 1, d.pages()),
                Seen::Media(_, p) => format!("media {:?}", p.as_ref().map(|p| { let s = p.state(); (s.ready, s.playing, (s.at * 10.0) as i64, (s.long * 10.0) as i64) })),
            },
        }
    }
    pub fn leaf(&mut self, by: i32) {
        let Some((_, Seen::Pdf(d))) = &self.look else { return };
        let n = d.pages().max(1);
        let to = (self.read.page as i64 + by as i64).clamp(0, n as i64 - 1) as u32;
        if to != self.read.page { self.read.page = to; if self.near.0 > 1.0 { self.near.2 = if by > 0 { 0.0 } else { 1.0 } } self.read.turn = 0.0; }
    }
    /// The next place the words were found at, or the one before.
    pub fn find_next(&mut self, back: bool) {
        let n = self.read.found.len();
        if n == 0 { return; }
        self.read.at = if back { (self.read.at + n - 1) % n } else { (self.read.at + 1) % n };
        let (p, h) = (self.read.found[self.read.at].0, self.look_at.h);
        self.read.show(p, h);
    }
    /// Keys that belong to the preview while it is in use. True when the key was one of them.
    pub fn read_key(&mut self, k: u16, ctrl: bool, shift: bool) -> bool {
        let some = self.read.span().is_some();
        if let (true, Some(e)) = (self.finding(), &mut self.read.find) {
            match k {
                0x1B => { self.read.find = None; self.read.found.clear(); self.read.asked.clear(); return true }
                0x0D | 0x72 => { self.find_next(shift); return true }
                0x56 if ctrl => { if let Some(t) = shell::clip_text(None) { e.put(t.lines().next().unwrap_or("")) } return true }
                0x43 if ctrl && some => {}
                _ => if e.key(k, ctrl, shift) || k == 0x20 { return true },
            }
        }
        if !(self.peeking || self.big) { return false; }
        let high = self.look_at.h;
        match (&self.look, k) {
            (Some((_, Seen::Text(p))), 0x43) if ctrl && !shift => {
                let t = match (&p.table, self.read.cell) { (Some(t), Some((r, c))) if !self.prefs.plain => t.rows.get(r).and_then(|r| r.get(c)).cloned(), _ => self.read.chosen() };
                let Some(t) = t else { return false };
                if shell::clip_text(Some(&t)).is_some() { self.say("Copied") } else { self.say("The clipboard is busy, try again") }
                true
            }
            (Some((_, Seen::Text(p))), 0x25..=0x28) if p.table.is_some() && self.read.cell.is_some() && !ctrl => {
                let t = p.table.as_ref().unwrap();
                let (r, c) = self.read.cell.unwrap();
                let (r, c) = match k { 0x25 => (r, c.saturating_sub(1)), 0x27 => (r, c + 1), 0x26 => (r.saturating_sub(1), c), _ => (r + 1, c) };
                let r = r.min(t.rows.len().saturating_sub(1));
                self.read.cell = Some((r, c.min(self.read.cols.len().saturating_sub(1))));
                let y = r.saturating_sub(1) as f32 * LINE;
                if y < self.read.y.to { self.read.y.to = y } else if y + LINE * 3.0 > self.read.y.to + high { self.read.y.to = y + LINE * 3.0 - high }
                let x: f32 = self.read.cols.iter().take(c).sum();
                let w = self.read.cols.get(c).copied().unwrap_or(0.0);
                if x < self.read.x { self.read.x = x } else if x + w > self.read.x + self.look_at.w - 24.0 { self.read.x = x + w - self.look_at.w + 24.0 }
                true
            }
            (Some((_, Seen::Text(_))), 0x41) if ctrl && self.peeking => { self.read.all(); true }
            (Some((_, Seen::Text(_))), 0x26 | 0x28 | 0x21 | 0x22 | 0x24 | 0x23) if (self.peeking || self.big && matches!(k, 0x21 | 0x22)) && !ctrl => { let d = match k { 0x26 => -57.0, 0x28 => 57.0, 0x21 => -high * 0.9, 0x22 => high * 0.9, 0x24 => -1e9, _ => 1e9 }; self.read.y.to = (self.read.y.to + d).clamp(0.0, self.read.room); true }
            (Some((_, Seen::Pdf(_))), 0x25 | 0x27 | 0x21 | 0x22 | 0x24 | 0x23) if !ctrl => { self.leaf(match k { 0x25 | 0x21 => -1, 0x27 | 0x22 => 1, 0x24 => -1_000_000, _ => 1_000_000 }); true }
            (Some((_, Seen::Media(_, Some(p)))), 0x25 | 0x27) if !ctrl => { let s = p.state(); p.seek((s.at + if k == 0x25 { -5.0 } else { 5.0 }).clamp(0.0, s.long.max(0.0))); true }
            _ => false,
        }
    }
    /// The wheel over the preview.
    pub fn read_wheel(&mut self, d: f32, ctrl: bool, shift: bool) {
        let (x, y) = self.mouse;
        let zoom = |a: &mut App| {
            // Closer to what the pointer is on.
            let (r, k) = (a.look_at, a.near.0);
            let n = (k * 1.25f32.powf(d)).clamp(1.0, 24.0);
            let (px, py) = ((x - r.x) / r.w - 0.5, (y - r.y) / r.h - 0.5);
            let hold = |c: f32, p: f32| (c + p / k - p / n).clamp(0.0, 1.0);
            a.near = if n <= 1.001 { (1.0, 0.5, 0.5) } else { (n, hold(a.near.1, px), hold(a.near.2, py)) }
        };
        match &self.look {
            Some((_, Seen::Text(_))) if ctrl => { let v = self.prefs.print * 1.1f32.powf(d); self.set("print", &v.to_string(), true) }
            Some((_, Seen::Text(p))) if shift && p.table.is_some() => self.read.x = (self.read.x - d * 90.0).clamp(0.0, (self.read.wide - self.look_at.w).max(0.0)),
            Some((_, Seen::Text(_) | Seen::Pack(_))) => self.read.y.to = (self.read.y.to - d * 66.0).clamp(0.0, self.read.room),
            Some((_, Seen::Picture(_) | Seen::Moving(..))) => zoom(self),
            Some((_, Seen::Pdf(_))) if ctrl => zoom(self),
            Some((_, Seen::Pdf(_))) => {
                // Down the page first, when it is larger than the pane, and then to the next one.
                let k = self.near.0;
                if k > 1.0 { let to = self.near.2 - d * 0.12 / k * 2.0; if (0.0..=1.0).contains(&to) { self.near.2 = to; return; } self.near.2 = to.clamp(0.0, 1.0); }
                self.read.turn += d;
                if self.read.turn.abs() >= 1.0 { let by = if self.read.turn > 0.0 { -1 } else { 1 }; self.leaf(by); self.read.turn = 0.0; }
            }
            _ => {}
        }
    }
    /// The button went down on the words: they are marked from here on.
    pub fn read_down(&mut self, x: f32, y: f32) { let r = self.look_at; if let Some(at) = self.read.spot(x - r.x - 14.0, y - r.y - 12.0 + self.read.y.x) { self.read.sel = Some((at, at)); } }
    pub fn read_drag(&mut self, x: f32, y: f32) {
        let r = self.look_at;
        if y < r.y { self.read.y.to = (self.read.y.to - 24.0).max(0.0) } else if y > r.bottom() { self.read.y.to = (self.read.y.to + 24.0).min(self.read.room) }
        if let (Some(at), Some(s)) = (self.read.spot(x - r.x - 14.0, y.clamp(r.y, r.bottom()) - r.y - 12.0 + self.read.y.x), &mut self.read.sel) { s.1 = at }
    }
    /// Let go without moving: a link is followed, everything else only takes the marks away.
    pub fn read_up(&mut self) {
        let Some((a, b)) = self.read.sel else { return };
        if a != b { return; }
        self.read.sel = None;
        let l = self.read.paras.get(a.0).and_then(|p| p.links.iter().find(|l| a.1 >= l.0 && a.1 < l.0 + l.1)).map(|l| l.2.clone());
        if let Some(l) = l { self.link(&l) }
    }
    pub fn read_word(&mut self, x: f32, y: f32) { let r = self.look_at; if let Some(at) = self.read.spot(x - r.x - 14.0, y - r.y - 12.0 + self.read.y.x) { self.read.word(at) } }
}
const LINE: f32 = 28.0;

/// A small line of buttons laid over the bottom of the preview.
fn strip(v: &mut V, area: Rect, w: f32) -> Rect {
    let b = rect(area.x + (area.w - w).max(0.0) / 2.0, area.bottom() - 46.0, w.min(area.w), 38.0);
    v.g.fill(b, 12.0, Col(0x0a0c0d, 0.82));
    v.on(b, Act::Nothing);
    b
}
const ON_DARK: Col = Col(0xf0eee8, 1.0);
fn dark(v: &mut V, r: Rect, glyph: &str, tip: &str, act: Act, able: bool) {
    let over = able && v.over(r);
    if over { v.g.fill(r, 9.0, Col(0xffffff, 0.16)); }
    v.g.text(glyph, Font::Glyph, r, Side::Mid, ON_DARK.a(if able { 1.0 } else { 0.35 }));
    if able { v.named(r, act, &tr(tip)); }
    v.tip(r, tip, "");
}
fn clock(s: f64) -> String { let s = s.max(0.0) as u64; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }

pub fn draw(a: &mut App, v: &mut V, area: Rect, it: &Item) {
    a.look_at = area;
    // Taken out while it is drawn, so that both can be used.
    let Some((path, mut seen)) = a.look.take() else { return };
    if path != it.path { a.look = Some((path, seen)); return; }
    let g = v.g;
    g.clip(area, || match &mut seen {
        Seen::Picture(b) => zoomed(a, v, b, area),
        Seen::Moving(f, since) => {
            let all: u32 = f.iter().map(|f| f.1).sum();
            let mut at = if a.prefs.feel == "none" { 0 } else { (since.elapsed().as_millis() % all.max(1) as u128) as u32 };
            let b = f.iter().find(|f| { let hit = at < f.1; if !hit { at -= f.1 } hit }).or(f.last());
            if let Some((b, ms)) = b { if a.prefs.feel != "none" { a.soon(ms - at.min(*ms)); } zoomed(a, v, b, area) }
        }
        Seen::Text(p) => if let (Some(t), false) = (&p.table, a.prefs.plain) { grid(a, v, t, area) } else { page(a, v, p, area) },
        Seen::Folder(f, n) => {
            if f.is_empty() { v.put("Empty folder", Font::Text, area, Side::Mid, v.d); }
            let fits = (area.h / 30.0) as usize;
            for (i, c) in f.iter().take(fits.saturating_sub(1)).enumerate() {
                let y = area.y + i as f32 * 30.0;
                if let Some(b) = a.icon(c, 48, false) { g.picture(&b, rect(area.x + 4.0, y + 5.0, 20.0, 20.0), 0.0, true, false, 1.0); }
                g.text(&c.name, Font::Text, rect(area.x + 34.0, y, area.w - 40.0, 30.0), Side::Left, v.t.a(0.9));
            }
            let left = n.saturating_sub(fits.saturating_sub(1).min(f.len()));
            if left > 0 { v.put(&format!("{left} more"), Font::Small, rect(area.x + 34.0, area.bottom() - 30.0, area.w, 30.0), Side::Left, v.d); }
        }
        Seen::Pack(e) => packed(a, v, e, area),
        Seen::Pdf(d) => book(a, v, d, area),
        Seen::Media(b, p) => film(a, v, b.as_ref(), p.as_ref(), area, it),
        Seen::Sorry(t, b) => { if let Some(b) = b { g.picture(b, rect(area.x, area.y, area.w, area.h - 40.0), 10.0, false, false, 1.0); } v.put(t, Font::Small, rect(area.x, area.bottom() - 36.0, area.w, 30.0), Side::Mid, v.d); }
        Seen::Nothing => if let Some(b) = a.icon(it, 256, false) { g.picture(&b, rect(area.x, area.y + area.h * 0.2, area.w, (area.h * 0.5).min(150.0)), 0.0, true, false, 1.0); },
        Seen::Wait => {}
    });
    a.look = Some((path, seen));
}
fn zoomed(a: &mut App, v: &mut V, b: &ID2D1Bitmap1, area: Rect) {
    let near = a.near;
    if near.0 <= 1.0 { v.g.picture(b, area, 10.0, false, false, 1.0); return; }
    let (w, h) = (area.w * near.0, area.h * near.0);
    v.g.picture(b, rect(area.x + area.w / 2.0 - w * near.1, area.y + area.h / 2.0 - h * near.2, w, h), 0.0, true, false, 1.0);
    v.on(area, Act::Pan);
    let t = tr(&format!("{:.0} %, wheel to change, two clicks for all of it", near.0 * 100.0)).into_owned();
    let b = rect(area.x + 10.0, area.bottom() - 38.0, v.g.width(&t, Font::Small) + 24.0, 28.0);
    v.g.fill(b, 9.0, Col(0x0a0c0d, 0.78));
    v.g.text(&t, Font::Small, b, Side::Mid, ON_DARK);
}
/// Words: plain, in colours, or set as notes.
fn page(a: &mut App, v: &mut V, p: &Page, area: Rect) {
    let g = v.g;
    let th = a.theme.clone();
    g.fill(area, 12.0, v.well);
    let k = a.prefs.print / 100.0;
    let set = !p.blocks.is_empty() && !a.prefs.plain;
    // While an edge is dragged, a long text is set again only now and then.
    let wide = (area.w / 8.0).floor() * 8.0;
    let key = (a.read_of.clone().unwrap_or_default(), wide as u32, (k * 1000.0) as u32, set, th.text.0 ^ th.accent.0.rotate_left(7) ^ th.tint.0.rotate_left(13));
    if a.read.key != key || a.read.paras.is_empty() {
        let col = inks(&th);
        let r = &mut a.read;
        r.rich.clear();
        r.sel = None;
        let old = if r.key.0 == key.0 && r.tall > 0.0 { r.y.x / r.tall } else { 0.0 };
        r.paras = if set { let mut rich = std::mem::take(&mut r.rich); let v = noted(g, &p.blocks, k, wide - 34.0, &th, &col, &mut rich); r.rich = rich; v } else {
            // Long lines go on below: a letter often is one line for each paragraph.
            let one = g.width("0000000000", Font::Mono) / 10.0 * k;
            lined(p, k, (((wide - 30.0) / one.max(1.0)) as usize).max(8), &col)
        };
        r.tall = r.paras.last().map_or(0.0, |p| p.y + p.h);
        let new = key.0 != r.key.0;
        r.key = key;
        r.y = Spring::at(if new { r.y.to } else { old * r.tall });
        r.asked.clear();
    }
    let bar = a.read.find.is_some();
    a.read.room = (a.read.tall + 28.0 + if bar { 46.0 } else { 0.0 } - area.h).max(0.0);
    if let Some(t) = a.read.find.as_ref().map(|e| e.text()) { if t != a.read.asked { a.read.look_for(&t); if let Some(f) = a.read.found.first().map(|f| f.0) { a.read.show(f, area.h - 60.0) } } }
    a.read.y.to = a.read.y.to.clamp(0.0, a.read.room);
    let s = a.read.y.x.clamp(0.0, a.read.room);
    let (ox, oy) = (area.x + 14.0, area.y + 12.0 - s);
    v.on(area, Act::Peek(Peek::Text));
    let r = &mut a.read;
    let span = r.span();
    if r.rich.len() > 1500 && !set { r.rich.clear(); }
    let from = r.paras.partition_point(|p| p.y + p.h < s - 12.0);
    for i in from..r.paras.len() {
        let p = &r.paras[i];
        if p.y > s + area.h { break; }
        let (x, y) = (ox + p.x, oy + p.y);
        if p.rule { g.fill(rect(ox, y, area.w - 28.0, 1.0), 0.0, v.d.a(0.35)); continue; }
        if p.back { g.fill(rect(ox, y, area.w - 28.0, p.h + 0.6), 0.0, v.t.a(0.05)); }
        for n in 0..p.bar { g.fill(rect(ox + n as f32 * 16.0 * k, y - 3.0, 3.0, p.h + 6.0), 1.5, v.acc.a(0.6)); }
        if !r.rich.contains_key(&i) { if let Some(x) = g.rich(&p.text, p.font.unwrap_or(Font::Text), p.k, p.w, &p.inks) { r.rich.insert(i, x); } }
        let Some(l) = r.rich.get(&i) else { continue };
        if let Some((a, b)) = span { if i >= a.0 && i <= b.0 { let f = if i == a.0 { a.1 } else { 0 }; let t = if i == b.0 { b.1 } else { units(&p.text).max(1) }; for m in l.marks(f, t.saturating_sub(f)) { g.fill(rect(x + m.x, y + m.y, m.w.max(3.0), m.h), 2.0, v.acc.a(0.35)); } } }
        if !r.found.is_empty() { let at = r.found.partition_point(|f| f.0 < i); for (n, f) in r.found.iter().enumerate().skip(at).take_while(|f| f.1.0 == i) { for m in l.marks(f.1, f.2) { let b = rect(x + m.x - 1.0, y + m.y, m.w + 2.0, m.h); g.fill(b, 3.0, Col(0xf2c14e, if n == r.at { 0.75 } else { 0.32 })); } } }
        if let Some(s) = &p.sign { g.text(s, Font::Text, rect(x - 24.0 * k, y, 20.0 * k, 19.0 * k), Side::Right, v.d); }
        let low = if p.font == Some(Font::Mono) && !set { (p.h - l.h) / 2.0 } else { 0.0 };
        g.draw_rich(l, x, y + low, v.t.a(0.9));
        if !v.pressed { for (f, n, _) in &p.links { for m in l.marks(*f, *n) { let b = rect(x + m.x, y + m.y, m.w, m.h); if v.over(b) { v.hand = true; } } } }
    }
    if r.room > 0.0 { let h = (area.h * area.h / (r.tall + 28.0)).max(28.0); g.fill(rect(area.right() - 6.0, area.y + (area.h - h) * s / r.room, 3.0, h), 1.5, v.d.a(0.45)); }
    if bar { finder(a, v, area) }
}
fn finder(a: &mut App, v: &mut V, area: Rect) {
    let b = rect(area.right() - 330.0f32.min(area.w - 16.0) - 8.0, area.bottom() - 48.0, 330.0f32.min(area.w - 16.0), 40.0);
    v.g.fill(b, 12.0, Col(a.theme.tint.0, 1.0));
    v.g.line(b, 12.0, v.acc);
    v.on(b, Act::Nothing);
    let n = a.read.found.len();
    let Some(e) = &a.read.find else { return };
    let t = if e.s.is_empty() { String::new() } else if n == 0 { tr("None").into_owned() } else { format!("{} / {n}{}", a.read.at + 1, if n >= 5000 { "+" } else { "" }) };
    if e.s.is_empty() { v.put("Find in this file", Font::Text, rect(b.x + 18.0, b.y, 160.0, b.h), Side::Left, v.d); }
    let w = v.g.width(&t, Font::Small);
    v.edit(e, rect(b.x + 14.0, b.y, b.w - 140.0 - w, b.h), Font::Text);
    v.g.text(&t, Font::Small, rect(b.right() - 116.0 - w, b.y, w, b.h), Side::Right, v.d);
    v.small(rect(b.right() - 108.0, b.y + 4.0, 32.0, 32.0), "\u{E70E}", "The one before", Act::Cmd("found-before"), n > 0);
    v.small(rect(b.right() - 74.0, b.y + 4.0, 32.0, 32.0), "\u{E70D}", "The next one", Act::Cmd("found-next"), n > 0);
    v.small(rect(b.right() - 40.0, b.y + 4.0, 32.0, 32.0), "\u{E711}", "Close", Act::Cmd("found-close"), true);
}
/// A spreadsheet: the first row stays, and the rest goes both ways.
fn grid(a: &mut App, v: &mut V, t: &Table, area: Rect) {
    let g = v.g;
    g.fill(area, 12.0, v.well);
    if a.read.cols.is_empty() || a.read.key.0 != a.read_of.clone().unwrap_or_default() {
        let heads: Vec<f32> = t.rows.first().into_iter().flatten().map(|h| g.width(h.lines().next().unwrap_or(""), Font::Strong) + 22.0).collect();
        a.read.cols = table::widths(t, 300).into_iter().enumerate().map(|(i, n)| (n as f32 * 7.4 + 24.0).max(heads.get(i).copied().unwrap_or(0.0)).clamp(46.0, 340.0)).collect();
        // A column stands to the right when what is in it are amounts; its heading goes along.
        let amount = |s: &str| { let s = s.trim_start_matches(['-', '+', '$', '\u{20ac}', '\u{a3}']).trim(); s.starts_with(|c: char| c.is_ascii_digit()) && !s.chars().any(|c| matches!(c, '-' | '/' | ':') || c.is_alphabetic() && c != 'e' && c != 'E') };
        a.read.nums = (0..a.read.cols.len()).map(|c| { let v: Vec<&String> = t.rows.iter().skip(1).take(200).filter_map(|r| r.get(c)).filter(|s| !s.is_empty()).collect(); !v.is_empty() && v.iter().filter(|s| amount(s)).count() * 10 >= v.len() * 8 }).collect();
        a.read.key.0 = a.read_of.clone().unwrap_or_default();
    }
    let foot = if t.sheets.len() > 1 { 40.0 } else { 0.0 };
    let body = rect(area.x, area.y + LINE + 4.0, area.w, area.h - LINE - 4.0 - foot);
    let nw = 14.0 + g.width(&t.rows.len().to_string(), Font::Small);
    let wide: f32 = a.read.cols.iter().sum::<f32>() + nw;
    a.read.wide = wide + 20.0;
    a.read.x = a.read.x.clamp(0.0, (a.read.wide - area.w).max(0.0));
    let tall = t.rows.len().saturating_sub(1) as f32 * LINE + if t.cut { LINE * 1.5 } else { 6.0 };
    a.read.room = (tall - body.h).max(0.0);
    a.read.y.to = a.read.y.to.clamp(0.0, a.read.room);
    let s = a.read.y.x.clamp(0.0, a.read.room);
    let ox = area.x + nw - a.read.x;
    let line = |v: &mut V, n: usize, y: f32, head: bool, clip: Rect| {
        let mut x = ox;
        let empty = vec![];
        let r = t.rows.get(n).unwrap_or(&empty);
        for (c, w) in a.read.cols.iter().enumerate() {
            if x > area.right() { break; }
            if x + w > area.x + nw {
                let b = rect(x, y, *w, LINE);
                let text = r.get(c).map(|s| s.lines().next().unwrap_or("")).unwrap_or("");
                let num = a.read.nums.get(c).copied().unwrap_or(false);
                if a.read.cell == Some((n, c)) { g.fill(b, 5.0, v.acc.a(0.22)); g.line(b, 5.0, v.acc); }
                g.text(text, if head { Font::Strong } else { Font::Small }, b.pad(9.0, 0.0), if num { Side::Right } else { Side::Left }, if head { v.t } else { v.t.a(0.88) });
                v.named(b.clip(&clip), Act::Peek(Peek::Cell(n, c)), &format!("{}{}: {text}", col_name(c), n + 1));
            }
            x += w;
        }
    };
    v.on(area, Act::Peek(Peek::Side));
    let first = (s / LINE) as usize;
    g.clip(body, || {
        for n in first..(first + (body.h / LINE) as usize + 2).min(t.rows.len().saturating_sub(1)) {
            let y = body.y + n as f32 * LINE - s;
            if n % 2 == 1 { g.fill(rect(area.x, y, area.w, LINE), 0.0, v.t.a(0.035)); }
            line(v, n + 1, y, false, body);
            g.fill(rect(area.x, y, nw - 4.0, LINE), 0.0, v.well.a(1.0));
            g.text(&(n + 2).to_string(), Font::Small, rect(area.x, y, nw - 8.0, LINE), Side::Right, v.d.a(0.6));
        }
        if t.cut { v.put("The file goes on. Open it to see the rest.", Font::Small, rect(area.x + 14.0, body.y + tall - LINE * 1.4 - s, area.w, LINE), Side::Left, v.d); }
    });
    let head = rect(area.x, area.y + 2.0, area.w, LINE);
    g.clip(head, || line(v, 0, head.y, true, head));
    g.fill(rect(area.x + 6.0, head.bottom() + 1.0, area.w - 12.0, 1.0), 0.0, v.d.a(0.4));
    if a.read.room > 0.0 { let h = (body.h * body.h / tall).max(28.0); g.fill(rect(area.right() - 5.0, body.y + (body.h - h) * s / a.read.room, 3.0, h), 1.5, v.d.a(0.45)); }
    if a.read.wide > area.w { let w = (area.w * area.w / a.read.wide).max(28.0); g.fill(rect(area.x + (area.w - w) * a.read.x / (a.read.wide - area.w), body.bottom() - 4.0, w, 3.0), 1.5, v.d.a(0.45)); }
    if foot > 0.0 {
        let mut x = area.x + 8.0;
        for (n, s) in t.sheets.iter().enumerate() { let w = g.width(s, Font::Small) + 24.0; if x + w > area.right() - 8.0 { break; } let b = rect(x, area.bottom() - 35.0, w, 28.0); let on = *s == t.sheet; if on || v.over(b) { g.fill(b, 9.0, v.s.a(if on { 1.3 } else { 0.8 })); } g.text(s, Font::Small, b, Side::Mid, if on { v.t } else { v.d }); v.named(b, Act::Peek(Peek::Sheet(n)), s); x += w + 2.0; }
    }
}
/// "A", "Z", "AA": the way a spreadsheet counts its columns.
fn col_name(mut n: usize) -> String { let mut s = String::new(); loop { s.insert(0, (b'A' + (n % 26) as u8) as char); if n < 26 { return s } n = n / 26 - 1 } }
fn packed(a: &mut App, v: &mut V, e: &[Entry], area: Rect) {
    let g = v.g;
    let held = a.read.rows.get_or_insert_with(|| Rc::new(Held { rows: inside(e, &a.read.inner), bytes: e.iter().map(|e| e.size).sum(), files: e.iter().filter(|e| !e.dir).count() as u64 })).clone();
    let rows = &held.rows;
    let head = rect(area.x, area.y, area.w, 30.0);
    let up = !a.read.inner.is_empty();
    if up { let to = a.read.inner.rsplit_once('\\').map_or(String::new(), |x| x.0.into()); v.small(rect(head.x, head.y, 30.0, 30.0), "\u{E74A}", "Up", Act::Peek(Peek::Dir(to)), true); }
    let t = if up { a.read.inner.clone() } else { tr(&if held.files == 1 { format!("1 file, {} unpacked", size_words(held.bytes)) } else { format!("{} files, {} unpacked", crate::view::thousands(held.files), size_words(held.bytes)) }).into_owned() };
    g.text(&t, Font::Small, rect(head.x + if up { 36.0 } else { 4.0 }, head.y, head.w - 40.0, 30.0), Side::Left, v.d);
    let body = rect(area.x, area.y + 34.0, area.w, area.h - 34.0);
    a.read.room = (rows.len() as f32 * 30.0 - body.h).max(0.0);
    a.read.y.to = a.read.y.to.clamp(0.0, a.read.room);
    let s = a.read.y.x.clamp(0.0, a.read.room);
    g.clip(body, || for (k, (name, i, dir, size)) in rows.iter().enumerate().skip((s / 30.0) as usize).take((body.h / 30.0) as usize + 2) {
        let b = rect(body.x, body.y + k as f32 * 30.0 - s, body.w, 30.0);
        let on = i.is_some_and(|i| a.read.picked.contains(&i));
        if on || v.over(b) { g.fill(b, 9.0, v.s.a(if on { 1.25 } else { 0.6 })); }
        let fake = Item { name: name.clone(), path: PathBuf::from(format!("C:\\x\\{name}")), dir: *dir, hidden: false, size: *size, time: 0, landed: 0, kind: if *dir { Kind::Folder } else { tide_core::kind::of(name) }, note: String::new() };
        // Only the picture for its kind: the file itself is not there.
        if let Some(p) = a.icon(&Item { kind: if *dir { Kind::Folder } else { Kind::Other }, ..fake }, 48, false) { g.picture(&p, rect(b.x + 8.0, b.y + 5.0, 20.0, 20.0), 0.0, true, false, 1.0); }
        let locked = i.and_then(|i| e.get(i)).is_some_and(|e| e.locked);
        let w = g.text(&if locked { tr("locked").into_owned() } else { size_words(*size) }, Font::Small, rect(b.right() - 90.0, b.y, 80.0, 30.0), Side::Right, v.d);
        g.text(name, Font::Text, rect(b.x + 36.0, b.y, b.w - 60.0 - w, 30.0), Side::Left, v.t.a(0.92));
        let full = if a.read.inner.is_empty() { name.clone() } else { format!("{}\\{name}", a.read.inner) };
        v.named(b.clip(&body), if *dir { Act::Peek(Peek::Dir(full)) } else { Act::Peek(Peek::Row(i.unwrap_or(0))) }, name);
    });
    if rows.is_empty() { v.put("Nothing in it", Font::Text, body, Side::Mid, v.d); }
}
fn book(a: &mut App, v: &mut V, d: &Arc<Pdf>, area: Rect) {
    let g = v.g;
    let n = d.pages();
    let page = a.read.page.min(n.saturating_sub(1));
    let near = a.near;
    let (pw, ph) = d.size(page);
    let k = (area.w / pw).min(area.h / ph);
    let (w, h) = (pw * k * near.0, ph * k * near.0);
    // As sharp as the glass can show, in steps, so that every turn of the wheel does not ask for a new one.
    let want = ((w * g.scale / 256.0).ceil() as u32 * 256).clamp(256, 6144);
    let have = a.read.pages.get(&page).map(|p| p.0);
    if have.is_none_or(|h| h < want) && a.read.asks != Some((page, want)) {
        a.read.asks = Some((page, want));
        let (d, of) = (d.clone(), a.read_of.clone());
        a.work.later(move |_| d.draw(page, want), move |a, r| {
            if a.read_of != of { return; }
            match r { Ok(p) => if let Some(b) = a.g.as_ref().and_then(|g| g.bitmap(&p).ok()) { a.read.leaf(page, want, b); }, Err(e) => a.say(&e) }
        });
    }
    let r = rect(area.x + area.w / 2.0 - w * near.1.clamp(0.0, 1.0), area.y + area.h / 2.0 - h * near.2.clamp(0.0, 1.0), w, h);
    let r = if near.0 <= 1.0 { rect(area.x + (area.w - w) / 2.0, area.y + (area.h - h) / 2.0, w, h) } else { r };
    if let Some((_, b)) = a.read.pages.get(&page) { g.picture(b, r, if near.0 <= 1.0 { 6.0 } else { 0.0 }, true, false, 1.0); } else { g.fill(r, 6.0, Col(0xffffff, 0.92)); }
    if near.0 > 1.0 { v.on(area, Act::Pan); }
    if n > 1 {
        let t = tr(&format!("{} of {n}", page + 1)).into_owned();
        let tw = g.width(&t, Font::Small) + 20.0;
        let b = strip(v, area, tw + 84.0);
        dark(v, rect(b.x + 4.0, b.y + 3.0, 34.0, 32.0), "\u{E76B}", "The page before", Act::Cmd("page-before"), page > 0);
        g.text(&t, Font::Small, rect(b.x + 40.0, b.y, tw, b.h), Side::Mid, ON_DARK);
        dark(v, rect(b.right() - 38.0, b.y + 3.0, 34.0, 32.0), "\u{E76C}", "The next page", Act::Cmd("page-next"), page + 1 < n);
    }
}
fn film(a: &mut App, v: &mut V, thumb: Option<&ID2D1Bitmap1>, p: Option<&Player>, area: Rect, it: &Item) {
    let g = v.g;
    let st = p.map(|p| p.state()).unwrap_or_default();
    let shown = p.filter(|_| st.has_picture).and_then(|p| p.frame(g.context()));
    let pic = shown.as_ref().or(thumb);
    let at = match pic {
        Some(b) => g.picture(b, area, 10.0, true, false, 1.0),
        None => { if let Some(b) = a.icon(it, 256, false) { g.picture(&b, rect(area.x, area.y + area.h * 0.2, area.w, (area.h * 0.4).min(130.0)), 0.0, true, false, 1.0); } area }
    };
    if let Some(w) = &st.wrong { let b = strip(v, area, area.w.min(520.0)); v.put(w, Font::Small, b.pad(12.0, 0.0), Side::Mid, ON_DARK); return; }
    if p.is_none() {
        // It never begins by itself.
        let c = rect(at.x + at.w / 2.0 - 34.0, at.y + at.h / 2.0 - 34.0, 68.0, 68.0);
        g.fill(c, 34.0, Col(0x0a0c0d, if v.over(c) { 0.92 } else { 0.72 }));
        g.scaled("\u{E768}", Font::Glyph, rect(c.x + 23.0, c.y + 18.0, 40.0, 32.0), 1.7, ON_DARK);
        v.named(c, Act::Cmd("play"), &tr("Play"));
        v.tip(c, "Play", "");
        return;
    };
    if st.playing { a.soon(16); } else if !st.ready { a.soon(100); }
    let b = strip(v, area, area.w - 16.0);
    dark(v, rect(b.x + 4.0, b.y + 3.0, 36.0, 32.0), if st.playing { "\u{E769}" } else { "\u{E768}" }, if st.playing { "Pause" } else { "Play" }, Act::Cmd("play"), true);
    let t = if st.long > 0.0 { format!("{} / {}", clock(st.at), clock(st.long)) } else { clock(st.at) };
    let tw = g.width(&t, Font::Small) + 8.0;
    let vol = if b.w > 420.0 { 92.0 } else if b.w > 290.0 { 64.0 } else { 0.0 };
    let bar = rect(b.x + 52.0, b.y + 4.0, b.w - 52.0 - tw - vol - 52.0, 30.0);
    let far = if st.long > 0.0 { (st.at / st.long) as f32 } else { 0.0 };
    let slide = |v: &mut V, r: Rect, k: f32, key: &'static str, hi: f32| {
        let y = r.y + r.h / 2.0;
        g.fill(rect(r.x, y - 2.0, r.w, 4.0), 2.0, Col(0xffffff, 0.28));
        g.fill(rect(r.x, y - 2.0, r.w * k.clamp(0.0, 1.0), 4.0), 2.0, v.acc);
        g.fill(rect(r.x + r.w * k.clamp(0.0, 1.0) - 6.0, y - 6.0, 12.0, 12.0), 6.0, ON_DARK);
        v.role(rect(r.x - 6.0, r.y, r.w + 12.0, r.h), Act::Slide(key, 0.0, hi, r.x, r.w), "", Role::Slider);
    };
    let held = matches!(&a.press, Some((_, _, Act::Slide("@seek", ..), _)));
    let far = if held { ((a.mouse.0 - bar.x) / bar.w.max(1.0)).clamp(0.0, 1.0) } else { far };
    if bar.w > 30.0 { slide(v, bar, far, "@seek", 100_000.0); }
    g.text(&t, Font::Small, rect(bar.right() + 10.0, b.y, tw, b.h), Side::Right, ON_DARK);
    dark(v, rect(b.right() - vol - 38.0, b.y + 3.0, 32.0, 32.0), if a.prefs.loud < 1.0 { "\u{E74F}" } else { "\u{E767}" }, "Sound", Act::Cmd("mute"), true);
    if vol > 0.0 { slide(v, rect(b.right() - vol, b.y + 4.0, vol - 14.0, 30.0), a.prefs.loud / 100.0, "loud", 100.0); }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cut(t: &str, n: usize) -> Vec<&str> { fold(t, n).into_iter().map(|(a, b)| &t[a..b]).collect() }
    #[test]
    fn long_lines_go_on_below() {
        assert_eq!(cut("one two three", 8), ["one two ", "three"]);
        assert_eq!(cut("", 8), [""]);
        assert_eq!(cut("abcdefghijkl", 5), ["abcde", "fghij", "kl"]);
        assert_eq!(cut("日本語日本語", 5), ["日本", "語日", "本語"]);
        let long = "word ".repeat(4000);
        let v = cut(&long, 60);
        assert!(v.iter().all(|l| l.chars().count() <= 60) && v.concat() == long, "nothing is lost");
    }
    #[test]
    fn words_are_found_and_copied_across_folds() {
        let p = Page { lines: vec!["Alpha beta gamma".into(), "delta BETA".into()], ..Default::default() };
        let mut r = Read { paras: lined(&p, 1.0, 9, &[Col(0, 1.0); 8]), ..Default::default() };
        assert_eq!(r.paras.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["Alpha ", "beta ", "gamma", "delta ", "BETA"]);
        r.look_for("beta");
        assert_eq!(r.found, [(1, 0, 4), (4, 0, 4)]);
        r.look_for("a beta");
        assert_eq!(r.found.len(), 2, "across a fold");
        r.all();
        assert_eq!(r.chosen().unwrap(), "Alpha beta gamma\r\ndelta BETA");
        r.word((1, 2));
        assert_eq!(r.chosen().unwrap(), "beta");
    }
    #[test]
    fn columns_are_counted_like_in_a_spreadsheet() { for (n, s) in [(0, "A"), (25, "Z"), (26, "AA"), (701, "ZZ"), (702, "AAA")] { assert_eq!(super::col_name(n), s); } }
    #[test]
    fn an_archive_reads_like_folders() {
        let e = |n: &str, dir| Entry { name: n.into(), dir, size: 5, packed: 0, time: 0, locked: false, link: false };
        let v = [e("a\\b\\c.txt", false), e("a", true), e("z.txt", false), e("a\\d.txt", false)];
        assert_eq!(inside(&v, "").iter().map(|r| (r.0.as_str(), r.2, r.3)).collect::<Vec<_>>(), [("a", true, 10), ("z.txt", false, 5)]);
        assert_eq!(inside(&v, "a").iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["b", "d.txt"]);
    }
}
