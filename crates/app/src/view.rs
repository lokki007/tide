//! Drawing. Every frame is drawn from the state and leaves behind the places that can be clicked.
use crate::app::*;
use crate::gfx::*;
use crate::prefs::{Sheet, Theme, View};
use crate::work::Place;
use tide_core::dir::{size_words, Item, Sort};
use tide_core::kind::{Group, Kind};
use std::path::PathBuf;


pub struct V<'a> { pub g: &'a Gfx, pub t: Col, pub d: Col, pub s: Col, pub acc: Col, pub rim: Col, pub well: Col, pub rad: f32, mouse: (f32, f32), pub hot: Vec<Hot>, glass: Vec<(Rect, f32)>, held: Option<Grip>, free: bool }
impl V<'_> {
    pub fn over(&self, r: Rect) -> bool { r.has(self.mouse.0, self.mouse.1) }
    pub fn on(&mut self, r: Rect, act: Act) { self.hot.push(Hot { r, act }) }
    pub fn island(&mut self, th: &Theme, r: Rect) {
        if th.one { self.g.fill(r, 0.0, th.rim.a(0.0)); return; }
        let k = self.rad.min(r.h / 2.0);
        // A soft edge of shade outside the glass keeps it apart from a bright desktop.
        for i in 1..5 { let e = i as f32; self.g.line(rect(r.x - e, r.y - e, r.w + 2.0 * e, r.h + 2.0 * e), k + e, Col(0, 0.10 / e)); }
        self.g.fill(r, k, th.tint);
        self.g.line(r, k, self.rim);
        self.glass.push((r, k));
    }
    pub fn button(&mut self, r: Rect, glyph: &str, label: &str, act: Act, lit: bool, able: bool) {
        let h = able && self.over(r);
        if lit || h { self.g.fill(r, r.h.min(12.0 * 2.0) / 2.0, if lit { self.s.a(1.25) } else { self.s }); }
        let c = if !able { self.d.a(0.4) } else if lit || h { self.t } else { self.d };
        if label.is_empty() { self.g.text(glyph, Font::Glyph, r, Side::Mid, c); } else {
            let mut x = r.x + 11.0;
            if !glyph.is_empty() { self.g.text(glyph, Font::Glyph, rect(x, r.y, 18.0, r.h), Side::Left, c); x += 24.0; }
            self.g.text(label, Font::Text, rect(x, r.y, r.right() - x - 6.0, r.h), Side::Left, c);
        }
        if able { self.on(r, act); }
    }
    /// A line between two pieces that can be dragged. It shows itself when the pointer is near.
    fn grip(&mut self, r: Rect, g: Grip) {
        let on = self.held == Some(g) || self.held.is_none() && self.free && self.over(r);
        if on { let h = if self.held.is_some() { r.h } else { (r.h * 0.5).max(r.h.min(60.0)) }; self.g.fill(rect(r.x + r.w / 2.0 - 1.5, r.y + (r.h - h) / 2.0, 3.0, h), 1.5, self.acc); }
        self.on(r, Act::Grip(g));
    }
    /// A small slider. The value moves while it is dragged.
    pub fn slider(&mut self, r: Rect, key: &'static str, lo: f32, hi: f32, now: f32) {
        let k = ((now - lo) / (hi - lo)).clamp(0.0, 1.0);
        let (y, big) = (r.y + r.h / 2.0, self.over(r));
        self.g.fill(rect(r.x, y - 2.0, r.w, 4.0), 2.0, self.s.a(1.5));
        self.g.fill(rect(r.x, y - 2.0, r.w * k, 4.0), 2.0, self.acc);
        let d = if big { 18.0 } else { 15.0 };
        self.g.fill(rect(r.x + r.w * k - d / 2.0, y - d / 2.0, d, d), d / 2.0, self.t);
        self.on(rect(r.x - 8.0, r.y, r.w + 16.0, r.h), Act::Slide(key, lo, hi, r.x, r.w));
    }
    /// Lays small buttons out from the right and returns where they begin.
    pub fn chips(&mut self, mut x: f32, y: f32, v: &[(&str, &str, Act, bool)]) -> f32 {
        for (glyph, label, act, lit) in v.iter().rev() {
            let w = if label.is_empty() { 32.0 } else { self.g.width(label, Font::Text) + 22.0 + if glyph.is_empty() { 0.0 } else { 24.0 } };
            x -= w;
            self.button(rect(x, y, w, 30.0), glyph, label, act.clone(), *lit, true);
            x -= 2.0;
        }
        x
    }
    pub fn edit(&self, e: &Edit, r: Rect, f: Font) {
        let t = e.text();
        let (a, b) = e.span();
        let part = |n: usize| self.g.width(&e.s[..n].iter().collect::<String>(), f);
        let caret = part(e.at);
        let shift = (caret - r.w + 4.0).max(0.0);
        self.g.clip(r, || {
            if a != b { self.g.fill(rect(r.x + part(a) - shift, r.y + r.h / 2.0 - 11.0, part(b) - part(a), 22.0), 4.0, self.acc.a(0.38)); }
            self.g.text(&t, f, rect(r.x - shift, r.y, 100_000.0, r.h), Side::Left, self.t);
            self.g.fill(rect(r.x + caret - shift, r.y + r.h / 2.0 - 9.0, 1.5, 18.0), 0.0, self.acc);
        });
    }
}
pub fn draw(a: &mut App, g: &Gfx, w: f32, h: f32) -> Vec<(Rect, f32)> {
    let th = a.theme.clone();
    let mut v = V { g, t: th.text, d: th.dim, s: th.sel, acc: th.accent, rim: th.rim, well: th.well, rad: th.radius, mouse: a.mouse, hot: vec![], glass: vec![], held: match &a.press { Some((_, _, Act::Grip(g), _)) => Some(*g), _ => None }, free: a.press.is_none() };
    let (m, gap) = (8.0, th.gap);
    if th.one {
        let r = rect(m, m, w - 2.0 * m, h - 2.0 * m);
        g.fill(r, th.radius, th.tint);
        g.line(r, th.radius, th.rim);
        v.glass.push((r, th.radius));
    }
    let top = m;
    let pill = a.shape == View::Pill;
    // A narrow window gives the path and the search a line of their own.
    let two = w < 720.0 && !pill;
    header(a, &mut v, &th, rect(m, top, w - 2.0 * m, 46.0), two);
    let y = top + 46.0 + gap + if two { 46.0 + gap.max(6.0) } else { 0.0 };
    a.widths.bar = y;
    // A message lies over the rest for its few seconds, rather than moving everything.
    let foot = !a.stash.borrow().is_empty() || pill && a.toast.is_some();
    let bottom = h - m - if foot { 58.0 + gap } else { 0.0 };
    let body = rect(m, y, w - 2.0 * m, (bottom - y).max(0.0));
    // It is there in small windows, too: without it there is no way to the drives.
    let crowded = a.setting.is_some() && w < 900.0 || a.shape == View::Two && w < 760.0 || a.bigness.x > 0.5 && w < 640.0
        // Columns need the room themselves, and lead everywhere, too.
        || a.shape == View::Columns && w < 720.0 && matches!(a.place, Place::Dir(_)) && a.hits.is_none();
    let side = if crowded || pill { 0.0 } else { a.prefs.side.min((w * if w > 820.0 { 0.4 } else { 0.28 }).max(140.0)) };
    if side > 0.0 { sidebar(a, &mut v, &th, rect(body.x, body.y, side, body.h)); }
    let mut x = body.x + if side > 0.0 { side + gap } else { 0.0 };
    // Laid over everything else at the end, so that they are always within reach.
    let mut grips: Vec<(Rect, Grip)> = vec![];
    a.widths.side = side;
    if side > 0.0 { grips.push((rect(body.x + side + gap / 2.0 - 5.0, body.y, 10.0, body.h), Grip::Side)); }
    // The way back, one narrow column for each folder above, as many as the screen has room for.
    if let (View::Columns, Place::Dir(d), None) = (a.shape, a.place.clone(), &a.hits) {
        let most = d.ancestors().count() - 1;
        // While a line is dragged their number stays, or the line would jump away from the hand.
        let all = body.right() - x;
        // Two at least where there is any room, for this is what the view is about; more when the preview fits as well.
        let fits = ((all - 960.0) / (a.prefs.col + gap)).max(0.0) as usize;
        let some = ((all - 300.0) / (130.0 + gap)).clamp(0.0, 2.0) as usize;
        // Making one wider never makes another go away.
        let n = if a.widths.ways > 0 && (a.widths.ways_at == (most, all) || matches!(v.held, Some(Grip::Column(_)))) { a.widths.ways } else { fits.max(some) }.min(most);
        let cw = a.prefs.col.min((all - 300.0) / n.max(1) as f32 - gap).max(110.0);
        (a.widths.ways, a.widths.ways_at, a.widths.col) = (n, (most, all), cw);
        let ups: Vec<PathBuf> = d.ancestors().take(n + 1).map(|p| p.to_path_buf()).collect();
        for k in (0..n).rev() {
            let r = rect(x, body.y, cw, body.h);
            v.island(&th, r);
            v.g.clip(r, || column(a, &mut v, r, &ups[k + 1], &ups[k]));
            x += cw + gap;
            grips.push((rect(x - gap / 2.0 - 5.0, body.y, 10.0, body.h), Grip::Column((n - 1 - k) as u8)));
        }
    }
    let rest = body.right() - x;
    // Only the view with the big preview keeps room for it; elsewhere it comes with the space bar.
    let roomy = matches!(a.view(), View::Preview | View::Columns);
    let wants = rest > 620.0 && roomy && ((a.place != Place::Home || a.hits.is_some()) || a.cur.is_some() && a.sel.len() < 2) && a.setting.is_none();
    let small = (rest * a.prefs.prev).clamp(220.0, (rest - 260.0).max(220.0));
    // The settings take that place, and leave the list in sight when there is room, so that every change shows.
    let pane = rest.min(780.0);
    let pw = if a.setting.is_some() { if rest - pane < 330.0 { rest } else { pane } } else if wants { small + (rest - small) * a.bigness.x.clamp(0.0, 1.0) } else { rest * a.bigness.x.clamp(0.0, 1.0) };
    let lw = rest - pw - if pw > 1.0 { gap } else { 0.0 };
    a.widths = Widths { rest, list: lw, pane: pw, ..a.widths };
    a.area = Rect::default();
    if let Some(o) = &mut a.other { o.area = Rect::default(); }
    let listed = lw > 140.0 && body.h > 60.0 && (!pill || a.place != Place::Home || a.hits.is_some());
    // Nobody may delete, open or move what they can't see. With the large look open, the file itself is in sight.
    let unseen = !listed && !(a.big || a.bigness.x > 0.5);
    a.unseen = unseen;
    if unseen { a.sel.clear(); a.cur = None; a.fit.clear(); }
    if wants && listed && !a.big { grips.push((rect(body.right() - pw - gap / 2.0 - 5.0, body.y, 10.0, body.h), Grip::Preview)); }
    if listed {
        let mut pane = |a: &mut App, r: Rect, on: bool| {
            v.island(&th, r);
            let from = v.hot.len();
            g.clip(if a.shape == View::Two { rect(r.x, r.y, r.w, r.h - 44.0) } else { r }, || if a.place == Place::Home && a.hits.is_none() { home(a, &mut v, if a.shape == View::Two { rect(r.x, r.y, r.w, r.h - 44.0) } else { r }) } else { listing(a, &mut v, if a.shape == View::Two { rect(r.x, r.y, r.w, r.h - 44.0) } else { r }) });
            // Nothing reaches past the edge of its own pane.
            let mine = if a.shape == View::Two { rect(r.x, r.y, r.w, r.h - 44.0) } else { r };
            for h in &mut v.hot[from..] { h.r = h.r.clip(&mine); }
            a.area = r;
            if a.shape == View::Two { across(a, &mut v, &th, r, on); }
        };
        if a.other.is_some() {
            let g = gap.max(6.0);
            let hw = ((lw - g) * a.prefs.split).round();
            let (l, r) = (rect(x, body.y, hw, body.h), rect(x + hw + g, body.y, lw - g - hw, body.h));
            grips.push((rect(x + hw + g / 2.0 - 5.0, body.y, 10.0, body.h), Grip::Split));
            pane(a, if a.left { l } else { r }, true);
            let there = if a.left { r } else { l };
            a.over_there(|a| pane(a, there, false));
        } else { pane(a, rect(x, body.y, lw, body.h), true) }
    }
    if pw > 140.0 && body.h > 60.0 {
        let r = rect(body.right() - pw, body.y, pw, body.h);
        v.island(&th, r);
        if th.one && lw > 140.0 { g.fill(rect(r.x, r.y, 1.0, r.h), 0.0, th.rim); }
        a.pane_at = r;
        a.look_at = Rect::default();
        g.clip(r, || if a.setting.is_some() { crate::set::draw(a, &mut v, r) } else { preview(a, &mut v, r) });
    } else { a.pane_at = Rect::default(); a.look_at = Rect::default(); }
    for (r, g) in grips { v.grip(r, g); }
    if foot || a.toast.is_some() { footer(a, &mut v, &th, rect(m, h - m - 58.0, w - 2.0 * m, 58.0)); }
    if let Some(d) = a.drop { g.line(d.pad(1.0, 1.0), 12.0, th.accent); g.fill(d, 12.0, th.accent.a(0.12)); }
    if let (Some(b), true) = (a.band, a.press.is_some()) {
        let r = rect(b.0.min(a.mouse.0), b.1.min(a.mouse.1), (b.0 - a.mouse.0).abs(), (b.1 - a.mouse.1).abs());
        g.fill(r, 4.0, th.accent.a(0.14));
        g.line(r, 4.0, th.accent.a(0.7));
    }
    if a.picking { picker(a, &mut v, &th, w, h); }
    if a.batch.is_some() { crate::set::batch(a, &mut v, &th, w, h); }
    let (hot, glass) = (std::mem::take(&mut v.hot), std::mem::take(&mut v.glass));
    a.hot = hot;
    a.glass = glass.iter().map(|g| g.0).collect();
    glass
}

