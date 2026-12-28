//! What the keyboard and the mouse do. Nothing here touches a file: a key or a click becomes one of the things the rest can do.
use super::*;

/// The keys a text field and the files have in common: choose all, copy, cut, paste, take back, delete.
fn shared(k: u16, ctrl: bool) -> bool { k == 0x2E || ctrl && matches!(k, 0x41 | 0x43 | 0x56 | 0x58 | 0x5A) }

impl App {
    /// The way to the open folder, written out and chosen: write over it, change its end, or copy it.
    pub fn address(&mut self) {
        (self.setting, self.peeking, self.focus) = (None, false, None);
        if let (None, false, Place::Dir(d)) = (&self.hits, self.field, &self.place) { self.query = Edit::whole(&d.to_string_lossy()) }
        (self.field, self.meant) = (true, false);
    }
    /// Whether the bar only shows where one is, with nothing written yet.
    pub fn untouched(&self) -> bool { self.field && self.hits.is_none() && matches!(&self.place, Place::Dir(d) if d.to_string_lossy().chars().eq(self.query.s.iter().copied())) }
    /// Back to the files. A path that was only begun is forgotten, a search stays.
    fn leave_bar(&mut self) { if self.field || self.hits.is_none() { self.field = false; if self.hits.is_none() && !self.query.s.is_empty() { self.query = Edit::default(); } } }
    /// Puts the writing mark where the pointer is. `whole`: two clicks, which choose everything. False when no text field is there.
    pub fn caret(&mut self, x: f32, y: f32, whole: bool) -> bool {
        let Some(g) = &self.g else { return false };
        let Some((_, _, _, who)) = g.wrote.borrow().iter().rev().find(|w| w.0.has(x, y)).copied() else { return false };
        self.writing = Some(who);
        (self.press, self.slow) = (None, None);
        self.mark_to(x, true);
        if whole { if let Some(e) = self.field_of(who) { (e.from, e.at) = (0, e.s.len()) } self.writing = None; }
        true
    }
    fn field_of(&mut self, who: usize) -> Option<&mut Edit> {
        let p = match &mut self.panel { Some(Panel::List(l)) => Some(&mut l.edit), Some(Panel::Ask(a)) => a.edit.as_mut(), _ => None };
        let (b, c) = self.batch.as_mut().map(|b| (&mut b.find, &mut b.with)).unzip();
        [p, b, c, self.naming.as_mut().map(|n| &mut n.1), self.rename.as_mut().map(|r| &mut r.1), self.read.find.as_mut(), Some(&mut self.query)].into_iter().flatten().find(|e| *e as *const Edit as usize == who)
    }
    fn mark_to(&mut self, x: f32, both: bool) {
        let Some(who) = self.writing else { return };
        let Some(g) = self.g.take() else { return };
        let at = g.wrote.borrow().iter().find(|w| w.3 == who).copied();
        if let (Some((r, shift, f, _)), Some(e)) = (at, self.field_of(who)) {
            let far = |n: usize| g.width(&e.s[..n].iter().collect::<String>(), f);
            let x = x - r.x + shift;
            let (mut lo, mut hi) = (0, e.s.len());
            while lo < hi { let m = (lo + hi).div_ceil(2); if far(m) <= x { lo = m } else { hi = m - 1 } }
            if lo < e.s.len() && x - far(lo) > (far(lo + 1) - far(lo)) / 2.0 { lo += 1 }
            e.at = lo;
            if both { e.from = lo }
        }
        self.g = Some(g);
    }
    /// The next part of the window: the bar, the side, the files, the other files, the preview, and what lies below.
    fn region(&mut self, back: bool) {
        let (sheet, there) = (self.area, self.other.as_ref().map(|o| o.area).unwrap_or_default());
        let (l, r) = if self.left { (sheet, there) } else { (there, sheet) };
        let v = self.walk();
        let of = |r: &Rect| v.iter().copied().find(|&i| { let h = self.hot[i].r; r.has(h.x + h.w / 2.0, h.y + h.h / 2.0) });
        let all: Vec<Rect> = [rect(0.0, 0.0, 1e5, self.widths.bar), self.side_at, l, r, self.pane_at, rect(0.0, sheet.bottom().max(self.pane_at.bottom()) + 1.0, 1e5, 1e5)].into_iter().filter(|r| r.w > 1.0 && r.h > 1.0 && (*r == sheet || *r == there || of(r).is_some())).collect();
        if all.is_empty() { return; }
        let now = match self.focused() { Some(i) => { let h = self.hot[i].r; all.iter().position(|r| r.has(h.x + h.w / 2.0, h.y + h.h / 2.0)) } None if self.field => Some(0), None if self.peeking => all.iter().position(|r| *r == self.pane_at), None => all.iter().position(|r| *r == sheet) }.unwrap_or(0);
        let to = all[(now + if back { all.len() - 1 } else { 1 }) % all.len()];
        let first = of(&to);
        self.leave_bar();
        (self.focus, self.peeking) = (None, to == self.pane_at && self.setting.is_none());
        if to == there { self.flip() }
        if to == sheet || to == there { if self.cur.is_none() { self.cur = (0..self.rows().len()).find(|&i| !self.folded(i)); } self.reveal = true; }
        else if let Some(i) = first { let h = &self.hot[i]; self.focus = Some((h.act.clone(), h.r.x, h.r.y)); }
    }
    /// The preview comes and goes. Order, choice and place in the list stay.
    pub fn pane_on(&mut self) {
        let v = if self.shape == View::Preview { View::List } else { View::Preview };
        (self.setting, self.big, self.reveal) = (None, false, true);
        self.shape_to(v);
        self.prefs.shape = v;
        self.prefs.save();
    }
    /// The next name that begins with these letters, for a list that is jumped in. The same letter again goes to the one after.
    fn leap_to(&mut self, c: char) {
        if self.leap.1.elapsed().as_millis() > 900 { self.leap.0.clear() }
        self.leap.1 = Instant::now();
        self.leap.0.extend(c.to_lowercase());
        let w = self.leap.0.clone();
        let one = w.chars().next().filter(|f| w.chars().all(|c| c == *f));
        let n = self.rows().len();
        let from = self.cur.map_or(0, |c| if one.is_some() { c + 1 } else { c });
        let find = |a: &App, w: &str| (0..n).map(|i| (from + i) % n).find(|&i| !a.folded(i) && a.rows()[i].name.to_lowercase().starts_with(w));
        match find(self, &w).or_else(|| find(self, one?.encode_utf8(&mut [0; 4]))) { Some(i) => self.pick(i, false, false), None => self.say(&format!("No name here begins with “{w}”")) }
    }
    /// Everything the box that is being drawn touches, also what has moved out of sight meanwhile.
    fn banded(&mut self) {
        let (Some((bx, by)), (x, y)) = (self.band, self.mouse) else { return };
        let r = rect(bx.min(x), by.min(y), (bx - x).abs(), (by - y).abs());
        let meets = |h: &Rect, r: &Rect| h.w > 0.0 && h.h > 0.0 && h.x < r.right() && h.right() > r.x && h.y < r.bottom() && h.bottom() > r.y;
        let new: std::collections::BTreeSet<usize> = if self.spots.len() == self.rows().len() {
            let r = rect(r.x - self.rows_at.x, r.y - self.rows_at.y + self.scroll.x, r.w, r.h);
            (0..self.spots.len()).filter(|&i| meets(&self.spots[i], &r)).collect()
        } else { let area = self.area; self.hot.iter().filter_map(|h| match h.act { Act::Item(i) if area.has(h.r.x + h.r.w / 2.0, h.r.y + h.r.h / 2.0) && meets(&h.r, &r) => Some(i), _ => None }).collect() };
        self.sel = new.symmetric_difference(&self.band_was).copied().collect();
        self.cur = self.sel.first().copied();
        self.meant = true;
    }
    /// What goes on while a button is held or was just let go: a box that reaches the edge moves the list along, and a
    /// name that was clicked again gets changed.
    pub fn held_on(&mut self, dt: f32) -> bool {
        if let (Some(b), (_, y)) = (self.band, self.mouse) {
            let r = self.rows_at;
            let by = if y > r.bottom() - 14.0 { y - r.bottom() + 14.0 } else if y < r.y + 4.0 && y < b.1 { y - r.y - 4.0 } else { 0.0 };
            let to = (self.scroll.x + by.clamp(-90.0, 90.0) * dt * 12.0).clamp(0.0, self.room);
            if by != 0.0 && to != self.scroll.x { self.band = Some((b.0, b.1 - (to - self.scroll.x))); self.scroll = Spring::at(to); self.banded(); return true; }
        }
        if let Some((t, p)) = self.slow.clone() {
            let wait = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() } + 60;
            let gone = t.elapsed().as_millis() as u32;
            if gone < wait { self.soon(wait - gone + 5) } else { self.slow = None; if self.panel.is_none() && self.active && self.chosen() == [p] { self.run("rename"); return true; } }
        }
        false
    }
    /// Whether the pointer is on the name of this one, not on its picture or beside it.
    fn on_name(&self, i: usize, x: f32, y: f32) -> bool {
        let Some(h) = self.hot.iter().rev().find(|h| h.act == Act::Item(i) && h.r.has(x, y)) else { return false };
        if self.sheet() != Sheet::Rows || self.per_row > 1 { return y > h.r.bottom() - 32.0; }
        let from = h.r.x + (h.r.h * 0.65).clamp(17.0, 40.0) + 16.0;
        x > from && x < from + 12.0 + self.rows().get(i).zip(self.g.as_ref()).map_or(0.0, |(r, g)| g.width(&r.name, Font::Text))
    }
    /// The controls the keyboard can walk to, in the order they were drawn.
    fn walk(&self) -> Vec<usize> { (self.hot_from.min(self.hot.len())..self.hot.len()).filter(|&i| { let h = &self.hot[i]; h.r.w > 1.0 && h.r.h > 1.0 && !matches!(h.act, Act::Item(_) | Act::Drag | Act::Take(_) | Act::Nothing | Act::Grip(_) | Act::Pan | Act::Peek(Peek::Text | Peek::Side) | Act::Panel(panel::On::Shade | panel::On::Body)) }).collect() }
    /// Which one the keyboard is on.
    pub fn focused(&self) -> Option<usize> {
        let (act, x, y) = self.focus.as_ref()?;
        self.walk().into_iter().filter(|&i| self.hot[i].act == *act || matches!((&self.hot[i].act, act), (Act::Slide(a, ..), Act::Slide(b, ..)) if a == b)).min_by(|&a, &b| { let d = |i: usize| (self.hot[i].r.x - x).abs() + (self.hot[i].r.y - y).abs(); d(a).total_cmp(&d(b)) })
    }
    pub fn step_focus(&mut self, back: bool) {
        let v = self.walk();
        if v.is_empty() { return; }
        let at = self.focused().and_then(|i| v.iter().position(|x| *x == i));
        // More of the page is still to come below or above: it is turned first, for only what is in sight can be reached.
        if let (Some(i), true) = (at, self.setting.is_some() && self.pane_at.w > 0.0) {
            let (r, p) = (self.hot[v[i]].r, self.pane_at);
            let last = if back { r.y > p.y + 100.0 && v[..i].iter().all(|x| self.hot[*x].r.y < p.y + 100.0) && self.pane.to > 1.0 } else { i + 1 == v.len() && self.pane.to < self.pane_room - 1.0 };
            if last && r.x >= p.x { self.pane.to = (self.pane.to + if back { -0.5 } else { 0.5 } * p.h).clamp(0.0, self.pane_room); return; }
        }
        let to = match at { Some(i) => (i + if back { v.len() - 1 } else { 1 }) % v.len(), None => if back { v.len() - 1 } else { 0 } };
        let h = &self.hot[v[to]];
        self.focus = Some((h.act.clone(), h.r.x, h.r.y));
        // In the settings the page goes along.
        if self.setting.is_some() && self.pane_at.w > 0.0 { let (r, p) = (h.r, self.pane_at); if r.x >= p.x { if r.bottom() > p.bottom() - 70.0 { self.pane.to += r.bottom() - p.bottom() + 130.0 } else if r.y < p.y + 150.0 && r.y > p.y + 90.0 && back { self.pane.to -= p.y + 210.0 - r.y } } }
    }
    /// Keys for the control the keyboard is on. `None`: not one of its keys.
    fn focus_key(&mut self, k: u16, shift: bool) -> Option<After> {
        let h = self.hot[self.focused()?].clone();
        match (k, &h.act) {
            (0x1B, _) => { self.focus = None; Some(After::None) }
            (0x25 | 0x27, Act::Slide(key, lo, hi, ..)) => { let v = self.slider_at(key).map_or(*lo, |v| v as f32) + (hi - lo) / 20.0 * if k == 0x25 { -1.0 } else { 1.0 }; self.set(key, &format!("{:.0}", v.clamp(lo.min(*hi), hi.max(*lo))), true); Some(After::None) }
            (0x0D | 0x20, _) => { self.ate = k == 0x20; self.mouse = (h.r.x + h.r.w / 2.0, h.r.y + h.r.h / 2.0); (self.focus, self.stirred) = (Some((h.act.clone(), h.r.x, h.r.y)), false); Some(self.act(h.act, false, shift)) }
            _ => None,
        }
    }
    pub fn key(&mut self, k: u16, ctrl: bool, shift: bool, alt: bool) -> After {
        // A key that is only held together with others is nothing yet.
        if matches!(k, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) { return After::None; }
        (self.ate, self.slow) = (false, None);
        if let Some(id) = self.binding { if k == 0x1B { self.binding = None } else if let Some(key) = cmds::chord(k, ctrl, shift, alt) { self.binding = None; self.bind(id, key) } else { self.say("Use it together with Ctrl or Alt, or take one of the F keys") } return After::None; }
        if matches!(self.panel, Some(Panel::Sheet(_) | Panel::Ask(_))) {
            if k == 0x09 { self.step_focus(shift); return After::None; }
            if let Some(r) = self.focus_key(k, shift).filter(|_| self.focus.is_some() || k != 0x1B) { return r; }
        }
        if let Some(r) = self.panel_key(k, ctrl, shift, alt) { self.focus = None; return r; }
        if self.batch.is_some() {
            if k == 0x09 {
                // The two fields come first, then the buttons.
                if self.focus.is_none() { let second = self.batch.as_ref().is_some_and(|b| b.second); self.focus = self.hot.iter().find(|h| h.act == Act::BatchField(second)).map(|h| (h.act.clone(), h.r.x, h.r.y)); }
                self.step_focus(shift);
                if let (Some((Act::BatchField(s), ..)), Some(b)) = (&self.focus, &mut self.batch) { b.second = *s; self.focus = None; }
                return After::None;
            }
            if self.focus.is_some() { if let Some(r) = self.focus_key(k, shift) { return r; } }
        }
        if let Some(b) = &mut self.batch {
            match k { 0x0D => return self.act(Act::Batch(true), false, false), 0x1B => self.batch = None, _ => { if b.second { &mut b.with } else { &mut b.find }.key(k, ctrl, shift); } }
            return After::None;
        }
        if let Some((_, e)) = &mut self.naming {
            match k { 0x0D | 0x09 => self.name_done(), 0x1B => self.naming = None, _ => { e.key(k, ctrl, shift); } }
            return After::None;
        }
        if k == 0x75 && !ctrl && !alt && cmds::by_key(&self.prefs, if shift { "Shift+F6" } else { "F6" }).is_none() { if self.name_ready() { self.region(shift) } return After::None; }
        if self.setting.is_some() { match k {
            0x09 => { self.step_focus(shift); return After::None }
            _ if self.focus.is_some() && matches!(k, 0x1B | 0x0D | 0x20 | 0x25 | 0x27) => if let Some(r) = self.focus_key(k, shift) { return r },
            0x1B => { self.setup(None); return After::None }
            0x28 | 0x26 if !ctrl => { self.pane.to += if k == 0x28 { 70.0 } else { -70.0 }; return After::None }
            0x21 | 0x22 => { self.pane.to += if k == 0x22 { 420.0 } else { -420.0 }; return After::None }
            0x0D | 0x08 => return After::None,
            // Taking back means the settings here, never a file nobody sees.
            0x5A if ctrl => { let n = self.undo.borrow().last().filter(|u| matches!(u.1, Done::Coll(..))).map(|u| u.0); if n.is_some() { self.undo_last(n) } else { self.say("Close the settings to undo what was done with files") } return After::None }
            _ => {}
        }
            // Nothing behind the settings is meant now: only what is about the window itself.
            if let Some(id) = cmds::chord(k, ctrl, shift, alt).and_then(|c| cmds::by_key(&self.prefs, &c)) { if cmds::cmd(id).is_some_and(|c| matches!(c.part, 1 | 5)) && id != "up" || matches!(id, "box" | "bar" | "find" | "inside" | "settings" | "keys" | "tour" | "save-settings" | "load-settings" | "asked") { return if id == "settings" { self.setup(None); After::None } else { self.run(id) }; } return After::None; }
        }
        if let Some((p, e)) = &mut self.rename {
            match k {
                0x0D => { self.name_ready(); }
                0x1B => self.rename = None,
                // On to the next one, with this name kept.
                0x09 => {
                    let p = p.clone();
                    let at = self.rows().iter().position(|r| r.path == p);
                    if !self.name_ready() || self.panel.is_some() { return After::None; }
                    let to = at.and_then(|i| { let mut v: Box<dyn Iterator<Item = usize>> = if shift { Box::new((0..i).rev()) } else { Box::new(i + 1..self.rows().len()) }; v.find(|&i| !self.folded(i)) });
                    if let Some((i, q)) = to.and_then(|i| Some((i, self.rows().get(i)?.path.clone()))).filter(|(_, q)| !cmds::unreal(q) && q.parent().is_some()) { self.pick(i, false, false); self.start_rename(&q); }
                }
                _ => { e.key(k, ctrl, shift); }
            }
            return After::None;
        }
        if self.focus.is_some() { if let Some(r) = self.focus_key(k, shift) { return r; } }
        if k == 0x09 && (ctrl || self.other.is_none()) { self.step_focus(shift); return After::None; }
        if !alt && self.read_key(k, ctrl, shift) { return After::None; }
        let n = self.rows().len();
        let typing = !self.query.s.is_empty() || self.field;
        // Text keys win while there is text, except the ones that move through the results. What a text field and the files have
        // in common is about the text, until somebody has chosen among the results.
        let text = !shared(k, ctrl) || !self.meant || self.query.at != self.query.from;
        if typing && !alt && text && !(matches!(k, 0x24 | 0x23) && self.query.s.is_empty()) {
            let before = self.query.text();
            if self.query.key(k, ctrl, shift) { if self.query.text() != before { self.asks() } return After::None; }
        }
        if typing && self.hits.is_none() && matches!(k, 0x26 | 0x28) { self.leave_bar() }
        // Larger, smaller, and as it was.
        if ctrl && !alt && matches!(k, 0x30 | 0x60 | 0xBB | 0x6B | 0xBD | 0x6D) {
            const Z: [f32; 10] = [70.0, 80.0, 90.0, 100.0, 110.0, 125.0, 140.0, 150.0, 175.0, 200.0];
            let z = self.prefs.zoom;
            let to = match k { 0x30 | 0x60 => 100.0, 0xBB | 0x6B => Z.into_iter().find(|x| *x > z + 1.0).unwrap_or(200.0), _ => Z.into_iter().rev().find(|x| *x < z - 1.0).unwrap_or(70.0) };
            self.set("zoom", &to.to_string(), true);
            self.say(&format!("Everything at {to} %"));
            return After::None;
        }
        if self.picking { match k { 0x1B => { self.picking = false; return After::None } 0x31..=0x38 => { self.view_to(View::ALL[(k - 0x31) as usize]); return After::None } _ if ctrl || alt => {} _ => return After::None } }
        if let Some(id) = cmds::chord(k, ctrl, shift, alt).and_then(|c| cmds::by_key(&self.prefs, &c)) {
            // While the best result stands there by itself, these are about the writing.
            if matches!(id, "cut" | "delete") && !self.query.s.is_empty() && !self.meant { return After::None; }
            return self.run(id);
        }
        if alt { return After::None; }
        let per = self.per_row.max(1);
        // With Ctrl only the outline moves, and what is chosen stays.
        let pick = |a: &mut App, i: usize| if ctrl && !shift { (a.cur, a.reveal, a.meant) = (Some(i), true, true); a.see() } else { a.pick(i, ctrl, shift) };
        let step = |a: &mut App, d: isize| {
            if a.place == Place::Home && a.hits.is_none() {
                let at = a.cur.and_then(|c| a.fit.iter().position(|&i| i == c));
                if let Some(&i) = a.fit.get(at.map_or(0, |p| (p as isize + d).clamp(0, a.fit.len() as isize - 1) as usize)) { pick(a, i) }
                return;
            } let c = match a.cur { Some(c) => (c as isize + d).clamp(0, n as isize - 1), None => 0 };
            // Past what is folded up under its heading.
            let (mut c, by) = (c, d.signum());
            let shut = |c: isize| a.spots.get(c as usize).is_some_and(|s| s.h <= 0.0) && a.spots.len() == n;
            while shut(c) && (0..n as isize).contains(&(c + by)) && by != 0 { c += by }
            if n > 0 && !shut(c) { pick(a, c as usize) } };
        match k {
            0x28 | 0x26 if self.spots.len() == n && n > 0 && self.cur.is_some_and(|c| c < n) && matches!(self.sheet(), Sheet::Time | Sheet::Board) => { let i = beside(&self.spots, self.cur.unwrap(), k == 0x28); pick(self, i) }
            0x28 => step(self, per as isize),
            0x26 => step(self, -(per as isize)),
            0x09 if self.other.is_some() => self.flip(),
            0x0D if ctrl => return match self.cur { Some(c) => self.own(c), None => After::New(self.place.clone(), None) },
            0x25 if per > 1 => step(self, -1),
            0x27 if per > 1 => step(self, 1),
            0x21 | 0x22 => { let h = self.spots.first().map_or(self.prefs.rows, |r| r.h).max(8.0); let d = ((self.page / h) as isize).max(1) * per as isize; step(self, if k == 0x21 { -d } else { d }) }
            0x24 | 0x23 if self.place == Place::Home && self.hits.is_none() => step(self, if k == 0x24 { -9999 } else { 9999 }),
            0x24 | 0x23 if n > 0 => { let i = if k == 0x24 { (0..n).find(|&i| !self.folded(i)) } else { (0..n).rev().find(|&i| !self.folded(i)) }; if let Some(i) = i { pick(self, i) } }
            0x20 if ctrl => if let Some(c) = self.cur { (self.ate, self.meant) = (true, true); if !self.sel.remove(&c) { self.sel.insert(c); } self.anchor = c },
            // As large, and as many side by side, as Explorer shows them with these.
            0x31..=0x36 if ctrl && shift => self.sized(k - 0x31),
            0x0D => { let q = self.query.text();
                if let (Some(s), false) = (cmds::of_windows(&q), self.meant) { self.query = Edit::default(); self.field = false; self.asks(); return After::Windows(s); }
                if let Some(p) = paths::read(&q) { self.ask_where(q.clone(), &q, p) }
                // The results on screen still belong to the letters before. In a moment they are right.
                else if let (true, Place::Dir(d)) = (q.starts_with("..") || q.starts_with(".\\"), &self.place) { if let Ok(p) = std::path::absolute(d.join(q.trim())) { let t = p.to_string_lossy().into_owned(); self.ask_where(q.clone(), &t, p) } }
                else if !q.trim().is_empty() && self.answered != q {}
                else if let Some(it) = self.cur.and_then(|c| self.rows().get(c)).cloned() {
                    // A name that came up by itself may not start a program at the first touch.
                    if self.hits.is_some() && !self.meant && !it.dir && tide_core::kind::starts(&it.name) && self.sure.as_ref() != Some(&it.path) { self.say(&format!("Press Enter again to start {}", it.name)); self.sure = Some(it.path); }
                    else { self.sure = None; self.open_at(self.cur.unwrap()) }
                } }
            0x1B => if self.big { self.big = false } else if typing { self.query = Edit::default(); self.field = false; self.asks() } else { self.sel.clear(); self.cur = None; self.see() },
            // Where one came from, and from the first folder on to the one above.
            0x08 => return if self.back.is_empty() { self.up(); After::None } else { self.act(Act::Back, false, false) },
            0x5D => return self.context_key(),
            0x79 if shift => return self.context_key(),
            0x41 if ctrl && !self.unseen => { self.sel = if self.place == Place::Home && self.hits.is_none() { self.fit.iter().copied().collect() } else { (0..n).collect() }; self.unfolded(); self.meant = true; if self.cur.is_none() { self.cur = self.sel.first().copied() } }
            _ => {}
        }
        After::None
    }
    pub fn char(&mut self, c: char) {
        if c.is_control() || self.picking || c == ' ' && std::mem::take(&mut self.ate) { return; }
        if self.binding.is_some() || self.panel_char(c) { return; }
        if let Some(b) = &mut self.batch { if b.second { &mut b.with } else { &mut b.find }.put(&c.to_string()); return; }
        if let Some((_, e)) = &mut self.naming { e.put(&c.to_string()); return; }
        if let Some((_, e)) = &mut self.rename { e.put(&c.to_string()); return; }
        if self.setting.is_some() && c == ' ' { return; }
        if self.setting.is_none() && self.finding() { if let Some(e) = &mut self.read.find { e.put(&c.to_string()); return; } }
        self.focus = None;
        // Writing is searching, whatever was open.
        self.setting = None;
        if c == ' ' && self.query.s.is_empty() { if self.cur.is_some() { self.big = !self.big } return; }
        self.big = false;
        if self.prefs.leap && !self.field && self.query.s.is_empty() && self.place != Place::Home { return self.leap_to(c); }
        self.query.put(&c.to_string());
        self.asks();
    }
    /// Letters beyond the first 65,536 arrive in two messages.
    pub fn surrogate(&mut self, u: u16) -> Option<char> {
        if (0xd800..0xdc00).contains(&u) { self.half = Some(u); return None; }
        match self.half.take() { Some(h) => char::decode_utf16([h, u]).next()?.ok(), None => char::from_u32(u as u32) }
    }
    pub fn pressed(&mut self, x: f32, y: f32, ctrl: bool, shift: bool) {
        self.mouse = (x, y);
        (self.focus, self.pressed_at, self.binding, self.slow) = (None, Instant::now(), None, None);
        if self.caret(x, y, false) { return; }
        // A name that can't be the one that was written stays to be changed.
        if !self.name_ready() || self.panel.is_some() && self.rename.is_some() { return; }
        if self.panel.is_some() { self.press = self.hit(x, y).map(|a| (x, y, a, false)); if let Some((_, _, Act::Pan, _)) = self.press { self.pull = (self.near.1, self.near.2, 0.0) } return; }
        self.peeking = self.look_at.has(x, y) && self.batch.is_none();
        if self.beyond(x, y) { self.flip(); }
        let h = self.hit(x, y);
        self.aimed = if let Some(Act::Item(i)) = h { self.rows().get(i).map(|r| r.path.clone()) } else { None };
        if self.naming.is_some() { self.name_done(); }
        match h {
            Some(Act::Item(i)) => {
                self.leave_bar();
                let held = self.sel.contains(&i);
                // Pressing on one of several must not drop the others: they may be about to be dragged.
                if !(held && self.sel.len() > 1) || ctrl || shift { self.pick(i, ctrl, shift); }
                self.press = Some((x, y, Act::Item(i), held && !ctrl && !shift));
            }
            Some(Act::Peek(Peek::Text)) => { self.read_down(x, y); self.press = Some((x, y, Act::Peek(Peek::Text), false)); }
            Some(a) => { match &a { Act::Grip(g) => self.grab(*g, x), Act::Pan => self.pull = (self.near.1, self.near.2, 0.0), _ => {} } self.press = Some((x, y, a.clone(), false)); if matches!(a, Act::Slide(..)) { self.slide(&a, x, false); } }
            // A gap between the pieces of the settings is not a place to choose from.
            None if self.setting.is_some() && self.pane_at.has(x, y) || self.batch.is_some() => {}
            None => { self.leave_bar(); if !ctrl { self.sel.clear(); self.cur = None; self.see(); } self.band_was = self.sel.clone(); self.band = Some((x, y)); self.press = Some((x, y, Act::Big, false)); }
        }
    }
    fn slide(&mut self, a: &Act, x: f32, keep: bool) { if let Act::Slide(k, lo, hi, x0, w) = a { let v = lo + ((x - x0) / w.max(1.0)).clamp(0.0, 1.0) * (hi - lo); self.set(k, &format!("{v:.0}"), keep); } }
    /// Moves a line between two pieces along with the pointer.
    fn tug(&mut self, g: Grip, x: f32, keep: bool) { let (was, from, by) = self.pull; self.set(g.key(), &format!("{:.4}", was + (x - from) * by), keep); }
    pub fn moved(&mut self, x: f32, y: f32) -> After {
        if self.mouse != (x, y) { (self.idle, self.stirred) = (Instant::now(), true); }
        self.mouse = (x, y);
        if self.writing.is_some() { self.mark_to(x, false); return After::None; }
        let Some((px, py, act, _)) = self.press.clone() else { return After::None };
        match &act {
            Act::Grip(g) => { self.tug(*g, x, false); return After::None }
            Act::Slide(..) => { self.slide(&act, x, false); return After::None }
            Act::Peek(Peek::Text) => { self.read_drag(x, y); return After::None }
            Act::Pan => { let (r, k) = (self.look_at, self.near.0); self.near.1 = (self.pull.0 - (x - px) / (r.w * k).max(1.0)).clamp(0.0, 1.0); self.near.2 = (self.pull.1 - (y - py) / (r.h * k).max(1.0)).clamp(0.0, 1.0); return After::None }
            _ => {}
        }
        if self.band.is_some() { self.banded(); return After::None; }
        if (x - px).hypot(y - py) < 5.0 { return After::None; }
        match act {
            // What lies in the Recycle Bin is put back, not dragged out.
            Act::Item(_) if self.in_bin() => After::None,
            Act::Item(_) => { self.press = None; After::Drag(self.chosen()) }
            Act::Go(Place::Dir(p)) if self.lifted.is_some() || self.pin_spots.iter().any(|s| s.1 == p && s.0.has(px, py)) => { self.lift(p, y); After::None }
            Act::Take(_) if self.in_bin() => After::None,
            Act::Reach(p) | Act::Take(p) => { self.press = None; After::Drag(vec![p]) }
            Act::StashItem(_) => { self.press = None; After::Drag(self.stash.borrow().clone()) }
            Act::Drag if !self.stash.borrow().is_empty() && py > self.widths.bar => { self.press = None; After::Drag(self.stash.borrow().clone()) }
            _ => After::None,
        }
    }
    /// With the right button something is dragged, too, and then Windows asks what to do with it where it is let go.
    pub fn moved_right(&mut self, x: f32, y: f32) -> After {
        let Some((px, py)) = self.right else { return After::None };
        if (x - px).hypot(y - py) < 5.0 || self.panel.is_some() || self.in_bin() || !self.name_ready() { return After::None; }
        self.right = None;
        if self.beyond(px, py) { self.flip(); }
        let Some(Act::Item(i)) = self.hit(px, py) else { return After::None };
        if !self.sel.contains(&i) { self.pick(i, false, false) }
        After::Drag(self.chosen())
    }
    pub fn released(&mut self, x: f32, y: f32, ctrl: bool, shift: bool) -> After {
        let was = self.press.take();
        if self.writing.take().is_some() { return After::None; }
        if self.lifted.take().is_some() { self.prefs.save(); return After::None; }
        if self.band.take().is_some() { self.see(); return After::None; }
        match was {
            Some((_, _, Act::Item(i), true)) if self.sel.len() > 1 && self.still_there(i) => { self.pick(i, false, false); After::None }
            Some((_, _, Act::Item(i), _)) if self.prefs.single && !ctrl && !shift && self.sel.len() == 1 && self.hit(x, y) == Some(Act::Item(i)) && self.still_there(i) => { self.open_at(i); After::None }
            // On a name that was chosen already. The first click on a window only brings it to the front.
            Some((_, _, Act::Item(i), true)) if !self.prefs.single && !ctrl && !shift && self.woke.elapsed().as_millis() > 500 && self.hit(x, y) == Some(Act::Item(i)) && self.on_name(i, x, y) && self.still_there(i) => { self.slow = self.rows().get(i).map(|r| (Instant::now(), r.path.clone())); After::None }
            Some((_, _, Act::Item(_), _)) | None => After::None,
            Some((_, _, Act::Grip(g), _)) => { self.tug(g, x, true); After::None }
            Some((_, _, a @ Act::Slide(..), _)) => { self.slide(&a, x, true); After::None }
            Some((_, _, Act::Peek(Peek::Text), _)) => { self.read_up(); After::None }
            Some((_, _, a, _)) => if self.hit(x, y) == Some(a.clone()) { self.act(a, ctrl, shift) } else { After::None },
        }
    }
    pub fn context(&mut self, x: f32, y: f32) -> After {
        self.mouse = (x, y);
        if !self.name_ready() { return After::None; }
        if self.panel.is_some() {
            // Beside a menu it asks for another one, as everywhere in Windows.
            let again = matches!(self.panel, Some(Panel::Menu(_))) && self.hit(x, y) == Some(Act::Panel(panel::On::Shade));
            if again { self.panel = None; self.hot.truncate(self.hot_from); self.hot_from = 0 } else { return if self.hit(x, y) == Some(Act::Panel(panel::On::Shade)) { self.shut() } else { After::None } }
        }
        if self.beyond(x, y) { self.flip(); }
        match self.hit(x, y) {
            Some(Act::Item(i)) => { if !self.sel.contains(&i) { self.pick(i, false, false) } if self.in_bin() { self.bin_menu() } else { let v = self.chosen(); self.files_menu(v) } }
            Some(Act::Back) => self.past(true),
            Some(Act::Forward) => self.past(false),
            Some(Act::Order(_) | Act::Grip(Grip::Wide(_)) | Act::Cmd("columns")) => self.columns_menu(),
            Some(Act::Undo) => self.history(),
            Some(Act::Go(Place::Dir(p))) => { let pinned = self.pin_spots.iter().any(|s| s.1 == p && s.0.has(x, y)); self.place_menu(Place::Dir(p), pinned) }
            Some(Act::Go(p)) => self.place_menu(p, false),
            Some(Act::Reach(p) | Act::Take(p)) => self.files_menu(vec![p]),
            Some(Act::StashItem(i)) => self.stash_menu(i),
            Some(Act::Peek(Peek::Text)) => self.words_menu(),
            None if self.batch.is_some() || self.setting.is_some() && self.pane_at.has(x, y) => {}
            None => { self.sel.clear(); self.cur = None; self.see(); if !self.in_bin() { self.here_menu() } }
            _ => {}
        }
        After::None
    }
    /// The same for the keyboard, beside what it is on.
    fn context_key(&mut self) -> After {
        if let Some(i) = self.focused() { let r = self.hot[i].r; return self.context(r.x + r.w / 2.0, r.y + r.h / 2.0); }
        let v = self.chosen();
        let r = self.cur.and_then(|c| self.hot.iter().find(|h| h.act == Act::Item(c))).map(|h| h.r);
        self.mouse = r.map_or((self.area.x + 40.0, self.area.y + 60.0), |r| (r.x + 40.0, r.bottom()));
        if self.in_bin() { self.bin_menu() } else if v.is_empty() { self.here_menu() } else { self.files_menu(v) }
        After::None
    }
    /// The folder that would receive something dropped here, and where to show it.
    pub fn landing(&mut self, x: f32, y: f32) -> Option<(PathBuf, Rect)> {
        if self.beyond(x, y) { return self.over_there(|a| a.lands(x, y)).flatten(); }
        self.lands(x, y)
    }
    fn lands(&self, x: f32, y: f32) -> Option<(PathBuf, Rect)> {
        if self.panel.is_some() || self.in_bin() && self.area.has(x, y) { return None; }
        let h = self.hot.iter().rev().find(|h| h.r.has(x, y));
        match h.map(|h| (&h.act, h.r)) {
            Some((Act::Item(i), r)) => if let Some(it) = self.rows().get(*i) { if it.dir { return Some((it.path.clone(), r)); } },
            Some((Act::Go(Place::Dir(p)), r)) => return Some((p.clone(), r)),
            Some((Act::Go(Place::Bin), r)) => return Some((BIN.into(), r)),
            Some((Act::Reach(p), r)) => return p.parent().map(|d| (d.to_path_buf(), r)),
            Some((Act::Go(Place::Coll(id)), r)) => return Some((format!("{JOIN}{id}").into(), r)),
            Some((Act::Take(_) | Act::Pan | Act::Nothing, _)) => return None,
            Some((Act::Only(Some(p)), r)) => return Some((p.clone(), r)),
            _ => {}
        }
        if self.batch.is_some() || self.setting.is_some() && self.pane_at.has(x, y) { return None; }
        // Only the files themselves stand for the open folder, not everything around them.
        let list = Some(self.area).filter(|r| r.has(x, y))?;
        // Between the files of several folders there is no saying which one is meant.
        if let (Place::Coll(id), None, None) = (&self.place, &self.hits, &self.only) { if self.prefs.coll(id).is_none_or(|c| c.from.len() != 1) { return None; } }
        self.here().map(|d| (d, list))
    }
    pub fn wheel(&mut self, d: f32, ctrl: bool, shift: bool) {
        let (x, y) = self.mouse;
        self.slow = None;
        if self.panel_wheel(d) { return; }
        if self.setting.is_some() && self.pane_at.has(x, y) { self.pane.to -= d * 90.0; return; }
        if self.look_at.has(x, y) {
            self.read_wheel(d, ctrl, shift);
            return;
        }
        if ctrl {
            // Larger or smaller pictures where there are pictures, taller or lower lines elsewhere.
            if self.beyond(x, y) { self.flip(); }
            let (k, v) = if self.sheet() == Sheet::Rows { ("rows", self.prefs.rows + d * 3.0) } else { ("thumb", self.prefs.thumb * 1.12f32.powf(d)) };
            self.set(k, &v.to_string(), true);
            return;
        }
        if self.side_at.has(self.mouse.0, self.mouse.1) { self.side.to = (self.side.to - d * 68.0).clamp(0.0, self.side_room); return; }
        let by = |a: &mut App| a.scroll.to = (a.scroll.to - d * 3.0 * a.prefs.rows.max(30.0)).clamp(0.0, a.room);
        if self.beyond(self.mouse.0, self.mouse.1) { self.over_there(by); } else { by(self) }
    }
}
