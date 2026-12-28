//! The settings, drawn beside the files so that every change shows at once, and the sheet for many new names.
use crate::app::*;
use crate::colls::{self, ICONS};
use crate::gfx::*;
use crate::prefs::*;
use crate::view::V;
use tide_core::kind::Group;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sec { Look, Sizes, Files, Colls, Windows, Privacy, Keys, About }
impl Sec {
    pub const ALL: [Sec; 8] = [Sec::Look, Sec::Sizes, Sec::Files, Sec::Colls, Sec::Windows, Sec::Privacy, Sec::Keys, Sec::About];
    fn name(self) -> &'static str { ["Look", "Sizes", "Files", "Collections", "Windows", "Privacy", "Shortcuts", "About"][self as usize] }
    fn glyph(self) -> &'static str { ["\u{E790}", "\u{E740}", "\u{E8FD}", "\u{E8F1}", "\u{E7C4}", "\u{E72E}", "\u{E765}", "\u{E946}"][self as usize] }
}
#[derive(Clone, Debug, PartialEq)]
pub enum CollDo { New, Back, Open(String), Folders(String), Rename(String), Remove(String), Up(String), Icon(String), Only(String, Group), Deep(String), Colour(String, usize), Drop(String, usize) }

/// Where the next thing goes.
struct Pen { x: f32, y: f32, w: f32 }
enum Ctl<'a> { Switch(&'static str), Slide(&'static str, f32, f32, &'a dyn Fn(f32) -> String), Pick(&'static str, &'a [(&'a str, &'a str)]), Toggle(bool, Act), Buttons(&'a [(&'a str, Act)]) }

fn head(v: &mut V, p: &mut Pen, t: &str) { p.y += 8.0; v.g.text(t, Font::Strong, rect(p.x, p.y, p.w, 28.0), Side::Left, v.acc); p.y += 34.0; }
fn say(v: &mut V, p: &mut Pen, t: &str) { p.y += v.g.para(t, Font::Small, p.x, p.y, p.w, v.d) + 12.0; }
fn switch(v: &mut V, x: f32, y: f32, on: bool, act: Act) {
    let r = rect(x, y, 46.0, 26.0);
    v.g.fill(r, 13.0, if on { v.acc } else { v.s.a(1.6) });
    if v.over(r) { v.g.line(r, 13.0, v.t.a(0.6)); }
    v.g.fill(rect(if on { r.right() - 23.0 } else { r.x + 3.0 }, r.y + 3.0, 20.0, 20.0), 10.0, if on { Col(0x0c1012, 0.92) } else { v.t.a(0.8) });
    v.on(r.pad(-6.0, -4.0), act);
}
fn opt(a: &App, v: &mut V, p: &mut Pen, name: &str, help: &str, c: Ctl) {
    let wide = |v: &V, t: &str| v.g.width(t, Font::Text) + 24.0;
    // How much room the thing on the right wants; when that is too much it goes below.
    let need = match &c { Ctl::Switch(_) | Ctl::Toggle(..) => 46.0, Ctl::Slide(..) => 230.0, Ctl::Pick(_, o) => o.iter().map(|o| wide(v, o.0) + 2.0).sum(), Ctl::Buttons(b) => b.iter().map(|b| wide(v, b.0) + 6.0).sum() };
    let below = need > p.w * 0.56;
    let tw = if below { p.w } else { p.w - need - 24.0 };
    let top = p.y;
    v.g.text(name, Font::Text, rect(p.x, top, tw, 26.0), Side::Left, v.t);
    let mut h = 28.0;
    if !help.is_empty() { h += v.g.para(help, Font::Small, p.x, top + 26.0, tw, v.d); }
    let (cx, cy) = if below { h += 6.0; (p.x, top + h) } else { (p.x + p.w - need, top) };
    match c {
        Ctl::Switch(k) => { let on = a.prefs.get(k) == "yes"; switch(v, cx, cy, on, Act::Set(k, if on { "no" } else { "yes" }.into())) }
        Ctl::Toggle(on, act) => switch(v, cx, cy, on, act),
        Ctl::Slide(k, lo, hi, f) => { let n: f32 = a.prefs.get(k).parse().unwrap_or(lo); v.slider(rect(cx, cy, 164.0, 28.0), k, lo, hi, n); v.g.text(&f(n), Font::Small, rect(cx + 174.0, cy, 56.0, 28.0), Side::Right, v.d); }
        Ctl::Pick(k, o) => {
            let now = a.prefs.get(k);
            let (mut x, mut y) = (cx, cy);
            for (t, val) in o { let w = wide(v, t); if x + w > p.x + p.w + 1.0 { x = cx; y += 34.0; } let b = rect(x, y, w, 30.0); if now == *val { v.g.line(b, 12.0, v.acc); } v.button(b, "", t, Act::Set(k, (*val).into()), now == *val, true); x += w + 2.0; }
            if below { h += y - cy + 30.0; }
        }
        Ctl::Buttons(b) => { let mut x = cx; for (t, act) in b { let w = wide(v, t); let r = rect(x, cy, w, 30.0); v.g.line(r, 12.0, v.rim); v.button(r, "", t, act.clone(), false, true); x += w + 6.0; } if below { h += 30.0; } }
    }
    p.y = top + h.max(30.0) + 16.0;
}
fn percent(n: f32) -> String { format!("{n:.0} %") }

