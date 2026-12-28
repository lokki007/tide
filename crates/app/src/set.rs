//! The settings, drawn beside the files so that every change shows at once, and the sheet for many new names.
use crate::app::*;
use crate::cmds;
use crate::lang::{self, tr};
use crate::panel::Line;
use crate::colls::ICONS;
use crate::gfx::*;
use crate::prefs::*;
use crate::view::V;
use tide_core::kind::Group;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sec { Look, Sizes, Home, Files, Search, Colls, Rules, Windows, Privacy, Keys, About }
impl Sec {
    pub const ALL: [Sec; 11] = [Sec::Look, Sec::Sizes, Sec::Home, Sec::Files, Sec::Search, Sec::Colls, Sec::Rules, Sec::Windows, Sec::Privacy, Sec::Keys, Sec::About];
    fn name(self) -> &'static str { ["Look", "Sizes", "First screen", "Files", "Search", "Collections", "Rules", "Windows", "Privacy", "Shortcuts", "About"][self as usize] }
    fn glyph(self) -> &'static str { ["\u{E790}", "\u{E740}", "\u{E80F}", "\u{E8FD}", "\u{E721}", "\u{E8F1}", "\u{E8AB}", "\u{E7C4}", "\u{E72E}", "\u{E765}", "\u{E946}"][self as usize] }
}
#[derive(Clone, Debug, PartialEq)]
pub enum CollDo { New, Back, Open(String), Folders(String), Rename(String), Remove(String), Up(String), Icon(String), Only(String, Group), Deep(String), Colour(String, usize), Drop(String, usize) }

/// Where the next thing goes.
struct Pen { x: f32, y: f32, w: f32 }
enum Ctl<'a> { Switch(&'static str), Slide(&'static str, f32, f32, &'a dyn Fn(f32) -> String), Pick(&'static str, &'a [(&'a str, &'a str)]), Toggle(bool, Act), Buttons(&'a [(&'a str, Act)]) }

fn head(v: &mut V, p: &mut Pen, t: &str) { p.y += 8.0; v.put(t, Font::Strong, rect(p.x, p.y, p.w, 28.0), Side::Left, v.acc); p.y += 34.0; }
fn say(v: &mut V, p: &mut Pen, t: &str) { p.y += v.g.para(&tr(t), Font::Small, p.x, p.y, p.w, v.d) + 12.0; }
fn switch(v: &mut V, x: f32, y: f32, on: bool, act: Act) {
    let r = rect(x, y, 46.0, 26.0);
    v.g.fill(r, 13.0, if on { v.acc } else { v.s.a(1.6) });
    if v.over(r) || !on { v.g.line(r, 13.0, v.t.a(if v.over(r) { 0.6 } else { 0.25 })); }
    v.g.fill(rect(if on { r.right() - 23.0 } else { r.x + 3.0 }, r.y + 3.0, 20.0, 20.0), 10.0, if on { Col(0x0c1012, 0.92) } else { v.t.a(0.8) });
    v.role(r.pad(-6.0, -4.0), act, "", Role::Switch(on));
}
/// How wide a small button with these words is.
fn wide(v: &V, t: &str) -> f32 { v.g.width(&tr(t), Font::Text) + 24.0 }
fn opt(a: &App, v: &mut V, p: &mut Pen, name: &str, help: &str, c: Ctl) {
    // How much room the thing on the right wants; when that is too much it goes below.
    let need = match &c { Ctl::Switch(_) | Ctl::Toggle(..) => 46.0, Ctl::Slide(..) => 244.0, Ctl::Pick(_, o) => o.iter().map(|o| wide(v, o.0) + 2.0).sum(), Ctl::Buttons(b) => b.iter().map(|b| wide(v, b.0) + 6.0).sum() };
    let below = need > p.w * 0.56;
    let tw = if below { p.w } else { p.w - need - 24.0 };
    let top = p.y;
    let named = tr(name).into_owned();
    // A name may be longer in another language.
    let mut h = v.g.para(&named, Font::Text, p.x, top + 3.0, tw, v.t).max(20.0) + 6.0;
    if !help.is_empty() { h += v.g.para(&tr(help), Font::Small, p.x, top + h, tw, v.d); }
    let (cx, cy) = if below { h += 6.0; (p.x, top + h) } else { (p.x + p.w - need, top) };
    v.about = named;
    match c {
        Ctl::Switch(k) => { let on = a.prefs.get(k) == "yes"; switch(v, cx, cy, on, Act::Set(k, if on { "no" } else { "yes" }.into())) }
        Ctl::Toggle(on, act) => switch(v, cx, cy, on, act),
        Ctl::Slide(k, lo, hi, f) => { let n: f32 = a.prefs.get(k).parse().unwrap_or(lo); v.slider(rect(cx + 8.0, cy, 156.0, 28.0), k, lo, hi, n); let t = tr(&f(n)).into_owned(); if let Some(h) = v.hot.last_mut() { h.name = format!("{}, {t}", h.name); } v.g.text(&t, Font::Small, rect(cx + 176.0, cy, 68.0, 28.0), Side::Right, v.d); if below { h += 30.0; } }
        Ctl::Pick(k, o) => {
            let now = a.prefs.get(k);
            let (mut x, mut y) = (cx, cy);
            for (t, val) in o { let w = wide(v, t); if x + w > p.x + p.w + 1.0 { x = cx; y += 34.0; } let b = rect(x, y, w, 30.0); let on = now == *val; if on { v.g.line(b, 12.0, v.acc); } v.button(b, "", t, Act::Set(k, (*val).into()), on, true); if let Some(h) = v.hot.last_mut() { h.role = Role::Switch(on); } x += w + 2.0; }
            if below { h += y - cy + 30.0; }
        }
        Ctl::Buttons(b) => { let (mut x, mut y) = (cx, cy); for (t, act) in b { let w = wide(v, t); if x + w > p.x + p.w + 1.0 { x = cx; y += 36.0; } let r = rect(x, y, w, 30.0); v.g.line(r, 12.0, v.rim); v.button(r, "", t, act.clone(), false, true); x += w + 6.0; } if below { h += y - cy + 30.0; } }
    }
    v.about.clear();
    p.y = top + h.max(30.0) + 16.0;
}
/// Small buttons one after another, on as many lines as they need. A tall one is something that is chosen.
fn chips(v: &mut V, p: &mut Pen, l: &[(String, Act, Option<bool>)]) {
    let mut x = p.x;
    for (t, act, on) in l {
        let w = (v.g.width(t, Font::Text) + 24.0).min(p.w);
        if x > p.x && x + w > p.x + p.w + 1.0 { x = p.x; p.y += 34.0; }
        let b = rect(x, p.y, w, 30.0);
        if *on == Some(true) { v.g.line(b, 12.0, v.acc); } else if on.is_none() { v.g.line(b, 12.0, v.rim); }
        v.raw(b, "", t, act.clone(), *on == Some(true), true);
        if let (Some(on), Some(h)) = (on, v.hot.last_mut()) { h.role = Role::Switch(*on); }
        x += w + 4.0;
    }
    p.y += 40.0;
}
fn percent(n: f32) -> String { format!("{n:.0} %") }

