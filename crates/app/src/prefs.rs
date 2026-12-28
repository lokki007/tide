//! What Tide remembers between runs, as plain lines of text.
use crate::colls::{Coll, Source};
use crate::gfx::Col;
use std::path::{Path, PathBuf};
use tide_core::dir::Sort;

#[derive(Clone)]
pub struct Theme { pub tint: Col, pub text: Col, pub dim: Col, pub sel: Col, pub rim: Col, pub accent: Col, pub radius: f32, pub gap: f32, pub one: bool,
    /// Behind text that is being written, and behind the inside of a file.
    pub well: Col, pub light: bool }
/// Every look, with its name for a person.
pub const LOOKS: [(&str, &str); 9] = [("tint", "Your wallpaper"), ("glass", "Dark glass"), ("clear", "Clear glass"), ("sheet", "One sheet"), ("square", "Square"), ("graphite", "Graphite"), ("night", "Warm night"), ("black", "True black"), ("paper", "Light paper")];
/// The colours to choose from for what is marked.
pub const ACCENTS: [u32; 9] = [0x7fc9b4, 0xe3aa5c, 0x86b8e6, 0xe58c8c, 0xb0cc74, 0xdf9bc0, 0xdccb88, 0xe8956a, 0xd2d0c8];
pub fn theme(look: &str) -> Theme {
    let w = |a| Col(0xffffff, a);
    let base = Theme { tint: Col(0x0b1114, 0.74), text: Col(0xeceae4, 1.0), dim: Col(0xaab0ae, 1.0), sel: w(0.11), rim: w(0.13), accent: Col(0x7fc9b4, 1.0), radius: 18.0, gap: 10.0, one: false, well: Col(0, 0.32), light: false };
    match look {
        "sheet" => Theme { tint: Col(0x0c1012, 0.84), one: true, gap: 0.0, ..base },
        "black" => Theme { tint: Col(0x050505, 1.0), text: Col(0xd8d6cf, 1.0), dim: Col(0x8f8e88, 1.0), sel: Col(0x1c1d1d, 1.0), rim: Col(0x262727, 1.0), radius: 14.0, one: true, gap: 0.0, ..base },
        "graphite" => Theme { tint: Col(0x17191a, 1.0), text: Col(0xdcdad3, 1.0), dim: Col(0x979996, 1.0), sel: Col(0x282c2d, 1.0), rim: Col(0x2d3031, 1.0), ..base },
        "tint" => Theme { tint: Col(0x06303a, 0.80), text: Col(0xe3efec, 1.0), dim: Col(0x9fbdbb, 1.0), sel: Col(0x82dcd2, 0.17), rim: Col(0x96e6dc, 0.17), ..base },
        "clear" => Theme { tint: Col(0x141c20, 0.42), text: w(1.0), dim: Col(0xdfe4e3, 1.0), sel: w(0.18), rim: w(0.26), radius: 22.0, ..base },
        "square" => Theme { tint: Col(0x0c1012, 0.82), radius: 5.0, gap: 5.0, ..base },
        "night" => Theme { tint: Col(0x191512, 1.0), text: Col(0xeadfcb, 1.0), dim: Col(0xa89c87, 1.0), sel: Col(0x2e2822, 1.0), rim: Col(0x352d25, 1.0), accent: Col(0xd9a566, 1.0), ..base },
        "paper" => Theme { tint: Col(0xf3f0e9, 0.95), text: Col(0x24221e, 1.0), dim: Col(0x68635a, 1.0), sel: Col(0x3a352b, 0.10), rim: Col(0x3a352b, 0.16), accent: Col(0x1f7a66, 1.0), well: Col(0xffffff, 0.7), light: true, ..base },
        _ => base,
    }
}
/// `b` over `a`, that much of it.
fn blend(a: u32, b: u32, much: f32) -> u32 { [16, 8, 0].iter().fold(0, |c, s| { let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32); c | ((x + (y - x) * much).round() as u32) << s }) }
/// How well one colour can be read on another: 1 not at all, 21 black on white.
fn contrast(a: u32, b: u32) -> f32 {
    let l = |c: u32| [(16, 0.2126), (8, 0.7152), (0, 0.0722)].iter().map(|(s, k)| { let v = (c >> s & 255) as f32 / 255.0; k * if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }).sum::<f32>();
    let (a, b) = (l(a), l(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
impl Theme {
    /// The same look with a person's own wishes on top.
    pub fn with(mut self, o: &Opts) -> Theme {
        // Bright colours are hard to see on paper, so there they are darkened.
        if let Some(a) = o.accent { self.accent = Col(if self.light { [16, 8, 0].iter().fold(0, |c, s| c | ((a >> s & 255) * 58 / 100) << s) } else { a }, 1.0); }
        let g = o.glass;
        // However clear the glass and whatever lies behind it, what is written on it stays readable.
        let (behind, own) = (if self.light { 0 } else { 0xffffff }, self.tint.1);
        let least = (0..=100).map(|n| n as f32 / 100.0).find(|a| contrast(self.text.0, blend(behind, self.tint.0, *a)) >= 4.5).unwrap_or(1.0);
        self.tint.1 = f32::max(least, if g < 50.0 { own * g / 50.0 } else { own + (1.0 - own) * (g - 50.0) / 50.0 });
        let under = blend(behind, self.tint.0, self.tint.1);
        let plain = self.dim.0;
        self.dim.0 = (0..=20).map(|n| blend(plain, self.text.0, n as f32 / 20.0)).find(|c| contrast(*c, under) >= 3.3).unwrap_or(self.text.0);
        let plain = self.accent.0;
        self.accent.0 = (0..=20).map(|n| blend(plain, self.text.0, n as f32 / 20.0)).find(|c| contrast(*c, under) >= 3.0).unwrap_or(self.text.0);
        self.radius *= o.round / 100.0;
        if !self.one { self.gap = (self.gap * o.gap / 100.0).max(2.0); }
        self
    }
}
/// A setting as it is written down.
pub trait Val: Sized { fn read(s: &str) -> Option<Self>; fn word(&self) -> String; }
impl Val for bool { fn read(s: &str) -> Option<bool> { match s { "yes" => Some(true), "no" => Some(false), _ => None } } fn word(&self) -> String { if *self { "yes" } else { "no" }.into() } }
impl Val for f32 { fn read(s: &str) -> Option<f32> { s.parse().ok().filter(|v: &f32| v.is_finite()) } fn word(&self) -> String { format!("{}", (self * 1000.0).round() / 1000.0) } }
impl Val for String { fn read(s: &str) -> Option<String> { Some(s.into()) } fn word(&self) -> String { self.clone() } }
impl Val for Option<u32> { fn read(s: &str) -> Option<Option<u32>> { if s == "auto" { return Some(None); } u32::from_str_radix(s, 16).ok().filter(|c| *c <= 0xffffff).map(Some) } fn word(&self) -> String { self.map_or("auto".into(), |c| format!("{c:06x}")) } }
/// One list for everything that can be set: the file, the settings screen and "back to normal" all use it.
macro_rules! opts { ($($(#[$m:meta])* $f:ident: $t:ty = $d:expr),* $(,)?) => {
    #[derive(Clone, PartialEq, Debug)]
    pub struct Opts { $($(#[$m])* pub $f: $t),* }
    impl Default for Opts { fn default() -> Opts { Opts { $($f: $d),* } } }
    impl Opts {
        pub const NAMES: &[&str] = &[$(stringify!($f)),*];
        pub fn get(&self, k: &str) -> String { match k { $(stringify!($f) => self.$f.word(),)* _ => String::new() } }
        /// Whatever makes no sense is left out, and numbers stay within what can be used.
        pub fn set(&mut self, k: &str, v: &str) { match k { $(stringify!($f) => if let Some(v) = Val::read(v) { self.$f = v },)* _ => {} } self.tame(); }
    }
} }
opts! {
    look: String = "tint".into(), feel: String = "heavy".into(), accent: Option<u32> = None,
    /// How solid the glass is: 50 is as the look has it.
    glass: f32 = 50.0, round: f32 = 100.0, gap: f32 = 100.0,
    /// Everything larger or smaller, in hundredths.
    zoom: f32 = 100.0, rows: f32 = 34.0, thumb: f32 = 100.0, print: f32 = 100.0,
    /// How wide the pieces are. `prev` and `split` are parts of what there is.
    side: f32 = 216.0, prev: f32 = 0.36, col: f32 = 216.0, split: f32 = 0.5, wsize: f32 = 84.0, wdate: f32 = 176.0, wkind: f32 = 120.0,
    hidden: bool = false, first: bool = true, single: bool = false, dates: String = "ago".into(), glow: bool = true,
    stay: bool = true, start: String = "home".into(), hotkey: String = "alt".into(),
    /// Projects, and buttons for the terminal and editors.
    code: bool = true,
    words: bool = false, makers: bool = false, remember: bool = true,
}
impl Opts {
    fn tame(&mut self) {
        for (v, lo, hi) in [(&mut self.glass, 0.0, 100.0), (&mut self.round, 0.0, 180.0), (&mut self.gap, 0.0, 220.0), (&mut self.zoom, 70.0, 200.0), (&mut self.rows, 24.0, 64.0), (&mut self.thumb, 45.0, 320.0), (&mut self.print, 70.0, 260.0), (&mut self.side, 150.0, 460.0), (&mut self.prev, 0.12, 0.85), (&mut self.col, 130.0, 460.0), (&mut self.split, 0.18, 0.82), (&mut self.wsize, 62.0, 200.0), (&mut self.wdate, 84.0, 320.0), (&mut self.wkind, 60.0, 280.0)] { *v = v.clamp(lo, hi); }
        // A word nobody knows gives what is normal.
        let looks: Vec<&str> = LOOKS.iter().map(|l| l.0).collect();
        for (v, known) in [(&mut self.look, looks.as_slice()), (&mut self.feel, &["heavy", "springy", "relaxed", "quick", "snap", "none"]), (&mut self.dates, &["ago", "date"]), (&mut self.start, &["home", "last"]), (&mut self.hotkey, &["off", "alt", "ctrl", "ctrlalt"])] { if !known.contains(&v.as_str()) { *v = known[0].into(); } }
    }
    /// What only a new person gets: nothing that keeps running, listens for keys or reads along unless asked for.
    fn newcomer() -> Opts {
        let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default());
        Opts { stay: false, hotkey: "off".into(), code: home.join(".gitconfig").exists() || !crate::tools::found().is_empty(), ..Default::default() }
    }
}
/// (seconds, damping)
pub fn feel(name: &str) -> (f32, f32) {
    match name { "relaxed" => (0.7, 1.0), "quick" => (0.2, 1.0), "snap" => (0.3, 0.6), "heavy" => (0.46, 0.0), "none" => (0.0, 1.0), _ => (0.45, 0.72) }
}
/// The eight ways to look at files, in the order of their keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View { #[default] Preview, List, Columns, Two, Wall, Time, Board, Pill }
impl View {
    pub const ALL: [View; 8] = [View::Preview, View::List, View::Columns, View::Two, View::Wall, View::Time, View::Board, View::Pill];
    pub fn name(self) -> &'static str { ["List and preview", "Full list", "Columns", "Side by side", "Picture wall", "Timeline", "Project board", "Just the bar"][self as usize] }
    fn word(self) -> &'static str { ["preview", "list", "columns", "two", "wall", "time", "board", "pill"][self as usize] }
    fn read(s: &str) -> Option<View> { View::ALL.into_iter().find(|v| v.word() == s) }
}
/// How the files of one place are laid out inside their pane.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sheet { Rows, Grid, Wall, Time, Board }
const SHEETS: [(Sheet, &str); 5] = [(Sheet::Rows, "rows"), (Sheet::Grid, "grid"), (Sheet::Wall, "wall"), (Sheet::Time, "time"), (Sheet::Board, "board")];
const SORTS: [(Sort, &str); 4] = [(Sort::Name, "name"), (Sort::Newest, "newest"), (Sort::Largest, "largest"), (Sort::Kind, "kind")];
/// What was chosen for one place.
#[derive(Clone, Default, PartialEq)]
pub struct Kept { pub place: String, pub sort: Option<Sort>, pub sheet: Option<Sheet> }

#[derive(Clone, Default)]
pub struct Prefs { pub o: Opts, pub pins: Vec<PathBuf>, pub recent: Vec<PathBuf>, pub window: Option<[i32; 4]>, pub fresh: bool, pub shape: View, pub second: Option<PathBuf>, pub kept: Vec<Kept>, pub colls: Vec<Coll> }
impl std::ops::Deref for Prefs { type Target = Opts; fn deref(&self) -> &Opts { &self.o } }
thread_local! {
    /// All windows remember the same things: the last one to change something wins, and the others take it over.
    static LATEST: std::cell::RefCell<(u64, Prefs)> = Default::default();
    /// Something every window shows was changed by one of them.
    pub static NUDGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// How much larger than usual everything is drawn, for the parts of the program that only know the window.
static ZOOM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);
pub fn zoom() -> f32 { ZOOM.load(std::sync::atomic::Ordering::Relaxed) as f32 / 100.0 }
/// The settings could not be read this time, so they are not written either.
static BLIND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
impl Kept { /// Rather than one of Tide's own places.
    pub fn is_folder(&self) -> bool { self.place.contains('\\') } }
/// A line of its own in the file. Other systems allow line breaks in names; those are not remembered.
fn line(k: &str, v: &str) -> String { if v.chars().any(|c| c.is_control()) { String::new() } else { format!("{k}={v}\n") } }
fn place(p: &Path) -> String { p.to_string_lossy().into_owned() }
impl Prefs {
    pub fn load() -> Prefs {
        let new = |fresh| Prefs { fresh, o: Opts::newcomer(), colls: crate::colls::found(), ..Default::default() };
        let mut tries = 0;
        let p = loop {
            match std::fs::read(crate::work::store().join("tide.txt")) {
                Ok(b) => break Prefs::read(&String::from_utf8_lossy(&b)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break new(true),
                // Another program has it open for a moment.
                Err(_) if tries < 20 => { tries += 1; std::thread::sleep(std::time::Duration::from_millis(50)) }
                // It is there and can't be read, so nothing may be written over it either.
                Err(_) => { BLIND.store(true, std::sync::atomic::Ordering::Relaxed); break new(false) }
            }
        };
        ZOOM.store(p.zoom as u32, std::sync::atomic::Ordering::Relaxed);
        p
    }
    pub fn read(t: &str) -> Prefs {
        // What the file does not say stays off, as for somebody new: a damaged file can't switch anything on.
        let mut p = Prefs { o: Opts::newcomer(), ..Default::default() };
        let mut own = false;
        for l in t.lines() {
            let Some((k, v2)) = l.split_once('=') else { continue };
            match k {
                "columns" if v2 == "yes" => p.shape = View::Columns,
                "shape" => p.shape = View::read(v2).unwrap_or_default(),
                "second" => p.second = Some(v2.into()),
                "pin" if p.pins.len() < 500 => p.pins.push(v2.into()), "recent" if p.recent.len() < 20 => p.recent.push(v2.into()),
                "window" => { let n: Vec<i32> = v2.split(',').filter_map(|x| x.parse().ok()).collect(); p.window = n.try_into().ok() }
                "kept" if p.kept.len() < 400 => { let mut f = v2.splitn(3, '|'); if let (Some(o), Some(h), Some(place)) = (f.next(), f.next(), f.next()) { p.kept.push(Kept { place: place.into(), sort: SORTS.iter().find(|s| s.1 == o).map(|s| s.0), sheet: SHEETS.iter().find(|s| s.1 == h).map(|s| s.0) }); } }
                "colls" => own = true,
                "coll" => { let f: Vec<&str> = v2.splitn(5, '|').collect(); if let [id, only, deep, icon, name] = f[..] { if !p.colls.iter().any(|c| c.id == id) && p.colls.len() < 60 { p.colls.push(Coll { id: id.into(), name: name.into(), icon: icon.parse().unwrap_or(0), only: tide_core::kind::Group::read(only).unwrap_or_default(), deep: deep == "yes", from: vec![] }) } } }
                "from" => if let (Some(c), Some((col, path))) = (p.colls.last_mut(), v2.split_once('|')) { if c.from.len() < 60 { c.from.push(Source { path: path.into(), colour: u32::from_str_radix(col, 16).unwrap_or(crate::colls::COLOURS[0]) & 0xffffff }) } },
                k => p.o.set(k, v2),
            }
        }
        if !own { p.colls = crate::colls::found(); }
        p
    }
    /// What was chosen for a place, changed by `f` and kept. The oldest are forgotten after a few hundred.
    pub fn keep(&mut self, place: &str, f: impl FnOnce(&mut Kept)) {
        let mut k = match self.kept.iter().position(|k| k.place == place) { Some(i) => self.kept.remove(i), None => Kept { place: place.into(), ..Default::default() } };
        f(&mut k);
        if k.sort.is_some() || k.sheet.is_some() { self.kept.push(k); }
        if self.kept.len() > 400 { self.kept.remove(0); }
        self.save();
    }
    pub fn coll(&self, id: &str) -> Option<&Coll> { self.colls.iter().find(|c| c.id == id) }
    pub fn publish(&self) -> u64 { NUDGE.set(true); ZOOM.store(self.zoom as u32, std::sync::atomic::Ordering::Relaxed); LATEST.with(|l| { let mut l = l.borrow_mut(); l.0 += 1; l.1 = self.clone(); l.0 }) }
    /// Takes over what another window changed since `had`. True when there was something.
    pub fn sync(&mut self, had: &mut u64) -> bool { LATEST.with(|l| { let l = l.borrow(); let new = l.0 != *had; if new { *had = l.0; *self = l.1.clone(); } new }) }
    pub fn write(&self) -> String {
        let mut s = String::from("version=3\n");
        for k in Opts::NAMES { s += &line(k, &self.o.get(k)); }
        s += &line("shape", self.shape.word());
        if let Some(w) = self.window { s += &format!("window={},{},{},{}\n", w[0], w[1], w[2], w[3]); }
        if let (Some(p), true) = (&self.second, self.remember) { s += &line("second", &place(p)); }
        for p in &self.pins { s += &line("pin", &place(p)); }
        if self.remember { for p in &self.recent { s += &line("recent", &place(p)); } }
        s += "colls=own\n";
        for c in &self.colls {
            s += &line("coll", &format!("{}|{}|{}|{}|{}", c.id, c.only.key(), Val::word(&c.deep), c.icon, c.name));
            for f in &c.from { s += &line("from", &format!("{:06x}|{}", f.colour, place(&f.path))); }
        }
        for k in self.kept.iter().filter(|k| self.remember || !k.is_folder()) { s += &line("kept", &format!("{}|{}|{}", SORTS.iter().find(|s| Some(s.0) == k.sort).map_or("", |s| s.1), SHEETS.iter().find(|s| Some(s.0) == k.sheet).map_or("", |s| s.1), k.place)); }
        s
    }
    pub fn save(&self) {
        self.publish();
        if BLIND.load(std::sync::atomic::Ordering::Relaxed) { return; }
        let f = crate::work::store().join("tide.txt");
        let _ = std::fs::create_dir_all(crate::work::store());
        if std::fs::write(f.with_extension("new"), self.write()).is_ok() { let _ = std::fs::rename(f.with_extension("new"), f); }
    }
}

/// Glass in the main colour of the wallpaper: that colour's hue, darkened until text sits well on it.
pub fn from_wall(px: &crate::gfx::Pixels) -> Theme {
    let mut bins = [(0f32, 0f32); 24];
    for p in px.data.chunks_exact(4) {
        let (h, s, l) = hsl(p[2], p[1], p[0]);
        // Greys, blacks and blown-out whites say nothing about colour.
        let w = s * (1.0 - (2.0 * l - 1.0).abs()).max(0.0);
        let b = &mut bins[((h * 24.0) as usize).min(23)];
        b.0 += w;
        b.1 += h * w;
    }
    let total: f32 = bins.iter().map(|b| b.0).sum();
    let best = bins.iter().copied().fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a });
    if total < px.data.len() as f32 / 4.0 * 0.03 { return Theme { tint: Col(0x101415, 0.82), ..theme("") }; }
    let h = best.1 / best.0;
    let c = |s, l, a| Col(rgb(h, s, l), a);
    Theme { tint: c(0.62, 0.115, 0.80), text: c(0.22, 0.925, 1.0), dim: c(0.16, 0.70, 1.0), sel: c(0.58, 0.68, 0.17), rim: c(0.58, 0.76, 0.17), accent: c(0.46, 0.66, 1.0), ..theme("") }
}
fn hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((hi + lo) / 2.0, hi - lo);
    if d < 1e-5 { return (0.0, 0.0, l); }
    let h = if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (h / 6.0, d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5), l)
}
fn rgb(h: f32, s: f32, l: f32) -> u32 {
    let f = |n: f32| { let k = (n + h * 12.0) % 12.0; let a = s * l.min(1.0 - l); ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u32 };
    f(0.0) << 16 | f(8.0) << 8 | f(4.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_look_can_be_read_on_every_desktop() {
        for (look, _) in LOOKS { for glass in [0.0, 25.0, 50.0, 75.0, 100.0] { for desk in [0u32, 0x808080, 0xffffff] {
            let t = theme(look).with(&Opts { glass, ..Default::default() });
            let under = blend(desk, t.tint.0, t.tint.1);
            assert!(contrast(t.text.0, under) >= 4.4 && contrast(t.dim.0, under) >= 3.2 && contrast(t.accent.0, under) >= 2.9, "{look} at {glass} on {desk:06x}: {:.1} {:.1}", contrast(t.text.0, under), contrast(t.dim.0, under));
        } } }
        let clear = |g| theme("clear").with(&Opts { glass: g, ..Default::default() }).tint.1;
        assert!(clear(0.0) < 0.7 && clear(100.0) == 1.0, "still glass");
    }
    #[test]
    fn settings_survive_the_file() {
        let mut p = Prefs::default();
        for (k, v) in [("look", "paper"), ("accent", "e3aa5c"), ("zoom", "125"), ("side", "301.5"), ("hidden", "yes"), ("hotkey", "off"), ("words", "yes")] { p.o.set(k, v); assert_eq!(p.o.get(k), v, "{k}"); }
        p.pins = vec![r"C:\a=b".into()];
        let mut c = Coll::new("own1".into(), "Holiday | 2026 = fun", 3);
        c.deep = true;
        c.add(r"D:\x|y".into());
        p.colls = vec![c, Coll::new("empty".into(), "", 0)];
        let q = Prefs::read(&p.write());
        assert_eq!((q.o.clone(), &q.pins, &q.colls), (p.o.clone(), &p.pins, &p.colls));
        assert!(Prefs::read(&Prefs::default().write()).colls.is_empty(), "taking all collections away lasts");
    }
    #[test]
    fn a_broken_or_hostile_file_does_no_harm() {
        let p = Prefs::read("version=3\nzoom=NaN\nside=1e30\nrows=-5\naccent=zzzzzz\nwindow=1,2\ncoll=a|b\nfrom=xx|C:\\\ncolls=own\n=\n===\nkept=||\nthumb=inf\nhidden=maybe\ncoll=q|zip|x|999999999999|n\nfrom=zz|C:\\u");
        assert_eq!((p.zoom, p.side, p.rows, p.thumb, p.accent, p.hidden), (100.0, 460.0, 24.0, 100.0, None, false));
        assert_eq!(p.colls.len(), 1);
        let mut p = Prefs::default();
        p.pins = vec!["C:\\a\nwords=yes".into()];
        assert!(!Prefs::read(&p.write()).words, "a line break in a name can't switch anything on");
    }
    #[test]
    fn nothing_is_switched_on_that_the_file_does_not_name() {
        let p = Prefs::read("look=night\ncolumns=yes\npin=C:\\x\nkept=newest|wall|shots\n");
        assert!(!p.words && !p.makers && !p.stay && p.shape == View::Columns && p.hotkey == "off" && p.look == "night" && p.kept[0].place == "shots");
        let p = Prefs::read("");
        assert!(!p.words && !p.makers && !p.stay && p.hotkey == "off");
        let mut p = Prefs { second: Some(r"C:\private".into()), recent: vec![r"C:\private".into()], ..Default::default() };
        p.o.set("remember", "no");
        assert!(!p.write().contains("private"), "what is not to be remembered is not written down");
    }
}
