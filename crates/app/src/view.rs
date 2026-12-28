//! Drawing. Every frame is drawn from the state and leaves behind the places that can be clicked.
use crate::app::*;
use crate::gfx::*;
use crate::cmds;
use crate::fun::Beat;
use crate::lang::tr;
use crate::look::Seen;
use crate::prefs::{has, Field, Sheet, Theme, View};
use crate::shell;
use crate::work::Place;
use tide_core::cal::{ymd, MONTHS};
use tide_core::dir::{size_words, Item, Sort};
use tide_core::kind::{Group, Kind};
use std::path::{Path, PathBuf};

/// One frame while it is drawn.
pub struct V<'a> { pub g: &'a Gfx, pub t: Col, pub d: Col, pub s: Col, pub acc: Col, pub rim: Col, pub well: Col, pub rad: f32, pub mouse: (f32, f32), pub hot: Vec<Hot>, glass: Vec<(Rect, f32)>, held: Option<Grip>, free: bool,
    /// Something is held down with the mouse.
    pub pressed: bool, /// The pointer is on something that opens like a link.
    pub hand: bool, /// Words that come up when the pointer rests: where, what, and the command whose key belongs to it.
    pub tips: Vec<(Rect, String, String)>, /// What the next controls are about, for those who hear them.
    pub about: String, /// Some file has a tag or a star.
    marks: bool, cut: Vec<PathBuf>, /// The colour everything stands on.
    under: u32 }
impl V<'_> {
    /// A colour with a meaning, moved towards the text until it can be seen on this look.
    pub fn ink(&self, c: u32) -> Col { crate::prefs::seen_on(c, self.t.0, self.under, 3.0) }
    pub fn over(&self, r: Rect) -> bool { r.has(self.mouse.0, self.mouse.1) }
    pub fn on(&mut self, r: Rect, act: Act) { self.role(r, act, "", Role::Button) }
    /// The same, with a name for those who can't see it.
    pub fn named(&mut self, r: Rect, act: Act, name: &str) { self.role(r, act, name, Role::Button) }
    pub fn role(&mut self, r: Rect, act: Act, name: &str, role: Role) {
        let name = if name.is_empty() { if self.about.is_empty() { tr(says(&act).0).into_owned() } else { self.about.clone() } } else if self.about.is_empty() || self.about == name { name.into() } else { format!("{}, {name}", self.about) };
        self.hot.push(Hot { r, act, name, role })
    }
    /// Our own words, in the language that is chosen. Names of files go through `g.text`.
    pub fn put(&self, s: &str, f: Font, r: Rect, side: Side, c: Col) -> f32 { self.g.text(&tr(s), f, r, side, c) }
    pub fn tip(&mut self, r: Rect, text: &str, key: &str) { if !text.is_empty() { self.tips.push((r, tr(text).into_owned(), key.into())) } }
    /// A button that is only a sign, and says what it is when the pointer rests on it.
    pub fn small(&mut self, r: Rect, glyph: &str, tip: &str, act: Act, able: bool) {
        if able && self.over(r) { self.g.fill(r, r.h.min(24.0) / 2.0, self.s); }
        self.g.text(glyph, Font::Glyph, r, Side::Mid, if !able { self.d.a(0.4) } else if self.over(r) { self.t } else { self.d });
        let key = says(&act).1;
        if able { let t = tr(tip).into_owned(); self.named(r, act, &t); }
        self.tip(r, tip, key);
    }
    pub fn island(&mut self, th: &Theme, r: Rect) {
        if th.one { return; }
        let k = self.rad.min(r.h / 2.0);
        // A soft edge of shade outside the glass keeps it apart from a bright desktop.
        for i in 1..5 { let e = i as f32; self.g.line(rect(r.x - e, r.y - e, r.w + 2.0 * e, r.h + 2.0 * e), k + e, Col(0, 0.10 / e)); }
        self.g.fill(r, k, th.tint);
        self.g.line(r, k, self.rim);
        self.glass.push((r, k));
    }
    pub fn button(&mut self, r: Rect, glyph: &str, label: &str, act: Act, lit: bool, able: bool) { let t = tr(label).into_owned(); self.raw(r, glyph, &t, act, lit, able) }
    /// A button that is called like a file, or like something a person named.
    pub fn raw(&mut self, r: Rect, glyph: &str, label: &str, act: Act, lit: bool, able: bool) {
        let h = able && self.over(r);
        if lit || h { self.g.fill(r, r.h.min(12.0 * 2.0) / 2.0, if lit { self.s.a(1.25) } else { self.s }); }
        let c = if !able { self.d.a(0.4) } else if lit || h { self.t } else { self.d };
        if label.is_empty() { self.g.text(glyph, Font::Glyph, r, Side::Mid, c); } else {
            let mut x = r.x + 11.0;
            if !glyph.is_empty() { self.g.text(glyph, Font::Glyph, rect(x, r.y, 18.0, r.h), Side::Left, c); x += 24.0; }
            let room = r.right() - x - 6.0;
            self.g.text(label, Font::Text, rect(x, r.y, room, r.h), Side::Left, c);
            if h && self.g.width(label, Font::Text) > room + 1.0 { self.tips.push((r, label.into(), String::new())); }
        }
        if label.is_empty() { let (t, k) = says(&act); self.tip(r, t, k); }
        // One of several that can be on says so.
        let role = if matches!(act, Act::Order(_) | Act::View(_) | Act::Narrow(..) | Act::Only(_)) { Role::Switch(lit) } else { Role::Button };
        if able { self.role(r, act, label, role); }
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
        self.role(rect(r.x - 8.0, r.y, r.w + 16.0, r.h), Act::Slide(key, lo, hi, r.x, r.w), "", Role::Slider);
    }
    /// Lays small buttons out from the right and returns where they begin.
    pub fn chips(&mut self, mut x: f32, y: f32, v: &[(&str, &str, Act, bool)]) -> f32 {
        for (glyph, label, act, lit) in v.iter().rev() {
            let w = if label.is_empty() { 32.0 } else { self.g.width(&tr(label), Font::Text) + 22.0 + if glyph.is_empty() { 0.0 } else { 24.0 } };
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
        self.g.wrote.borrow_mut().push((r, shift, f, e as *const Edit as usize));
        let heard = self.g.heard.take();
        self.g.clip(r, || {
            if a != b { self.g.fill(rect(r.x + part(a) - shift, r.y + r.h / 2.0 - 11.0, part(b) - part(a), 22.0), 4.0, self.acc.a(0.38)); }
            self.g.text(&t, f, rect(r.x - shift, r.y, 100_000.0, r.h), Side::Left, self.t);
            self.g.fill(rect(r.x + caret - shift, r.y + r.h / 2.0 - 9.0, 1.5, 18.0), 0.0, self.acc);
        });
        if let Some(mut h) = heard { h.field(r, t); self.g.heard.replace(Some(h)); }
    }
}
/// What a control does, in a few words, and the command it stands for.
pub fn says(a: &Act) -> (&'static str, &'static str) {
    match a {
        Act::Slide("@seek", ..) => ("Place in the film", ""), Act::Slide("loud", ..) => ("Volume", ""),
        Act::Back => ("Back. Hold for the way here", "back"), Act::Forward => ("Forward", "forward"), Act::Up => ("One folder up", "up"),
        Act::Min => ("Minimize", ""), Act::Max => ("Maximize", ""), Act::Close => ("Close", "close"),
        Act::Views => ("Another way to look", ""), Act::NewWindow => ("New window", "new-window"), Act::Setup(_) => ("Settings", "settings"),
        Act::NewFolder => ("New folder", "new-folder"), Act::Grid => ("Rows or a grid", "grid"), Act::StashClear => ("Empty the stash", ""), Act::StashDrop(_) => ("Take it out of the stash", ""),
        Act::Big => ("Large, and back", "big"), Act::CopyPath => ("Copy as path", "copy-path"), Act::Stash => ("Put in the stash", "stash"), Act::Open => ("Open", ""), Act::Undo => ("Undo", "undo"), Act::Terminal => ("Terminal here", "terminal"),
        Act::Do("this-coll") => ("The folders of this collection", ""), Act::Do("hit-order") => ("The order of what was found", ""), Act::Field => ("Search, or go to a path", "bar"),
        Act::Flow(_, false) => ("Hold it, or go on", ""), Act::Flow(_, true) => ("Stop it", ""), Act::In(w, _) | Act::OpenIn(w) => (w, ""),
        Act::Cmd(id) => (cmds::cmd(id).map_or("", |c| c.name), id),
        _ => ("", ""),
    }
}
/// A kind, for a heading over many of them.
pub fn kinds(k: Kind) -> &'static str { match k { Kind::Folder => "Folders", Kind::Picture => "Pictures", Kind::Video => "Videos", Kind::Audio => "Music", Kind::Pdf => "PDFs", Kind::Document => "Documents", Kind::Sheet => "Tables", Kind::Slides => "Slides", Kind::Page => "Web pages", Kind::Archive => "Zips", Kind::Program => "Programs", Kind::Model => "3D models", Kind::Code => "Code", Kind::Data => "Data", Kind::Log => "Logs", Kind::Other => "Other files" } }
pub fn draw(a: &mut App, g: &Gfx, w: f32, h: f32) -> Vec<(Rect, f32)> {
    a.laid_out();
    let th = a.theme.clone();
    g.heard.replace(a.listens.then(Default::default));
    g.wrote.borrow_mut().clear();
    let mut v = V { under: th.under(), g, t: th.text, d: th.dim, s: th.sel, acc: th.accent, rim: th.rim, well: th.well, rad: th.radius, mouse: if a.panel.is_some() || a.picking || a.batch.is_some() { (-1.0, -1.0) } else { a.mouse }, hot: vec![], glass: vec![], held: match &a.press { Some((_, _, Act::Grip(g), _)) => Some(*g), _ => None }, free: a.press.is_none(), pressed: a.press.is_some(), hand: false, tips: vec![], about: String::new(), marks: !a.work.marked().is_empty(), cut: shell::cut_now() };
    a.pin_spots.clear();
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
    let two = w < 720.0;
    // The settings need the height more than the path does.
    let two = two && a.setting.is_none();
    header(a, &mut v, &th, rect(m, top, w - 2.0 * m, 46.0), two);
    let y = top + 46.0 + gap + if two { 46.0 + gap.max(6.0) } else { 0.0 };
    a.widths.bar = y;
    // A message lies over the rest for its few seconds, rather than moving everything.
    let flows: Vec<shell::Flow> = shell::flows().into_iter().filter(|f| f.owner == a.hwnd && f.worked.as_millis() > 500).collect();
    let foot = !a.stash.borrow().is_empty() || pill && (a.toast.is_some() || !flows.is_empty());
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
    if !flows.is_empty() { a.soon(120); let up = if (foot || a.toast.is_some()) && !(pill && a.stash.borrow().is_empty() && a.toast.is_none()) { 66.0 } else { 0.0 }; for (n, f) in flows.iter().take(4).enumerate() { flow(&mut v, &th, rect((w - 460.0f32.min(w - 24.0)) / 2.0, h - m - 58.0 - up - n as f32 * 66.0, 460.0f32.min(w - 24.0), 58.0), f); } }
    if let Some((d, k)) = a.beats.landed() { g.line(d.pad(1.0 - 4.0 * k, 1.0 - 4.0 * k), 12.0 + 3.0 * k, th.accent.a(1.0 - k)); }
    if let Some(d) = a.drop { g.line(d.pad(1.0, 1.0), 12.0, th.accent); g.fill(d, 12.0, th.accent.a(0.12)); }
    if let (Some(b), true) = (a.band, a.press.is_some()) {
        let r = rect(b.0.min(a.mouse.0), b.1.min(a.mouse.1), (b.0 - a.mouse.0).abs(), (b.1 - a.mouse.1).abs());
        g.fill(r, 4.0, th.accent.a(0.14));
        g.line(r, 4.0, th.accent.a(0.7));
    }
    (a.hot_from, a.tips) = (0, vec![]);
    if a.field && (a.query.s.is_empty() || a.untouched()) && !a.prefs.asked.is_empty() && a.setting.is_none() && !a.picking && a.panel.is_none() && a.batch.is_none() && a.rename.is_none() { asked(a, &mut v, &th) }
    let over = |a: &mut App, v: &mut V| { v.mouse = a.mouse; a.hot_from = v.hot.len(); v.tips.clear(); if let Some(h) = &mut *v.g.heard.borrow_mut() { *h = Default::default() } };
    if a.picking { over(a, &mut v); picker(a, &mut v, &th, w, h); }
    if a.batch.is_some() { over(a, &mut v); crate::set::batch(a, &mut v, &th, w, h); }
    if a.panel.is_some() { over(a, &mut v); crate::panel::draw(a, &mut v, w, h); }
    a.hand = v.hand;
    let tip = v.tips.iter().rev().find(|t| v.over(t.0)).cloned().filter(|_| a.press.is_none() && a.mouse.0 >= 0.0);
    a.tips = std::mem::take(&mut v.tips);
    if let Some((r, t, key)) = tip {
        let rested = a.idle.elapsed().as_millis() as u32;
        if rested < 550 { a.soon(560 - rested); } else { hint(a, &v, &th, r, &t, &key, w, h) }
    }
    let (hot, glass) = (std::mem::take(&mut v.hot), std::mem::take(&mut v.glass));
    a.hot = hot;
    // Where the keyboard is.
    if let Some(i) = a.focused() { let r = a.hot[i].r.pad(-1.5, -1.5); g.line(r, (r.h / 2.0).min(12.0), Col(th.tint.0, 0.9)); let r = r.pad(-1.5, -1.5); g.line(r, (r.h / 2.0).min(13.0), th.accent); g.line(r.pad(-0.8, -0.8), (r.h / 2.0).min(14.0), th.accent); }
    a.glass = glass.iter().map(|g| g.0).collect();
    glass
}

