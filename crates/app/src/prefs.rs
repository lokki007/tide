//! What Tide remembers between runs, as plain lines of text.
use crate::colls::{Coll, Source};
use crate::gfx::Col;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tide_core::{dir::Sort, store};

#[derive(Clone)]
pub struct Theme { pub tint: Col, pub text: Col, pub dim: Col, pub sel: Col, pub rim: Col, pub accent: Col, pub radius: f32, pub gap: f32, pub one: bool,
    /// Behind text that is being written, and behind the inside of a file.
    pub well: Col, pub light: bool }
/// Every look, with its name for a person.
pub const LOOKS: [(&str, &str); 12] = [("tint", "Your wallpaper"), ("glass", "Dark glass"), ("clear", "Clear glass"), ("sheet", "One sheet"), ("square", "Square"), ("graphite", "Graphite"), ("night", "Warm night"), ("black", "True black"), ("paper", "Light paper"), ("contrast", "High contrast"), ("bright", "High contrast, light"), ("own", "Your own")];
/// What the colours for what is marked are called when read out.
pub const HUES: [&str; 9] = ["Turquoise", "Amber", "Blue", "Red", "Green", "Pink", "Sand", "Orange", "Grey"];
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
        "contrast" => Theme { tint: Col(0x000000, 1.0), text: w(1.0), dim: Col(0xe8e8e8, 1.0), sel: Col(0x2b4a8c, 1.0), rim: Col(0xffffff, 1.0), accent: Col(0xffe14d, 1.0), radius: 8.0, one: true, gap: 0.0, well: Col(0, 1.0), light: false },
        "bright" => Theme { tint: Col(0xffffff, 1.0), text: Col(0, 1.0), dim: Col(0x1f1f1f, 1.0), sel: Col(0xb9d3ff, 1.0), rim: Col(0, 1.0), accent: Col(0x0b3d91, 1.0), radius: 8.0, one: true, gap: 0.0, well: Col(0xffffff, 1.0), light: true },
        _ => base,
    }
}
/// A look that somebody made: behind, text, highlight, how solid, and whether it is one sheet.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Own { pub back: u32, pub text: u32, pub accent: u32, pub solid: f32, pub one: bool }
impl Own {
    pub fn read(s: &str) -> Own {
        let mut f = s.split(' ');
        let mut c = |d: u32| f.next().and_then(|x| u32::from_str_radix(x, 16).ok()).filter(|c| *c <= 0xffffff).unwrap_or(d);
        let (back, text, accent) = (c(0x1b1b2a), c(0xefece6), c(0xe3aa5c));
        Own { back, text, accent, solid: f.next().and_then(|x| x.parse().ok()).filter(|x: &f32| x.is_finite()).unwrap_or(88.0).clamp(0.0, 100.0), one: f.next() == Some("1") }
    }
    pub fn word(&self) -> String { format!("{:06x} {:06x} {:06x} {:.0} {}", self.back, self.text, self.accent, self.solid, self.one as u8) }
    /// Whatever was picked, text can be read on it: a colour that is too close goes towards black or white.
    pub fn theme(&self) -> Theme {
        let to = if contrast(self.back, 0xffffff) > contrast(self.back, 0) { 0xffffff } else { 0 };
        let text = (0..=20).map(|n| blend(self.text, to, n as f32 / 20.0)).find(|c| contrast(*c, self.back) >= 7.0).unwrap_or(to);
        let light = to == 0;
        Theme { tint: Col(self.back, 0.4 + self.solid * 0.006), text: Col(text, 1.0), dim: Col(blend(text, self.back, 0.3), 1.0), sel: Col(text, 0.12), rim: Col(text, 0.15), accent: Col(self.accent, 1.0), one: self.one, gap: if self.one { 0.0 } else { 10.0 }, light, well: if light { Col(0xffffff, 0.6) } else { Col(0, 0.3) }, ..theme("") }
    }
}
/// The look that counts now: by day and by night another one, and Windows' own high contrast before all others.
pub fn look_now(o: &Opts) -> (String, Theme) {
    let look = if crate::shell::high_contrast() { "contrast".to_string() } else if o.auto { if crate::shell::light_apps() { o.day.clone() } else { o.night.clone() } } else { o.look.clone() };
    let t = if look == "own" { Own::read(&o.own).theme() } else if let Some(s) = crate::shell::contrast_colours().filter(|_| look == "contrast" && crate::shell::high_contrast()) { of_windows(s) } else { theme(&look) };
    (look, t)
}
/// The colours of the contrast theme that Windows itself uses now: behind, text, chosen, and links.
pub fn of_windows([back, text, sel, link]: [u32; 4]) -> Theme {
    let light = contrast(back, 0) > contrast(back, 0xffffff);
    // What is written on the marked line is the same colour as elsewhere, so the mark is only as strong as that allows.
    let sel = (0..=20).map(|n| blend(sel, back, n as f32 / 20.0)).find(|c| contrast(*c, text) >= 4.5).unwrap_or(back);
    Theme { tint: Col(back, 1.0), text: Col(text, 1.0), dim: Col(text, 1.0), sel: Col(sel, 1.0), rim: Col(text, 1.0), accent: Col(link, 1.0), well: Col(back, 1.0), light, ..theme("contrast") }
}
/// `b` over `a`, that much of it.
pub fn blend(a: u32, b: u32, much: f32) -> u32 { [16, 8, 0].iter().fold(0, |c, s| { let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32); c | ((x + (y - x) * much).round() as u32) << s }) }
/// How well one colour can be read on another: 1 not at all, 21 black on white.
pub fn contrast(a: u32, b: u32) -> f32 {
    let l = |c: u32| [(16, 0.2126), (8, 0.7152), (0, 0.0722)].iter().map(|(s, k)| { let v = (c >> s & 255) as f32 / 255.0; k * if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }).sum::<f32>();
    let (a, b) = (l(a), l(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
/// `c`, moved towards `text` as far as it takes to be seen on `under`.
pub fn seen_on(c: u32, text: u32, under: u32, least: f32) -> Col { Col((0..=20).map(|n| blend(c, text, n as f32 / 20.0)).find(|c| contrast(*c, under) >= least).unwrap_or(text), 1.0) }
impl Theme {
    /// The colour of its glass over whatever is hardest to read on.
    pub fn under(&self) -> u32 { blend(if self.light { 0 } else { 0xffffff }, self.tint.0, self.tint.1) }
    /// The same look with a person's own wishes on top.
    pub fn with(mut self, o: &Opts) -> Theme {
        // Bright colours are hard to see on paper, so there they are darkened.
        if let Some(a) = o.accent { self.accent = Col(if self.light { [16, 8, 0].iter().fold(0, |c, s| c | ((a >> s & 255) * 58 / 100) << s) } else { a }, 1.0); }
        let g = o.glass;
        // However clear the glass and whatever lies behind it, what is written on it stays readable.
        let (behind, own) = (if self.light { 0 } else { 0xffffff }, self.tint.1);
        let least = (0..=100).map(|n| n as f32 / 100.0).find(|a| contrast(self.text.0, blend(behind, self.tint.0, *a)) >= 4.5).unwrap_or(1.0);
        self.tint.1 = f32::max(least, if g < 50.0 { own * g / 50.0 } else { own + (1.0 - own) * (g - 50.0) / 50.0 });
        let under = self.under();
        self.dim = seen_on(self.dim.0, self.text.0, under, 3.3);
        self.accent = seen_on(self.accent.0, self.text.0, under, 3.0);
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
    hidden: bool = false, first: bool = true, single: bool = false,
    /// Letters written in a list go to the next name that begins like that, and don't search.
    leap: bool = false,
    dates: String = "ago".into(), glow: bool = true,
    stay: bool = true, start: String = "home".into(), hotkey: String = "alt".into(),
    /// Projects, and buttons for the terminal and editors.
    code: bool = true,
    words: bool = false, makers: bool = false, remember: bool = true,
    /// Another look by day than by night, as Windows has it.
    auto: bool = false, day: String = "paper".into(), night: String = "tint".into(), own: String = String::new(), font: String = String::new(),
    /// What stands on the first screen, and in the side bar, in this order. What is not named is hidden.
    blocks: String = "landed,downloads,clear,shots".into(), parts: String = "colls,pins,recent,bin,drives".into(), folded: String = "recent".into(),
    sums: bool = false, git: bool = false,
    /// Large old files: from so many MB, and so many months old.
    large: f32 = 1000.0, months: f32 = 12.0,
    loud: f32 = 60.0, linux: String = "mnt".into(), lang: String = "auto".into(), plain: bool = false, toured: bool = false,
    wcame: f32 = 150.0, wend: f32 = 70.0, wtags: f32 = 120.0, wplace: f32 = 180.0,
}
pub const BLOCKS: [(&str, &str); 6] = [("landed", "Just landed"), ("downloads", "Downloads"), ("clear", "To clear out"), ("shots", "Screenshots"), ("agents", "Made by agents today"), ("starred", "Starred")];
pub const PARTS: [(&str, &str); 6] = [("bin", "Recycle Bin"), ("colls", "Collections"), ("recent", "Recent folders"), ("pins", "Pinned folders"), ("tree", "Folder tree"), ("drives", "Drives")];
pub fn has(list: &str, w: &str) -> bool { list.split(',').any(|x| x == w) }
/// The same list with `w` in it, or without it.
pub fn flip(list: &str, w: &str) -> String { let v: Vec<&str> = list.split(',').filter(|x| !x.is_empty()).collect(); if v.contains(&w) { v.into_iter().filter(|x| *x != w).collect::<Vec<_>>() } else { v.into_iter().chain([w]).collect() }.join(",") }
/// The same with `w` one place further up.
pub fn raise(list: &str, w: &str) -> String { let mut v: Vec<&str> = list.split(',').collect(); if let Some(i) = v.iter().position(|x| *x == w).filter(|i| *i > 0) { v.swap(i, i - 1); } v.join(",") }
impl Opts {
    fn tame(&mut self) {
        for (v, lo, hi) in [(&mut self.glass, 0.0, 100.0), (&mut self.round, 0.0, 180.0), (&mut self.gap, 0.0, 220.0), (&mut self.zoom, 70.0, 200.0), (&mut self.rows, 24.0, 64.0), (&mut self.thumb, 45.0, 320.0), (&mut self.print, 70.0, 260.0), (&mut self.side, 150.0, 460.0), (&mut self.prev, 0.12, 0.85), (&mut self.col, 130.0, 460.0), (&mut self.split, 0.18, 0.82), (&mut self.wsize, 62.0, 200.0), (&mut self.wdate, 84.0, 320.0), (&mut self.wkind, 60.0, 280.0), (&mut self.wcame, 84.0, 320.0), (&mut self.wend, 46.0, 160.0), (&mut self.wtags, 60.0, 320.0), (&mut self.wplace, 80.0, 420.0), (&mut self.large, 50.0, 20_000.0), (&mut self.months, 1.0, 60.0), (&mut self.loud, 0.0, 100.0)] { *v = v.clamp(lo, hi); }
        // A word nobody knows gives what is normal.
        let looks: Vec<&str> = LOOKS.iter().map(|l| l.0).collect();
        for (v, known) in [(&mut self.look, looks.as_slice()), (&mut self.feel, &["heavy", "springy", "relaxed", "quick", "snap", "none"]), (&mut self.dates, &["ago", "date"]), (&mut self.start, &["home", "last", "all"]), (&mut self.linux, &["mnt", "short"]), (&mut self.hotkey, &["off", "alt", "ctrl", "ctrlalt"])] { if !known.contains(&v.as_str()) { *v = known[0].into(); } }
        for (v, d) in [(&mut self.day, "paper"), (&mut self.night, "tint")] { if !looks.contains(&v.as_str()) { *v = d.into(); } }
        for (v, known) in [(&mut self.blocks, BLOCKS.map(|b| b.0).as_slice()), (&mut self.parts, PARTS.map(|b| b.0).as_slice())] { let mut had = vec![]; for w in v.split(',') { if known.contains(&w) && !had.contains(&w) { had.push(w) } } *v = had.join(","); }
        if self.lang != "auto" && !crate::lang::LANGS.iter().any(|l| l.0 == self.lang) { self.lang = "auto".into(); }
        for v in [&mut self.font, &mut self.own, &mut self.folded] { v.retain(|c| !c.is_control()); if v.chars().count() > 600 { v.clear(); } }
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
const SORTS: [(Sort, &str); 6] = [(Sort::Changed, "changed"), (Sort::Ending, "ending"), (Sort::Name, "name"), (Sort::Newest, "newest"), (Sort::Largest, "largest"), (Sort::Kind, "kind")];
/// What the files of one place are gathered under.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By { Nothing, Date, Kind, Size }
const BYS: [(By, &str); 4] = [(By::Nothing, "nothing"), (By::Date, "date"), (By::Kind, "kind"), (By::Size, "size")];
/// A column of the full list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field { Size, Changed, Came, Kind, Ending, Place, Tags }
impl Field {
    pub const ALL: [Field; 7] = [Field::Size, Field::Changed, Field::Came, Field::Kind, Field::Ending, Field::Place, Field::Tags];
    pub fn name(self) -> &'static str { ["Size", "Date modified", "Date added", "Type", "File extension", "Where", "Tags"][self as usize] }
    fn word(self) -> &'static str { ["size", "changed", "came", "kind", "ending", "place", "tags"][self as usize] }
    /// The setting that says how wide it is.
    pub fn key(self) -> &'static str { ["wsize", "wdate", "wcame", "wkind", "wend", "wplace", "wtags"][self as usize] }
}
pub const FIELDS: [Field; 3] = [Field::Kind, Field::Changed, Field::Size];
/// What was chosen for one place.
#[derive(Clone, Default, PartialEq)]
pub struct Kept { pub place: String, pub sort: Option<Sort>, pub sheet: Option<Sheet>, pub turn: bool, pub by: Option<By>, pub cols: Option<Vec<Field>> }
/// A window that was open when Tide stopped.
#[derive(Clone, PartialEq, Debug)]
pub struct Shown { pub at: [i32; 4], pub view: View, pub max: bool, pub path: String }

#[derive(Clone, Default)]
pub struct Prefs { pub o: Opts, pub pins: Vec<PathBuf>, pub recent: Vec<PathBuf>, pub window: Option<[i32; 4]>, pub fresh: bool, /// Written by a Tide before 0.4, whose keys were others.
    pub older: bool, pub shape: View, pub second: Option<PathBuf>, pub kept: Vec<Kept>, pub colls: Vec<Coll>,
    /// Folders no search looks into, and what was searched for lately.
    pub skip: Vec<PathBuf>, pub asked: Vec<String>, /// Another name for a pinned folder in the side bar.
    pub label: HashMap<PathBuf, String>, /// Commands with a key of a person's own choice. An empty key: none.
    pub binds: Vec<(String, String)>, pub shown: Vec<Shown>, /// Looks somebody made, by name.
    pub looks: Vec<(String, String)> }
impl std::ops::Deref for Prefs { type Target = Opts; fn deref(&self) -> &Opts { &self.o } }
thread_local! {
    /// All windows remember the same things: the last one to change something wins, and the others take it over.
    static LATEST: std::cell::RefCell<(u64, Prefs)> = Default::default();
    /// Something every window shows was changed by one of them.
    pub static NUDGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// How much larger than usual everything is drawn, for the parts of the program that only know the window.
static ZOOM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);
/// Pixels for one unit. Large text is wanted, but never so large that no file fits into the window any more. `bar`: a
/// window that is only as high as what it shows, so its height says nothing.
pub fn scale_in(dpi: f32, w: f32, h: f32, bar: bool) -> f32 {
    let (z, least) = (zoom(), zoom().min(1.0));
    let fits = (w / 520.0).min(if bar { f32::MAX } else { h / 400.0 }) / dpi;
    if w < 1.0 || h < 1.0 { dpi * z } else { dpi * z.min(fits.max(least)) }
}
pub fn zoom() -> f32 { ZOOM.load(std::sync::atomic::Ordering::Relaxed) as f32 / 100.0 }
/// The settings could not be read this time, so they are not written either.
pub static BLIND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// What a person has to hear about their settings, once.
pub static TROUBLE: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
/// Nothing Tide writes for itself is ever larger.
pub const LARGEST: u64 = 4 << 20;
/// Collections, at most.
pub const COLLS: usize = 60;
fn odd(f: &Path) { if std::fs::copy(f, f.with_file_name("tide-damaged.txt")).is_ok() { let _ = TROUBLE.set("The settings were damaged. What could be read is used, and the old file is kept beside it"); } }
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
            store::rest();
            let f = crate::work::store().join("tide.txt");
            match store::read(&f, LARGEST) {
                Ok(b) => {
                    // Not as Tide writes it: what can be read of it counts, and all of it is kept beside.
                    if !b.starts_with(b"version=") { odd(&f); }
                    break Prefs::read(&String::from_utf8_lossy(&b))
                }
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData => { odd(&f); break new(false) }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break new(true),
                // Another program has it open for a moment.
                Err(_) if tries < 20 => { tries += 1; std::thread::sleep(std::time::Duration::from_millis(50)) }
                // It is there and can't be read, so nothing may be written over it either.
                Err(_) => { BLIND.store(true, std::sync::atomic::Ordering::Relaxed); let _ = TROUBLE.set("The settings can't be read just now, so changes to them are not kept"); break new(false) }
            }
        };
        ZOOM.store(p.zoom as u32, std::sync::atomic::Ordering::Relaxed);
        p
    }
    pub fn read(t: &str) -> Prefs {
        // What the file does not say stays off, as for somebody new: a damaged file can't switch anything on.
        let mut p = Prefs { o: Opts::newcomer(), ..Default::default() };
        // Whether the last collection was taken: the lines after it are about that one and no other.
        let (mut own, mut last) = (false, false);
        for l in t.lines() {
            let Some((k, v2)) = l.split_once('=') else { continue };
            match k {
                "version" => p.older = v2.parse::<u32>().is_ok_and(|n| n < 4),
                "columns" if v2 == "yes" => p.shape = View::Columns,
                "shape" => p.shape = View::read(v2).unwrap_or_default(),
                "second" => p.second = Some(v2.into()),
                "pin" if p.pins.len() < 500 => p.pins.push(v2.into()), "recent" if p.recent.len() < 20 => p.recent.push(v2.into()),
                "window" => { let n: Vec<i32> = v2.split(',').filter_map(|x| x.parse().ok()).collect(); p.window = n.try_into().ok() }
                "kept" if p.kept.len() < 400 => { let mut f = v2.splitn(3, '|'); if let (Some(o), Some(h), Some(place)) = (f.next(), f.next(), f.next()) { p.kept.push(Kept { place: place.into(), sort: SORTS.iter().find(|s| s.1 == o).map(|s| s.0), sheet: SHEETS.iter().find(|s| s.1 == h).map(|s| s.0), ..Default::default() }); } }
                "colls" => own = true,
                "coll" => { last = false; let f: Vec<&str> = v2.splitn(5, '|').collect(); if let [id, only, deep, icon, name] = f[..] { if !p.colls.iter().any(|c| c.id == id) && p.colls.len() < COLLS { last = true; p.colls.push(Coll { id: id.into(), name: name.into(), icon: icon.parse().unwrap_or(0), only: tide_core::kind::Group::read(only).unwrap_or_default(), deep: deep == "yes", from: vec![], ask: String::new() }) } } }
                "ask" if last => if let Some(c) = p.colls.last_mut() { c.ask = v2.into(); },
                "theme" if p.looks.len() < 40 => if let Some((n, o)) = v2.split_once('|') { p.looks.push((n.into(), Own::read(o).word())); },
                "skip" if p.skip.len() < 200 => p.skip.push(v2.into()),
                "asked" if p.asked.len() < 20 => p.asked.push(v2.into()),
                "label" => if let Some((n, path)) = v2.split_once('|') { if p.label.len() < 500 { p.label.insert(path.into(), n.into()); } },
                "bind" if p.binds.len() < 200 => if let Some((c, key)) = v2.split_once('|').filter(|b| crate::cmds::may(b.0, b.1)) { p.binds.push((c.into(), key.into())); },
                "shown" if p.shown.len() < 30 => { let f: Vec<&str> = v2.splitn(3, '|').collect(); if let [at, v, path] = f[..] { let n: Vec<i32> = at.split(',').filter_map(|x| x.parse().ok()).collect(); if let Ok(at) = n.try_into() { p.shown.push(Shown { at, view: View::read(v.trim_end_matches('+')).unwrap_or_default(), max: v.ends_with('+'), path: path.into() }) } } }
                "keptmore" => { let f: Vec<&str> = v2.splitn(4, '|').collect(); if let [turn, by, cols, place] = f[..] {
                    if p.kept.len() < 400 && !p.kept.iter().any(|k| k.place == place) { p.kept.push(Kept { place: place.into(), ..Default::default() }); }
                    if let Some(k) = p.kept.iter_mut().find(|k| k.place == place) { k.turn = turn == "yes"; k.by = BYS.iter().find(|b| b.1 == by).map(|b| b.0); if cols != "-" { let mut v: Vec<Field> = vec![]; for c in cols.split(',') { if let Some(f) = Field::ALL.into_iter().find(|f| f.word() == c) { if !v.contains(&f) { v.push(f) } } } k.cols = Some(v); } }
                } }
                "from" if last => if let (Some(c), Some((col, path))) = (p.colls.last_mut(), v2.split_once('|')) { if c.from.len() < 60 { c.from.push(Source { path: path.into(), colour: u32::from_str_radix(col, 16).unwrap_or(crate::colls::COLOURS[0]) & 0xffffff }) } },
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
        if k != (Kept { place: k.place.clone(), ..Default::default() }) { self.kept.push(k); }
        if self.kept.len() > 400 { self.kept.remove(0); }
        self.save();
    }
    /// What a pinned folder is called in the side bar, when a person gave it a name there.
    pub fn called(&self, p: &Path) -> Option<&String> { self.label.get(p).filter(|n| !n.is_empty()) }
    /// What was searched for, for the next time. Nothing when remembering is off.
    pub fn searched(&mut self, q: &str) { let q = q.trim(); if !self.remember || q.chars().count() < 3 || q.chars().any(char::is_control) { return; } self.asked.retain(|a| a != q); self.asked.insert(0, q.into()); self.asked.truncate(12); self.publish(); }
    pub fn coll(&self, id: &str) -> Option<&Coll> { self.colls.iter().find(|c| c.id == id) }
    pub fn publish(&self) -> u64 { NUDGE.set(true); ZOOM.store(self.zoom as u32, std::sync::atomic::Ordering::Relaxed); LATEST.with(|l| { let mut l = l.borrow_mut(); l.0 += 1; l.1 = self.clone(); l.0 }) }
    /// Takes over what another window changed since `had`. True when there was something.
    pub fn sync(&mut self, had: &mut u64) -> bool { LATEST.with(|l| { let l = l.borrow(); let new = l.0 != *had; if new { *had = l.0; *self = l.1.clone(); } new }) }
    pub fn write(&self) -> String {
        let mut s = String::from("version=4\n");
        for k in Opts::NAMES { s += &line(k, &self.o.get(k)); }
        s += &line("shape", self.shape.word());
        if let Some(w) = self.window { s += &format!("window={},{},{},{}\n", w[0], w[1], w[2], w[3]); }
        if let (Some(p), true) = (&self.second, self.remember) { s += &line("second", &place(p)); }
        for p in &self.pins { s += &line("pin", &place(p)); }
        if self.remember { for p in &self.recent { s += &line("recent", &place(p)); } }
        s += "colls=own\n";
        for c in &self.colls {
            s += &line("coll", &format!("{}|{}|{}|{}|{}", c.id, c.only.key(), Val::word(&c.deep), c.icon, c.name));
            if !c.ask.is_empty() { s += &line("ask", &c.ask); }
            for f in &c.from { s += &line("from", &format!("{:06x}|{}", f.colour, place(&f.path))); }
        }
        for k in self.kept.iter().filter(|k| self.remember || !k.is_folder()) { s += &line("kept", &format!("{}|{}|{}", SORTS.iter().find(|s| Some(s.0) == k.sort).map_or("", |s| s.1), SHEETS.iter().find(|s| Some(s.0) == k.sheet).map_or("", |s| s.1), k.place));
            if k.turn || k.by.is_some() || k.cols.is_some() { s += &line("keptmore", &format!("{}|{}|{}|{}", Val::word(&k.turn), BYS.iter().find(|b| Some(b.0) == k.by).map_or("", |b| b.1), k.cols.as_ref().map_or("-".into(), |c| c.iter().map(|f| f.word()).collect::<Vec<_>>().join(",")), k.place)); } }
        for p in &self.skip { s += &line("skip", &place(p)); }
        if self.remember { for q in &self.asked { s += &line("asked", q); } for w in &self.shown { s += &line("shown", &format!("{},{},{},{}|{}{}|{}", w.at[0], w.at[1], w.at[2], w.at[3], w.view.word(), if w.max { "+" } else { "" }, w.path)); } }
        let mut v: Vec<_> = self.label.iter().filter(|x| self.pins.contains(x.0)).collect();
        v.sort();
        for (p, n) in v { s += &line("label", &format!("{}|{}", n.replace('|', " "), place(p))); }
        for (n, o) in &self.looks { s += &line("theme", &format!("{}|{o}", n.replace('|', " "))); }
        for (c, k) in &self.binds { s += &line("bind", &format!("{c}|{k}")); }
        s
    }
    pub fn save(&self) {
        self.publish();
        if BLIND.load(std::sync::atomic::Ordering::Relaxed) { return; }
        store::later(crate::work::store().join("tide.txt"), self.write().into());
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
            let t = if look == "own" { Own::read("777777 808080 7f7f70 0 0").theme() } else { theme(look) }.with(&Opts { glass, ..Default::default() });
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
        let mut p = Prefs { skip: vec![r"C:\cache".into()], asked: vec!["over 1 GB = big".into()], binds: vec![("undo".into(), "Ctrl+U".into())], pins: vec![r"C:\a".into()], shown: vec![Shown { at: [-5, 1, 900, 700], view: View::Wall, max: true, path: r"C:\a|b".into() }], ..Default::default() };
        p.colls = vec![Coll { ask: "pdf last week".into(), ..Coll::new("own2".into(), "Found", 1) }];
        p.label.insert(r"C:\a".into(), "Mine".into());
        p.kept = vec![Kept { place: r"c:\a".into(), turn: true, by: Some(By::Size), cols: Some(vec![Field::Tags, Field::Size]), ..Default::default() }];
        let q = Prefs::read(&p.write());
        assert!(q.skip == p.skip && q.asked == p.asked && q.binds == p.binds && q.colls == p.colls && q.label == p.label && q.shown == p.shown && q.kept == p.kept);
        p.o.set("remember", "no");
        let q = Prefs::read(&p.write());
        assert!(q.asked.is_empty() && q.shown.is_empty(), "nothing of what was done is kept");
        assert!(Prefs::read(&Prefs::default().write()).colls.is_empty(), "taking all collections away lasts");
    }
    #[test]
    fn a_broken_or_hostile_file_does_no_harm() {
        let p = Prefs::read("version=3\nzoom=NaN\nside=1e30\nrows=-5\naccent=zzzzzz\nwindow=1,2\ncoll=a|b\nfrom=xx|C:\\\ncolls=own\n=\n===\nkept=||\nthumb=inf\nhidden=maybe\ncoll=q|zip|x|999999999999|n\nfrom=zz|C:\\u");
        assert_eq!((p.zoom, p.side, p.rows, p.thumb, p.accent, p.hidden), (100.0, 460.0, 24.0, 100.0, None, false));
        assert_eq!(p.colls.len(), 1);
        // A collection that is not taken keeps its folders to itself.
        let p = Prefs::read("version=3\ncolls=own\ncoll=a|all|no|0|A\nfrom=112233|C:\\a\ncoll=a|all|no|0|Again\nfrom=112233|C:\\b\nask=x\nbind=undo|Q\nbind=undo|Alt+F4\nbind=nothing|Ctrl+U\nbind=undo|Ctrl+U\nbind=star|\n");
        assert!(p.colls.len() == 1 && p.colls[0].from.len() == 1 && p.colls[0].ask.is_empty());
        assert_eq!(p.binds, vec![("undo".to_string(), "Ctrl+U".to_string()), ("star".into(), String::new())]);
        let many: String = (0..900).map(|n| format!("keptmore=yes|kind|-|C:\\{n}\n")).collect();
        assert_eq!(Prefs::read(&many).kept.len(), 400);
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