fn header(a: &mut App, v: &mut V, th: &Theme, r: Rect, two: bool) {
    let nav = rect(r.x, r.y, 126.0, r.h);
    v.island(th, nav);
    for (i, (gl, act, able)) in [("\u{E72B}", Act::Back, !a.back.is_empty()), ("\u{E72A}", Act::Forward, !a.fwd.is_empty()), ("\u{E74A}", Act::Up, a.place != Place::Home)].into_iter().enumerate() {
        v.button(rect(nav.x + 9.0 + i as f32 * 36.0, nav.y + 6.0, 34.0, 34.0), gl, "", act, false, able);
    }
    let win = rect(r.right() - 126.0, r.y, 126.0, r.h);
    v.island(th, win);
    for (i, (gl, act)) in [("\u{E921}", Act::Min), ("\u{E922}", Act::Max), ("\u{E8BB}", Act::Close)].into_iter().enumerate() {
        v.button(rect(win.x + 9.0 + i as f32 * 36.0, win.y + 6.0, 34.0, 34.0), gl, "", act, false, true);
    }
    let g = th.gap.max(6.0);
    // How to look at it, and one more window.
    let tools = rect(win.x - g - TOOLS, r.y, TOOLS, r.h);
    v.island(th, tools);
    let b = rect(tools.x + 9.0, tools.y + 6.0, 34.0, 34.0);
    v.button(b, "", "", Act::Views, a.picking, true);
    let c = if a.picking || v.over(b) { v.t } else { v.d };
    sketch(v, a.view(), rect(b.x + 6.0, b.y + 9.0, 22.0, 16.0), c);
    v.button(rect(tools.x + 45.0, tools.y + 6.0, 34.0, 34.0), "\u{E8A7}", "", Act::NewWindow, false, true);
    v.button(rect(tools.x + 81.0, tools.y + 6.0, 34.0, 34.0), "\u{E713}", "", Act::Setup(Some(a.setting.unwrap_or(crate::set::Sec::Look))), a.setting.is_some(), true);
    let room = tools.x - nav.right() - 2.0 * g;
    let pw = room.min(860.0);
    let p = if two { rect(r.x, r.bottom() + g, r.w, r.h) } else { rect(nav.right() + g + (room - pw) / 2.0, r.y, pw, r.h) };
    v.island(th, p);
    if th.one { v.g.fill(p.pad(0.0, 3.0), 20.0, v.s); }
    v.on(p, Act::Drag);
    let inner = p.pad(16.0, 0.0);
    let typing = a.field || !a.query.s.is_empty();
    v.g.text("\u{E721}", Font::Glyph, rect(inner.x, p.y, 20.0, p.h), Side::Left, if typing { v.acc } else { v.d });
    let x = inner.x + 28.0;
    let status = if a.hits.is_some() { format!("{} in {:.0} ms", match a.rows().len() { 0 => "Nothing".into(), 200 => "First 200".into(), n => format!("{n} found") }, a.took.max(1.0)) } else { a.count_words() };
    // What is typed, and where one is, matter more than the count.
    let sw = v.g.width(&status, Font::Small);
    let sw = if inner.w - sw < 300.0 { 0.0 } else { sw };
    v.g.text(&status, Font::Small, rect(inner.right() - sw, p.y, sw, p.h), Side::Right, v.d);
    let field = rect(x, p.y, inner.right() - sw - 14.0 - x, p.h);
    if typing {
        v.on(field, Act::Field);
        if a.query.s.is_empty() { v.g.text("Type a name, or paste a path", Font::Text, rect(field.x + 6.0, field.y, field.w, field.h), Side::Left, v.d); }
        v.edit(&a.query, field, Font::Text);
        return;
    }
    // The way here, each step a place to go back to.
    let mut steps: Vec<(String, Place)> = Vec::new();
    match &a.place {
        Place::Dir(d) => for p in d.ancestors() { steps.push((p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().trim_end_matches('\\').to_string()), Place::Dir(p.to_path_buf()))) },
        Place::Copies(p) => { steps.push((p.file_name().unwrap_or_default().to_string_lossy().into_owned(), a.place.clone())); steps.push(("Projects".into(), Place::Projects)) }
        Place::Home => {}
        p => steps.push((a.title(p), p.clone())),
    }
    steps.reverse();
    let wide = |s: &str| v.g.width(s, Font::Strong) + 18.0;
    let mut total: f32 = steps.iter().map(|s| wide(&s.0) + 14.0).sum();
    let mut from = 0;
    while total > field.w - 20.0 && from + 1 < steps.len() { total -= wide(&steps[from].0) + 14.0; from += 1; }
    if steps.is_empty() { v.on(field, Act::Field); v.g.text("Type a name, or paste a path", Font::Text, field, Side::Left, v.d); return; }
    let mut at = field.x - 4.0;
    v.on(field, Act::Field);
    if from > 0 { v.g.text("…", Font::Text, rect(at, p.y, 14.0, p.h), Side::Left, v.d); at += 16.0; }
    let last = steps.len() - 1;
    for (i, (s, to)) in steps.into_iter().enumerate().skip(from) {
        let w = wide(&s).min(field.right() - at);
        let b = rect(at, p.y + 8.0, w, p.h - 16.0);
        if v.over(b) && i != last { v.g.fill(b, 9.0, v.s); }
        v.g.text(&s, if i == last { Font::Strong } else { Font::Text }, b.pad(8.0, 0.0), Side::Left, if i == last { v.t } else { v.d });
        if i != last { v.on(b, Act::Go(to)); v.g.text("\u{E76C}", Font::Glyph, rect(at + w, p.y, 12.0, p.h), Side::Left, v.d.a(0.5)); }
        at += w + 14.0;
    }
}
const TOOLS: f32 = 126.0;
/// Collections have names of their own: ask the `App` for those.
pub fn title(p: &Place) -> String {
    match p { Place::Clear(n) => ["Old installers", "Exact copies", "Leftover logs"][(*n).min(2) as usize].into(), Place::Home => "Home".into(), Place::Dir(d) | Place::Copies(d) => d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| d.to_string_lossy().trim_end_matches('\\').into()), Place::Coll(_) => "Collection".into(), Place::Projects => "Projects".into(), Place::Landed => "Just landed".into() }
}
fn sidebar(a: &mut App, v: &mut V, th: &Theme, r: Rect) {
    v.island(th, r);
    let mut y = r.y + 10.0;
    let mut main = vec![("\u{E80F}", Place::Home), ("\u{E81C}", Place::Landed)];
    if a.prefs.code { main.push(("\u{E943}", Place::Projects)); }
    let row = |v: &mut V, y: f32, gl: &str, name: &str, p: Place, here: bool| v.button(rect(r.x + 10.0, y, r.w - 20.0, 33.0), gl, name, Act::Go(p), here, true);
    let free = a.hits.is_none();
    let drives: Vec<tide_core::walk::Drive> = a.drives.iter().filter(|d| d.total > 0).cloned().collect();
    let below = drives.len() as f32 * 44.0;
    let colls: Vec<(usize, String, Place)> = a.prefs.colls.iter().map(|c| { let p = Place::Coll(c.id.clone()); (c.icon, a.title(&p), p) }).collect();
    let pins: Vec<PathBuf> = a.prefs.pins.iter().filter(|p| p.parent().is_some()).cloned().collect();
    let top = y + main.len() as f32 * 34.0;
    let head = 32.0;
    let tall = colls.len() as f32 * 34.0 + if pins.is_empty() { 0.0 } else { head + pins.len() as f32 * 34.0 };
    // The drives stay at the bottom, unless that leaves too little for the rest. Then all of it scrolls together.
    let tight = r.bottom() - below - 22.0 - top < tall.min(102.0);
    let foot = if tight { 0.0 } else { below + 12.0 };
    let area = rect(r.x, top, r.w, (r.bottom() - foot - 10.0 - top).max(0.0));
    let tall = tall + if tight { below + 8.0 } else { 0.0 };
    let place = a.place.clone();
    // The wheel turns the list wherever the pointer is in the side bar.
    a.side_at = r;
    a.side_room = (tall - area.h).max(0.0);
    if area.h > 30.0 {
        let names: Vec<String> = pins.iter().map(|p| title(&Place::Dir(p.clone()))).collect();
        v.g.clip(area, || {
            let mut y = top - a.side.x;
            let seen = |y: f32| y + 34.0 >= area.y && y <= area.bottom();
            let from = v.hot.len();
            for (icon, name, p) in colls { if seen(y) { row(v, y, crate::colls::ICONS[icon % crate::colls::ICONS.len()], &name, p.clone(), free && a.place == p); } y += 34.0; }
            if !pins.is_empty() { v.g.text("Pinned", Font::Small, rect(r.x + 21.0, y + 8.0, 100.0, 22.0), Side::Left, v.d); y += head; }
            for (i, p) in pins.iter().enumerate() {
                if seen(y) {
                    // Two folders called the same are told apart by where they are.
                    let n = if names.iter().filter(|n| **n == names[i]).count() > 1 { format!("{}, {}", names[i], p.parent().map(|u| title(&Place::Dir(u.to_path_buf()))).unwrap_or_default()) } else { names[i].clone() };
                    let pl = Place::Dir(p.clone());
                    row(v, y, "\u{E8B7}", &n, pl.clone(), free && a.place == pl);
                }
                y += 34.0;
            }
            if tight { y += 8.0; for d in &drives { if y + 44.0 >= area.y && y <= area.bottom() { drive(v, r, y, d, free && place == Place::Dir(PathBuf::from(&d.root))); } y += 44.0; } }
            for h in &mut v.hot[from..] { h.r = h.r.clip(&area); }
        });
        if a.side_room > 0.0 { let h = (area.h * area.h / tall).max(24.0); v.g.fill(rect(r.right() - 6.0, area.y + (area.h - h) * a.side.x / a.side_room, 3.0, h), 1.5, v.d.a(0.35)); }
    }
    // Drawn after the pinned ones, so a half-hidden line there never takes a click meant for these.
    for (gl, p) in main { row(v, y, gl, &title(&p), p.clone(), free && a.place == p); y += 34.0; }
    if tight { return; }
    let mut y = (r.bottom() - foot).max(y + 12.0);
    for d in &drives {
        if y + 42.0 > r.bottom() { break; }
        drive(v, r, y, d, free && a.place == Place::Dir(PathBuf::from(&d.root)));
        y += 44.0;
    }
}
/// One drive in the side bar, with how full it is.
fn drive(v: &mut V, r: Rect, y: f32, d: &tide_core::walk::Drive, here: bool) {
        let b = rect(r.x + 10.0, y, r.w - 20.0, 41.0);
        let pl = Place::Dir(PathBuf::from(&d.root));
        if v.over(b) || here { v.g.fill(b, 12.0, v.s); }
        let left = d.free as f32 / d.total as f32;
        let low = left < 0.08;
        let warn = Col(0xe0a458, 1.0);
        let fr = format!("{} free", size_words(d.free));
        let fw = v.g.width(&fr, Font::Small);
        v.g.text(&fr, Font::Small, rect(b.x, b.y + 4.0, b.w - 11.0, 22.0), Side::Right, if low { warn } else { v.d });
        // "Media - 8 TB disk": the part before the dash is the name.
        let label = d.label.split(" - ").next().unwrap_or("");
        v.g.text(&format!("{} {}", &d.root[..1], label), Font::Text, rect(b.x + 11.0, b.y + 4.0, b.w - fw - 30.0, 22.0), Side::Left, v.t);
        let bar = rect(b.x + 11.0, b.y + 31.0, b.w - 22.0, 3.0);
        v.g.fill(bar, 1.5, v.s);
        v.g.fill(rect(bar.x, bar.y, bar.w * (1.0 - left), 3.0), 1.5, if low { warn } else { v.d.a(0.7) });
        v.on(b, Act::Go(pl));
}
/// One line of a list. `i` is its number among everything that can be selected.
fn row(a: &mut App, v: &mut V, i: usize, it: &Item, r: Rect, wide: bool, full: Option<&Clock>) {
    let sel = a.sel.contains(&i);
    let lone = a.sel.len() == 1 && a.cur == Some(i);
    if sel && !lone { v.g.fill(r, 10.0, v.s.a(1.1)); } else if !sel && v.over(r) && a.press.is_none() { v.g.fill(r, 10.0, v.s.a(0.55)); }
    // Taller lines leave room for a larger picture.
    let e = (r.h * 0.65).clamp(17.0, 40.0).round();
    let ic = rect(r.x + 9.0, r.y + (r.h - e) / 2.0, e, e);
    if let Some(c) = a.tint(i, it) { v.g.fill(rect(r.x + 2.0, r.y + r.h * 0.24, 3.0, r.h * 0.52), 1.5, c); }
    let faint = if it.hidden { 0.5 } else { 1.0 };
    match a.icon(it, 48, true) {
        Some(b) => { let thumb = matches!(it.kind, Kind::Picture | Kind::Video); v.g.picture(&b, ic, if thumb { 4.0 } else { 0.0 }, true, thumb, faint); }
        None => v.g.fill(ic.pad(2.0, 2.0), 4.0, v.s),
    }
    let mut right = r.right() - 11.0;
    let x = ic.right() + 10.0;
    // Something that came in within the last minutes says so, once it is noticed it fades.
    if a.prefs.glow && it.landed > 0 && a.place != Place::Landed { let age = tide_core::now().saturating_sub(it.landed); if age < 180 { v.g.fill(rect(ic.right() - 3.0, ic.y - 2.0, 7.0, 7.0), 3.5, v.acc.a(1.0 - age as f32 / 220.0)); } }
    if let Some(k) = full {
        let [size, date, kind] = wide_of(a, r.w);
        for (t, w, side) in [(if it.dir { String::new() } else { size_words(it.size) }, size, Side::Right), (k.date(it.landed), date, Side::Right), (it.kind.word().to_string(), kind, Side::Right)] {
            v.g.text(&t, Font::Small, rect(right - w, r.y, w, r.h), side, v.d);
            right -= w + 12.0;
        }
    } else if wide {
        let sz = if it.dir { String::new() } else { size_words(it.size) };
        v.g.text(&sz, Font::Small, rect(right - 72.0, r.y, 72.0, r.h), Side::Right, v.d);
        right -= 84.0;
    }
    let ago = if full.is_some() { String::new() } else { a.ago(it.landed) };
    v.g.text(&ago, Font::Small, rect(right - 84.0, r.y, 84.0, r.h), Side::Right, v.d);
    right -= if ago.is_empty() { 0.0 } else { 94.0 };
    if let Some((p, e)) = &a.rename { if p == &it.path { let f = rect(x - 6.0, r.y + 3.0, right - x, r.h - 6.0); v.g.fill(f, 7.0, v.well); v.g.line(f, 7.0, v.acc); v.edit(e, f.pad(6.0, 0.0), Font::Text); v.on(r, Act::Drag); return; } }
    let room = right - x;
    let nw = v.g.width(&it.name, Font::Text);
    let mut name = room;
    if !it.note.is_empty() && room > 120.0 {
        let want = v.g.width(&it.note, Font::Small);
        // The name comes first; what is left goes to the note.
        let note = (room - nw - 16.0).max(room * 0.28).min(want);
        name = room - note - 14.0;
        v.g.text(&it.note, Font::Small, rect(right - note, r.y, note, r.h), Side::Right, v.d.a(0.85));
    }
    v.g.text(&it.name, Font::Text, rect(x, r.y, name, r.h), Side::Left, v.t.a(faint));
    v.on(r, Act::Item(i));
}