pub fn draw(a: &mut App, v: &mut V, r: Rect) {
    let Some(sec) = a.setting else { return };
    v.on(r, Act::Drag);
    v.g.text("Settings", Font::Title, rect(r.x + 20.0, r.y + 10.0, 200.0, 36.0), Side::Left, v.t);
    v.button(rect(r.right() - 46.0, r.y + 11.0, 34.0, 34.0), "\u{E8BB}", "", Act::Setup(None), false, true);
    // The names of the parts: beside the page when there is room, else above it.
    let beside = r.w > 600.0;
    let mut page = if beside { rect(r.x + 200.0, r.y + 56.0, r.w - 224.0, r.h - 64.0) } else { rect(r.x + 20.0, r.y + 56.0, r.w - 40.0, r.h - 64.0) };
    let (mut x, mut y) = (r.x + 12.0, r.y + 56.0);
    for s in Sec::ALL {
        let w = if beside { 168.0 } else { v.g.width(s.name(), Font::Text) + 46.0 };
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
        Sec::Files => files(a, v, &mut p),
        Sec::Colls => collections(a, v, &mut p),
        Sec::Windows => windows(a, v, &mut p),
        Sec::Privacy => privacy(a, v, &mut p),
        Sec::Keys => keys(v, &mut p),
        Sec::About => about(a, v, &mut p),
    });
    for h in &mut v.hot[from..] { h.r = h.r.clip(&page.pad(-8.0, 0.0)); }
    let tall = p.y + s - page.y;
    a.pane_room = (tall - page.h).max(0.0);
    if a.pane_room > 0.0 { let h = (page.h * page.h / tall).max(34.0); v.g.fill(rect(r.right() - 9.0, page.y + (page.h - h) * s / a.pane_room, 3.0, h), 1.5, v.d.a(0.45)); }
}
fn look(a: &mut App, v: &mut V, p: &mut Pen) {
    head(v, p, "Theme");
    let cols = (p.w / 150.0).floor().clamp(2.0, 4.0);
    let (cw, ch) = (p.w / cols, 108.0);
    for (i, (key, name)) in LOOKS.into_iter().enumerate() {
        let c = rect(p.x + (i as f32 % cols) * cw, p.y + (i as f32 / cols).floor() * ch, cw, ch).pad(4.0, 4.0);
        let on = a.prefs.look == key || key == "glass" && !LOOKS.iter().any(|l| l.0 == a.prefs.look);
        let t = if key == "tint" && on { a.theme.clone() } else { theme(key) };
        // A small window in that look.
        let b = rect(c.x, c.y, c.w, c.h - 26.0);
        v.g.fill(b, 12.0, if key == "tint" { Col(0x2c6a78, 1.0) } else { Col(0x4a5c60, 1.0) });
        let k = t.radius * 0.38;
        if t.one { v.g.fill(b.pad(8.0, 8.0), k, t.tint); v.g.line(b.pad(8.0, 8.0), k, t.rim); }
        for q in [rect(b.x + 8.0, b.y + 8.0, b.w - 16.0, 14.0), rect(b.x + 8.0, b.y + 26.0, b.w * 0.24, b.h - 34.0), rect(b.x + 12.0 + b.w * 0.24, b.y + 26.0, b.w * 0.76 - 20.0, b.h - 34.0)] { if !t.one { v.g.fill(q, k.min(7.0), t.tint); v.g.line(q, k.min(7.0), t.rim); } }
        let x = b.x + 18.0 + b.w * 0.24;
        for n in 0..3 { let y = b.y + 32.0 + n as f32 * 11.0; if n == 1 { v.g.fill(rect(x - 3.0, y - 3.0, b.w * 0.66 - 14.0, 10.0), 3.0, t.sel.a(1.4)); } v.g.fill(rect(x, y, b.w * [0.34, 0.46, 0.28][n], 4.0), 2.0, if n == 1 { t.accent } else { t.text.a(0.8) }); }
        if on { v.g.line(b, 12.0, v.acc); v.g.line(b.pad(1.0, 1.0), 11.0, v.acc); } else if v.over(c) { v.g.line(b, 12.0, v.t.a(0.6)); }
        v.g.text(name, Font::Small, rect(c.x, c.bottom() - 25.0, c.w, 24.0), Side::Mid, if on { v.t } else { v.d });
        v.on(c, Act::Set("look", key.into()));
    }
    p.y += (LOOKS.len() as f32 / cols).ceil() * ch + 14.0;
    head(v, p, "Highlight colour");
    let mut x = p.x;
    for c in std::iter::once(None).chain(ACCENTS.into_iter().map(Some)) {
        let own = Theme { accent: Col(0, 1.0), ..a.theme.clone() }.with(&Opts { accent: c, ..Default::default() }).accent;
        let w = if c.is_none() { v.g.width("From the theme", Font::Text) + 24.0 } else { 34.0 };
        if x + w > p.x + p.w { x = p.x; p.y += 38.0; }
        let b = rect(x, p.y, w, 32.0);
        let on = a.prefs.accent == c;
        let act = Act::Set("accent", c.map_or("auto".into(), |c| format!("{c:06x}")));
        if c.is_none() { if on { v.g.line(b, 12.0, v.acc); } v.button(b, "", "From the theme", act, on, true) } else {
            v.g.fill(rect(b.x + 5.0, b.y + 5.0, 22.0, 22.0), 11.0, own);
            if on || v.over(b) { v.g.line(rect(b.x + 1.0, b.y + 1.0, 30.0, 30.0), 15.0, v.t.a(if on { 1.0 } else { 0.5 })); }
            v.on(b, act);
        }
        x += w + 4.0;
    }
    p.y += 52.0;
    head(v, p, "Shape and movement");
    opt(a, v, p, "Glass", "Left lets more of the desktop through, right is solid.", Ctl::Slide("glass", 0.0, 100.0, &|n| if n < 45.0 { "Clearer".into() } else if n > 55.0 { "Solid".into() } else { "Normal".into() }));
    opt(a, v, p, "Corners", "", Ctl::Slide("round", 0.0, 180.0, &|n| if n < 8.0 { "Square".into() } else { percent(n) }));
    if !a.theme.one { opt(a, v, p, "Space between the pieces", "", Ctl::Slide("gap", 0.0, 220.0, &percent)); }
    opt(a, v, p, "Movement", "How things come in and settle.", Ctl::Pick("feel", &[("Heavy", "heavy"), ("Springy", "springy"), ("Relaxed", "relaxed"), ("Quick", "quick"), ("Snappy", "snap"), ("None", "none")]));
    opt(a, v, p, "Back to normal", "Theme, colour, shape and movement as they came.", Ctl::Buttons(&[("Reset the look", Act::Do("reset-look"))]));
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
    head(v, p, "Opening");
    opt(a, v, p, "Open with one click", "Otherwise one click chooses and two clicks open.", Ctl::Switch("single"));
    opt(a, v, p, "A new window shows", "", Ctl::Pick("start", &[("The first screen", "home"), ("The last folder", "last")]));
    head(v, p, "For people who write code");
    let t = crate::tools::found().iter().map(|t| t.name).collect::<Vec<_>>().join(" and ");
    let help = format!("Your projects in the side bar, and buttons for the terminal{}.", if t.is_empty() { String::new() } else { format!(" and for {t}") });
    opt(a, v, p, "Projects and tools", &help, Ctl::Switch("code"));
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
        let kinds: Vec<(Group, &str, f32)> = Group::EVERY.into_iter().filter(|g| *g != Group::Folders).map(|g| (g, if g == Group::Pictures { "Pictures and videos" } else { g.word() })).map(|(g, t)| (g, t, v.g.width(t, Font::Text) + 22.0)).collect();
        let (mut x, mut rows) = (0.0, 1.0);
        for k in &kinds { if x + k.2 > p.w - 18.0 { x = 0.0; rows += 1.0; } x += k.2 + 2.0; }
        let tall = if open { 48.0 + lines * 36.0 + 4.0 + 46.0 + 26.0 + rows * 34.0 + 10.0 + 42.0 + 42.0 } else { 48.0 };
        let b = rect(p.x, top, p.w, tall);
        v.g.fill(b, 14.0, v.s.a(0.45));
        v.on(rect(b.x, b.y, b.w, 48.0), Act::Coll(CollDo::Open(id())));
        let ic = rect(b.x + 8.0, b.y + 8.0, 32.0, 32.0);
        if open { v.button(ic, ICONS[c.icon % ICONS.len()], "", Act::Coll(CollDo::Icon(id())), false, true) } else { v.g.text(ICONS[c.icon % ICONS.len()], Font::Glyph, ic, Side::Mid, v.d); }
        let nr = rect(b.x + 48.0, b.y + 9.0, (b.w - 200.0).max(80.0), 30.0);
        if let Some((_, e)) = a.naming.as_ref().filter(|x| x.0 == c.id) { v.g.fill(nr, 8.0, v.well); v.g.line(nr, 8.0, v.acc); v.edit(e, nr.pad(8.0, 0.0), Font::Text); v.on(nr, Act::Drag); } else {
            let w = v.g.text(if c.name.is_empty() { "No name" } else { &c.name }, Font::Strong, nr, Side::Left, v.t);
            // The colours tell at a glance how many folders there are.
            if !open { for (i, s) in c.from.iter().take(12).enumerate() { v.g.fill(rect(nr.x + w + 16.0 + i as f32 * 15.0, nr.y + 10.0, 10.0, 10.0), 5.0, Col(s.colour, 1.0)); } }
            if open { v.button(rect(nr.x + w + 8.0, nr.y, 32.0, 30.0), "\u{E70F}", "", Act::Coll(CollDo::Rename(id())), false, true); }
        }
        v.g.text(if open { "\u{E70E}" } else { "\u{E70D}" }, Font::Glyph, rect(b.right() - 40.0, b.y, 30.0, 48.0), Side::Mid, v.d);
        if n > 0 { v.button(rect(b.right() - 78.0, b.y + 8.0, 34.0, 32.0), "\u{E74A}", "", Act::Coll(CollDo::Up(id())), false, true); }
        if open {
            let mut y = b.y + 50.0;
            if c.from.is_empty() { v.g.text("No folders yet", Font::Text, rect(b.x + 16.0, y, b.w - 30.0, 34.0), Side::Left, v.d); }
            for (i, s) in c.from.iter().enumerate() {
                let l = rect(b.x + 10.0, y + i as f32 * 36.0, b.w - 20.0, 34.0);
                let dot = rect(l.x, l.y + 1.0, 32.0, 32.0);
                if v.over(dot) { v.g.line(rect(dot.x + 5.0, dot.y + 5.0, 22.0, 22.0), 11.0, v.t.a(0.7)); }
                v.g.fill(rect(dot.x + 8.0, dot.y + 8.0, 16.0, 16.0), 8.0, Col(s.colour, 1.0));
                v.on(dot, Act::Coll(CollDo::Colour(id(), i)));
                // Asking a drive that sleeps would hold up the drawing, so only drives that are always there are asked.
                let away = a.work.knows(&s.path) && !s.path.is_dir();
                let mut room = l.w - 84.0;
                if away { let n = v.g.width("not there now", Font::Small); v.g.text("not there now", Font::Small, rect(l.x + 40.0 + room - n, l.y, n, l.h), Side::Right, v.acc); room -= n + 12.0; }
                v.g.text(&middle(v, &s.path.to_string_lossy(), room), Font::Text, rect(l.x + 40.0, l.y, room, l.h), Side::Left, if away { v.d } else { v.t });
                v.button(rect(l.right() - 36.0, l.y, 34.0, 34.0), "\u{E711}", "", Act::Coll(CollDo::Drop(id(), i)), false, true);
            }
            y += lines * 36.0 + 4.0;
            let add = rect(b.x + 10.0, y, v.g.width("Add folders", Font::Text) + 50.0, 34.0);
            v.g.line(add, 12.0, v.acc);
            v.button(add, "\u{E710}", "Add folders", Act::Coll(CollDo::Folders(id())), false, true);
            y += 46.0;
            v.g.text("Show", Font::Small, rect(b.x + 16.0, y, 60.0, 24.0), Side::Left, v.d);
            y += 26.0;
            let mut x = b.x + 10.0;
            for (g, t, w) in kinds {
                if x + w > b.right() - 8.0 { x = b.x + 10.0; y += 34.0; }
                v.button(rect(x, y, w, 30.0), "", t, Act::Coll(CollDo::Only(id(), g)), c.only == g, true);
                x += w + 2.0;
            }
            y += 44.0;
            v.g.text("Also look inside the folders in them", Font::Text, rect(b.x + 16.0, y, b.w - 90.0, 28.0), Side::Left, v.t);
            switch(v, b.right() - 62.0, y + 1.0, c.deep, Act::Coll(CollDo::Deep(id())));
            y += 42.0;
            let w = v.g.width("Remove this collection", Font::Text) + 50.0;
            v.button(rect(b.x + 6.0, y, w, 32.0), "\u{E74D}", "Remove this collection", Act::Coll(CollDo::Remove(id())), false, true);
        }
        p.y = p.y.max(top + tall) + 8.0;
    }
    p.y += 6.0;
    let b = rect(p.x, p.y, v.g.width("New collection", Font::Text) + 50.0, 36.0);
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
    opt(a, v, p, "Remember folders", "The last ones you opened, for a new window.", Ctl::Switch("remember"));
    head(v, p, "Forget");
    opt(a, v, p, "Text from screenshots", "", Ctl::Buttons(&[("Forget it", Act::Do("forget-words"))]));
    opt(a, v, p, "Folders opened, and how each was shown", "", Ctl::Buttons(&[("Forget them", Act::Do("forget-recent"))]));
    opt(a, v, p, "The folder with all of it", "Settings, the list of file names, and the text from screenshots.", Ctl::Buttons(&[("Open", Act::Do("data"))]));
}
const KEYS: [(&str, &[(&str, &str)]); 5] = [
    ("Finding", &[("Any letter", "Search every drive"), ("Ctrl+V", "Go to a copied path"), ("Ctrl+L", "Write in the bar"), ("Esc", "Leave the search")]),
    ("Moving around", &[("Enter", "Open"), ("Backspace", "Up"), ("Alt+Left, Alt+Right", "Back, forward"), ("Ctrl+N", "New window"), ("Ctrl+Enter", "Open in a new window"), ("Ctrl+W", "Close the window"), ("Ctrl+Shift+T", "Bring back a closed window"), ("Ctrl+1 to Ctrl+8", "The eight views"), ("Tab", "The other side")]),
    ("Files", &[("Space", "A large look"), ("F2", "Rename, also many at once"), ("Delete", "To the Recycle Bin"), ("Ctrl+Z", "Undo"), ("Ctrl+C, Ctrl+X, Ctrl+V", "Copy, cut, paste"), ("Ctrl+V", "A copied picture becomes a file"), ("Ctrl+Shift+N", "New folder"), ("Ctrl+D", "Put in the stash"), ("Ctrl+Shift+C", "Copy the path"), ("F6, Shift+F6", "Move or copy to the other side")]),
    ("Looking", &[("Ctrl+wheel", "Larger or smaller"), ("Ctrl+plus, Ctrl+minus", "Everything larger or smaller"), ("Ctrl+G", "Rows or a grid"), ("Ctrl+H", "Hidden files"), ("F5", "Read again")]),
    ("Tools", &[("Ctrl+T", "Terminal here"), ("Ctrl+E", "Open in the code editor"), ("Ctrl+comma", "Settings"), ("F1", "This list")]),
];
fn keys(v: &mut V, p: &mut Pen) {
    for (t, l) in KEYS {
        head(v, p, t);
        let k = (p.w * 0.46).min(230.0);
        for (a, b) in l { v.g.text(a, Font::Text, rect(p.x, p.y, k, 28.0), Side::Left, v.t); v.g.text(b, Font::Text, rect(p.x + k + 10.0, p.y, p.w - k - 10.0, 28.0), Side::Left, v.d); p.y += 29.0; }
        p.y += 10.0;
    }
}
fn about(a: &mut App, v: &mut V, p: &mut Pen) {
    head(v, p, &format!("Tide {}", env!("CARGO_PKG_VERSION")));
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
    let r = rect((w - 760.0).max(16.0) / 2.0, 70.0, 760.0f32.min(w - 16.0), (h - 90.0).min(170.0 + plan.len() as f32 * 28.0 + 70.0).max(260.0).min(h - 74.0));
    v.g.fill(r, v.rad, Col(th.tint.0, 1.0));
    v.g.line(r, v.rad, th.rim);
    let x = r.x + 22.0;
    let iw = r.w - 44.0;
    v.g.text(&format!("Rename {} files", plan.len()), Font::Title, rect(x, r.y + 12.0, iw, 34.0), Side::Left, v.t);
    let half = (iw - 14.0) / 2.0;
    for (i, (e, t)) in [(&b.find, "Find (empty: a whole new name)"), (&b.with, if b.find.s.is_empty() { "New name, with {n} for a number and {name} for the old one" } else { "Put this in its place" })].into_iter().enumerate() {
        let f = rect(x + i as f32 * (half + 14.0), r.y + 76.0, half, 36.0);
        v.g.text(t, Font::Small, rect(f.x + 2.0, f.y - 26.0, f.w, 22.0), Side::Left, v.d);
        v.g.fill(f, 10.0, v.well);
        let on = b.second == (i == 1);
        v.g.line(f, 10.0, if on { v.acc } else { v.rim });
        if on { v.edit(e, f.pad(12.0, 0.0), Font::Text) } else { v.g.text(&e.text(), Font::Text, f.pad(12.0, 0.0), Side::Left, v.t); }
        v.on(f, Act::BatchField(i == 1));
    }
    let list = rect(x, r.y + 124.0, iw, r.h - 124.0 - 62.0);
    let fits = (list.h / 28.0) as usize;
    let wrong = plan.iter().filter(|p| p.is_err()).count();
    // What is wrong comes first, or it could sit out of sight.
    let mut order: Vec<usize> = (0..plan.len()).collect();
    order.sort_by_key(|&i| plan[i].is_ok());
    for (k, &i) in order.iter().take(fits).enumerate() {
        let y = list.y + k as f32 * 28.0;
        let last = k + 1 == fits && plan.len() > fits;
        if last { v.g.text(&format!("and {} more", plan.len() - k), Font::Small, rect(x, y, iw, 28.0), Side::Left, v.d); break; }
        v.g.text(&b.files[i].1, Font::Text, rect(x, y, half - 20.0, 28.0), Side::Left, v.d);
        v.g.text("\u{E72A}", Font::Glyph, rect(x + half - 14.0, y, 20.0, 28.0), Side::Mid, v.d.a(0.6));
        match &plan[i] { Ok(n) => v.g.text(n, Font::Text, rect(x + half + 14.0, y, half, 28.0), Side::Left, if *n == b.files[i].1 { v.d } else { v.t }), Err(e) => v.g.text(e, Font::Small, rect(x + half + 14.0, y, half, 28.0), Side::Left, Col(0xe39a5c, 1.0)) };
    }
    let y = r.bottom() - 50.0;
    let nothing = plan.iter().zip(&b.files).all(|(p, f)| p.as_ref().is_ok_and(|p| *p == f.1));
    let words = if wrong > 0 { format!("{wrong} can't be named like that") } else { "Can be undone in one go".into() };
    let gw = v.g.width("Rename", Font::Text) + 23.0;
    let cw = v.g.width("Cancel", Font::Text) + 23.0;
    v.g.text(&words, Font::Small, rect(x, y, iw - gw - cw - 20.0, 34.0), Side::Left, v.d);
    let go = rect(r.right() - 22.0 - gw, y, gw, 34.0);
    if wrong == 0 && !nothing { v.g.line(go, 12.0, v.acc); }
    v.button(rect(go.x - cw - 8.0, y, cw, 34.0), "", "Cancel", Act::Batch(false), false, true);
    v.button(go, "", "Rename", Act::Batch(true), false, wrong == 0 && !nothing);
}
#[allow(unused_imports)]
use colls::Coll as _;