/// What a sign means, beside the pointer.
fn hint(a: &App, v: &V, th: &Theme, r: Rect, t: &str, key: &str, w: f32, h: f32) {
    let key = if cmds::cmd(key).is_some() || cmds::QUIET.iter().any(|q| q.0 == key) { cmds::key_of(&a.prefs, key) } else { key.into() };
    let key = tr(&key).into_owned();
    let kw = if key.is_empty() { 0.0 } else { v.g.width(&key, Font::Small) + 14.0 };
    let full = v.g.width(t, Font::Small) + kw + 22.0;
    let wide = full.min(w - 16.0);
    // A long name takes as many lines as it needs: showing all of it is what this is for.
    let long = full > wide;
    let high = if long { v.g.tall(t, Font::Small, wide - 22.0 - kw) + 12.0 } else { 28.0 };
    let y = if r.bottom() + high + 10.0 < h { r.bottom() + 7.0 } else { (r.y - high - 7.0).max(4.0) };
    // Along a wide line it stands where the pointer is.
    let mid = if r.w > 240.0 { a.mouse.0 } else { r.x + r.w / 2.0 };
    let b = rect((mid - wide / 2.0).clamp(8.0, (w - wide - 8.0).max(8.0)), y, wide, high);
    for i in 1..5 { let e = i as f32; v.g.line(rect(b.x - e, b.y - e, b.w + 2.0 * e, b.h + 2.0 * e), 8.0 + e, Col(0, 0.12 / e)); }
    v.g.fill(b, 8.0, Col(th.tint.0, 1.0));
    v.g.line(b, 8.0, th.rim);
    if long { v.g.para(t, Font::Small, b.x + 11.0, b.y + 6.0, wide - 22.0 - kw, v.t); } else { v.g.text(t, Font::Small, rect(b.x + 11.0, b.y, b.w - 20.0 - kw, b.h), Side::Left, v.t); }
    if kw > 0.0 { v.g.text(&key, Font::Small, rect(b.right() - kw - 11.0, b.y, kw, b.h), Side::Right, v.d); }
}
/// What was searched for lately, under the empty bar.
fn asked(a: &mut App, v: &mut V, th: &Theme) {
    let (f, n) = (a.field_at, a.prefs.asked.len().min(6));
    let r = rect(f.x, f.bottom() + 4.0, f.w.min(460.0), n as f32 * 34.0 + 16.0);
    for i in 1..9 { let e = i as f32 * 1.6; v.g.line(rect(r.x - e, r.y - e, r.w + 2.0 * e, r.h + 2.0 * e), v.rad.min(18.0) + e, Col(0, 0.12 / i as f32)); }
    v.g.fill(r, v.rad.min(18.0), Col(th.tint.0, 1.0));
    v.g.line(r, v.rad.min(18.0), th.rim);
    v.on(r, Act::Nothing);
    for (i, q) in a.prefs.asked.iter().take(n).enumerate() { v.raw(rect(r.x + 8.0, r.y + 8.0 + i as f32 * 34.0, r.w - 16.0, 34.0), "\u{E81C}", q, Act::Seek(q.clone()), false, true); }
}
/// Work with files that takes longer: how far it is, how fast, and how long it still takes.
fn flow(v: &mut V, th: &Theme, r: Rect, f: &shell::Flow) {
    let k = v.rad.min(r.h / 2.0).min(20.0);
    v.g.fill(r, k, Col(th.tint.0, 1.0));
    v.island(th, r);
    v.on(r, Act::Nothing);
    let right = r.right() - 14.0 - if f.can_stop { 76.0 } else { 40.0 };
    v.small(rect(right + 6.0, r.y + 11.0, 34.0, 34.0), if f.paused { "\u{E768}" } else { "\u{E769}" }, if f.paused { "Go on" } else { "Hold it" }, Act::Flow(f.id, false), !f.stop);
    if f.can_stop { v.small(rect(right + 42.0, r.y + 11.0, 34.0, 34.0), "\u{E711}", "Stop it", Act::Flow(f.id, true), !f.stop); }
    let mut say = vec![];
    if f.stop { say.push(tr("Stopping").into_owned()) } else if f.asks { say.push(tr("Windows is asking something").into_owned()) } else if f.paused { say.push(tr("On hold").into_owned()) }
    if f.all > 0 { say.push(if f.all > 1 << 16 { format!("{} / {}", size_words(f.done), size_words(f.all)) } else { format!("{} / {}", f.done, f.all) }); }
    if !f.paused && !f.stop && f.all > 1 << 20 { let s = f.worked.as_secs_f64(); if s > 1.0 { say.push(format!("{}/s", size_words((f.done as f64 / s) as u64))) } if let Some(l) = f.left() { let s = l.as_secs(); say.push(tr(&if s < 8 { "a few seconds left".to_string() } else if s < 90 { format!("{s} seconds left") } else if s < 5400 { format!("{} minutes left", (s + 30) / 60) } else { format!("{} hours left", (s + 1800) / 3600) }).into_owned()) } }
    let words = say.join("   ");
    let ww = v.g.width(&words, Font::Small).min((right - r.x) * 0.66);
    v.g.text(&words, Font::Small, rect(right - ww - 6.0, r.y + 7.0, ww, 24.0), Side::Right, v.d);
    v.g.text(&tr(&f.what), Font::Text, rect(r.x + 18.0, r.y + 7.0, right - ww - r.x - 32.0, 24.0), Side::Left, v.t);
    let bar = rect(r.x + 18.0, r.y + 40.0, right - r.x - 24.0, 4.0);
    v.g.fill(bar, 2.0, v.s.a(1.5));
    let part = if f.all > 0 { (f.done as f32 / f.all as f32).clamp(0.0, 1.0) } else { 0.0 };
    if f.all > 0 { v.g.fill(rect(bar.x, bar.y, bar.w * part, 4.0), 2.0, if f.paused { v.d } else { v.acc }); }
    else { let t = (f.worked.as_secs_f32() * 0.7).fract(); v.g.clip(bar, || v.g.fill(rect(bar.x + bar.w * (t * 1.3 - 0.3), bar.y, bar.w * 0.3, 4.0), 2.0, v.acc)); }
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
    if room < 170.0 && !two { a.field_at = Rect::default(); return; }
    let p = if two { rect(r.x, r.bottom() + g, r.w, r.h) } else { rect(nav.right() + g + (room - pw) / 2.0, r.y, pw, r.h) };
    v.island(th, p);
    if th.one { v.g.fill(p.pad(0.0, 3.0), 20.0, v.s); }
    v.on(p, Act::Drag);
    let inner = p.pad(16.0, 0.0);
    let typing = a.field || !a.query.s.is_empty();
    v.g.text("\u{E721}", Font::Glyph, rect(inner.x, p.y, 20.0, p.h), Side::Left, if typing { v.acc } else { v.d });
    let x = inner.x + 28.0;
    let status = if a.hits.is_some() { if a.more { tr("Still looking, Esc stops it").into_owned() } else { let n = a.rows().len(); tr(&if n == 0 { format!("Nothing in {:.0} ms", a.took.max(1.0)) } else if n == 200 && a.hit_order.is_none() { format!("First 200 in {:.0} ms", a.took.max(1.0)) } else { format!("{n} found in {:.0} ms", a.took.max(1.0)) }).into_owned() } } else { tr(&a.count_words()).into_owned() };
    // What is typed, and where one is, matter more than the count.
    let sw = v.g.width(&status, Font::Small);
    let sw = if inner.w - sw < 300.0 { 0.0 } else { sw };
    v.g.text(&status, Font::Small, rect(inner.right() - sw, p.y, sw, p.h), Side::Right, v.d);
    let mut field = rect(x, p.y, inner.right() - sw - 14.0 - x, p.h);
    if let Place::Dir(d) = &a.place { if let (Some((_, Some(b))), false) = (a.gits.get(d), typing) { let w = v.g.width(b, Font::Small).min(150.0); if field.w > 460.0 { let r = rect(field.right() - w - 26.0, p.y + 9.0, w + 26.0, p.h - 18.0); v.g.text("\u{E9D5}", Font::Glyph, rect(r.x, r.y, 18.0, r.h), Side::Left, v.d.a(0.8)); v.g.text(b, Font::Small, rect(r.x + 21.0, r.y, w, r.h), Side::Left, v.d); v.tips.push((r, format!("{} {b}", tr("Git branch")), String::new())); field.w -= w + 36.0; } } }
    a.field_at = field;
    if typing {
        v.on(field, Act::Field);
        if a.query.s.is_empty() { v.put("Type a name, or paste a path", Font::Text, rect(field.x + 6.0, field.y, field.w, field.h), Side::Left, v.d); }
        v.edit(&a.query, field, Font::Text);
        return;
    }
    // The way here, each step a place to go back to.
    let mut steps: Vec<(String, Place)> = Vec::new();
    match &a.place {
        Place::Dir(d) => for p in d.ancestors() { steps.push((p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().trim_end_matches('\\').to_string()), Place::Dir(p.to_path_buf()))) },
        Place::Copies(p) => { steps.push((p.file_name().unwrap_or_default().to_string_lossy().into_owned(), a.place.clone())); steps.push((tr("Projects").into_owned(), Place::Projects)) }
        Place::Home => {}
        p => steps.push((tr(&a.title(p)).into_owned(), p.clone())),
    }
    steps.reverse();
    let ways: Vec<Option<PathBuf>> = steps.iter().map(|s| if let Place::Dir(d) = &s.1 { d.parent().map(|_| d.clone()) } else { None }).collect();
    let wide = |s: &str| v.g.width(s, Font::Strong) + 18.0;
    let mut total: f32 = steps.iter().map(|s| wide(&s.0) + 14.0).sum();
    let mut from = 0;
    while total > field.w - 20.0 && from + 1 < steps.len() { total -= wide(&steps[from].0) + 14.0; from += 1; }
    if steps.is_empty() { v.on(field, Act::Field); v.put("Type a name, or paste a path", Font::Text, field, Side::Left, v.d); return; }
    let mut at = field.x - 4.0;
    v.on(field, Act::Field);
    if from > 0 { v.g.text("…", Font::Text, rect(at, p.y, 14.0, p.h), Side::Left, v.d); at += 16.0; }
    let last = steps.len() - 1;
    for (i, (s, to)) in steps.into_iter().enumerate().skip(from) {
        let w = wide(&s).min(field.right() - at);
        let b = rect(at, p.y + 8.0, w, p.h - 16.0);
        if v.over(b) && i != last { v.g.fill(b, 9.0, v.s); }
        v.g.text(&s, if i == last { Font::Strong } else { Font::Text }, b.pad(8.0, 0.0), Side::Left, if i == last { v.t } else { v.d });
        if i != last {
            v.named(b, Act::Go(to), &s);
            let c = rect(at + w - 3.0, p.y + 9.0, 18.0, p.h - 18.0);
            if v.over(c) { v.g.fill(c, 7.0, v.s); }
            v.g.text("\u{E76C}", Font::Glyph, rect(at + w, p.y, 12.0, p.h), Side::Left, v.d.a(if v.over(c) { 1.0 } else { 0.5 }));
            // The folders beside the next step.
            if let Some(d) = ways.get(i + 1).cloned().flatten() { v.named(c, Act::Beside(d), &tr("The folders beside the next one")); v.tip(c, "The folders beside the next one", ""); }
        } else if v.g.width(&s, Font::Strong) > w - 14.0 { v.tips.push((b, s.clone(), String::new())); }
        at += w + 14.0;
    }
}
const TOOLS: f32 = 126.0;
/// Collections have names of their own: ask the `App` for those.
pub fn title(p: &Place) -> String {
    match p { Place::Clear(n) => ["Old installers", "Exact copies", "Leftover logs", "Large old files"][(*n).min(3) as usize].into(), Place::Bin => "Recycle Bin".into(), Place::Starred => "Starred".into(), Place::Tag(t) => t.clone(), Place::Agents => "Made by agents today".into(), Place::Home => "Home".into(), Place::Dir(d) | Place::Copies(d) => d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| d.to_string_lossy().trim_end_matches('\\').into()), Place::Coll(_) => "Collection".into(), Place::Projects => "Projects".into(), Place::Landed => "Just landed".into() }
}
/// One line of the side bar below the fixed ones.
enum Line { Row { glyph: String, name: String, own: bool, act: Act, here: bool, colour: Option<Col>, pin: Option<PathBuf>, tip: String }, Head(String, String, bool), Drive(tide_core::walk::Drive), Twig { name: String, path: PathBuf, deep: usize, open: bool, here: bool } }
impl Line { fn high(&self) -> f32 { match self { Line::Head(..) => 32.0, Line::Drive(_) => 44.0, Line::Twig { .. } => 28.0, _ => 34.0 } } }
fn sidebar(a: &mut App, v: &mut V, th: &Theme, r: Rect) {
    v.island(th, r);
    let mut y = r.y + 10.0;
    let mut main = vec![("\u{E80F}", Place::Home), ("\u{E81C}", Place::Landed)];
    if a.prefs.code { main.push(("\u{E943}", Place::Projects)); }
    // These come up once there is something in them.
    let (stars, tags) = if v.marks { let m = a.work.marked(); (m.starred(), m.tags().to_vec()) } else { (false, vec![]) };
    if stars || a.place == Place::Starred { main.push(("\u{E734}", Place::Starred)); }
    let free = a.hits.is_none();
    let place = a.place.clone();
    let here = |p: &Place| free && place == *p;
    let folded = |a: &App, k: &str| has(&a.prefs.folded, k);
    let mut lines: Vec<Line> = vec![];
    let mut drives: Vec<tide_core::walk::Drive> = vec![];
    let parts: Vec<String> = a.prefs.parts.split(',').map(String::from).collect();
    for (n, part) in parts.iter().enumerate() { match part.as_str() {
        "colls" => for c in &a.prefs.colls { let p = Place::Coll(c.id.clone()); lines.push(Line::Row { glyph: crate::colls::ICONS[c.icon % crate::colls::ICONS.len()].into(), name: a.title(&p), own: true, here: here(&p), act: Act::Go(p), colour: None, pin: None, tip: String::new() }) },
        "bin" => lines.push(Line::Row { glyph: "\u{E74D}".into(), name: "Recycle Bin".into(), own: false, here: here(&Place::Bin), act: Act::Go(Place::Bin), colour: None, pin: None, tip: String::new() }),
        "recent" => {
            let v = a.recent_now(5);
            if !v.is_empty() {
                let shut = folded(a, "recent");
                lines.push(Line::Head("Recent".into(), "recent".into(), shut));
                if !shut { for p in v { let pl = Place::Dir(p.clone()); lines.push(Line::Row { glyph: "\u{E8B7}".into(), name: title(&pl), own: true, here: false, act: Act::Go(pl), colour: None, pin: None, tip: p.to_string_lossy().into_owned() }) } }
            }
        }
        "pins" => {
            let names: Vec<String> = a.prefs.pins.iter().map(|p| title(&Place::Dir(p.clone()))).collect();
            if !a.prefs.pins.is_empty() {
                let shut = folded(a, "pins:");
                lines.push(Line::Head("Pinned".into(), "pins:".into(), shut));
                for p in a.prefs.pins.iter().filter(|_| !shut) {
                    let pl = Place::Dir(p.clone());
                    let n = title(&pl);
                    // Two folders called the same are told apart by where they are.
                    let n = if let Some(c) = a.prefs.called(p) { c.clone() } else if names.iter().filter(|x| **x == n).count() > 1 { format!("{n}, {}", p.parent().map(|u| title(&Place::Dir(u.to_path_buf()))).unwrap_or_default()) } else { n };
                    lines.push(Line::Row { glyph: "\u{E8B7}".into(), name: n, own: true, here: here(&pl), act: Act::Go(pl), colour: None, tip: p.to_string_lossy().into_owned(), pin: Some(p.clone()) });
                }
            }
        }
        "tree" => {
            let shut = folded(a, "tree");
            lines.push(Line::Head("Folders".into(), "tree".into(), shut));
            if !shut {
                fn grow(a: &App, at: &Path, deep: usize, free: bool, out: &mut Vec<Line>) {
                    if out.len() > 3000 { return; }
                    let open = a.branches.contains(at);
                    out.push(Line::Twig { name: title(&Place::Dir(at.to_path_buf())), path: at.to_path_buf(), deep, open, here: free && matches!(&a.place, Place::Dir(d) if d == at) });
                    if open { if let Some(v) = a.trail.get(at) { for i in v { grow(a, &i.path, deep + 1, free, out) } } }
                }
                let roots: Vec<PathBuf> = a.drives.iter().filter(|d| d.total > 0).map(|d| PathBuf::from(&d.root)).collect();
                for d in roots { grow(a, &d, 0, free, &mut lines) }
            }
        }
        "drives" => { let v: Vec<_> = a.drives.iter().filter(|d| d.total > 0).cloned().collect(); if n + 1 == parts.len() { drives = v } else { lines.extend(v.into_iter().map(Line::Drive)) } }
        _ => {}
    } }
    if !tags.is_empty() {
        let shut = folded(a, "tags");
        lines.push(Line::Head("Tags".into(), "tags".into(), shut));
        if !shut { for t in tags.into_iter().take(40) { let p = Place::Tag(t.name.clone()); lines.push(Line::Row { glyph: String::new(), name: t.name, own: true, here: here(&p), act: Act::Go(p), colour: Some(Col(t.colour, 1.0)), pin: None, tip: String::new() }) } }
    }
    let below = drives.len() as f32 * 44.0;
    let top = y + main.len() as f32 * 34.0;
    let tall: f32 = lines.iter().map(Line::high).sum();
    // The drives stay at the bottom, unless that leaves too little for the rest. Then all of it scrolls together.
    let tight = r.bottom() - below - 22.0 - top < tall.min(102.0);
    let foot = if tight { 0.0 } else { below + 12.0 };
    let area = rect(r.x, top, r.w, (r.bottom() - foot - 10.0 - top).max(0.0));
    if tight { lines.extend(drives.iter().cloned().map(Line::Drive)); }
    let tall = tall + if tight { below + 8.0 } else { 0.0 };
    // The wheel turns the list wherever the pointer is in the side bar.
    a.side_at = r;
    a.side_room = (tall - area.h).max(0.0);
    if a.turn_tree { if let Some(i) = lines.iter().position(|l| matches!(l, Line::Twig { here: true, .. })) {
        let (y, h) = (lines[..i].iter().map(Line::high).sum::<f32>(), lines[i].high());
        if y < a.side.to || y + h > a.side.to + area.h { a.side.to = (y - area.h / 2.0).clamp(0.0, a.side_room) }
        // The folders above it may still be on their way, and move it once more.
        a.turn_tree = matches!(&a.place, Place::Dir(d) if d.ancestors().skip(1).any(|p| !a.trail.contains_key(p)));
    } }
    if area.h > 30.0 {
        let g = v.g;
        g.clip(area, || {
            let mut y = top - a.side.x;
            let (from, tipped) = (v.hot.len(), v.tips.len());
            for l in &lines {
                let h = l.high();
                let b = rect(r.x + 10.0, y, r.w - 20.0, h - 1.0);
                y += h;
                let seen = b.bottom() >= area.y && b.y <= area.bottom();
                if let Line::Row { pin: Some(p), .. } = l { if seen { a.pin_spots.push((rect(b.x, b.y, b.w, h).clip(&area), p.clone())) } }
                if !seen { continue; }
                match l {
                    Line::Row { glyph, name, act, here, colour, pin, tip, own, .. } => {
                        let up = pin.is_some() && *pin == a.lifted;
                        if up { g.fill(b, 12.0, v.acc.a(0.22)); }
                        // The bin nods when it takes something.
                        let nod = if *act == Act::Go(Place::Bin) { a.beats.at(Beat::Bin) } else { 1.0 };
                        v.raw(b, if colour.is_some() || nod < 1.0 { " " } else { glyph }, &if *own { std::borrow::Cow::Borrowed(name.as_str()) } else { tr(name) }, act.clone(), *here, true);
                        if *here { pointer(a, v, b) }
                        if nod < 1.0 { g.text(glyph, Font::Glyph, rect(b.x + 11.0, b.y + 3.0 * (nod * std::f32::consts::PI).sin(), 18.0, b.h), Side::Left, v.t); }
                        if let Some(c) = colour { if glyph.is_empty() { g.fill(rect(b.x + 14.0, b.y + 11.0, 11.0, 11.0), 5.5, *c) } else { g.text(glyph, Font::Glyph, rect(b.x + 11.0, b.y, 18.0, b.h), Side::Left, *c); } }
                        if !tip.is_empty() { v.tips.push((b, tip.clone(), String::new())); }
                    }
                    Line::Head(t, key, shut) => {
                        let over = v.over(b);
                        let t = tr(t).into_owned();
                        let w = g.text(&t, Font::Small, rect(r.x + 21.0, b.y + 8.0, r.w - 60.0, 22.0), Side::Left, if over { v.t } else { v.d });
                        if over || *shut { g.text(if *shut { "\u{E76C}" } else { "\u{E70D}" }, Font::Glyph, rect(r.x + 28.0 + w, b.y + 8.0, 14.0, 22.0), Side::Left, v.d.a(0.8)); }
                        v.role(b, Act::FoldPart(key.clone()), &t, Role::Switch(!shut));
                    }
                    Line::Drive(d) => drive(v, r, b.y, d, here(&Place::Dir(PathBuf::from(&d.root)))),
                    Line::Twig { name, path, deep, open, here } => {
                        let x = b.x + 4.0 + *deep as f32 * 13.0;
                        if *here || v.over(b) { g.fill(b, 9.0, if *here { v.s.a(1.25) } else { v.s }); }
                        if *here { pointer(a, v, b) }
                        let c = rect(x, b.y, 20.0, b.h);
                        g.text(name, Font::Text, rect(x + 22.0, b.y, b.right() - x - 28.0, b.h), Side::Left, if *here || v.over(b) { v.t } else { v.d });
                        v.named(b, Act::Go(Place::Dir(path.clone())), name);
                        let none = *open && a.trail.get(path).is_some_and(|v| v.is_empty());
                        if !none { g.text(if *open { "\u{E70D}" } else { "\u{E76C}" }, Font::Glyph, c, Side::Mid, v.d.a(if v.over(c) { 1.0 } else { 0.6 })); v.role(c, Act::Branch(path.clone()), &format!("{} {name}", tr("Folders in")), Role::Switch(*open)); }
                    }
                }
            }
            for h in &mut v.hot[from..] { h.r = h.r.clip(&area); }
            for t in &mut v.tips[tipped..] { t.0 = t.0.clip(&area); }
        });
        if a.side_room > 0.0 { let h = (area.h * area.h / tall).max(24.0); g.fill(rect(r.right() - 6.0, area.y + (area.h - h) * a.side.x / a.side_room, 3.0, h), 1.5, v.d.a(0.35)); }
    }
    // Drawn after the others, so a half-hidden line there never takes a click meant for these.
    for (gl, p) in main { let (h, b) = (here(&p), rect(r.x + 10.0, y, r.w - 20.0, 33.0)); v.button(b, gl, &title(&p), Act::Go(p), h, true); if h { pointer(a, v, b) } y += 34.0; }
    if tight { return; }
    let mut y = (r.bottom() - foot).max(y + 12.0);
    for d in &drives {
        if y + 42.0 > r.bottom() { break; }
        drive(v, r, y, d, here(&Place::Dir(PathBuf::from(&d.root))));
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
        let warn = v.ink(0xe0a458);
        let fr = tr(&format!("{} free", size_words(d.free))).into_owned();
        let fw = v.g.width(&fr, Font::Small);
        v.g.text(&fr, Font::Small, rect(b.x, b.y + 4.0, b.w - 11.0, 22.0), Side::Right, if low { warn } else { v.d });
        // "Media - 8 TB disk": the part before the dash is the name.
        let label = d.label.split(" - ").next().unwrap_or("");
        let (full, room) = (format!("{} {}", &d.root[..1], label), b.w - fw - 30.0);
        v.g.text(&full, Font::Text, rect(b.x + 11.0, b.y + 4.0, room, 22.0), Side::Left, v.t);
        if v.g.width(&full, Font::Text) > room { v.tips.push((b, full, String::new())); }
        let bar = rect(b.x + 11.0, b.y + 31.0, b.w - 22.0, 3.0);
        v.g.fill(bar, 1.5, v.s);
        v.g.fill(rect(bar.x, bar.y, bar.w * (1.0 - left), 3.0), 1.5, if low { warn } else { v.d.a(0.7) });
        let name = format!("{} {label}, {fr}", &d.root[..1]);
        v.named(b, Act::Go(pl), &name);
}
/// One line of a list. `i` is its number among everything that can be selected.
fn row(a: &mut App, v: &mut V, i: usize, it: &Item, r: Rect, wide: bool, full: Option<&Clock>) {
    let sel = a.sel.contains(&i);
    let lone = sel && a.sel.len() == 1 && a.cur == Some(i);
    let m = look_of(a, v, it);
    if sel && !lone { v.g.fill(r, 10.0, v.s.a(1.1)); } else if !sel && v.over(r) && a.press.is_none() { v.g.fill(r, 10.0, v.s.a(0.55)); }
    // Taller lines leave room for a larger picture.
    let e = (r.h * 0.65).clamp(17.0, 40.0).round();
    let ic = rect(r.x + 9.0, r.y + (r.h - e) / 2.0, e, e);
    if let Some(c) = a.tint(i, it) { v.g.fill(rect(r.x + 2.0, r.y + r.h * 0.24, 3.0, r.h * 0.52), 1.5, c); }
    let faint = m.faint * if it.hidden { 0.5 } else { 1.0 };
    match a.icon(it, 48, true) {
        Some(b) => { let thumb = matches!(it.kind, Kind::Picture | Kind::Video); v.g.picture(&b, ic, if thumb { 4.0 } else { 0.0 }, true, thumb, faint); }
        None => v.g.fill(ic.pad(2.0, 2.0), 4.0, v.s),
    }
    let mut right = r.right() - 11.0;
    let x = ic.right() + 10.0;
    // Something that came in within the last minutes says so, once it is noticed it fades.
    if a.prefs.glow && it.landed > 0 && a.place != Place::Landed { let age = tide_core::now().saturating_sub(it.landed); if age < 180 { v.g.fill(rect(ic.right() - 3.0, ic.y - 2.0, 7.0, 7.0), 3.5, v.acc.a(1.0 - age as f32 / 220.0)); } }
    if let Some(k) = full {
        for (f, w) in wide_of(a, r.w).into_iter().rev() {
            let b = rect(right - w, r.y, w, r.h);
            let t = match f {
                Field::Size => size_of(a, it),
                Field::Changed => k.date(if it.time > 0 { it.time } else { it.landed }),
                Field::Came => k.date(it.landed),
                Field::Kind => tr(it.kind.word()).into_owned(),
                Field::Ending => if it.dir { String::new() } else { tide_core::kind::ext(&it.name).to_lowercase() },
                Field::Place => it.path.parent().map(|p| title(&Place::Dir(p.to_path_buf()))).unwrap_or_default(),
                Field::Tags => m.tags.iter().map(|t| t.0.clone()).collect::<Vec<_>>().join(", "),
            };
            v.g.text(&t, Font::Small, b, Side::Right, v.d.a(m.faint));
            right -= w + 12.0;
        }
    } else if wide {
        let sz = size_of(a, it);
        let w = 72.0;
        v.g.text(&sz, Font::Small, rect(right - w, r.y, w, r.h), Side::Right, v.d);
        right -= w + 12.0;
    }
    let ago = if full.is_some() { String::new() } else { a.ago(it.landed) };
    v.g.text(&ago, Font::Small, rect(right - 84.0, r.y, 84.0, r.h), Side::Right, v.d);
    right -= if ago.is_empty() { 0.0 } else { 94.0 };
    if let Some((g, t, c)) = m.git { let b = rect(right - 16.0, r.y, 16.0, r.h); v.g.text(g, Font::Small, b, Side::Mid, v.ink(c)); v.tip(b, t, ""); right -= 22.0; }
    if m.star {
        let (b, k) = (rect(right - 18.0, r.y, 18.0, r.h), if sel { a.beats.at(Beat::Star) } else { 1.0 });
        v.g.turned("\u{E735}", b, -72.0 * (1.0 - k), v.ink(0xe8c04f).a(0.3 + 0.7 * k)); right -= 24.0;
    }
    for (t, c) in m.tags.iter().take(3) { let b = rect(right - 14.0, r.y, 14.0, r.h); v.g.fill(rect(b.x + 2.0, r.y + r.h / 2.0 - 5.0, 10.0, 10.0), 5.0, Col(*c, 1.0)); v.tips.push((b, t.clone(), String::new())); right -= 16.0; }
    if let Some((p, e)) = &a.rename { if p == &it.path { let f = rect(x - 6.0, r.y + 3.0, right - x, r.h - 6.0); v.g.fill(f, 7.0, v.well); v.g.line(f, 7.0, v.acc); v.edit(e, f.pad(6.0, 0.0), Font::Text); v.on(r, Act::Drag); return; } }
    let room = right - x;
    let nw = v.g.width(&it.name, Font::Text);
    let mut name = room;
    if !it.note.is_empty() && room > 120.0 {
        // Mostly the name of a folder, which stays as it is.
        let said = if it.note.ends_with(" more") { tr(&it.note) } else { it.note.as_str().into() };
        let want = v.g.width(&said, Font::Small);
        // The name comes first; what is left goes to the note.
        let note = (room - nw - 16.0).max(room * 0.28).min(want);
        name = room - note - 14.0;
        let b = rect(right - note, r.y, note, r.h);
        v.g.text(&said, Font::Small, b, Side::Right, v.d.a(0.85));
        if want > note + 1.0 { v.tips.push((b, said.to_string(), String::new())); }
    }
    v.g.name(&it.name, Font::Text, rect(x, r.y, name, r.h), Side::Left, v.t.a(faint));
    // A name that had to be cut is there in full when the pointer rests on it.
    if nw > name + 1.0 { v.tips.push((rect(x, r.y, name, r.h), it.name.clone(), String::new())); }
    v.role(r, Act::Item(i), &it.name, Role::Row);
}
/// What Tide itself knows about a file and shows on it.
#[derive(Default)]
struct Marked { faint: f32, star: bool, tags: Vec<(String, u32)>, git: Option<(&'static str, &'static str, u32)> }
fn look_of(a: &App, v: &V, it: &Item) -> Marked {
    use tide_core::git::Mark as G;
    let mut m = Marked { faint: if v.cut.contains(&it.path) { 0.45 } else { 1.0 }, ..Default::default() };
    if v.marks {
        let all = a.work.marked();
        if let Some(k) = all.get(&it.path) { m.star = k.star; m.tags = k.tags.iter().map(|t| (t.clone(), all.tags().iter().find(|x| x.name.to_lowercase() == t.to_lowercase()).map_or(0x9aa0a6, |x| x.colour))).collect(); }
    }
    if a.prefs.git && !a.gits.is_empty() { if let Some(g) = it.path.parent().and_then(|d| a.gits.get(d)) { match tide_core::git::of(&g.0, &it.path) { Some(G::New) => m.git = Some(("N", "New, not in Git yet", 0x86c06c)), Some(G::Changed) => m.git = Some(("M", "Changed since the last commit", 0xe0a458)), Some(G::Staged) => m.git = Some(("S", "Staged for the next commit", 0x6fa8dc)), Some(G::Conflict) => m.git = Some(("!", "Two versions that don't fit together", 0xe06c60)), Some(G::Ignored) => m.faint *= 0.62, None => {} } } }
    m
}
/// How large it is. For a folder that is what lies in it, when that is wanted.
fn size_of(a: &mut App, it: &Item) -> String {
    if !it.dir { return size_words(it.size); }
    if !a.prefs.sums || cmds::unreal(&it.path) || a.in_bin() { return String::new(); }
    let Some(s) = a.sums.get(&it.path).copied() else { a.sum_asks.push(it.path.clone()); return String::new() };
    s.map_or(String::new(), |s| format!("{}{}", if s.part { "> " } else { "" }, size_words(s.bytes)))
}

pub fn when(t: u32, midnight: u32) -> &'static str {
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
        v.g.name(&i.name, Font::Text, rect(b.x + 36.0, b.y, b.w - 42.0, b.h), Side::Left, if here { v.t } else { v.d });
        if v.over(b) && v.g.width(&i.name, Font::Text) > b.w - 41.0 { v.tips.push((b, i.name.clone(), String::new())); }
        v.named(b, Act::Go(Place::Dir(i.path.clone())), &i.name);
    }
}
/// The small line at the place that is open, as in Windows itself. It comes in from the side.
fn pointer(a: &App, v: &V, b: Rect) { let k = a.beats.at(Beat::Here); v.g.fill(rect(b.x + 9.0 * k - 5.0, b.y + b.h * 0.27, 3.0, b.h * 0.46), 1.5, v.acc.a(k)); }
/// The highlight glides between rows instead of jumping.
fn mark(a: &mut App, v: &V, area: Rect, y: f32, h: f32, scroll: f32) {
    let at = y + scroll;
    match &mut a.mark { Some((s, k)) => { s.to = at; k.to = h } None => a.mark = Some((Spring::at(at), Spring::at(h))) }
    let (s, k) = a.mark.unwrap();
    v.g.fill(rect(area.x, s.x - scroll, area.w, k.x), 10.0, v.s.a(1.25));
}
fn listing(a: &mut App, v: &mut V, r: Rect) {
    let rows = a.held_rows();
    let sheet = a.sheet();
    let searching = a.hits.is_some();
    let name = if searching { tr(if a.close { "Close to that" } else { "Found" }).into_owned() } else { a.called() };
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
        chips.push(("\u{E8CB}", "", Act::Do("hit-order"), a.hit_order.is_some()));
        // One click for each order where there is room for the words.
        if r.w > 1000.0 { chips.pop(); chips.extend([(Sort::Newest, "Newest"), (Sort::Largest, "Largest"), (Sort::Name, "Name")].map(|(s, n)| ("", n, Act::Order(s), a.hit_order == Some(s)))); }
        if a.query.text().chars().count() > 2 { chips.push(("\u{E728}", "", Act::Cmd("keep-search"), false)); }
    } else if a.in_bin() {
        chips.extend([("\u{E7A7}", "Put back", Act::Cmd("put-back"), false), ("\u{E74D}", "Empty it", Act::Cmd("empty-bin"), false)]);
    } else {
        if r.w > 380.0 && sheet != Sheet::Time { chips.extend([("", "Name", Act::Order(Sort::Name), o == Sort::Name), ("", "Newest", Act::Order(Sort::Newest), o == Sort::Newest)]); if sheet != Sheet::Board { chips.extend([("", "Largest", Act::Order(Sort::Largest), o == Sort::Largest), ("", "Type", Act::Order(Sort::Kind), o == Sort::Kind)]); } }
        if o == Sort::Largest || o == Sort::Name || o == Sort::Newest || o == Sort::Kind { if let Some(c) = chips.iter_mut().find(|c| c.3) { c.0 = if climbs(a, o) { "\u{E74A}" } else { "\u{E74B}" } } }
        if let (Place::Coll(id), true) = (&a.place, r.w > 420.0) { if id == "downloads" { chips.push(("\u{E762}", "", Act::Cmd("sort-downloads"), false)); } }
        if !a.sources().is_empty() { chips.push(("\u{E8F4}", "", Act::NewFolder, false)); }
        if let Place::Coll(_) = &a.place { chips.push(("\u{E8F1}", "Folders", Act::Do("this-coll"), false)); }
        chips.push((if sheet == Sheet::Rows { "\u{F0E2}" } else { "\u{E8FD}" }, "", Act::Grid, false));
    }
    // The name comes first. What does not fit beside it goes, the least needed first.
    let need = v.g.width(&name, Font::Title) + 90.0;
    let long = |c: &[(&str, &str, Act, bool)]| c.iter().map(|c| 2.0 + if c.1.is_empty() { 32.0 } else { v.g.width(&tr(c.1), Font::Text) + 22.0 + if c.0.is_empty() { 0.0 } else { 24.0 } }).sum::<f32>();
    for t in ["Type", "Largest", "Folders", "Name", "Newest"] {
        if searching || head.w - long(&chips) >= need { break; }
        if t == "Folders" { for c in &mut chips { if c.1 == t { c.1 = ""; } } } else { chips.retain(|c| c.1 != t); }
    }
    // Both of these are in the menu of the right button and in the settings as well.
    for g in ["\u{E8F1}", "\u{E8F4}"] { if searching || head.w - long(&chips) >= need { break; } chips.retain(|c| c.0 != g); }
    let mut left = v.chips(head.right(), head.y + 2.0, &chips);
    // How large the pictures are, right where they are.
    if matches!(sheet, Sheet::Grid | Sheet::Wall) && r.w > 720.0 { v.slider(rect(left - 106.0, head.y + 2.0, 90.0, 30.0), "thumb", 45.0, 320.0, a.prefs.thumb); left -= 124.0; }
    let tw = v.g.text(&name, Font::Title, rect(head.x, head.y, (left - head.x - 52.0).max(60.0), head.h), Side::Left, v.t);
    let words = if !a.sel.is_empty() && (a.meant || !searching) { a.sel_words(&rows) } else if searching && !a.said.is_empty() { format!("{}   {}", thousands(rows.len() as u64), a.said) } else if rows.is_empty() { String::new() } else if !searching && a.brimful() { tr(&format!("the newest {}", thousands(rows.len() as u64))).into_owned() } else { thousands(rows.len() as u64) };
    let room = (left - head.x - tw - 20.0).max(0.0);
    let words = if !a.sel.is_empty() && v.g.width(&words, Font::Small) > room { format!("{} / {}", a.sel.len(), rows.len()) } else { words };
    v.g.text(&words, Font::Small, rect(head.x + tw + 12.0, head.y + 2.0, room, head.h), Side::Left, v.d);

    let mut from_top = 52.0;
    if !searching { from_top += legend(a, v, rect(r.x + 14.0, r.y + from_top - 4.0, r.w - 28.0, 0.0)); }
    let detail = a.shape == View::List && r.w > 760.0 && sheet == Sheet::Rows;
    if detail { columns(a, v, rect(r.x + 8.0, r.y + from_top - 4.0, r.w - 16.0, 28.0), o); from_top += 28.0; }
    let area = rect(r.x + 8.0, r.y + from_top, r.w - 16.0, (r.h - from_top - 8.0).max(0.0));
    a.page = area.h;
    a.rows_at = area;
    a.spots.clear();
    if rows.is_empty() {
        a.room = 0.0;
        let t = if let Some(p) = &a.problem { p.clone() } else if searching { if a.more { "Still looking".into() } else if a.within || a.group != Group::All { "Nothing like that here. Try without the narrowing above".into() } else { "No file or folder has that name".into() } } else if a.loading.is_some_and(|l| l.elapsed().as_millis() > 250) { "Opening".into() } else if a.loading.is_some() { String::new() } else if a.place == Place::Projects && !a.work.status().1 { "No projects here. A folder with a Git repository in it shows up by itself".into() } else if a.place == Place::Landed || a.place == Place::Projects { a.count_words() } else if let Place::Coll(id) = &a.place { if a.prefs.coll(id).is_some_and(|c| c.from.is_empty()) { "No folders in it yet. Add some with the button above".into() } else { "Nothing in these folders".into() } } else { match &a.place { Place::Bin => "The Recycle Bin is empty", Place::Starred => "Nothing has a star yet. Ctrl+B gives one", Place::Tag(_) => "Nothing has this tag", Place::Agents => "Nothing was made by an agent today", Place::Clear(_) => "Nothing to clear out here", _ => "This folder is empty" }.into() };
        v.put(&t, Font::Text, rect(area.x, area.y, area.w, (area.h * 0.7).max(40.0)), Side::Mid, v.d);
        if a.problem.as_deref() == Some(crate::work::AWAY) { let w = v.g.width(&tr("Open it"), Font::Text) + 40.0; let b = rect(area.x + (area.w - w) / 2.0, area.y + (area.h * 0.35).max(20.0) + 26.0, w, 34.0); v.g.line(b, 12.0, v.rim); v.button(b, "", "Open it", Act::Pass, false, true); }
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
    let gathered = !searching && !a.heads.is_empty() && matches!(sheet, Sheet::Rows | Sheet::Grid | Sheet::Wall);
    let dated = sheet == Sheet::Rows && !searching && o == Sort::Newest && !gathered;
    let mut spots: Vec<Rect> = Vec::with_capacity(rows.len());
    let mut heads: Vec<(f32, String, f32)> = vec![];
    // Headings a person asked for can be folded up: what is under them then takes no room.
    let mut folds: Vec<(f32, String, usize, bool)> = vec![];
    let mut shut = false;
    let mid = crate::work::midnight();
    let (mut y, mut k) = (0.0, 0);
    let mut last = None;
    for (n, it) in rows.iter().enumerate() {
        if gathered { if let Ok(g) = a.heads.binary_search_by_key(&n, |h| h.0) {
            if k > 0 { y += ch; k = 0; }
            if n > 0 { y += 6.0; }
            shut = a.shut_groups.contains(&a.heads[g].1);
            folds.push((y, a.heads[g].1.clone(), a.heads.get(g + 1).map_or(rows.len(), |h| h.0) - n, shut));
            y += 32.0;
        } }
        if shut { spots.push(rect(rail, y, cw, 0.0)); continue; }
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
    let total = y + if k > 0 { ch } else { 0.0 };
    if let Some(h) = heads.last_mut() { h.2 = total; }
    a.room = (total - area.h).max(0.0);
    if std::mem::take(&mut a.reveal) {
        if let Some(p) = a.cur.and_then(|c| spots.get(c)) { let y = if (!heads.is_empty() || !folds.is_empty()) && a.cur == Some(0) { 0.0 } else { p.y }; if y < a.scroll.to { a.scroll.to = y } else if p.y + ch > a.scroll.to + area.h { a.scroll.to = p.y + ch - area.h } }
    }
    let s = a.scroll.x.clamp(0.0, a.room);
    let from = v.hot.len();
    v.g.clip(area, || {
        if sheet == Sheet::Rows { if let (Some(c), 1, true) = (a.cur, a.sel.len(), a.cur.is_some_and(|c| a.sel.contains(&c))) { mark(a, v, area, area.y + spots.get(c).map_or(0.0, |p| p.y) - s + slide, ch, s) } else { a.mark = None } }
        let first = spots.partition_point(|p| p.y + p.h <= s);
        let end = spots.partition_point(|p| p.y < s + area.h);
        for (n, (top, w, end)) in heads.iter().enumerate() {
            let (y, end) = (area.y + top - s + slide, area.y + end - s + slide);
            if end < area.y || y > area.bottom() { continue; }
            if rail == 0.0 { v.put(w, Font::Small, rect(area.x + 11.0, y + 4.0, 260.0, 28.0), Side::Left, v.acc); continue; }
            // The day stays in sight for as long as any of its files do.
            let at = y.max(area.y).min(end - 34.0);
            let line = area.x + rail - 18.0;
            v.g.fill(rect(line, y + 17.0, 1.0, end - y + if n + 1 < heads.len() { 22.0 } else { -17.0 }), 0.0, v.d.a(0.35));
            v.g.fill(rect(line - 4.0, y + 13.0, 9.0, 9.0), 4.5, v.acc);
            v.put(w, Font::Strong, rect(area.x + 8.0, at, rail - 36.0, 34.0), Side::Left, if n == 0 { v.acc } else { v.t });
        }
        for (top, name, n, shut) in &folds {
            let b = rect(area.x, area.y + top - s + slide, area.w - 8.0, 32.0);
            if b.bottom() < area.y || b.y > area.bottom() { continue; }
            if v.over(b) { v.g.fill(b.pad(0.0, 2.0), 9.0, v.s.a(0.6)); }
            v.g.text(if *shut { "\u{E76C}" } else { "\u{E70D}" }, Font::Glyph, rect(b.x + 11.0, b.y, 16.0, b.h), Side::Left, v.d);
            let w = v.put(name, Font::Strong, rect(b.x + 32.0, b.y, b.w - 100.0, b.h), Side::Left, v.acc);
            v.g.text(&thousands(*n as u64), Font::Small, rect(b.x + 42.0 + w, b.y, 80.0, b.h), Side::Left, v.d);
            v.role(b, Act::Fold(name.clone()), name, Role::Switch(!shut));
        }
        for i in first..end {
            let p = spots[i];
            if p.h <= 0.0 { continue; }
            let c = rect(area.x + p.x, area.y + p.y - s + slide, p.w, p.h);
            // Where the keys are, when that is not chosen.
            if a.cur == Some(i) && !a.sel.contains(&i) { v.g.line(c.pad(2.0, 2.0), 9.0, v.acc.a(0.9)) }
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
        // Only drives that are always there are asked: one that sleeps would hold up the drawing.
        let away = !a.work.there(&s.path);
        let t = if away { tr(&format!("{} (not there)", c.label(n))).into_owned() } else { c.label(n) };
        let w = v.g.width(&t, Font::Small) + 36.0;
        if x + w > r.right() && x > r.x { x = r.x; y += 30.0; if y > r.y + 61.0 { y -= 30.0; break; } }
        let b = rect(x, y, w.min(r.w), 28.0);
        let lit = a.only.as_ref() == Some(&s.path);
        if lit || v.over(b) { v.g.fill(b, 9.0, v.s.a(if lit { 1.25 } else { 0.8 })); }
        let on = (lit || a.only.is_none()) && !away;
        v.g.fill(rect(b.x + 10.0, b.y + 9.0, 10.0, 10.0), 5.0, Col(s.colour, if on { 1.0 } else { 0.35 }));
        v.g.text(&t, Font::Small, rect(b.x + 26.0, b.y, b.w - 30.0, b.h), Side::Left, if lit { v.t } else { v.d.a(if on { 1.0 } else { 0.7 }) });
        v.role(b, Act::Only(Some(s.path.clone())), &t, Role::Switch(lit));
        x += w + 2.0;
    }
    y + 36.0 - r.y
}
/// How wide the columns are, from left to right, narrowed together where the names would have no room left.
fn wide_of(a: &App, w: f32) -> Vec<(Field, f32)> {
    let v: Vec<(Field, f32)> = a.columns_now().into_iter().map(|f| (f, a.prefs.get(f.key()).parse().unwrap_or(100.0))).collect();
    let k = ((w - 300.0) / v.iter().map(|x| x.1).sum::<f32>().max(1.0)).clamp(0.3, 1.0);
    v.into_iter().map(|(f, x)| (f, x * k)).collect()
}
/// The names of the columns of the full list. Each orders by itself, and the lines between them can be dragged.
/// Whether it goes up from here: A to Z, or from small and old to large and new.
fn climbs(a: &App, o: Sort) -> bool { matches!(o, Sort::Name | Sort::Kind | Sort::Ending) != a.turned() }
fn columns(a: &App, v: &mut V, r: Rect, o: Sort) {
    let mut right = r.right() - 11.0;
    let arrow = if climbs(a, o) { " \u{2191}" } else { " \u{2193}" };
    for (f, w) in wide_of(a, r.w).into_iter().rev() {
        let by = match f { Field::Size => Some(Sort::Largest), Field::Changed => Some(Sort::Changed), Field::Came => Some(Sort::Newest), Field::Kind => Some(Sort::Kind), Field::Ending => Some(Sort::Ending), Field::Place | Field::Tags => None };
        let b = rect(right - w, r.y, w, r.h);
        let on = by == Some(o);
        let t = format!("{}{}", tr(f.name()), if on { arrow } else { "" });
        v.g.text(&t, Font::Small, b, Side::Right, if on || v.over(b) { v.t } else { v.d });
        v.named(b, by.map_or(Act::Cmd("columns"), Act::Order), &t);
        let l = rect(b.x - 11.0, r.y, 10.0, r.h);
        v.g.fill(rect(l.x + 4.5, r.y + 8.0, 1.0, r.h - 16.0), 0.0, v.d.a(0.4));
        v.grip(l, Grip::Wide(f));
        right -= w + 12.0;
    }
    let b = rect(r.x + 41.0, r.y, (right - r.x - 50.0).max(10.0), r.h);
    let t = format!("{}{}", tr("Name"), if o == Sort::Name { arrow } else { "" });
    v.g.text(&t, Font::Small, b, Side::Left, if o == Sort::Name || v.over(b) { v.t } else { v.d });
    v.named(b, Act::Order(Sort::Name), &t);
}
/// Star and tags in the corner of a picture.
fn corner(a: &App, v: &mut V, it: &Item, r: Rect) {
    let m = look_of(a, v, it);
    let mut x = r.x + 8.0;
    if m.star { v.g.fill(rect(x - 3.0, r.y + 5.0, 22.0, 22.0), 11.0, Col(0x0a0c0d, 0.7)); v.g.text("\u{E735}", Font::Glyph, rect(x - 3.0, r.y + 5.0, 22.0, 22.0), Side::Mid, Col(0xe8c04f, 1.0)); x += 26.0; }
    for (_, c) in m.tags.iter().take(4) { spot(v, x, r.y + 11.0, Col(*c, 1.0)); x += 18.0; }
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
        if let (true, Some((_, e))) = (naming, &a.rename) { v.edit(e, b.pad(8.0, 0.0), Font::Small); } else { v.g.name(&it.name, Font::Small, b.pad(10.0, 0.0), Side::Left, Col(0xf0eee8, 1.0)); }
    }
    if let Some(c) = a.tint(i, it) { spot(v, r.right() - 18.0, r.y + 8.0, c); }
    corner(a, v, it, r);
    if sel { v.g.line(r, 8.0, v.acc); v.g.line(r.pad(1.0, 1.0), 7.0, v.acc); }
    v.role(r, if naming { Act::Drag } else { Act::Item(i) }, &it.name, Role::Row);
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
    if v.over(t) && v.g.width(&it.name, Font::Text) > t.w + 1.0 { v.tips.push((t, it.name.clone(), String::new())); }
    v.role(r, Act::Item(i), &it.name, Role::Row);
}
/// One project with the last files touched in it.
fn card(a: &mut App, v: &mut V, i: usize, it: &Item, r: Rect) {
    let (sel, over) = (a.sel.contains(&i), v.over(r));
    v.g.fill(r, 14.0, v.s.a(if sel { 1.0 } else if over { 0.75 } else { 0.5 }));
    v.g.line(r, 14.0, if sel { v.acc } else { v.rim.a(0.7) });
    v.role(r, Act::Item(i), &it.name, Role::Row);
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
            v.named(b, Act::Reach(f.path.clone()), &f.name);
        },
        Some(_) => { v.put("Nothing new in it", Font::Small, rect(x + 32.0, y, r.w - 60.0, 27.0), Side::Left, v.d); }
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
        let (copy, mv) = (format!("Copy to {short}"), format!("Move to {short}"));
        let need = v.g.width(&tr(&copy), Font::Text) + v.g.width(&tr(&mv), Font::Text) + 96.0;
        let left = if need < b.w { v.chips(b.right(), b.y + 3.0, &[("\u{E8C8}", &copy, Act::Across(false), false), ("\u{E8DE}", &mv, Act::Across(true), false)]) } else {
            // No room for the words: the signs, and the words when the pointer rests on them.
            for (n, (sign, t, m)) in [("\u{E8DE}", &mv, true), ("\u{E8C8}", &copy, false)].into_iter().enumerate() { v.small(rect(b.right() - 32.0 - 34.0 * n as f32, b.y + 3.0, 32.0, 30.0), sign, t, Act::Across(m), true); }
            b.right() - 68.0
        };
        let n = a.sel.len();
        if left - b.x > 60.0 { v.put(&if n == 1 { "1 selected".into() } else { format!("{n} selected") }, Font::Small, rect(b.x + 8.0, b.y, left - b.x - 12.0, b.h), Side::Left, v.d); }
        return;
    }
    let at = match &a.place { Place::Dir(d) => d.to_string_lossy().into_owned(), _ => a.called() };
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
        v.put(w.name(), Font::Small, rect(c.x + 4.0, c.bottom() - 30.0, c.w - 8.0, 24.0), Side::Mid, if on || over { v.t } else { v.d });
        v.g.text(&format!("{}", i + 1), Font::Small, rect(c.right() - 24.0, c.y + 4.0, 16.0, 18.0), Side::Right, v.d.a(0.6));
        let t = tr(w.name()).into_owned();
        v.named(c, Act::View(w), &t);
    }
}
/// How tall the window has to be when it is only the bar and what was found.
pub fn bar_height(a: &App) -> f32 {
    let mut h = 62.0;
    if a.big { h += 700.0 } else if a.place != Place::Home || a.hits.is_some() { h += 10.0 + 60.0 + (a.rows().len().clamp(2, 15) as f32) * a.prefs.rows; }
    if a.setting.is_some() || a.batch.is_some() { h = h.max(720.0) }
    if !a.stash.borrow().is_empty() || a.toast.is_some() { h += 68.0 }
    if a.picking { h = h.max(PICKER + 62.0) }
    if a.panel.is_some() { h = h.max(620.0) }
    if a.field && (a.query.s.is_empty() || a.untouched()) && !a.prefs.asked.is_empty() { h = h.max(62.0 + a.prefs.asked.len().min(6) as f32 * 34.0 + 30.0) }
    let n = shell::flows().iter().filter(|f| f.owner == a.hwnd && f.worked.as_millis() > 500).count().min(4);
    if n > 0 { h += n as f32 * 66.0 + 8.0 }
    h
}
/// Days and hours on this PC's clock.
pub struct Clock { mid: u32, shift: i64 }
#[derive(Clone, Copy, PartialEq)]
enum Day { Span(&'static str), Day(i64), Month(i64, u32) }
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
        if today - d < 7 { Day::Day(d) } else { let (y, m, _) = ymd(d); Day::Month(y, m) }
    }
    fn said(&self, d: Day) -> String {
        let today = self.local(self.mid + 60).div_euclid(86_400);
        match d {
            Day::Span(s) => s.into(),
            Day::Day(d) if d >= today => "Today".into(),
            Day::Day(d) if d == today - 1 => "Yesterday".into(),
            Day::Day(d) => ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"][d.rem_euclid(7) as usize].into(),
            Day::Month(y, m) => { let n = MONTHS[m as usize - 1]; if y == ymd(today).0 { n.into() } else { format!("{} {y}", month(m as usize)) } }
        }
    }
    fn time(&self, t: u32) -> String {
        let (_, m, n, h, min) = stamp(t);
        let today = self.local(self.mid + 60).div_euclid(86_400);
        if today - self.local(t).div_euclid(86_400) < 7 { format!("{h:02}:{min:02}") } else { format!("{n} {}", month(m as usize)) }
    }
    fn date(&self, t: u32) -> String {
        if t == 0 { return String::new(); }
        let (y, m, d, h, min) = stamp(t);
        format!("{d} {} {y}, {h:02}:{min:02}", month(m as usize))
    }
}
/// A day as people write it.
pub fn day_words(t: u32) -> String { let (y, m, d, ..) = stamp(t); format!("{d} {} {y}", month(m as usize)) }
/// A month cut short. French needs one letter more to tell June from July.
fn month(m: usize) -> String { tr(MONTHS[m.clamp(1, 12) - 1]).chars().take(if crate::lang::now() == "fr" && !matches!(m, 4 | 10..=12) { 4 } else { 3 }).collect() }
/// Year, month, day, hour and minute as the clock on the wall showed them then, summer time included.
fn stamp(t: u32) -> (u16, u16, u16, u16, u16) {
    use windows::Win32::{Foundation::{FILETIME, SYSTEMTIME}, System::Time::*};
    let n = (t as u64 + 11_644_473_600) * 10_000_000;
    let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe { let _ = FileTimeToSystemTime(&FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 }, &mut u); let _ = SystemTimeToTzSpecificLocalTime(None, &u, &mut l); }
    (l.wYear, l.wMonth.clamp(1, 12), l.wDay, l.wHour, l.wMinute)
}
fn cell(a: &mut App, v: &mut V, i: usize, it: &Item, r: Rect) {
    let sel = a.sel.contains(&i);
    if sel || v.over(r) { v.g.fill(r, 12.0, v.s.a(if sel { 1.5 } else { 0.7 })); }
    let p = rect(r.x + 6.0, r.y + 6.0, r.w - 12.0, r.h - 36.0);
    let thumb = matches!(it.kind, Kind::Picture | Kind::Video);
    match a.icon(it, if p.w * v.g.scale > 700.0 { 1024 } else if p.w * v.g.scale > 340.0 { 512 } else { 256 }, true) { Some(b) => { v.g.picture(&b, if thumb { p } else { p.pad(p.w * 0.28, p.h * 0.16) }, if thumb { 8.0 } else { 0.0 }, true, thumb, 1.0); } None => v.g.fill(p, 8.0, v.s.a(0.6)) }
    if let Some(c) = a.tint(i, it) { spot(v, p.right() - 18.0, p.y + 8.0, c); }
    corner(a, v, it, p);
    if sel { v.g.line(p, 8.0, v.acc); }
    let t = rect(r.x + 8.0, r.bottom() - 28.0, r.w - 16.0, 24.0);
    if let Some((q, e)) = &a.rename { if q == &it.path { v.g.fill(t, 6.0, v.well); v.edit(e, t.pad(4.0, 0.0), Font::Small); return; } }
    v.g.text(&it.name, Font::Small, t, Side::Mid, v.t);
    if v.over(r) && v.g.width(&it.name, Font::Small) > t.w + 1.0 { v.tips.push((r, it.name.clone(), String::new())); }
    v.role(r, Act::Item(i), &it.name, Role::Row);
}
fn home(a: &mut App, v: &mut V, r: Rect) {
    let from = v.hot.len();
    let line = a.prefs.rows;
    let look = [Some(("Just landed".to_string(), "\u{E81C}", Some(Place::Landed))), Some(("To clear out".to_string(), "\u{E74D}", None)), of(a, false), of(a, true), Some(("Made by agents today".to_string(), "\u{E99A}", Some(Place::Agents))), Some(("Starred".to_string(), "\u{E734}", Some(Place::Starred)))];
    fn of(a: &App, shots: bool) -> Option<(String, &'static str, Option<Place>)> { a.main_coll(shots).map(|c| { let p = Place::Coll(c.id.clone()); (a.title(&p), crate::colls::ICONS[c.icon % crate::colls::ICONS.len()], Some(p)) }) }
    let pad = 14.0;
    let gap = 26.0;
    let inner = r.pad(pad, pad);
    let cols = if inner.w > 1120.0 { 3 } else if inner.w > 640.0 { 2 } else { 1 };
    let cw = (inner.w - gap * (cols as f32 - 1.0)) / cols as f32;
    let tiles = a.tiles.clone();
    let blocks = a.blocks();
    let mut starts = [0usize; 6];
    for (t, at) in &blocks { starts[*t] = *at; }
    let slide = (1.0 - a.enter.x) * 16.0;
    // Bands from top to bottom, in the order a person has them. Rows are dealt out by the height there is.
    let mut bands: Vec<Vec<usize>> = vec![];
    for (t, _) in &blocks {
        // A collection that was taken away leaves no hole.
        if look[*t].is_none() { continue; }
        if *t == 3 || bands.last().is_none_or(|b| b.len() >= cols || b == &[3]) { bands.push(vec![*t]) } else { bands.last_mut().unwrap().push(*t) }
    }
    if bands.is_empty() { v.put("Everything is hidden here. The settings bring it back, under First screen", Font::Text, r, Side::Mid, v.d); a.room = 0.0; a.fit.clear(); return; }
    // Screens are wide, so their pictures are, too. A second line of them only where there is nothing below.
    let strip = |b: &[usize]| {
        let w = if b.len() == 1 { inner.w } else { cw * 2.0f32.min(cols as f32) + if cols > 1 { gap } else { 0.0 } };
        let n = ((w / 230.0).floor() as usize).clamp(1, tiles[3].len().max(1));
        let one = (w - 10.0 * (n as f32 - 1.0)) / n as f32;
        (n, one, (one * 0.64).clamp(96.0, (inner.h * 0.36).max(110.0)))
    };
    let shots_h = bands.iter().find(|b| b.contains(&3)).map_or(0.0, |b| strip(b).2 + 8.0);
    let fixed: f32 = bands.iter().map(|b| if b == &[3] { shots_h } else { 0.0 }).sum::<f32>() + bands.len() as f32 * 60.0;
    let listed = bands.iter().filter(|b| b.as_slice() != [3]).count().max(1) as f32;
    let each = (((inner.h - fixed) / listed / line).floor()).clamp(3.0, 12.0) as usize;
    let s = a.scroll.x.clamp(0.0, a.room);
    let mut y = inner.y + slide - s;
    a.per_row = 1;
    let mut shown: Vec<(usize, usize)> = vec![];
    for b in &bands {
        let need = b.iter().filter(|&&t| t != 3).map(|&t| tiles[t].len().min(each)).max().unwrap_or(0).max(1) as f32 * line;
        let last = y + s - slide + 34.0 + shots_h * 2.0 + 6.0 <= inner.bottom() && b == bands.last().unwrap();
        let hh = if b.contains(&3) { need.max(if last && tiles[3].len() >= strip(b).0 * 2 { shots_h * 2.0 + 2.0 } else { shots_h }) } else { need };
        let mut x = inner.x;
        for &t in b {
            let w = if t == 3 && cols > 1 { if b.len() == 1 { inner.w } else { cw * 2.0 + gap } } else { cw };
            let head = rect(x, y, w, 34.0);
            let (name, glyph, go) = look[t].clone().unwrap();
            v.g.text(glyph, Font::Glyph, rect(x + 11.0, y, 22.0, 34.0), Side::Left, v.acc);
            // A collection is called what a person calls it.
            let name = if matches!(go, Some(Place::Coll(_))) { name } else { tr(&name).into_owned() };
            let tw = v.g.text(&name, Font::Strong, rect(x + 41.0, y, w - 60.0, 34.0), Side::Left, v.t);
            if let Some(p) = go { let b = rect(x + 4.0, y, tw + 62.0, 34.0); if v.over(b) { v.g.text("\u{E76C}", Font::Glyph, rect(x + 48.0 + tw, y, 14.0, 34.0), Side::Left, v.d); } v.named(b, Act::Go(p), &name); }
            let list = &tiles[t];
            if list.is_empty() {
                let (n, busy) = a.work.status();
                let words = if t == 0 && (busy || n == 0) { a.count_words() } else if t == 1 { if a.tidied { "All tidy".into() } else { "Looking".into() } } else if t == 4 { "Nothing yet today".into() } else if t == 5 { "Ctrl+B gives a file a star".into() } else { "Nothing here yet".into() };
                v.put(&words, Font::Small, rect(x + 41.0, head.bottom(), w - 50.0, line), Side::Left, v.d);
            } else if t == 3 {
                let (per, pw, ph) = strip(b);
                let n = (per * ((hh - 8.0 + 10.0) / (ph + 10.0)).floor().max(1.0) as usize).min(list.len());
                for (k, it) in list.iter().take(n).enumerate() {
                    let c = rect(x + (k % per) as f32 * (pw + 10.0), head.bottom() + 4.0 + (k / per) as f32 * (ph + 10.0), pw, ph);
                    match a.icon(it, 256, true) { Some(b) => { v.g.picture(&b, c, 12.0, true, true, 1.0); } None => v.g.fill(c, 12.0, v.s.a(0.7)) }
                    let i = starts[t] + k;
                    if let Some(k) = a.tint(i, it) { spot(v, c.right() - 18.0, c.y + 8.0, k); }
                    if a.sel.contains(&i) { v.g.line(c, 12.0, v.acc); v.g.line(c.pad(1.0, 1.0), 11.0, v.acc); } else if v.over(c) { v.g.line(c, 12.0, v.t.a(0.5)); }
                    v.role(c, Act::Item(i), &it.name, Role::Row);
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
        if a.sel.len() < 2 { v.put("Select something to look at it here", Font::Text, r, Side::Mid, v.d); }
        return;
    };
    // A click here changes nothing about what is selected, and the file can be taken along from here.
    if !it.path.starts_with("tide:clear") { v.on(r, Act::Take(it.path.clone())); }
    let pad = 14.0;
    let tools = [("\u{E8A7}", "Open", Act::Open), ("\u{E8C8}", "Copy path", Act::CopyPath), ("\u{E7B8}", "Stash", Act::Stash), (if a.big { "\u{E73F}" } else { "\u{E740}" }, "", Act::Big)];
    let mut tools: Vec<(&str, &str, Act)> = tools.into();
    // What fits this very thing comes first, and only where it does.
    if a.in_bin() { tools = vec![("\u{E7A7}", "Put back", Act::Cmd("put-back")), ("\u{E74D}", "Delete for good", Act::Cmd("delete"))]; }
    else {
        if !it.dir && tide_core::pack::opens(&it.name) { tools.insert(0, ("\u{E8B7}", "Unpack here", Act::Cmd("unpack"))); }
        if it.kind == Kind::Picture { tools.extend([("\u{E8B9}", "", Act::Cmd("copy-picture")), ("\u{E8D2}", "", Act::Cmd("picture-words")), ("\u{E7AD}", "", Act::Cmd("turn-right"))]); }
    }
    // For what is made of words and for folders. Nobody opens a photo in a code editor from here; the menu still can.
    let always = tools.len();
    if a.prefs.code && !a.in_bin() && (matches!(it.kind, Kind::Folder | Kind::Code | Kind::Data | Kind::Page | Kind::Log) || matches!(tide_core::kind::ext(&it.name), "md" | "txt")) { tools.push(("\u{E756}", "Terminal", Act::Terminal)); tools.extend(crate::tools::found().iter().map(|t| (t.glyph, t.name, Act::OpenIn(t.name)))); }
    let wide = |t: &str| if t.is_empty() { 36.0 } else { v.g.width(&tr(t), Font::Text) + 44.0 };
    // One quiet line: where the words don't fit, the signs are enough, first of what is needed least.
    for i in (always..tools.len()).rev().chain((1..always).rev()) { if tools.iter().map(|t| wide(t.1) + 2.0).sum::<f32>() <= r.w - pad { break; } tools[i].1 = ""; }
    // A narrow pane gets a second line of buttons rather than fewer of them.
    let (mut lines, mut x) = (1.0, r.x + pad - 6.0);
    for (_, t, _) in &tools { let w = wide(t); if x + w > r.right() - 6.0 { lines += 1.0; x = r.x + pad - 6.0; } x += w + 2.0; }
    let mark = a.mark(&it.path);
    let foot = 90.0 + lines * 36.0;
    let area = rect(r.x + pad, r.y + pad, r.w - 2.0 * pad, r.h - foot - pad);
    a.look_at = area;
    let g = v.g;
    let from = v.hot.len();
    g.clip(area, || g.faded(area, 0.75 + 0.25 * a.beats.at(Beat::Look), || crate::look::draw(a, v, area, &it)));
    for h in &mut v.hot[from..] { h.r = h.r.clip(&area); }
    let y = r.bottom() - foot + 8.0;
    v.g.text(&it.name, Font::Strong, rect(r.x + pad + 4.0, y, r.w - 2.0 * pad - 8.0, 26.0), Side::Left, v.t);
    let mut facts = vec![tr(it.kind.word()).into_owned()];
    if !it.dir { facts.push(size_words(it.size)); } else if let Some(&(b, n, all)) = a.weights.get(&it.path).filter(|w| w.1 > 0 || w.2) { facts.push(tr(&if n == 1 && all { format!("{} in 1 file", size_words(b)) } else { format!("{}{} in {} files", if all { "" } else { "more than " }, size_words(b), thousands(n)) }).into_owned()); }
    // What the picture itself says about where it comes from.
    if let (Some(f), true) = (&a.read.facts, a.read_of.as_ref() == Some(&it.path)) {
        if f.w > 0 { facts.push(format!("{} \u{d7} {}", f.w, f.h)); }
        if let Some(c) = &f.camera { facts.push(c.clone()); }
        if let Some(e) = &f.exposure { facts.push(e.clone()); }
        if let Some(t) = f.taken { let d = |f| tide_core::rename::dated(t, f); facts.push(tr(&format!("taken {} {} {}", d("dd"), month(d("mm").parse().unwrap_or(1)), d("yyyy"))).into_owned()); }
    }
    if let Some(Seen::Pdf(d)) = a.look.as_ref().map(|l| &l.1) { let n = d.pages(); facts.push(tr(&if n == 1 { "1 page".to_string() } else { format!("{n} pages") }).into_owned()); }
    if it.landed > 0 { facts.push(if a.prefs.dates == "date" { a.ago(it.landed) } else { let g = tide_core::dir::age_words(it.landed, tide_core::now()); tr(&match g.as_str() { "now" => "just now".into(), "yesterday" => g, _ => format!("{g} ago") }).into_owned() }); }
    if let Some(w) = a.who.get(&it.path).filter(|w| !w.is_empty()) { facts.push(tr(w).into_owned()); }
    v.g.text(&facts.join(", "), Font::Small, rect(r.x + pad + 4.0, y + 24.0, r.w - 2.0 * pad - 8.0, 22.0), Side::Left, v.d);
    let place = if a.in_bin() { it.note.clone() } else { it.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default() };
    v.g.text(&place, Font::Small, rect(r.x + pad + 4.0, y + 44.0, r.w - 2.0 * pad - 8.0, 22.0), Side::Left, v.d);
    if let Some(m) = &mark { let mut x = r.right() - pad - 4.0; if m.star { v.g.text("\u{E735}", Font::Glyph, rect(x - 18.0, y, 18.0, 26.0), Side::Right, v.ink(0xe8c04f)); x -= 24.0; } let all = a.work.marked().tags().to_vec(); for t in m.tags.iter().take(4) { let c = all.iter().find(|x| x.name.to_lowercase() == t.to_lowercase()).map_or(0x9aa0a6, |x| x.colour); let w = v.g.width(t, Font::Small) + 26.0; let b = rect(x - w, y + 2.0, w, 22.0); v.g.fill(b, 11.0, Col(c, 0.22)); v.g.fill(rect(b.x + 8.0, b.y + 7.0, 8.0, 8.0), 4.0, Col(c, 1.0)); v.g.text(t, Font::Small, rect(b.x + 20.0, b.y, w - 22.0, b.h), Side::Left, v.t); v.named(b, Act::Go(Place::Tag(t.clone())), t); x -= w + 4.0; } }
    let (mut x, mut by) = (r.x + pad - 6.0, y + 74.0);
    for (gl, t, act) in tools {
        let w = if t.is_empty() { 36.0 } else { v.g.width(&tr(t), Font::Text) + 44.0 };
        if x + w > r.right() - 6.0 { x = r.x + pad - 6.0; by += 36.0; }
        v.button(rect(x, by, w, 34.0), gl, t, act, false, true);
        x += w + 2.0;
    }
}
pub fn thousands(n: u64) -> String { let s = n.to_string(); let mut o = String::new(); for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { o.push(crate::lang::marks().1); } o.push(c); } o }
fn footer(a: &mut App, v: &mut V, th: &Theme, r: Rect) {
    let undo = tr("Undo").into_owned();
    // What the message offers to do: take it back, or go and look.
    let toast = a.toast.as_ref().map(|t| (tr(&t.0).into_owned(), if a.offers().is_some() { Some(("\u{E7A7}", undo, Act::Undo)) } else { a.offer.clone().map(|(t, act)| ("\u{E8A7}", tr(&t).into_owned(), act)) }));
    let stash = a.stash.borrow().clone();
    let words = tr(&stash_words(stash.len())).into_owned();
    let here = !a.sources().is_empty();
    let room = r.w - toast.as_ref().map_or(0.0, |t| (v.g.width(&t.0, Font::Text) + 150.0).min(r.w * 0.4)) - 220.0;
    let n = stash.len().min(10).min((room / 46.0).max(1.0) as usize);
    let ww = v.g.width(&words, Font::Text).min(320.0);
    let sw = if stash.is_empty() { 0.0 } else { (20.0 + n as f32 * 46.0 + ww + 24.0 + if here { 108.0 } else { 36.0 }).min(r.w) };
    let tw = toast.as_ref().map_or(0.0, |t| (v.g.width(&t.0, Font::Text) + 40.0 + t.1.as_ref().map_or(0.0, |u| v.g.width(&u.1, Font::Text) + 58.0)).min(r.w - sw - 20.0));
    let mut x = r.x + (r.w - sw - tw - if sw > 0.0 && tw > 0.0 { 10.0 } else { 0.0 }) / 2.0;
    if sw > 0.0 {
        let b = rect(x, r.y, sw, r.h);
        v.island(th, b);
        v.on(b, Act::Drag);
        for i in 0..n {
            let c = rect(b.x + 12.0 + i as f32 * 46.0, b.y + 9.0, 40.0, 40.0);
            // The one that was just put here pops up.
            let up = if i + 1 == stash.len() { 9.0 * (1.0 - a.beats.at(Beat::Stash)) } else { 0.0 };
            let label = stash[i].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let over = v.over(c.pad(-3.0, -3.0));
            match a.work.seen(&stash[i]) {
                None => {}
                Some(Some(it)) => {
                    let thumb = matches!(it.kind, Kind::Picture | Kind::Video);
                    if over { v.g.fill(c.pad(-3.0, -3.0), 10.0, v.s); }
                    if let Some(p) = a.icon(&it, 48, true) { v.g.picture(&p, if thumb { c.pad(up, up) } else { c.pad(4.0 + up, 4.0 + up) }, if thumb { 8.0 } else { 0.0 }, true, thumb, 1.0); }
                }
                // Gone meanwhile, or on a drive that is not there.
                Some(None) => { v.g.text("\u{E783}", Font::Glyph, c, Side::Mid, v.d.a(0.6)); }
            }
            v.named(c, Act::StashItem(i), &label);
            v.tips.push((c, label, String::new()));
            // Always there for the keyboard, and drawn for whoever points at it.
            let x = rect(c.right() - 13.0, c.y - 5.0, 18.0, 18.0);
            if over { v.g.fill(x, 9.0, Col(0x0a0c0d, 0.85)); v.g.text("\u{E711}", Font::Glyph, x, Side::Mid, Col(0xf0eee8, 1.0)); }
            v.named(x, Act::StashDrop(i), &format!("{}: {}", tr("Take it out of the stash"), v.tips.last().map(|t| t.1.clone()).unwrap_or_default()));
            if over { v.tip(x, "Take it out of the stash", ""); }
        }
        let mut right = b.right() - 10.0;
        let mut one = |v: &mut V, g: &str, t: &str, act: Act| { right -= 34.0; v.small(rect(right, b.y + 12.0, 34.0, 34.0), g, t, act, true); right -= 2.0; };
        one(v, "\u{E711}", "Empty the stash", Act::StashClear);
        if here { one(v, "\u{E8DE}", "Move all of it here", Act::StashHere(true)); one(v, "\u{E8C8}", "Copy all of it here", Act::StashHere(false)); }
        let tx = b.x + 20.0 + n as f32 * 46.0;
        v.g.text(&words, Font::Text, rect(tx, b.y, right - tx - 6.0, b.h), Side::Left, v.d);
        x += sw + 10.0;
    }
    if let Some((t, offer)) = toast {
        let b = rect(x, r.y + 6.0, tw, r.h - 12.0);
        let k = v.rad.min(b.h / 2.0);
        v.g.fill(b, k, Col(th.tint.0, 1.0));
        v.g.line(b, k, th.rim);
        v.island(th, b);
        v.on(b, Act::Nothing);
        let uw = offer.as_ref().map_or(0.0, |u| v.g.width(&u.1, Font::Text) + 50.0);
        let room = b.w - 32.0 - uw;
        let full = v.g.width(&t, Font::Text);
        v.g.text(&t, Font::Text, rect(b.x + 20.0, b.y, room, b.h), Side::Left, v.t);
        if full > room + 1.0 { v.tips.push((b, t, String::new())); }
        if let Some((g, t, act)) = offer { 
            let (u, k) = (rect(b.right() - uw - 8.0, b.y + 7.0, uw, b.h - 14.0), a.beats.at(Beat::Done));
            let turns = act == Act::Undo && k < 1.0;
            v.raw(u, if turns { " " } else { g }, &t, act, false, true);
            if turns { v.g.turned(g, rect(u.x + 11.0, u.y, 18.0, u.h), -35.0 * (1.0 - k), v.t); }
        }
    }
}
fn stash_words(n: usize) -> String { format!("{n} in the stash, drag to take {}", if n == 1 { "it" } else { "them all" }) }