pub fn draw(a: &mut App, v: &mut V, r: Rect) {
    let Some(sec) = a.setting else { return };
    v.on(r, Act::Drag);
    v.put("Settings", Font::Title, rect(r.x + 20.0, r.y + 10.0, 200.0, 36.0), Side::Left, v.t);
    v.small(rect(r.right() - 46.0, r.y + 11.0, 34.0, 34.0), "\u{E8BB}", "Close the settings", Act::Setup(None), true);
    // The names of the parts: beside the page when there is room, else above it.
    let beside = r.w > 600.0;
    let col = Sec::ALL.iter().map(|s| v.g.width(&tr(s.name()), Font::Text) + 46.0).fold(168.0, f32::max).min(230.0);
    let mut page = if beside { rect(r.x + col + 32.0, r.y + 56.0, r.w - col - 56.0, r.h - 64.0) } else { rect(r.x + 20.0, r.y + 56.0, r.w - 40.0, r.h - 64.0) };
    let (mut x, mut y) = (r.x + 12.0, r.y + 56.0);
    for s in Sec::ALL {
        let w = if beside { col } else { v.g.width(&tr(s.name()), Font::Text) + 46.0 };
        if !beside && x + w > r.right() - 10.0 { x = r.x + 12.0; y += 36.0; }
        // Choosing the part that is open already leaves it open.
        v.button(rect(x, y, w, 34.0), s.glyph(), s.name(), if s == sec { Act::Drag } else { Act::Setup(Some(s)) }, s == sec, true);
        if beside { y += 36.0 } else { x += w + 2.0 }
    }
    if !beside { let d = y + 46.0 - page.y; page = rect(page.x, page.y + d, page.w, (page.h - d).max(0.0)); }
    let s = a.pane.x.clamp(0.0, a.pane_room);
    let mut p = Pen { x: page.x, y: page.y - s, w: page.w - 14.0 };
    let from = v.hot.len();
    let g = v.g;
    g.clip(page.pad(-8.0, 0.0), || match sec {
        Sec::Look => look(a, v, &mut p),
        Sec::Sizes => sizes(a, v, &mut p),
        Sec::Home => first(a, v, &mut p),
        Sec::Files => files(a, v, &mut p),
        Sec::Search => search(a, v, &mut p),
        Sec::Rules => rules(a, v, &mut p),
        Sec::Colls => collections(a, v, &mut p),
        Sec::Windows => windows(a, v, &mut p),
        Sec::Privacy => privacy(a, v, &mut p),
        Sec::Keys => keys(a, v, &mut p),
        Sec::About => about(a, v, &mut p),
    });
    for h in &mut v.hot[from..] { h.r = h.r.clip(&page.pad(-8.0, 0.0)); }
    let seen = page.pad(-8.0, 0.0);
    v.tips.retain(|t| seen.has(t.0.x + t.0.w / 2.0, t.0.y + t.0.h / 2.0) || !page.has(t.0.x, t.0.y));
    let tall = p.y + s - page.y;
    a.pane_room = (tall - page.h).max(0.0);
    if a.pane_room > 0.0 { let h = (page.h * page.h / tall).max(34.0); v.g.fill(rect(r.right() - 9.0, page.y + (page.h - h) * s / a.pane_room, 3.0, h), 1.5, v.d.a(0.45)); }
}
fn look(a: &mut App, v: &mut V, p: &mut Pen) {
    head(v, p, "Theme");
    opt(a, v, p, "Follow the light and dark of Windows", "One theme by day and another by night, whenever Windows changes.", Ctl::Switch("auto"));
    if a.prefs.auto {
        for (k, t) in [("day", "By day"), ("night", "By night")] {
            v.put(t, Font::Text, rect(p.x, p.y, p.w, 26.0), Side::Left, v.t);
            p.y += 28.0;
            v.about = tr(t).into_owned();
            let l: Vec<(String, Act, Option<bool>)> = LOOKS.into_iter().map(|(key, n)| (tr(n).into_owned(), Act::Set(k, key.into()), Some(a.prefs.get(k) == key))).collect();
            chips(v, p, &l);
            v.about.clear();
        }
    } else { themes(a, v, p); }
    if a.prefs.look == "own" || a.prefs.auto && [&a.prefs.day, &a.prefs.night].iter().any(|l| *l == "own") { own(a, v, p); }
    head(v, p, "Highlight colour");
    let theirs = tr("From the theme").into_owned();
    let mut x = p.x;
    for c in std::iter::once(None).chain(ACCENTS.into_iter().map(Some)) {
        let own = Theme { accent: Col(0, 1.0), ..a.theme.clone() }.with(&Opts { accent: c, ..Default::default() }).accent;
        let w = if c.is_none() { v.g.width(&theirs, Font::Text) + 24.0 } else { 34.0 };
        if x + w > p.x + p.w { x = p.x; p.y += 38.0; }
        let b = rect(x, p.y, w, 32.0);
        let on = a.prefs.accent == c;
        let act = Act::Set("accent", c.map_or("auto".into(), |c| format!("{c:06x}")));
        if c.is_none() { if on { v.g.line(b, 12.0, v.acc); } v.button(b, "", "From the theme", act, on, true) } else {
            v.g.fill(rect(b.x + 5.0, b.y + 5.0, 22.0, 22.0), 11.0, own);
            if on || v.over(b) { v.g.line(rect(b.x + 1.0, b.y + 1.0, 30.0, 30.0), 15.0, v.t.a(if on { 1.0 } else { 0.5 })); }
            v.role(b, act, &format!("{}: {}", tr("Highlight colour"), tr(c.and_then(|c| ACCENTS.iter().position(|x| *x == c)).map_or("", |n| crate::prefs::HUES[n]))), Role::Switch(on));
        }
        x += w + 4.0;
    }
    p.y += 52.0;
    head(v, p, "Font and language");
    let f = a.prefs.font.clone();
    opt(a, v, p, "Font", &if f.is_empty() { tr("The one of Windows. This is how it looks: 1234567890, il1 O0.").into_owned() } else { format!("{f}: {}", tr("This is how it looks: 1234567890, il1 O0.")) }, Ctl::Buttons(&if f.is_empty() { vec![("Choose", Act::Cmd("font"))] } else { vec![("Choose", Act::Cmd("font")), ("As it came", Act::Set("font", String::new()))] }));
    let l: Vec<(&str, &str)> = std::iter::once(("As Windows has it", "auto")).chain(lang::LANGS.iter().map(|l| (l.1, l.0))).collect();
    opt(a, v, p, "Language", "All but English were translated by an AI and not yet read by somebody who grew up with them. Corrections are welcome.", Ctl::Pick("lang", &l));
    head(v, p, "Shape and movement");
    opt(a, v, p, "Glass", "Left lets more of the desktop through, right is solid.", Ctl::Slide("glass", 0.0, 100.0, &|n| if n < 45.0 { "Clearer".into() } else if n > 55.0 { "Solid".into() } else { "Normal".into() }));
    opt(a, v, p, "Corners", "", Ctl::Slide("round", 0.0, 180.0, &|n| if n < 8.0 { "Square".into() } else { percent(n) }));
    if !a.theme.one || a.prefs.look != "own" && !theme(&a.prefs.look).one { opt(a, v, p, "Space between the pieces", "", Ctl::Slide("gap", 0.0, 220.0, &percent)); }
    opt(a, v, p, "Movement", "How things come in and settle.", Ctl::Pick("feel", &[("Heavy", "heavy"), ("Springy", "springy"), ("Relaxed", "relaxed"), ("Quick", "quick"), ("Snappy", "snap"), ("None", "none")]));
    opt(a, v, p, "Back to normal", "Theme, colour, shape and movement as they came.", Ctl::Buttons(&[("Reset the look", Act::Do("reset-look"))]));
}
fn themes(a: &mut App, v: &mut V, p: &mut Pen) {
    let cols = (p.w / 150.0).floor().clamp(2.0, 4.0);
    let (cw, ch) = (p.w / cols, 108.0);
    for (i, (key, name)) in LOOKS.into_iter().enumerate() {
        let c = rect(p.x + (i as f32 % cols) * cw, p.y + (i as f32 / cols).floor() * ch, cw, ch).pad(4.0, 4.0);
        let on = a.prefs.look == key || key == "glass" && !LOOKS.iter().any(|l| l.0 == a.prefs.look);
        let t = if key == "tint" && on { a.theme.clone() } else if key == "own" { Own::read(&a.prefs.own).theme() } else { theme(key) };
        // A small window in that look.
        let b = rect(c.x, c.y, c.w, c.h - 26.0);
        v.g.fill(b, 12.0, if key == "tint" { Col(0x2c6a78, 1.0) } else { Col(0x4a5c60, 1.0) });
        let k = t.radius * 0.38;
        if t.one { v.g.fill(b.pad(8.0, 8.0), k, t.tint); v.g.line(b.pad(8.0, 8.0), k, t.rim); }
        for q in [rect(b.x + 8.0, b.y + 8.0, b.w - 16.0, 14.0), rect(b.x + 8.0, b.y + 26.0, b.w * 0.24, b.h - 34.0), rect(b.x + 12.0 + b.w * 0.24, b.y + 26.0, b.w * 0.76 - 20.0, b.h - 34.0)] { if !t.one { v.g.fill(q, k.min(7.0), t.tint); v.g.line(q, k.min(7.0), t.rim); } }
        let x = b.x + 18.0 + b.w * 0.24;
        for n in 0..3 { let y = b.y + 32.0 + n as f32 * 11.0; if n == 1 { v.g.fill(rect(x - 3.0, y - 3.0, b.w * 0.66 - 14.0, 10.0), 3.0, t.sel.a(1.4)); } v.g.fill(rect(x, y, b.w * [0.34, 0.46, 0.28][n], 4.0), 2.0, if n == 1 { t.accent } else { t.text.a(0.8) }); }
        if on { v.g.line(b, 12.0, v.acc); v.g.line(b.pad(1.0, 1.0), 11.0, v.acc); } else if v.over(c) { v.g.line(b, 12.0, v.t.a(0.6)); }
        v.put(name, Font::Small, rect(c.x, c.bottom() - 25.0, c.w, 24.0), Side::Mid, if on { v.t } else { v.d });
        v.role(c, Act::Set("look", key.into()), &tr(name), Role::Switch(on));
    }
    p.y += (LOOKS.len() as f32 / cols).ceil() * ch + 14.0;
}
/// Hue, strength and lightness of a colour, each from 0 to 1.
fn hsl(c: u32) -> [f32; 3] {
    let [r, g, b] = [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((hi + lo) / 2.0, hi - lo);
    if d < 0.001 { return [0.0, 0.0, l]; }
    let h = if hi == r { (g - b) / d + if g < b { 6.0 } else { 0.0 } } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [h / 6.0, d / (1.0 - (2.0 * l - 1.0).abs()).max(0.001), l]
}
fn rgb([h, s, l]: [f32; 3]) -> u32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let part = |n: f32| { let k = (n + h * 12.0) % 12.0; ((l - c / 2.0 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round().clamp(0.0, 255.0) as u32 };
    part(0.0) << 16 | part(8.0) << 8 | part(4.0)
}
thread_local! {
    /// The sliders of a grey have no hue to stand at, so where they stood is kept as long as the colour is the same.
    static STOOD: std::cell::RefCell<[(u32, [f32; 3]); 3]> = Default::default();
    static FACES: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}
fn stood(n: usize, c: u32) -> [f32; 3] { STOOD.with(|s| { let mut s = s.borrow_mut(); if s[n].0 != c || s[n].1 == [0.0; 3] { s[n] = (c, hsl(c)); } s[n].1 }) }
const OWN: [[&str; 3]; 3] = [["@own00", "@own01", "@own02"], ["@own10", "@own11", "@own12"], ["@own20", "@own21", "@own22"]];
/// One slider of a colour was moved. True when `k` was one.
pub fn own_slid(o: &mut Own, k: &str, v: f32) -> bool {
    if k == "@solid" { o.solid = v.clamp(0.0, 100.0); return true; }
    let Some((n, i)) = OWN.iter().enumerate().find_map(|(n, r)| r.iter().position(|x| *x == k).map(|i| (n, i))) else { return false };
    let c = match n { 0 => &mut o.back, 1 => &mut o.text, _ => &mut o.accent };
    let mut h = stood(n, *c);
    h[i] = (v / 1000.0).clamp(0.0, 1.0);
    *c = rgb(h);
    STOOD.with(|s| s.borrow_mut()[n] = (*c, h));
    true
}
/// Where such a slider stands.
pub fn own_at(o: &Own, k: &str) -> Option<f32> {
    if k == "@solid" { return Some(o.solid); }
    let (n, i) = OWN.iter().enumerate().find_map(|(n, r)| r.iter().position(|x| *x == k).map(|i| (n, i)))?;
    Some(stood(n, [o.back, o.text, o.accent][n])[i] * 1000.0)
}
/// The sliders for a look of one's own.
fn own(a: &mut App, v: &mut V, p: &mut Pen) {
    head(v, p, "Your own look");
    say(v, p, "Everything changes while you drag. Whatever you choose, text is kept readable.");
    let o = Own::read(&a.prefs.own);
    let lw = (p.w * 0.26).clamp(90.0, 170.0);
    for (n, (t, c)) in [("Behind everything", o.back), ("Text", o.text), ("Highlight", o.accent)].into_iter().enumerate() {
        v.g.fill(rect(p.x, p.y + 1.0, 28.0, 28.0), 14.0, Col(c, 1.0));
        v.g.line(rect(p.x, p.y + 1.0, 28.0, 28.0), 14.0, v.t.a(0.5));
        v.put(t, Font::Text, rect(p.x + 40.0, p.y, lw, 30.0), Side::Left, v.t);
        let h = stood(n, c);
        let (x, w) = (p.x + 48.0 + lw, (p.w - lw - 56.0 - 44.0) / 3.0);
        for i in 0..3 {
            v.about = format!("{}, {}", tr(t), tr(["Colour", "Strength", "Lightness"][i]));
            let r = rect(x + i as f32 * (w + 22.0), p.y + 1.0, w.max(30.0), 28.0);
            v.slider(r, OWN[n][i], 0.0, 1000.0, h[i] * 1000.0);
            v.g.text(&tr(["Colour", "Strength", "Lightness"][i]), Font::Small, rect(r.x, r.y + 20.0, r.w, 18.0), Side::Left, v.d);
        }
        v.about.clear();
        p.y += 46.0;
    }
    v.about = tr("How solid").into_owned();
    v.put("How solid", Font::Text, rect(p.x + 40.0, p.y, lw, 30.0), Side::Left, v.t);
    v.slider(rect(p.x + 48.0 + lw, p.y + 1.0, (p.w - lw - 100.0) / 3.0, 28.0), "@solid", 0.0, 100.0, o.solid);
    v.about.clear();
    p.y += 42.0;
    opt(a, v, p, "One sheet", "No gaps between the pieces.", Ctl::Toggle(o.one, Act::OwnColour(3, !o.one as u32)));
    let name = a.look_name();
    if !a.prefs.looks.is_empty() {
        let l: Vec<(String, Act, Option<bool>)> = a.prefs.looks.iter().map(|(n, w)| (n.clone(), Act::Set("own", w.clone()), Some(name.as_ref() == Some(n)))).collect();
        chips(v, p, &l);
    }
    let mut b = vec![("Keep it under a name", Act::Cmd("name-look")), ("Save as a file", Act::Cmd("save-look")), ("Take one from a file", Act::Cmd("load-look"))];
    if name.is_some() { b.push(("Remove this one", Act::Cmd("drop-look"))); }
    opt(a, v, p, "Keep and share", "A file holds only colours, so it is safe to take one from somebody else.", Ctl::Buttons(&b));
}
impl App {
    /// The fonts of this PC to choose from. Every window shows the one that is picked at once.
    pub fn font_menu(&mut self) {
        let Some(all) = FACES.with(|f| f.borrow().clone()) else {
            self.say("Looking for the fonts", false);
            return self.work.later(|_| crate::faces::families(), |a, v| { let any = !v.is_empty(); FACES.with(|f| *f.borrow_mut() = Some(v)); if any { a.toast = None; a.font_menu() } else { a.say("Windows gave no list of fonts", false) } });
        };
        let from = Some((self.mouse.0 - 160.0, self.mouse.1 - 60.0));
        self.list("font", "Font", "Find a font", from, move |a, _| {
            std::iter::once(String::new()).chain(all.iter().cloned()).map(|n| { let on = a.prefs.font == n; let t = if n.is_empty() { tr("As it came").into_owned() } else { n.clone() }; Line::new("", t, move |a| { a.set("font", &n, true); After::None }).own().on(on) }).collect()
        });
    }
    pub fn drop_look(&mut self) { if let Some(n) = self.look_name() { self.prefs.looks.retain(|l| l.0 != n); self.prefs.save(); self.say("Removed. The colours stay until you choose others", false) } }
}
fn sizes(a: &mut App, v: &mut V, p: &mut Pen) {
    head(v, p, "How large things are");
    opt(a, v, p, "Text and buttons", "Also with Ctrl and plus or minus. Ctrl and 0 is normal.", Ctl::Pick("zoom", &[("80", "80"), ("90", "90"), ("100", "100"), ("110", "110"), ("125", "125"), ("150", "150"), ("175", "175"), ("200", "200")]));
    opt(a, v, p, "Height of a line", "In a list you can also hold Ctrl and turn the wheel.", Ctl::Slide("rows", 24.0, 64.0, &|n| if n < 30.0 { "Compact".into() } else if n > 42.0 { "Roomy".into() } else { "Normal".into() }));
    opt(a, v, p, "Pictures in a grid or on the wall", "There, hold Ctrl and turn the wheel.", Ctl::Slide("thumb", 45.0, 320.0, &percent));
    opt(a, v, p, "Text in the preview", "Over the preview, hold Ctrl and turn the wheel. A picture comes closer with the wheel alone.", Ctl::Slide("print", 70.0, 260.0, &percent));
    opt(a, v, p, "Back to normal", "", Ctl::Buttons(&[("Reset these sizes", Act::Do("reset-sizes"))]));
    head(v, p, "How wide the pieces are");
    say(v, p, "Drag the line between any two pieces: the side bar, the list, the preview, the columns, the two sides. Two clicks on a line put it back. Everything you set is remembered.");
    opt(a, v, p, "All lines", "", Ctl::Buttons(&[("Put them all back", Act::Do("widths"))]));
}
fn files(a: &mut App, v: &mut V, p: &mut Pen) {
    head(v, p, "In the lists");
    opt(a, v, p, "Hidden files", "Files that Windows and programs keep out of sight. Also Ctrl+H.", Ctl::Switch("hidden"));
    opt(a, v, p, "Folders first", "When a list is in order of name or kind.", Ctl::Switch("first"));
    opt(a, v, p, "Dates", "", Ctl::Pick("dates", &[("3 days ago", "ago"), ("24 Dec 2026", "date")]));
    opt(a, v, p, "Mark what just came in", "A small dot on files of the last three minutes.", Ctl::Switch("glow"));
    opt(a, v, p, "Sizes of folders", "Worked out from the list of file names Tide already keeps.", Ctl::Switch("sums"));
    opt(a, v, p, "How many things are in a folder", "", Ctl::Switch("counts"));
    opt(a, v, p, "A bar for the size", "Behind each line: how much of this folder it takes.", Ctl::Switch("bars"));
    opt(a, v, p, "Changes that Git knows of", "Small marks on files that are new, changed or in conflict since the last commit.", Ctl::Switch("git"));
    say(v, p, "A right click on the headings of the full list chooses its columns. A second click on a heading turns the order around.");
    head(v, p, "Looking inside");
    opt(a, v, p, "Notes and tables as plain text", "Otherwise headings, lists and tables are set out nicely.", Ctl::Switch("plain"));
    opt(a, v, p, "Sound", "Films and music never start by themselves.", Ctl::Slide("loud", 0.0, 100.0, &percent));
    opt(a, v, p, "A picture of the slideshow stays", "", Ctl::Slide("secs", 1.0, 30.0, &|n| format!("{n:.0} seconds")));
    head(v, p, "Zips");
    opt(a, v, p, "Delete the zip after unpacking", "To the Recycle Bin, and only when everything came out whole.", Ctl::Switch("binzip"));
    head(v, p, "Opening");
    opt(a, v, p, "Open with one click", "Otherwise one click chooses and two clicks open.", Ctl::Switch("single"));
    opt(a, v, p, "When Tide starts", "All windows come back after a restart, each at its place. Folders that are gone are left out.", Ctl::Pick("start", &[("The first screen", "home"), ("The last folder", "last"), ("All windows as they were", "all")]));
    head(v, p, "For people who write code");
    let t = crate::tools::found().iter().map(|t| t.name).collect::<Vec<_>>().join(" and ");
    let help = format!("Your projects in the side bar, and buttons for the terminal{}.", if t.is_empty() { String::new() } else { format!(" and for {t}") });
    opt(a, v, p, "Projects and tools", &help, Ctl::Switch("code"));
    opt(a, v, p, "Paths in Linux style", "For tools that run in Linux on this PC.", Ctl::Pick("linux", &[("/mnt/c/folder", "mnt"), ("/c/folder", "short")]));
}
/// What stands on the first screen and in the side bar, and what counts as large and old.
fn first(a: &mut App, v: &mut V, p: &mut Pen) {
    for (key, all, t, help) in [("blocks", BLOCKS.as_slice(), "On the first screen", "The arrow moves a block up."), ("parts", PARTS.as_slice(), "In the side bar", "A click on a heading there folds a part up.")] {
        head(v, p, t);
        say(v, p, help);
        let now = a.prefs.get(key);
        let mut l: Vec<&(&str, &str)> = now.split(',').filter_map(|w| all.iter().find(|b| b.0 == w)).collect();
        let shown = l.len();
        l.extend(all.iter().filter(|b| !has(&now, b.0)));
        for (n, (w, name)) in l.into_iter().enumerate() {
            let r = rect(p.x, p.y, p.w, 36.0);
            let on = n < shown;
            v.g.fill(r.pad(0.0, 1.0), 10.0, v.s.a(if on { 0.5 } else { 0.2 }));
            v.put(name, Font::Text, rect(r.x + 14.0, r.y, r.w - 120.0, r.h), Side::Left, if on { v.t } else { v.d });
            v.about = tr(name).into_owned();
            if on && n > 0 { v.small(rect(r.right() - 102.0, r.y + 2.0, 34.0, 32.0), "\u{E74A}", "Further up", Act::Raise(key, w), true); }
            switch(v, r.right() - 58.0, r.y + 5.0, on, Act::Flip(key, w));
            v.about.clear();
            p.y += 38.0;
        }
        p.y += 6.0;
        if key == "blocks" && has(&now, "agents") && !a.prefs.makers { say(v, p, "“Made by agents today” stays empty until “Say which AI agent made a file” is on, under Privacy."); }
    }
    opt(a, v, p, "Back to normal", "", Ctl::Buttons(&[("Reset both lists", Act::Do("reset-blocks"))]));
    head(v, p, "To clear out");
    opt(a, v, p, "Large files start at", "", Ctl::Pick("large", &[("100 MB", "100"), ("500 MB", "500"), ("1 GB", "1000"), ("5 GB", "5000"), ("20 GB", "20000")]));
    opt(a, v, p, "Old files start at", "Not changed for so long.", Ctl::Pick("months", &[("3 months", "3"), ("6 months", "6"), ("1 year", "12"), ("2 years", "24"), ("5 years", "60")]));
    opt(a, v, p, "Tell when a drive is nearly full", "Once for each drive, when less than this is free.", Ctl::Pick("full", &[("Never", "0"), ("5 GB", "5"), ("20 GB", "20"), ("50 GB", "50"), ("100 GB", "100"), ("200 GB", "200")]));
}
fn search(a: &mut App, v: &mut V, p: &mut Pen) {
    head(v, p, "What you can type");
    let k = (p.w * 0.46).min(260.0);
    for (t, b) in [("invoice pdf last week", "Words, kinds and days together"), ("over 1 GB, under 5 MB, 2 to 10 MB", "By size"), ("March 2025", "By month or year"), ("invoice -draft", "Without a word"), ("\"exact words\"", "Together, in this order"), ("*.psd", "* for anything, ? for one letter"), ("4k, 1920x1080, wider than 1920", "Pictures by their size"), ("inside: contract", "Inside text files. Esc stops it"), ("tag:red, starred, note:paid", "What you marked")] {
        let h = v.g.para(t, Font::Text, p.x, p.y + 3.0, k, v.t).max(v.g.para(&tr(b), Font::Text, p.x + k + 14.0, p.y + 3.0, p.w - k - 14.0, v.d));
        p.y += h + 9.0;
    }
    p.y += 10.0;
    opt(a, v, p, "Remember what was searched", "A click into the empty bar offers it again. Goes together with the folders you opened.", Ctl::Switch("remember"));
    head(v, p, "Folders left out");
    say(v, p, "No search looks into these. They open as always. A right click on a folder leaves it out, or takes it in again.");
    if a.prefs.skip.is_empty() { v.put("None", Font::Text, rect(p.x, p.y, p.w, 30.0), Side::Left, v.d); p.y += 36.0; }
    for (n, d) in a.prefs.skip.clone().iter().enumerate() {
        let t = middle(v, &d.to_string_lossy(), p.w - 50.0);
        v.g.text(&t, Font::Text, rect(p.x, p.y, p.w - 50.0, 34.0), Side::Left, v.t);
        v.about = t;
        v.small(rect(p.x + p.w - 36.0, p.y, 34.0, 34.0), "\u{E711}", "Search in it again", Act::Unskip(n), true);
        v.about.clear();
        p.y += 36.0;
    }
}
fn rules(a: &mut App, v: &mut V, p: &mut Pen) {
    head(v, p, "Rules for new files");
    say(v, p, "When a file like this lands in a folder, move it there. Every move can be undone and is written down. Nothing happens until you switch this on.");
    opt(a, v, p, "Use the rules", "", Ctl::Switch("rules"));
    for (n, r) in a.prefs.moves.clone().into_iter().enumerate() {
        let top = p.y;
        let mut q = Pen { x: p.x + 14.0, y: top + 12.0, w: p.w - 28.0 };
        // Drawn after its size is known, so the shade behind it goes by the size it had last time.
        let trouble = tide_core::rules::trouble(&a.prefs.moves, n);
        let mb = |b: Option<u64>| b.map(|b| tide_core::dir::size_words(b));
        v.about = format!("{} {}", tr("Rule"), n + 1);
        v.g.text(&format!("{} {}", tr("Rule"), n + 1), Font::Strong, rect(q.x, q.y, q.w - 120.0, 28.0), Side::Left, v.t);
        v.small(rect(q.x + q.w - 98.0, q.y - 2.0, 34.0, 32.0), "\u{E74D}", "Remove this rule", Act::RuleDo("remove", n), true);
        switch(v, q.x + q.w - 48.0, q.y + 1.0, r.on, Act::RuleDo("on", n));
        q.y += 36.0;
        v.put("New files in", Font::Small, rect(q.x, q.y, q.w, 22.0), Side::Left, v.d);
        q.y += 24.0;
        let at = middle(v, &r.folder.to_string_lossy(), q.w - 30.0);
        chips(v, &mut q, &[(at, Act::RuleDo("folder", n), None)]);
        v.put("that are", Font::Small, rect(q.x, q.y, q.w, 22.0), Side::Left, v.d);
        q.y += 24.0;
        let kind = r.kind.map_or(tr("Any kind").into_owned(), |k| tr(crate::view::kinds(k)).into_owned());
        let name = if r.name.is_empty() { tr("Any name").into_owned() } else { format!("{} {}", tr("called"), r.name) };
        let more = mb(r.bigger).map_or(tr("Any size").into_owned(), |b| format!("{} {b}", tr("over")));
        let less = mb(r.smaller).map_or(tr("No limit").into_owned(), |b| format!("{} {b}", tr("under")));
        chips(v, &mut q, &[(kind, Act::RuleDo("kind", n), None), (name, Act::RuleDo("name", n), None), (more, Act::RuleDo("bigger", n), None), (less, Act::RuleDo("smaller", n), None)]);
        v.put("go to", Font::Small, rect(q.x, q.y, q.w, 22.0), Side::Left, v.d);
        q.y += 24.0;
        let to = middle(v, &r.to.to_string_lossy(), q.w - 30.0);
        chips(v, &mut q, &[(to, Act::RuleDo("to", n), None)]);
        if let Some(t) = trouble { q.y += v.g.para(&tr(&t), Font::Small, q.x, q.y, q.w, Col(0xe39a5c, 1.0)) + 8.0; }
        v.about.clear();
        v.g.line(rect(p.x, top, p.w, q.y - top + 2.0), 14.0, v.rim);
        p.y = q.y + 14.0;
    }
    let b = rect(p.x, p.y, wide(v, "New rule") + 26.0, 36.0);
    v.g.line(b, 12.0, v.acc);
    v.button(b, "\u{E710}", "New rule", Act::RuleDo("new", 0), false, true);
    p.y += 52.0;
    opt(a, v, p, "Try them", "Shows what the rules that are on would do with the files there now. Nothing moves until you say so.", Ctl::Buttons(&[("Try", Act::Do("try-rules"))]));
    opt(a, v, p, "What they did", "", Ctl::Buttons(&[("Open the list", Act::Do("rule-log"))]));
    head(v, p, "In one go");
    opt(a, v, p, "Sort Downloads by kind", "Pictures, documents and so on each get a folder. Shown first, and undone in one go.", Ctl::Buttons(&[("Show me", Act::Cmd("sort-downloads"))]));
}
fn collections(a: &mut App, v: &mut V, p: &mut Pen) {
    head(v, p, "Collections");
    say(v, p, "A collection shows several folders as one. The files stay where they are. Each folder has a colour, so you can see where a file comes from.");
    for (n, c) in a.prefs.colls.clone().into_iter().enumerate() {
        let open = a.opened.as_deref() == Some(&c.id);
        let top = p.y;
        let id = || c.id.clone();
        let lines = c.from.len().max(1) as f32;
        // How many lines the kinds need, so that the card is as tall as what stands in it.
        let kinds: Vec<(Group, &str, f32)> = Group::EVERY.into_iter().filter(|g| *g != Group::Folders).map(|g| (g, if g == Group::Pictures { "Pictures and videos" } else { g.word() })).map(|(g, t)| (g, t, v.g.width(&tr(t), Font::Text) + 22.0)).collect();
        let (mut x, mut rows) = (0.0, 1.0);
        for k in &kinds { if x + k.2 > p.w - 18.0 { x = 0.0; rows += 1.0; } x += k.2 + 2.0; }
        let asks = !c.ask.is_empty();
        let tall = if open && asks { 48.0 + 36.0 + 42.0 } else if open { 48.0 + lines * 36.0 + 4.0 + 46.0 + 26.0 + rows * 34.0 + 10.0 + 42.0 + 42.0 } else { 48.0 };
        let b = rect(p.x, top, p.w, tall);
        v.g.fill(b, 14.0, v.s.a(0.45));
        v.about = if c.name.is_empty() { tr("No name").into_owned() } else { c.name.clone() };
        v.role(rect(b.x, b.y, b.w, 48.0), Act::Coll(CollDo::Open(id())), "", Role::Switch(open));
        let ic = rect(b.x + 8.0, b.y + 8.0, 32.0, 32.0);
        if open { v.small(ic, ICONS[c.icon % ICONS.len()], "Another sign", Act::Coll(CollDo::Icon(id())), true) } else { v.g.text(ICONS[c.icon % ICONS.len()], Font::Glyph, ic, Side::Mid, v.d); }
        let nr = rect(b.x + 48.0, b.y + 9.0, (b.w - 200.0).max(80.0), 30.0);
        if let Some((_, e)) = a.naming.as_ref().filter(|x| x.0 == c.id) { v.g.fill(nr, 8.0, v.well); v.g.line(nr, 8.0, v.acc); v.edit(e, nr.pad(8.0, 0.0), Font::Text); v.on(nr, Act::Drag); } else {
            let w = v.g.text(&if c.name.is_empty() { tr("No name") } else { c.name.as_str().into() }, Font::Strong, nr, Side::Left, v.t);
            // The colours tell at a glance how many folders there are.
            if !open { for (i, s) in c.from.iter().take(12).enumerate() { v.g.fill(rect(nr.x + w + 16.0 + i as f32 * 15.0, nr.y + 10.0, 10.0, 10.0), 5.0, Col(s.colour, 1.0)); } }
            if open { v.small(rect(nr.x + w + 8.0, nr.y, 32.0, 30.0), "\u{E70F}", "Another name", Act::Coll(CollDo::Rename(id())), true); }
        }
        v.g.text(if open { "\u{E70E}" } else { "\u{E70D}" }, Font::Glyph, rect(b.right() - 40.0, b.y, 30.0, 48.0), Side::Mid, v.d);
        if n > 0 { v.small(rect(b.right() - 78.0, b.y + 8.0, 34.0, 32.0), "\u{E74A}", "Further up", Act::Coll(CollDo::Up(id())), true); }
        if open && asks {
            v.g.text(&format!("{} {}", tr("Always shows what is found with"), c.ask), Font::Text, rect(b.x + 16.0, b.y + 48.0, b.w - 30.0, 32.0), Side::Left, v.d);
            let w = v.g.width(&tr("Remove this collection"), Font::Text) + 50.0;
            v.button(rect(b.x + 6.0, b.y + 86.0, w, 32.0), "\u{E74D}", "Remove this collection", Act::Coll(CollDo::Remove(id())), false, true);
        } else if open {
            let mut y = b.y + 50.0;
            if c.from.is_empty() { v.put("No folders yet", Font::Text, rect(b.x + 16.0, y, b.w - 30.0, 34.0), Side::Left, v.d); }
            for (i, s) in c.from.iter().enumerate() {
                let l = rect(b.x + 10.0, y + i as f32 * 36.0, b.w - 20.0, 34.0);
                let dot = rect(l.x, l.y + 1.0, 32.0, 32.0);
                if v.over(dot) { v.g.line(rect(dot.x + 5.0, dot.y + 5.0, 22.0, 22.0), 11.0, v.t.a(0.7)); }
                v.g.fill(rect(dot.x + 8.0, dot.y + 8.0, 16.0, 16.0), 8.0, Col(s.colour, 1.0));
                v.named(dot, Act::Coll(CollDo::Colour(id(), i)), &format!("{}, {}", tr("Another colour"), s.path.display()));
                // Asking a drive that sleeps would hold up the drawing, so only drives that are always there are asked.
                let away = a.work.knows(&s.path) && !s.path.is_dir();
                let mut room = l.w - 84.0;
                if away { let n = v.g.width(&tr("not there now"), Font::Small); v.put("not there now", Font::Small, rect(l.x + 40.0 + room - n, l.y, n, l.h), Side::Right, v.acc); room -= n + 12.0; }
                v.g.text(&middle(v, &s.path.to_string_lossy(), room), Font::Text, rect(l.x + 40.0, l.y, room, l.h), Side::Left, if away { v.d } else { v.t });
                v.small(rect(l.right() - 36.0, l.y, 34.0, 34.0), "\u{E711}", "Take this folder out. Its files stay", Act::Coll(CollDo::Drop(id(), i)), true);
            }
            y += lines * 36.0 + 4.0;
            let add = rect(b.x + 10.0, y, v.g.width(&tr("Add folders"), Font::Text) + 50.0, 34.0);
            v.g.line(add, 12.0, v.acc);
            v.button(add, "\u{E710}", "Add folders", Act::Coll(CollDo::Folders(id())), false, true);
            y += 46.0;
            v.put("Show", Font::Small, rect(b.x + 16.0, y, 60.0, 24.0), Side::Left, v.d);
            y += 26.0;
            let mut x = b.x + 10.0;
            for (g, t, w) in kinds {
                if x + w > b.right() - 8.0 { x = b.x + 10.0; y += 34.0; }
                v.button(rect(x, y, w, 30.0), "", t, Act::Coll(CollDo::Only(id(), g)), c.only == g, true);
                x += w + 2.0;
            }
            y += 44.0;
            v.put("Also look inside the folders in them", Font::Text, rect(b.x + 16.0, y, b.w - 90.0, 28.0), Side::Left, v.t);
            switch(v, b.right() - 62.0, y + 1.0, c.deep, Act::Coll(CollDo::Deep(id())));
            y += 42.0;
            let w = v.g.width(&tr("Remove this collection"), Font::Text) + 50.0;
            v.button(rect(b.x + 6.0, y, w, 32.0), "\u{E74D}", "Remove this collection", Act::Coll(CollDo::Remove(id())), false, true);
        }
        v.about.clear();
        p.y = p.y.max(top + tall) + 8.0;
    }
    p.y += 6.0;
    let b = rect(p.x, p.y, v.g.width(&tr("New collection"), Font::Text) + 50.0, 36.0);
    v.g.line(b, 12.0, v.acc);
    v.button(b, "\u{E710}", "New collection", Act::Coll(CollDo::New), false, true);
    p.y += 52.0;
    say(v, p, "A right click on any folder offers to add it to a collection, too.");
    opt(a, v, p, "Look again", "Finds Downloads, Screenshots and Pictures on all drives and adds what is missing.", Ctl::Buttons(&[("Find them", Act::Coll(CollDo::Back))]));
}
fn windows(a: &mut App, v: &mut V, p: &mut Pen) {
    let (on, starts) = a.win;
    head(v, p, "Instead of Windows Explorer");
    say(v, p, "Tide changes nothing in Windows until you switch it on here. Each switch takes its change back completely.");
    opt(a, v, p, "Every folder opens in Tide", "Folders from the desktop, other programs, \u{201C}show in folder\u{201D}, and the Windows key with E.", Ctl::Toggle(on, Act::Do(if on { "give" } else { "take" })));
    opt(a, v, p, "Start with Windows", "Waits out of sight, so the first window is there at once.", Ctl::Toggle(starts, Act::Do(if starts { "start-off" } else { "start-on" })));
    opt(a, v, p, "Stay ready after the last window closes", "Tide keeps its icon by the clock and follows new files. The key below needs this.", Ctl::Switch("stay"));
    opt(a, v, p, "Slide down with a key", "A window comes down from the top of the screen, and goes up again.", Ctl::Pick("hotkey", &[("Off", "off"), ("Alt and `", "alt"), ("Ctrl and `", "ctrl"), ("Ctrl+Alt+E", "ctrlalt")]));
    opt(a, v, p, "Leave no trace", "Folders, the start and the key go back to how Windows had them. After that Tide can simply be deleted.", Ctl::Buttons(&[("Give everything back", Act::Do("everything"))]));
}
fn privacy(a: &mut App, v: &mut V, p: &mut Pen) {
    head(v, p, "Everything stays on this PC");
    say(v, p, "Tide never goes online. It has no account, no advertising and counts nothing. What it remembers lies in one folder, which you can open and delete.");
    opt(a, v, p, "Find words in screenshots", "Reads the text in your Screenshots collection with the reader built into Windows, so that a search finds it. The text is kept on this PC only, and forgotten when this is switched off.", Ctl::Switch("words"));
    opt(a, v, p, "Say which AI agent made a file", "Looks for the file in the records that Claude Code and Codex keep on this PC, only when you choose a file.", Ctl::Switch("makers"));
    opt(a, v, p, "Remember folders and searches", "The last ones, to offer them again.", Ctl::Switch("remember"));
    head(v, p, "Forget");
    opt(a, v, p, "Text from screenshots", "", Ctl::Buttons(&[("Forget it", Act::Do("forget-words"))]));
    opt(a, v, p, "Folders opened, how each was shown, and searches", "", Ctl::Buttons(&[("Forget them", Act::Do("forget-recent"))]));
    opt(a, v, p, "The folder with all of it", "Settings, the list of file names, tags and notes, and the text from screenshots.", Ctl::Buttons(&[("Open", Act::Do("data"))]));
}
fn keys(a: &mut App, v: &mut V, p: &mut Pen) {
    say(v, p, "Click a key to choose another one for that command. If something else has it already, Tide asks.");
    let k = (p.w * 0.40).clamp(150.0, 230.0);
    for (n, part) in cmds::PARTS.iter().enumerate() {
        head(v, p, part);
        for c in cmds::CMDS.iter().filter(|c| c.part == n) {
            let r = rect(p.x, p.y, p.w, 32.0);
            let (key, waits) = (cmds::key_of(&a.prefs, c.id), a.binding == Some(c.id));
            let changed = a.prefs.binds.iter().any(|b| b.0 == c.id);
            if v.over(r) || waits { v.g.fill(r.pad(-6.0, 1.0), 8.0, v.s.a(0.5)); }
            v.put(c.name, Font::Text, rect(r.x, r.y, r.w - k - 44.0, r.h), Side::Left, v.t);
            let b = rect(r.right() - k - 34.0, r.y + 1.0, k, 30.0);
            if waits { v.g.line(b, 10.0, v.acc); } else if v.over(b) { v.g.line(b, 10.0, v.rim); }
            let t = if waits { tr("Press the keys").into_owned() } else if key.is_empty() { "\u{2013}".into() } else { key.clone() };
            v.g.text(&t, Font::Text, b.pad(10.0, 0.0), Side::Right, if waits || changed { v.acc } else { v.d });
            v.role(b, Act::Bind(c.id), &format!("{}, {t}", tr(c.name)), Role::Button);
            if changed { v.about = tr(c.name).into_owned(); v.small(rect(r.right() - 32.0, r.y, 32.0, 32.0), "\u{E7A7}", "As it came", Act::Unbind(c.id), true); v.about.clear(); }
            p.y += 32.0;
        }
        p.y += 10.0;
    }
    head(v, p, "Always the same");
    for (t, b) in cmds::FIXED { v.put(t, Font::Text, rect(p.x, p.y, p.w * 0.46, 28.0), Side::Left, v.t); v.put(b, Font::Text, rect(p.x + p.w * 0.46 + 10.0, p.y, p.w * 0.54 - 10.0, 28.0), Side::Left, v.d); p.y += 29.0; }
    p.y += 12.0;
    opt(a, v, p, "Back to normal", "", Ctl::Buttons(&[("Reset all keys", Act::Do("reset-keys"))]));
}
fn about(a: &mut App, v: &mut V, p: &mut Pen) {
    head(v, p, &format!("Tide {}", env!("CARGO_PKG_VERSION")));
    opt(a, v, p, "A short tour", "Five small steps.", Ctl::Buttons(&[("Show it", Act::Do("tour"))]));
    opt(a, v, p, "Your settings as a file", "To keep, or to take to another PC. Without searches, folders you only opened, tags, notes, or text from screenshots. Before a file is taken over you see what would change.", Ctl::Buttons(&[("Save", Act::Cmd("save-settings")), ("Take from a file", Act::Cmd("load-settings"))]));
    say(v, p, "A file explorer for Windows. Free for everybody, and open: anybody may read, change and share how it is made (MIT licence).");
    opt(a, v, p, "The project", "Opens in your browser.", Ctl::Buttons(&[("How it is made", Act::Do("page")), ("New versions", Act::Do("news"))]));
    say(v, p, &format!("{}. Deleting always goes to the Recycle Bin. When something is too large for it, Windows asks first.", a.count_words()));
}

/// New names for many files, shown before anything happens.
/// A path with its middle left out when it is too long: where it begins and what it is called say the most.
fn middle(v: &V, p: &str, room: f32) -> String {
    let fits = |t: &str| v.g.width(t, Font::Text) <= room;
    if fits(p) { return p.into(); }
    let parts: Vec<&str> = p.split('\\').filter(|s| !s.is_empty()).collect();
    let mut t = String::new();
    for i in 2..parts.len().max(3) { t = format!("{}\\\u{2026}\\{}", parts[0], parts.get(i.min(parts.len() - 1)..).unwrap_or_default().join("\\")); if fits(&t) { break; } }
    t
}
pub fn batch(a: &mut App, v: &mut V, th: &Theme, w: f32, h: f32) {
    let Some(b) = &a.batch else { return };
    let plan = b.plan();
    v.on(rect(0.0, 0.0, w, h), Act::Drag);
    v.g.fill(rect(0.0, 0.0, w, h), 0.0, Col(0, 0.35));
    let r = rect((w - 780.0).max(16.0) / 2.0, 70.0, 780.0f32.min(w - 16.0), (h - 90.0).min(258.0 + plan.len() as f32 * 28.0 + 70.0).max(330.0).min(h - 74.0));
    v.g.fill(r, v.rad, Col(th.tint.0, 1.0));
    v.g.line(r, v.rad, th.rim);
    let x = r.x + 22.0;
    let iw = r.w - 44.0;
    v.put(&format!("Rename {} files", plan.len()), Font::Title, rect(x, r.y + 12.0, iw, 34.0), Side::Left, v.t);
    let half = (iw - 14.0) / 2.0;
    for (i, (e, t)) in [(&b.find, "Find (empty: a whole new name)"), (&b.with, if b.find.s.is_empty() { "New name, with {n} for a number and {name} for the old one" } else { "Put this in its place" })].into_iter().enumerate() {
        let f = rect(x + i as f32 * (half + 14.0), r.y + 76.0, half, 36.0);
        v.put(t, Font::Small, rect(f.x + 2.0, f.y - 26.0, f.w, 22.0), Side::Left, v.d);
        v.g.fill(f, 10.0, v.well);
        let on = b.second == (i == 1);
        v.g.line(f, 10.0, if on { v.acc } else { v.rim });
        if on { v.edit(e, f.pad(12.0, 0.0), Font::Text) } else { v.g.text(&e.text(), Font::Text, f.pad(12.0, 0.0), Side::Left, v.t); }
        v.role(f, Act::BatchField(i == 1), &tr(t), Role::Text);
    }
    // What can be put into the new name, how it is written, and where counting begins.
    let (case, start) = (b.case, b.start);
    let mut q = Pen { x, y: r.y + 122.0, w: iw };
    let l: Vec<(String, Act, Option<bool>)> = ["Old name", "Number", "Number 001", "Day changed", "Day taken"].iter().enumerate().map(|(i, t)| (format!("+ {}", tr(t)), Act::BatchPick(2, i as i32), None)).collect();
    chips(v, &mut q, &l);
    let mut l: Vec<(String, Act, Option<bool>)> = ["As it is", "lower case", "CAPITALS", "Every Word", "Only the first"].iter().enumerate().map(|(i, t)| (tr(t).into_owned(), Act::BatchPick(0, i as i32), Some(case == tide_core::rename::Case::EVERY[i]))).collect();
    l.extend([("\u{2212}".to_string(), Act::BatchPick(1, -1), None), (format!("{} {start}", tr("Count from")), Act::Drag, Some(false)), ("+".to_string(), Act::BatchPick(1, 1), None)]);
    chips(v, &mut q, &l);
    let top = q.y - r.y + 2.0;
    let list = rect(x, r.y + top, iw, r.h - top - 62.0);
    let fits = (list.h / 28.0) as usize;
    let wrong = plan.iter().filter(|p| p.is_err()).count();
    // What is wrong comes first, or it could sit out of sight.
    let mut order: Vec<usize> = (0..plan.len()).collect();
    order.sort_by_key(|&i| plan[i].is_ok());
    for (k, &i) in order.iter().take(fits).enumerate() {
        let y = list.y + k as f32 * 28.0;
        let last = k + 1 == fits && plan.len() > fits;
        if last { v.put(&format!("and {} more", plan.len() - k), Font::Small, rect(x, y, iw, 28.0), Side::Left, v.d); break; }
        v.g.text(&b.files[i].1.name, Font::Text, rect(x, y, half - 20.0, 28.0), Side::Left, v.d);
        v.g.text("\u{E72A}", Font::Glyph, rect(x + half - 14.0, y, 20.0, 28.0), Side::Mid, v.d.a(0.6));
        match &plan[i] { Ok(n) => v.g.text(n, Font::Text, rect(x + half + 14.0, y, half, 28.0), Side::Left, if *n == b.files[i].1.name { v.d } else { v.t }), Err(e) => v.put(e, Font::Small, rect(x + half + 14.0, y, half, 28.0), Side::Left, Col(0xe39a5c, 1.0)) };
    }
    let y = r.bottom() - 50.0;
    let nothing = plan.iter().zip(&b.files).all(|(p, f)| p.as_ref().is_ok_and(|p| *p == f.1.name));
    let words = if wrong > 0 { format!("{wrong} can't be named like that") } else { "Can be undone in one go".into() };
    let gw = v.g.width(&tr("Rename"), Font::Text) + 23.0;
    let cw = v.g.width(&tr("Cancel"), Font::Text) + 23.0;
    v.put(&words, Font::Small, rect(x, y, iw - gw - cw - 20.0, 34.0), Side::Left, v.d);
    let go = rect(r.right() - 22.0 - gw, y, gw, 34.0);
    if wrong == 0 && !nothing { v.g.line(go, 12.0, v.acc); }
    v.button(rect(go.x - cw - 8.0, y, cw, 34.0), "", "Cancel", Act::Batch(false), false, true);
    v.button(go, "", "Rename", Act::Batch(true), false, wrong == 0 && !nothing);
}