fn when(t: u32, midnight: u32) -> &'static str {
    let d = 86_400;
    if t >= midnight { "Today" } else if t >= midnight - d { "Yesterday" } else if t >= midnight - 6 * d { "This week" } else if t >= midnight - 30 * d { "This month" } else if t >= midnight - 180 * d { "Last six months" } else { "Older" }
}
fn column(a: &mut App, v: &mut V, r: Rect, dir: &PathBuf, on: &PathBuf) {
    let list = a.trail.get(dir).cloned().unwrap_or_default();
    let fits = ((r.h - 20.0) / 32.0) as usize;
    let at = list.iter().position(|i| &i.path == on).unwrap_or(0);
    // Keeps the folder we came through in sight, however long the list.
    let from = (at + 1).saturating_sub(fits.saturating_sub(3).max(1)).min(list.len().saturating_sub(fits));
    for (k, i) in list.iter().skip(from).take(fits).enumerate() {
        let b = rect(r.x + 8.0, r.y + 10.0 + k as f32 * 32.0, r.w - 16.0, 32.0);
        let here = &i.path == on;
        if here || v.over(b) { v.g.fill(b, 10.0, v.s.a(if here { 1.25 } else { 0.55 })); }
        if let Some(p) = a.icon(i, 48, false) { v.g.picture(&p, rect(b.x + 8.0, b.y + 6.0, 20.0, 20.0), 0.0, true, false, 1.0); }
        v.g.text(&i.name, Font::Text, rect(b.x + 36.0, b.y, b.w - 42.0, b.h), Side::Left, if here { v.t } else { v.d });
        v.on(b, Act::Go(Place::Dir(i.path.clone())));
    }
}
/// The highlight glides between rows instead of jumping.
fn mark(a: &mut App, v: &V, area: Rect, y: f32, h: f32, scroll: f32) {
    let at = y + scroll;
    match &mut a.mark { Some((s, k)) => { s.to = at; k.to = h } None => a.mark = Some((Spring::at(at), Spring::at(h))) }
    let (s, k) = a.mark.unwrap();
    v.g.fill(rect(area.x, s.x - scroll, area.w, k.x), 10.0, v.s.a(1.25));
}
fn listing(a: &mut App, v: &mut V, r: Rect) {
    let rows: Vec<Item> = a.rows().to_vec();
    let sheet = a.sheet();
    let searching = a.hits.is_some();
    let name = if searching { "Found".to_string() } else { a.title(&a.place) };
    let head = rect(r.x + 18.0, r.y + 10.0, r.w - 28.0, 34.0);
    let o = a.order();
    let mut chips: Vec<(&str, &str, Act, bool)> = vec![];
    let folder = match &a.place { Place::Dir(d) if a.work.knows(d) => Some(format!("In {}", short(&title(&a.place), 18))), Place::Coll(_) => Some(format!("In {}", short(&a.title(&a.place), 18))), _ => None };
    if searching {
        // What the search is about: this folder or everything, and one kind of thing.
        if let Some(f) = &folder { chips.push(("", f, Act::Narrow(!a.within, a.group), a.within)); }
        for (g, need) in [(Group::Folders, 420.0), (Group::Pictures, 500.0), (Group::Documents, 610.0), (Group::Videos, 700.0), (Group::Music, 780.0)] {
            if r.w > need || a.group == g { chips.push(("", g.word(), Act::Narrow(a.within, if a.group == g { Group::All } else { g }), a.group == g)); }
        }
    } else {
        if r.w > 380.0 && sheet != Sheet::Time { chips.extend([("", "Name", Act::Order(Sort::Name), o == Sort::Name), ("", "Newest", Act::Order(Sort::Newest), o == Sort::Newest)]); if sheet != Sheet::Board { chips.extend([("", "Largest", Act::Order(Sort::Largest), o == Sort::Largest), ("", "Kind", Act::Order(Sort::Kind), o == Sort::Kind)]); } }
        if a.here().is_some() { chips.push(("\u{E8F4}", "", Act::NewFolder, false)); }
        if let Place::Coll(_) = &a.place { chips.push(("\u{E8F1}", "Folders", Act::Do("this-coll"), false)); }
        chips.push((if sheet == Sheet::Rows { "\u{F0E2}" } else { "\u{E8FD}" }, "", Act::Grid, false));
    }
    // The name comes first. What does not fit beside it goes, the least needed first.
    let need = v.g.width(&name, Font::Title) + 90.0;
    let long = |c: &[(&str, &str, Act, bool)]| c.iter().map(|c| 2.0 + if c.1.is_empty() { 32.0 } else { v.g.width(c.1, Font::Text) + 22.0 + if c.0.is_empty() { 0.0 } else { 24.0 } }).sum::<f32>();
    for t in ["Kind", "Largest", "Folders", "Name", "Newest"] {
        if searching || head.w - long(&chips) >= need { break; }
        if t == "Folders" { for c in &mut chips { if c.1 == t { c.1 = ""; } } } else { chips.retain(|c| c.1 != t); }
    }
    // Both of these are in the menu of the right button and in the settings as well.
    for g in ["\u{E8F1}", "\u{E8F4}"] { if searching || head.w - long(&chips) >= need { break; } chips.retain(|c| c.0 != g); }
    let mut left = v.chips(head.right(), head.y + 2.0, &chips);
    // How large the pictures are, right where they are.
    if matches!(sheet, Sheet::Grid | Sheet::Wall) && r.w > 720.0 { v.slider(rect(left - 106.0, head.y + 2.0, 90.0, 30.0), "thumb", 45.0, 320.0, a.prefs.thumb); left -= 124.0; }
    let tw = v.g.text(&name, Font::Title, rect(head.x, head.y, (left - head.x - 52.0).max(60.0), head.h), Side::Left, v.t);
    let words = if a.sel.len() > 1 { let s: u64 = a.sel.iter().filter_map(|&i| rows.get(i)).map(|i| i.size).sum(); format!("{} selected, {}", a.sel.len(), size_words(s)) } else if rows.is_empty() { String::new() } else if !searching && a.brimful() { format!("the newest {}", thousands(rows.len() as u64)) } else { thousands(rows.len() as u64) };
    v.g.text(&words, Font::Small, rect(head.x + tw + 12.0, head.y + 2.0, (left - head.x - tw - 20.0).max(0.0), head.h), Side::Left, v.d);

    let mut from_top = 52.0;
    if !searching { from_top += legend(a, v, rect(r.x + 14.0, r.y + from_top - 4.0, r.w - 28.0, 0.0)); }
    let detail = a.shape == View::List && r.w > 760.0 && sheet == Sheet::Rows;
    if detail { columns(a, v, rect(r.x + 8.0, r.y + from_top - 4.0, r.w - 16.0, 28.0), o); from_top += 28.0; }
    let area = rect(r.x + 8.0, r.y + from_top, r.w - 16.0, (r.h - from_top - 8.0).max(0.0));
    a.page = area.h;
    a.spots.clear();
    if rows.is_empty() {
        a.room = 0.0;
        let t = if let Some(p) = &a.problem { p.clone() } else if searching { if a.within || a.group != Group::All { "Nothing like that here. Try without the narrowing above".into() } else { "No file or folder has that name".into() } } else if a.loading.is_some_and(|l| l.elapsed().as_millis() > 250) { "Opening".into() } else if a.loading.is_some() { String::new() } else if a.place == Place::Projects && !a.work.status().1 { "No projects here. A folder with a Git repository in it shows up by itself".into() } else if a.place == Place::Landed || a.place == Place::Projects { a.count_words() } else if let Place::Coll(id) = &a.place { if a.prefs.coll(id).is_some_and(|c| c.from.is_empty()) { "No folders in it yet. Add some with the button above".into() } else { "Nothing in these folders".into() } } else { "This folder is empty".into() };
        v.g.text(&t, Font::Text, rect(area.x, area.y, area.w, (area.h * 0.7).max(40.0)), Side::Mid, v.d);
        return;
    }
    let slide = (1.0 - a.enter.x) * 16.0;
    let clock = Clock::now();
    // How wide the strip with the days is, how many side by side, how large each is, and the air around it.
    let rail = if sheet == Sheet::Time { if area.w > 520.0 { 148.0 } else { 0.0 } } else { 0.0 };
    let fit = |want: f32| ((area.w - rail) / want).floor().max(1.0);
    let (cols, ch) = match sheet {
        Sheet::Rows => (1.0, a.prefs.rows),
        Sheet::Grid => { let c = fit(190.0 * a.prefs.thumb / 100.0); (c, area.w / c * 0.74 + 30.0) }
        Sheet::Wall => { let c = fit(280.0 * a.prefs.thumb / 100.0); (c, area.w / c * 0.68) }
        Sheet::Time => (fit(290.0), 62.0),
        Sheet::Board => (fit(330.0), 44.0 + 5.0 * 27.0 + 48.0),
    };
    let cw = (area.w - rail) / cols;
    let cols = cols as usize;
    a.per_row = cols;
    // Newest first reads as a timeline, with a heading wherever the day changes.
    let dated = sheet == Sheet::Rows && !searching && o == Sort::Newest;
    let mut spots: Vec<Rect> = Vec::with_capacity(rows.len());
    let mut heads: Vec<(f32, String, f32)> = vec![];
    let mid = crate::work::midnight();
    let (mut y, mut k) = (0.0, 0);
    let mut last = None;
    for it in rows.iter() {
        if dated || sheet == Sheet::Time {
            let day = if dated { Day::Span(when(it.landed, mid)) } else { clock.day(it.landed) };
            if last != Some(day) {
                if k > 0 { y += ch; k = 0; }
                if let Some(h) = heads.last_mut() { h.2 = y; }
                if last.is_some() { y += if dated { 10.0 } else { 22.0 }; }
                heads.push((y, clock.said(day), 0.0));
                if dated || rail == 0.0 { y += 32.0; }
                last = Some(day);
            }
        }
        if k == cols { y += ch; k = 0; }
        spots.push(rect(rail + k as f32 * cw, y, cw, ch));
        k += 1;
    }
    let total = y + ch;
    if let Some(h) = heads.last_mut() { h.2 = total; }
    a.room = (total - area.h).max(0.0);
    if std::mem::take(&mut a.reveal) {
        if let Some(p) = a.cur.and_then(|c| spots.get(c)) { let y = if !heads.is_empty() && a.cur == Some(0) { 0.0 } else { p.y }; if y < a.scroll.to { a.scroll.to = y } else if p.y + ch > a.scroll.to + area.h { a.scroll.to = p.y + ch - area.h } }
    }
    let s = a.scroll.x.clamp(0.0, a.room);
    let from = v.hot.len();
    v.g.clip(area, || {
        if sheet == Sheet::Rows { if let (Some(c), 1) = (a.cur, a.sel.len()) { mark(a, v, area, area.y + spots.get(c).map_or(0.0, |p| p.y) - s + slide, ch, s) } else { a.mark = None } }
        let first = spots.partition_point(|p| p.y + ch <= s);
        let end = spots.partition_point(|p| p.y < s + area.h);
        for (n, (top, w, end)) in heads.iter().enumerate() {
            let (y, end) = (area.y + top - s + slide, area.y + end - s + slide);
            if end < area.y || y > area.bottom() { continue; }
            if rail == 0.0 { v.g.text(w, Font::Small, rect(area.x + 11.0, y + 4.0, 260.0, 28.0), Side::Left, v.acc); continue; }
            // The day stays in sight for as long as any of its files do.
            let at = y.max(area.y).min(end - 34.0);
            let line = area.x + rail - 18.0;
            v.g.fill(rect(line, y + 17.0, 1.0, end - y + if n + 1 < heads.len() { 22.0 } else { -17.0 }), 0.0, v.d.a(0.35));
            v.g.fill(rect(line - 4.0, y + 13.0, 9.0, 9.0), 4.5, v.acc);
            v.g.text(w, Font::Strong, rect(area.x + 8.0, at, rail - 36.0, 34.0), Side::Left, if n == 0 { v.acc } else { v.t });
        }
        for i in first..end {
            let p = spots[i];
            let c = rect(area.x + p.x, area.y + p.y - s + slide, p.w, p.h);
            match sheet {
                Sheet::Rows => row(a, v, i, &rows[i], c, r.w > 460.0, detail.then_some(&clock)),
                Sheet::Grid => cell(a, v, i, &rows[i], c.pad(4.0, 4.0)),
                Sheet::Wall => picture(a, v, i, &rows[i], c.pad(3.0, 3.0)),
                Sheet::Time => moment(a, v, i, &rows[i], c.pad(4.0, 4.0), &clock),
                Sheet::Board => card(a, v, i, &rows[i], c.pad(6.0, 6.0)),
            }
        }
        // Nothing outside the list may be clicked through it.
        for h in &mut v.hot[from..] { h.r = h.r.clip(&area); }
        if a.room > 0.0 {
            let bh = (area.h * area.h / total).max(34.0);
            v.g.fill(rect(area.right() - 4.0, area.y + (area.h - bh) * (s / a.room), 3.0, bh), 1.5, v.d.a(0.45));
        }
    });
    a.spots = spots;
}
/// The folders a collection is made of, each with its colour. A click shows one of them alone.
fn legend(a: &App, v: &mut V, r: Rect) -> f32 {
    let Place::Coll(id) = &a.place else { return 0.0 };
    let Some(c) = a.prefs.coll(id).filter(|c| c.from.len() > 1) else { return 0.0 };
    let (mut x, mut y) = (r.x, r.y);
    for (n, s) in c.from.iter().enumerate() {
        let t = c.label(n) + if a.work.knows(&s.path) && !s.path.is_dir() { " (not there)" } else { "" };
        let w = v.g.width(&t, Font::Small) + 36.0;
        if x + w > r.right() && x > r.x { x = r.x; y += 30.0; if y > r.y + 61.0 { y -= 30.0; break; } }
        let b = rect(x, y, w.min(r.w), 28.0);
        let lit = a.only.as_ref() == Some(&s.path);
        if lit || v.over(b) { v.g.fill(b, 9.0, v.s.a(if lit { 1.25 } else { 0.8 })); }
        // Only drives that are always there are asked: one that sleeps would hold up the drawing.
        let away = a.work.knows(&s.path) && !s.path.is_dir();
        let on = (lit || a.only.is_none()) && !away;
        v.g.fill(rect(b.x + 10.0, b.y + 9.0, 10.0, 10.0), 5.0, Col(s.colour, if on { 1.0 } else { 0.35 }));
        v.g.text(&t, Font::Small, rect(b.x + 26.0, b.y, b.w - 30.0, b.h), Side::Left, if lit { v.t } else { v.d.a(if on { 1.0 } else { 0.7 }) });
        v.on(b, Act::Only(Some(s.path.clone())));
        x += w + 2.0;
    }
    y + 36.0 - r.y
}
/// How wide the columns are, narrowed together where the names would have no room left.
fn wide_of(a: &App, w: f32) -> [f32; 3] {
    let v = [a.prefs.wsize, a.prefs.wdate, a.prefs.wkind];
    let k = ((w - 300.0) / v.iter().sum::<f32>()).clamp(0.3, 1.0);
    v.map(|x| x * k)
}
/// The names of the columns of the full list. Each orders by itself, and the lines between them can be dragged.
fn columns(a: &App, v: &mut V, r: Rect, o: Sort) {
    let mut right = r.right() - 11.0;
    let [size, date, kind] = wide_of(a, r.w);
    for (t, w, by, g) in [("Size", size, Sort::Largest, Grip::Size), ("Changed", date, Sort::Newest, Grip::Date), ("Kind", kind, Sort::Kind, Grip::Kind)] {
        let b = rect(right - w, r.y, w, r.h);
        v.g.text(t, Font::Small, b, Side::Right, if o == by || v.over(b) { v.t } else { v.d });
        v.on(b, Act::Order(by));
        let l = rect(b.x - 11.0, r.y, 10.0, r.h);
        v.g.fill(rect(l.x + 4.5, r.y + 8.0, 1.0, r.h - 16.0), 0.0, v.d.a(0.4));
        v.grip(l, g);
        right -= w + 12.0;
    }
    let b = rect(r.x + 41.0, r.y, (right - r.x - 50.0).max(10.0), r.h);
    v.g.text("Name", Font::Small, b, Side::Left, if o == Sort::Name || v.over(b) { v.t } else { v.d });
    v.on(b, Act::Order(Sort::Name));
}
/// A dot in a folder's colour, readable on any picture.
fn spot(v: &V, x: f32, y: f32, c: Col) { v.g.fill(rect(x - 2.0, y - 2.0, 14.0, 14.0), 7.0, Col(0x0a0c0d, 0.7)); v.g.fill(rect(x, y, 10.0, 10.0), 5.0, c); }
fn short(s: &str, n: usize) -> String { if s.chars().count() > n { s.chars().take(n - 1).collect::<String>() + "\u{2026}" } else { s.into() } }
/// One picture on the wall. Its name shows only when it is pointed at or chosen.
fn picture(a: &mut App, v: &mut V, i: usize, it: &Item, r: Rect) {
    if !matches!(it.kind, Kind::Picture | Kind::Video) { return cell(a, v, i, it, r); }
    let sel = a.sel.contains(&i);
    match a.icon(it, if r.w * v.g.scale > 700.0 { 1024 } else { 512 }, true) { Some(b) => { v.g.picture(&b, r, 8.0, true, true, 1.0); } None => v.g.fill(r, 8.0, v.s.a(0.6)) }
    let naming = a.rename.as_ref().is_some_and(|(p, _)| p == &it.path);
    if sel || naming || v.over(r) {
        let b = rect(r.x + 8.0, r.bottom() - 36.0, (v.g.width(&it.name, Font::Small) + 20.0).min(r.w - 16.0).max(if naming { r.w - 16.0 } else { 0.0 }), 28.0);
        v.g.fill(b, 9.0, Col(0x0a0c0d, 0.78));
        if let (true, Some((_, e))) = (naming, &a.rename) { v.edit(e, b.pad(8.0, 0.0), Font::Small); } else { v.g.text(&it.name, Font::Small, b.pad(10.0, 0.0), Side::Left, Col(0xf0eee8, 1.0)); }
    }
    if let Some(c) = a.tint(i, it) { spot(v, r.right() - 18.0, r.y + 8.0, c); }
    if sel { v.g.line(r, 8.0, v.acc); v.g.line(r.pad(1.0, 1.0), 7.0, v.acc); }
    v.on(r, if naming { Act::Drag } else { Act::Item(i) });
}
/// One file on the timeline.
fn moment(a: &mut App, v: &mut V, i: usize, it: &Item, r: Rect, k: &Clock) {
    let sel = a.sel.contains(&i);
    if sel || v.over(r) { v.g.fill(r, 12.0, v.s.a(if sel { 1.4 } else { 0.6 })); }
    let thumb = matches!(it.kind, Kind::Picture | Kind::Video);
    let c = rect(r.x + 8.0, r.y + 6.0, 42.0, 42.0);
    match a.icon(it, if thumb { 256 } else { 48 }, true) { Some(b) => { v.g.picture(&b, if thumb { c } else { c.pad(8.0, 8.0) }, if thumb { 7.0 } else { 0.0 }, true, thumb, 1.0); } None => v.g.fill(c.pad(4.0, 4.0), 7.0, v.s) }
    let t = rect(c.right() + 10.0, r.y + 5.0, r.right() - c.right() - 18.0, 22.0);
    if let Some((_, e)) = a.rename.as_ref().filter(|(p, _)| p == &it.path) { v.g.fill(t.pad(-4.0, 0.0), 6.0, v.well); v.edit(e, t, Font::Text); v.on(r, Act::Drag); return; }
    v.g.text(&it.name, Font::Text, t, Side::Left, v.t.a(if it.hidden { 0.5 } else { 1.0 }));
    let mut say = vec![k.time(it.landed)];
    if !it.dir { say.push(size_words(it.size)); }
    if !it.note.is_empty() { say.push(it.note.clone()); }
    if let Some(c) = a.tint(i, it) { v.g.fill(rect(r.x + 1.0, r.y + 12.0, 3.0, r.h - 24.0), 1.5, c); }
    v.g.text(&say.join("   "), Font::Small, rect(t.x, t.y + 21.0, t.w, 20.0), Side::Left, v.d);
    v.on(r, Act::Item(i));
}
/// One project with the last files touched in it.
fn card(a: &mut App, v: &mut V, i: usize, it: &Item, r: Rect) {
    let (sel, over) = (a.sel.contains(&i), v.over(r));
    v.g.fill(r, 14.0, v.s.a(if sel { 1.0 } else if over { 0.75 } else { 0.5 }));
    v.g.line(r, 14.0, if sel { v.acc } else { v.rim.a(0.7) });
    v.on(r, Act::Item(i));
    let x = r.x + 14.0;
    if let Some(b) = a.icon(it, 48, false) { v.g.picture(&b, rect(x, r.y + 11.0, 22.0, 22.0), 0.0, true, false, 1.0); }
    let ago = a.ago(it.landed);
    let w = v.g.text(&ago, Font::Small, rect(r.right() - 94.0, r.y + 6.0, 80.0, 32.0), Side::Right, v.d);
    let t = rect(x + 32.0, r.y + 6.0, r.w - 74.0 - w, 32.0);
    if let Some((_, e)) = a.rename.as_ref().filter(|(p, _)| p == &it.path) { v.g.fill(t.pad(-4.0, 2.0), 6.0, v.well); v.edit(e, t, Font::Text); v.on(r, Act::Drag); return; }
    v.g.text(&it.name, Font::Strong, t, Side::Left, v.t);
    let files = a.fresh.get(&it.path).cloned();
    let y = r.y + 42.0;
    match files {
        Some(f) if !f.is_empty() => for (n, f) in f.iter().take(5).enumerate() {
            let b = rect(r.x + 6.0, y + n as f32 * 27.0, r.w - 12.0, 27.0);
            if v.over(b) { v.g.fill(b, 8.0, v.s); }
            if let Some(p) = a.icon(f, 48, true) { let th = matches!(f.kind, Kind::Picture | Kind::Video); v.g.picture(&p, rect(b.x + 11.0, b.y + 5.0, 17.0, 17.0), if th { 3.0 } else { 0.0 }, true, th, 1.0); }
            let g = a.ago(f.landed);
            let w = v.g.text(&g, Font::Small, rect(b.right() - 82.0, b.y, 74.0, b.h), Side::Right, v.d.a(0.8));
            let room = b.w - 58.0 - w;
            let nw = v.g.text(&f.name, Font::Small, rect(b.x + 40.0, b.y, room, b.h), Side::Left, if v.over(b) { v.t } else { v.t.a(0.82) });
            // Which of the copies it was made in, when there is room to say so.
            if !f.note.is_empty() && room - nw > 70.0 { v.g.text(&f.note, Font::Small, rect(b.x + 52.0 + nw, b.y, room - nw - 12.0, b.h), Side::Left, v.d.a(0.6)); }
            v.on(b, Act::Reach(f.path.clone()));
        },
        Some(_) => { v.g.text("Nothing new in it", Font::Small, rect(x + 32.0, y, r.w - 60.0, 27.0), Side::Left, v.d); }
        None => {}
    }
    let foot = r.bottom() - 40.0;
    if !it.note.is_empty() {
        let b = rect(r.x + 8.0, foot, v.g.width(&it.note, Font::Small) + 20.0, 32.0);
        if v.over(b) { v.g.fill(b, 9.0, v.s); }
        v.g.text(&it.note, Font::Small, b.pad(10.0, 0.0), Side::Left, if v.over(b) { v.t } else { v.d });
        v.on(b, Act::Go(Place::Copies(it.path.clone())));
    }
    let tools = std::iter::once(("\u{E756}", "Terminal")).chain(crate::tools::found().iter().map(|t| (t.glyph, t.name)));
    for (n, (gl, what)) in tools.enumerate() {
        v.button(rect(r.right() - 42.0 - n as f32 * 36.0, foot, 34.0, 32.0), gl, "", Act::In(what, it.path.clone()), false, true);
    }
}
/// Under each side of a double window: where it is, and what can be sent across.
fn across(a: &mut App, v: &mut V, th: &Theme, r: Rect, on: bool) {
    if on { v.g.line(r, v.rad, th.accent.a(0.9)); v.g.line(r.pad(0.8, 0.8), v.rad - 0.8, th.accent.a(0.5)); }
    let b = rect(r.x + 10.0, r.bottom() - 42.0, r.w - 20.0, 34.0);
    v.g.fill(rect(b.x + 6.0, b.y - 3.0, b.w - 12.0, 1.0), 0.0, th.rim);
    let to = if on { a.other.as_ref().and_then(|o| match (&o.place, &o.hits) { (Place::Dir(_) | Place::Coll(_), None) => Some(a.title(&o.place)), _ => None }) } else { None };
    if let (true, Some(to), false) = (on, to, a.chosen().is_empty()) {
        let short = short(&to, 21);
        let left = v.chips(b.right(), b.y + 3.0, &[("\u{E8C8}", &format!("Copy to {short}"), Act::Across(false), false), ("\u{E8DE}", &format!("Move to {short}"), Act::Across(true), false)]);
        let n = a.sel.len();
        v.g.text(&if n == 1 { "1 selected".into() } else { format!("{n} selected") }, Font::Small, rect(b.x + 8.0, b.y, left - b.x - 12.0, b.h), Side::Left, v.d);
        return;
    }
    let at = match &a.place { Place::Dir(d) => d.to_string_lossy().into_owned(), p => a.title(p) };
    v.g.text(&at, Font::Small, rect(b.x + 8.0, b.y, b.w - 16.0, b.h), Side::Left, v.d.a(if on { 1.0 } else { 0.7 }));
}
/// A small drawing of each view, used on its button and in the list of views.
fn sketch(v: &V, w: View, r: Rect, c: Col) {
    let u = r.w / 22.0;
    let f = |x: f32, y: f32, w: f32, h: f32, k: f32| v.g.fill(rect(r.x + x * u, r.y + y * u, w * u, h * u), 1.4 * u, c.a(k));
    let lines = |x: f32, w: f32| for i in 0..4 { f(x, i as f32 * 4.5, w, 2.4, 0.9) };
    match w {
        View::Preview => { lines(0.0, 8.0); f(10.5, 0.0, 11.5, 16.0, 0.55) }
        View::List => { f(0.0, 0.0, 5.0, 16.0, 0.4); lines(7.0, 15.0) }
        View::Columns => for i in 0..3 { f(i as f32 * 7.6, 0.0, 6.4, 16.0, 0.35 + 0.27 * i as f32) },
        View::Two => { f(0.0, 0.0, 10.2, 16.0, 0.9); f(11.8, 0.0, 10.2, 16.0, 0.5) }
        View::Wall => for i in 0..6 { f((i % 3) as f32 * 7.6, (i / 3) as f32 * 8.6, 6.6, 7.4, if i % 2 == 0 { 0.9 } else { 0.55 }) },
        View::Time => { f(2.4, 0.0, 1.0, 16.0, 0.5); for i in 0..3 { f(1.0, i as f32 * 6.2, 3.8, 3.6, 1.0); f(8.0, i as f32 * 6.2, if i == 1 { 9.0 } else { 14.0 }, 3.6, 0.55) } }
        View::Board => for i in 0..2 { let x = i as f32 * 11.6; f(x, 0.0, 10.4, 16.0, 0.35); f(x + 1.6, 2.0, 6.0, 2.4, 1.0); f(x + 1.6, 6.8, 7.2, 1.8, 0.8); f(x + 1.6, 10.6, 7.2, 1.8, 0.8) },
        View::Pill => { f(0.0, 1.0, 22.0, 5.0, 0.95); f(3.0, 8.6, 16.0, 2.2, 0.45); f(3.0, 12.6, 16.0, 2.2, 0.45) }
    }
}
pub const PICKER: f32 = 268.0;
fn picker(a: &mut App, v: &mut V, th: &Theme, w: f32, h: f32) {
    // Anywhere else closes it.
    v.on(rect(0.0, 0.0, w, h), Act::Views);
    let cols = if w > 640.0 { 4 } else { 2 };
    let lines = 8 / cols;
    let r = rect((w - 8.0 - 126.0 - th.gap.max(6.0) - TOOLS + 36.0 - (cols as f32 * 146.0 + 20.0) / 2.0).min(w - 28.0 - cols as f32 * 146.0).max(8.0), 60.0, cols as f32 * 146.0 + 20.0, (PICKER - 14.0).max(0.0).min(if cols == 4 { 1e4 } else { h - 68.0 }).max(if cols == 4 { 0.0 } else { h.min(460.0) - 68.0 }));
    for i in 1..9 { let e = i as f32 * 1.6; v.g.line(rect(r.x - e, r.y - e, r.w + 2.0 * e, r.h + 2.0 * e), v.rad + e, Col(0, 0.12 / i as f32)); }
    v.g.fill(r, v.rad, Col(th.tint.0, 1.0));
    v.g.line(r, v.rad, th.rim);
    v.on(r, Act::Drag);
    let (now, ch) = (a.view(), (r.h - 20.0) / lines as f32);
    for (i, w) in View::ALL.into_iter().enumerate() {
        let c = rect(r.x + 10.0 + (i % cols) as f32 * 146.0, r.y + 10.0 + (i / cols) as f32 * ch, 146.0, ch).pad(4.0, 4.0);
        let (on, over) = (w == now, v.over(c));
        v.g.fill(c, 12.0, v.s.a(if on { 1.3 } else if over { 0.8 } else { 0.35 }));
        if on { v.g.line(c, 12.0, v.acc); }
        let k = ((c.h - 44.0) / 16.0).clamp(1.2, 3.4);
        sketch(v, w, rect(c.x + (c.w - 22.0 * k) / 2.0, c.y + (c.h - 26.0 - 16.0 * k) / 2.0, 22.0 * k, 16.0 * k), if on { v.acc } else { v.t.a(0.8) });
        v.g.text(w.name(), Font::Small, rect(c.x + 4.0, c.bottom() - 30.0, c.w - 8.0, 24.0), Side::Mid, if on || over { v.t } else { v.d });
        v.g.text(&format!("{}", i + 1), Font::Small, rect(c.right() - 24.0, c.y + 4.0, 16.0, 18.0), Side::Right, v.d.a(0.6));
        v.on(c, Act::View(w));
    }
}
/// How tall the window has to be when it is only the bar and what was found.
pub fn bar_height(a: &App) -> f32 {
    let mut h = 62.0;
    if a.big { h += 700.0 } else if a.place != Place::Home || a.hits.is_some() { h += 10.0 + 60.0 + (a.rows().len().clamp(2, 15) as f32) * a.prefs.rows; }
    if a.setting.is_some() || a.batch.is_some() { h = h.max(720.0) }
    if !a.stash.borrow().is_empty() || a.toast.is_some() { h += 68.0 }
    if a.picking { h = h.max(PICKER + 62.0) }
    h
}
/// Days and hours on this PC's clock.
pub struct Clock { mid: u32, shift: i64 }
#[derive(Clone, Copy, PartialEq)]
enum Day { Span(&'static str), Day(i64), Month(i64, u32) }
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
impl Clock {
    fn now() -> Clock {
        let mid = crate::work::midnight();
        // How far this clock is from the world's, to the quarter of an hour, so that midnight is midnight.
        let r = (mid as i64 + 450).rem_euclid(86_400) - 450;
        let r = (r as f64 / 900.0).round() as i64 * 900;
        Clock { mid, shift: if r > 43_200 { 86_400 - r } else { -r } }
    }
    fn local(&self, t: u32) -> i64 { t as i64 + self.shift }
    fn day(&self, t: u32) -> Day {
        let (d, today) = (self.local(t).div_euclid(86_400), self.local(self.mid + 60).div_euclid(86_400));
        if today - d < 7 { Day::Day(d) } else { let (y, m, _) = civil(d); Day::Month(y, m) }
    }
    fn said(&self, d: Day) -> String {
        let today = self.local(self.mid + 60).div_euclid(86_400);
        match d {
            Day::Span(s) => s.into(),
            Day::Day(d) if d >= today => "Today".into(),
            Day::Day(d) if d == today - 1 => "Yesterday".into(),
            Day::Day(d) => ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"][d.rem_euclid(7) as usize].into(),
            Day::Month(y, m) => { let n = MONTHS[m as usize - 1]; if y == civil(today).0 { n.into() } else { format!("{} {y}", &n[..3]) } }
        }
    }
    fn time(&self, t: u32) -> String {
        let (_, m, n, h, min) = stamp(t);
        let today = self.local(self.mid + 60).div_euclid(86_400);
        if today - self.local(t).div_euclid(86_400) < 7 { format!("{h:02}:{min:02}") } else { format!("{n} {}", &MONTHS[m as usize - 1][..3]) }
    }
    fn date(&self, t: u32) -> String {
        if t == 0 { return String::new(); }
        let (y, m, d, h, min) = stamp(t);
        format!("{d} {} {y}, {h:02}:{min:02}", &MONTHS[m as usize - 1][..3])
    }
}
/// A day as people write it.
pub fn day_words(t: u32) -> String { let (y, m, d, ..) = stamp(t); format!("{d} {} {y}", &MONTHS[m as usize - 1][..3]) }
/// Year, month, day, hour and minute as the clock on the wall showed them then, summer time included.
fn stamp(t: u32) -> (u16, u16, u16, u16, u16) {
    use windows::Win32::{Foundation::{FILETIME, SYSTEMTIME}, System::Time::*};
    let n = (t as u64 + 11_644_473_600) * 10_000_000;
    let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe { let _ = FileTimeToSystemTime(&FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 }, &mut u); let _ = SystemTimeToTzSpecificLocalTime(None, &u, &mut l); }
    (l.wYear, l.wMonth.clamp(1, 12), l.wDay, l.wHour, l.wMinute)
}
/// Days since 1970 as year, month and day.
fn civil(d: i64) -> (i64, u32, u32) {
    let z = d + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (m <= 2) as i64, m, (doy - (153 * mp + 2) / 5 + 1) as u32)
}
fn cell(a: &mut App, v: &mut V, i: usize, it: &Item, r: Rect) {
    let sel = a.sel.contains(&i);
    if sel || v.over(r) { v.g.fill(r, 12.0, v.s.a(if sel { 1.5 } else { 0.7 })); }
    let p = rect(r.x + 6.0, r.y + 6.0, r.w - 12.0, r.h - 36.0);
    let thumb = matches!(it.kind, Kind::Picture | Kind::Video);
    match a.icon(it, if p.w * v.g.scale > 700.0 { 1024 } else if p.w * v.g.scale > 340.0 { 512 } else { 256 }, true) { Some(b) => { v.g.picture(&b, if thumb { p } else { p.pad(p.w * 0.28, p.h * 0.16) }, if thumb { 8.0 } else { 0.0 }, true, thumb, 1.0); } None => v.g.fill(p, 8.0, v.s.a(0.6)) }
    if let Some(c) = a.tint(i, it) { spot(v, p.right() - 18.0, p.y + 8.0, c); }
    if sel { v.g.line(p, 8.0, v.acc); }
    let t = rect(r.x + 8.0, r.bottom() - 28.0, r.w - 16.0, 24.0);
    if let Some((q, e)) = &a.rename { if q == &it.path { v.g.fill(t, 6.0, v.well); v.edit(e, t.pad(4.0, 0.0), Font::Small); return; } }
    v.g.text(&it.name, Font::Small, t, Side::Mid, v.t);
    v.on(r, Act::Item(i));
}
fn home(a: &mut App, v: &mut V, r: Rect) {
    let from = v.hot.len();
    let line = a.prefs.rows;
    let look = [Some(("Just landed".to_string(), "\u{E81C}", Some(Place::Landed))), Some(("To clear out".to_string(), "\u{E74D}", None)), of(a, false), of(a, true)];
    fn of(a: &App, shots: bool) -> Option<(String, &'static str, Option<Place>)> { a.main_coll(shots).map(|c| { let p = Place::Coll(c.id.clone()); (a.title(&p), crate::colls::ICONS[c.icon % crate::colls::ICONS.len()], Some(p)) }) }
    let pad = 14.0;
    let gap = 26.0;
    let inner = r.pad(pad, pad);
    let cols = if inner.w > 1120.0 { 3 } else if inner.w > 640.0 { 2 } else { 1 };
    let cw = (inner.w - gap * (cols as f32 - 1.0)) / cols as f32;
    let tiles = a.tiles.clone();
    let starts: Vec<usize> = tiles.iter().scan(0, |s, t| { let b = *s; *s += t.len(); Some(b) }).collect();
    let slide = (1.0 - a.enter.x) * 16.0;
    // Two bands: what is new on top, where to go on below. Rows are dealt out by the height there is.
    let bands: Vec<Vec<usize>> = match cols { 3 => vec![vec![0, 2, 1], vec![3]], 2 => vec![vec![0, 2], vec![3], vec![1]], _ => vec![vec![0], vec![2], vec![1]] };
    // A collection that was taken away leaves no hole.
    let bands: Vec<Vec<usize>> = bands.into_iter().map(|b| b.into_iter().filter(|&t| look[t].is_some()).collect::<Vec<_>>()).filter(|b| !b.is_empty()).collect();
    let shots_h = (inner.h * 0.3).clamp(150.0, 300.0);
    let fixed: f32 = bands.iter().map(|b| if b == &[3] { shots_h } else { 0.0 }).sum::<f32>() + bands.len() as f32 * 60.0;
    let listed = bands.iter().filter(|b| b.as_slice() != [3]).count() as f32;
    let each = (((inner.h - fixed) / listed / line).floor()).clamp(3.0, 12.0) as usize;
    let s = a.scroll.x.clamp(0.0, a.room);
    let mut y = inner.y + slide - s;
    a.per_row = 1;
    let mut shown: Vec<(usize, usize)> = vec![];
    for b in &bands {
        let need = b.iter().filter(|&&t| t != 3).map(|&t| tiles[t].len().min(each)).max().unwrap_or(0).max(1) as f32 * line;
        let hh = if b.contains(&3) { need.max(shots_h) } else { need };
        let mut x = inner.x;
        for &t in b {
            let w = if t == 3 && cols > 1 { if b.len() == 1 { inner.w } else { cw * 2.0 + gap } } else { cw };
            let head = rect(x, y, w, 34.0);
            let (name, glyph, go) = look[t].clone().unwrap();
            v.g.text(glyph, Font::Glyph, rect(x + 11.0, y, 22.0, 34.0), Side::Left, v.acc);
            let tw = v.g.text(&name, Font::Strong, rect(x + 41.0, y, w - 60.0, 34.0), Side::Left, v.t);
            if let Some(p) = go { let b = rect(x + 4.0, y, tw + 62.0, 34.0); if v.over(b) { v.g.text("\u{E76C}", Font::Glyph, rect(x + 48.0 + tw, y, 14.0, 34.0), Side::Left, v.d); } v.on(b, Act::Go(p)); }
            let list = &tiles[t];
            if list.is_empty() {
                let (n, busy) = a.work.status();
                let words = if t == 0 && (busy || n == 0) { a.count_words() } else if t == 1 { if a.tidied { "All tidy".into() } else { "Looking".into() } } else { "Nothing here yet".into() };
                v.g.text(&words, Font::Small, rect(x + 41.0, head.bottom(), w - 50.0, line), Side::Left, v.d);
            } else if t == 3 {
                let n = ((w / 230.0).floor() as usize).clamp(1, list.len());
                let pw = (w - 10.0 * (n as f32 - 1.0)) / n as f32;
                for (k, it) in list.iter().take(n).enumerate() {
                    let c = rect(x + k as f32 * (pw + 10.0), head.bottom() + 4.0, pw, hh - 8.0);
                    match a.icon(it, 256, true) { Some(b) => { v.g.picture(&b, c, 12.0, true, true, 1.0); } None => v.g.fill(c, 12.0, v.s.a(0.7)) }
                    let i = starts[t] + k;
                    if let Some(k) = a.tint(i, it) { spot(v, c.right() - 18.0, c.y + 8.0, k); }
                    if a.sel.contains(&i) { v.g.line(c, 12.0, v.acc); v.g.line(c.pad(1.0, 1.0), 11.0, v.acc); } else if v.over(c) { v.g.line(c, 12.0, v.t.a(0.5)); }
                    v.on(c, Act::Item(i));
                }
                shown.push((starts[t], n));
            } else {
                for (k, it) in list.iter().take(each).enumerate() {
                    let i = starts[t] + k;
                    let rr = rect(x, head.bottom() + k as f32 * line, w, line);
                    if a.sel.len() == 1 && a.cur == Some(i) { v.g.fill(rr, 10.0, v.s.a(1.25)); }
                    row(a, v, i, it, rr, false, None);
                }
                shown.push((starts[t], list.len().min(each)));
            }
            x += w + gap;
        }
        y += 34.0 + hh + 26.0;
    }
    a.room = (y + s - slide - 26.0 - inner.bottom()).max(0.0);
    // Only its own: with two sides open, the rows of the other one are in there as well.
    for h in v.hot[from..].iter_mut().filter(|h| matches!(h.act, Act::Item(_))) { h.r = h.r.clip(&r); }
    // What has been pushed out of sight is no longer selected: nothing may happen to a row nobody sees.
    a.fit = shown.iter().flat_map(|&(s, n)| s..s + n).collect();
    let fit = std::mem::take(&mut a.fit);
    a.sel.retain(|i| fit.contains(i));
    if a.cur.is_some_and(|c| !fit.contains(&c)) { a.cur = None; }
    a.fit = fit;
}
fn preview(a: &mut App, v: &mut V, r: Rect) {
    let Some(it) = a.cur.and_then(|c| a.rows().get(c)).cloned() else {
        if a.sel.len() < 2 { v.g.text("Select something to look at it here", Font::Text, r, Side::Mid, v.d); }
        return;
    };
    // A click here changes nothing about what is selected, and the file can be taken along from here.
    if !it.path.starts_with("tide:clear") { v.on(r, Act::Take(it.path.clone())); }
    let pad = 14.0;
    let tools = [("\u{E8A7}", "Open", Act::Open), ("\u{E8C8}", "Copy path", Act::CopyPath), ("\u{E7B8}", "Stash", Act::Stash), (if a.big { "\u{E73F}" } else { "\u{E740}" }, "", Act::Big)];
    let mut tools: Vec<(&str, &str, Act)> = tools.into();
    if a.prefs.code { tools.push(("\u{E756}", "Terminal", Act::Terminal)); tools.extend(crate::tools::found().iter().map(|t| (t.glyph, t.name, Act::OpenIn(t.name)))); }
    let wide = |t: &str| if t.is_empty() { 36.0 } else { v.g.width(t, Font::Text) + 44.0 };
    // A narrow pane gets a second line of buttons rather than fewer of them.
    let (mut lines, mut x) = (1.0, r.x + pad - 6.0);
    for (_, t, _) in &tools { let w = wide(t); if x + w > r.right() - 6.0 { lines += 1.0; x = r.x + pad - 6.0; } x += w + 2.0; }
    let foot = 90.0 + lines * 36.0;
    let area = rect(r.x + pad, r.y + pad, r.w - 2.0 * pad, r.h - foot - pad);
    a.look_at = area;
    let near = a.near;
    v.g.clip(area, || match a.look.as_ref().map(|l| &l.1) {
        Some(Seen::Picture(b)) if near.0 > 1.0 => {
            let (w, h) = (area.w * near.0, area.h * near.0);
            v.g.picture(b, rect(area.x + area.w / 2.0 - w * near.1, area.y + area.h / 2.0 - h * near.2, w, h), 0.0, true, false, 1.0);
            v.on(area, Act::Pan);
            let t = format!("{:.0} %, wheel to change, two clicks for all of it", near.0 * 100.0);
            let b = rect(area.x + 10.0, area.bottom() - 38.0, v.g.width(&t, Font::Small) + 24.0, 28.0);
            v.g.fill(b, 9.0, Col(0x0a0c0d, 0.78));
            v.g.text(&t, Font::Small, b, Side::Mid, Col(0xf0eee8, 1.0));
        }
        Some(Seen::Picture(b)) => { v.g.picture(b, area, 10.0, false, false, 1.0); }
        Some(Seen::Text(t)) => {
            v.g.fill(area, 12.0, v.well);
            let k = a.prefs.print / 100.0;
            // Long lines go on below: a letter often is one line for each paragraph.
            let wide = v.g.width("0000000000", Font::Mono) / 10.0 * k;
            let cols = (((area.w - 30.0) / wide.max(1.0)) as usize).max(8);
            if a.folded.0 != it.path || a.folded.1 != cols || a.folded.2.is_empty() { a.folded = (it.path.clone(), cols, t.iter().flat_map(|l| fold(l, cols)).collect()); }
            let t = &a.folded.2;
            let from = (near.2 as usize).min(t.len().saturating_sub(4)) * (near.2 >= 1.0) as usize;
            for (i, l) in t.iter().skip(from).enumerate() { let y = area.y + 12.0 + i as f32 * 19.0 * k; if y > area.bottom() { break; } v.g.scaled(l, Font::Mono, rect(area.x + 14.0, y, area.w - 24.0, 19.0 * k), k, v.t.a(0.88)); }
        }
        Some(Seen::Folder(f, n)) => {
            let (f, n) = (f.clone(), *n);
            if f.is_empty() { v.g.text("Empty folder", Font::Text, area, Side::Mid, v.d); }
            let fits = (area.h / 30.0) as usize;
            for (i, c) in f.iter().take(fits.saturating_sub(1)).enumerate() {
                let y = area.y + i as f32 * 30.0;
                if let Some(b) = a.icon(c, 48, false) { v.g.picture(&b, rect(area.x + 4.0, y + 5.0, 20.0, 20.0), 0.0, true, false, 1.0); }
                v.g.text(&c.name, Font::Text, rect(area.x + 34.0, y, area.w - 40.0, 30.0), Side::Left, v.t.a(0.9));
            }
            let left = n.saturating_sub(fits.saturating_sub(1).min(f.len()));
            if left > 0 { v.g.text(&format!("{left} more"), Font::Small, rect(area.x + 34.0, area.bottom() - 30.0, area.w, 30.0), Side::Left, v.d); }
        }
        Some(Seen::Nothing) => if let Some(b) = a.icon(&it, 256, false) { v.g.picture(&b, rect(area.x, area.y + area.h * 0.2, area.w, (area.h * 0.5).min(150.0)), 0.0, true, false, 1.0); },
        _ => {}
    });
    let y = r.bottom() - foot + 8.0;
    v.g.text(&it.name, Font::Strong, rect(r.x + pad + 4.0, y, r.w - 2.0 * pad - 8.0, 26.0), Side::Left, v.t);
    let mut facts = vec![it.kind.word().to_string()];
    if !it.dir { facts.push(size_words(it.size)); } else if let Some(&(b, n, all)) = a.weights.get(&it.path).filter(|w| w.1 > 0 || w.2) { facts.push(format!("{}{} in {}{}", if all { "" } else { "more than " }, size_words(b), if n == 1 { "1 file".into() } else { format!("{} files", thousands(n)) }, if all { "" } else { " so far" })); }
    if it.landed > 0 { let g = a.ago(it.landed); facts.push(match g.as_str() { "now" => "just now".into(), "yesterday" => g, _ if a.prefs.dates == "date" => g, _ => format!("{g} ago") }); }
    if let Some(w) = a.who.get(&it.path).filter(|w| !w.is_empty()) { facts.push(w[..1].to_lowercase() + &w[1..]); }
    v.g.text(&facts.join(", "), Font::Small, rect(r.x + pad + 4.0, y + 24.0, r.w - 2.0 * pad - 8.0, 22.0), Side::Left, v.d);
    v.g.text(&it.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(), Font::Small, rect(r.x + pad + 4.0, y + 44.0, r.w - 2.0 * pad - 8.0, 22.0), Side::Left, v.d);
    let (mut x, mut by) = (r.x + pad - 6.0, y + 74.0);
    for (gl, t, act) in tools {
        let w = if t.is_empty() { 36.0 } else { v.g.width(t, Font::Text) + 44.0 };
        if x + w > r.right() - 6.0 { x = r.x + pad - 6.0; by += 36.0; }
        v.button(rect(x, by, w, 34.0), gl, t, act, false, true);
        x += w + 2.0;
    }
}
/// Breaks a line where a word ends, or in the middle of a word that is too long. Letters of the Far East are twice as wide.
fn fold(l: &str, cols: usize) -> Vec<String> {
    let mut out = vec![];
    let (mut line, mut w, mut gap) = (String::new(), 0, None);
    for c in l.chars() {
        let n = if (c as u32) >= 0x1100 { 2 } else { 1 };
        if w + n > cols {
            // Up to the last space, unless that is far back.
            let rest = match gap { Some(g) if g * 2 > line.len() => line.split_off(g), _ => String::new() };
            out.push(std::mem::replace(&mut line, rest));
            w = line.chars().map(|c| if (c as u32) >= 0x1100 { 2 } else { 1 }).sum();
            gap = None;
            if c == ' ' && line.is_empty() { continue; }
        }
        line.push(c);
        w += n;
        if c == ' ' { gap = Some(line.len()); }
    }
    out.push(line);
    out
}
pub fn thousands(n: u64) -> String { let s = n.to_string(); let mut o = String::new(); for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { o.push(','); } o.push(c); } o }
fn footer(a: &mut App, v: &mut V, th: &Theme, r: Rect) {
    let toast = a.toast.as_ref().map(|t| (t.0.clone(), a.offers().is_some()));
    let stash = a.stash.borrow().clone();
    let n = stash.len().min(10);
    let sw = if stash.is_empty() { 0.0 } else { 20.0 + n as f32 * 46.0 + v.g.width(&stash_words(stash.len()), Font::Text) + 60.0 };
    let tw = toast.as_ref().map_or(0.0, |t| (v.g.width(&t.0, Font::Text) + 40.0 + if t.1 { 96.0 } else { 0.0 }).min(r.w - sw - 20.0));
    let mut x = r.x + (r.w - sw - tw - if sw > 0.0 && tw > 0.0 { 10.0 } else { 0.0 }) / 2.0;
    if sw > 0.0 {
        let b = rect(x, r.y, sw, r.h);
        v.island(th, b);
        v.on(b, Act::Drag);
        for i in 0..n {
            let Some(it) = Item::at(stash[i].clone()) else { continue };
            let c = rect(b.x + 12.0 + i as f32 * 46.0, b.y + 9.0, 40.0, 40.0);
            let thumb = matches!(it.kind, Kind::Picture | Kind::Video);
            if v.over(c) { v.g.fill(c.pad(-3.0, -3.0), 10.0, v.s); }
            if let Some(p) = a.icon(&it, 48, true) { v.g.picture(&p, if thumb { c } else { c.pad(4.0, 4.0) }, if thumb { 8.0 } else { 0.0 }, true, thumb, 1.0); }
            v.on(c, Act::StashItem(i));
        }
        let tx = b.x + 20.0 + n as f32 * 46.0;
        v.g.text(&stash_words(stash.len()), Font::Text, rect(tx, b.y, b.right() - tx - 46.0, b.h), Side::Left, v.d);
        v.button(rect(b.right() - 44.0, b.y + 12.0, 34.0, 34.0), "\u{E711}", "", Act::StashClear, false, true);
        x += sw + 10.0;
    }
    if let Some((t, undo)) = toast {
        let b = rect(x, r.y + 6.0, tw, r.h - 12.0);
        let k = v.rad.min(b.h / 2.0);
        v.g.fill(b, k, Col(th.tint.0, 1.0));
        v.g.line(b, k, th.rim);
        v.island(th, b);
        v.on(b, Act::Nothing);
        v.g.text(&t, Font::Text, rect(b.x + 20.0, b.y, b.w - 32.0 - if undo { 98.0 } else { 0.0 }, b.h), Side::Left, v.t);
        if undo { v.button(rect(b.right() - 104.0, b.y + 7.0, 96.0, b.h - 14.0), "\u{E7A7}", "Undo", Act::Undo, false, true); }
    }
}
fn stash_words(n: usize) -> String { format!("{n} in the stash, drag to take {}", if n == 1 { "it" } else { "them all" }) }
#[cfg(test)]
mod tests {
    use super::fold;
    #[test]
    fn long_lines_go_on_below() {
        assert_eq!(fold("one two three", 8), ["one two ", "three"]);
        assert_eq!(fold("", 8), [""]);
        assert_eq!(fold("abcdefghijkl", 5), ["abcde", "fghij", "kl"]);
        assert_eq!(fold("日本語日本語", 5), ["日本", "語日", "本語"]);
        let long = "word ".repeat(4000);
        let v = fold(&long, 60);
        assert!(v.iter().all(|l| l.chars().count() <= 60) && v.concat().split_whitespace().count() == 4000, "nothing is lost");
    }
}
