//! Tide for people who can't see it: what is on screen now as a list of things with names, for Narrator and others like it.
//! Everything comes from what was drawn last, so nothing can be on screen and missing here. It is only put together once
//! such a program asks for it.
use crate::app::*;
use crate::gfx::{rect, Rect};
use crate::lang::tr;
use crate::look::Peek;
use crate::panel::{On, Panel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use tide_core::dir::size_words;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Tells the window that something was asked for, which it does once nothing else is going on.
pub const DO: u32 = WM_APP + 3;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind { Button, Switch(bool), Slider(f64, f64, f64), Row { on: bool, at: i32, of: i32 }, Words, Edit(String), List, Page(String) }
#[derive(Clone, Debug)]
pub struct Node { pub id: i32, /// See `Mine`.
    pub mine: Mine, pub kind: Kind, pub name: String, pub key: String, pub r: Rect, pub act: Option<Act>, /// The list it is a file of.
    pub list: Option<i32> }
#[derive(Default, Debug)]
pub struct Snap { pub nodes: Vec<Node>, pub focus: Option<i32>, /// Said once when it changes: a message, a question, what a search found.
    pub news: Vec<String> }
/// What somebody asked for through such a program. By the time it is done the screen may show something else, so each
/// wish says what stood there: only when that is still so does anything happen.
pub enum Wish { Press(Act, Mine), Pick(usize, Mine, u8), Slide(&'static str, f64), Write(String), Go(Act, Mine, f32, f32) }
/// The path of a file, or the name of anything else and the question it belongs to.
pub type Mine = String;

thread_local! {
    static WISHES: RefCell<Vec<(isize, Wish)>> = const { RefCell::new(vec![]) };
    static SNAPS: RefCell<Vec<(isize, Rc<Snap>)>> = const { RefCell::new(vec![]) };
    static FRESH: Cell<bool> = const { Cell::new(false) };
}
fn number(s: &str, n: usize) -> i32 { let mut h = 0xcbf29ce484222325u64 ^ n as u64; for b in s.bytes() { h = (h ^ b as u64).wrapping_mul(0x100000001b3); } ((h ^ h >> 32) as i32 & 0x3fff_ffff) | 0x1000_0000 }

impl Snap {
    pub fn of(a: &App) -> Snap {
        let mut s = Snap::default();
        let mut had = std::collections::HashMap::new();
        let mut id = |k: String| { let n = had.entry(k.clone()).or_insert(0usize); *n += 1; number(&k, *n) };
        let from = a.hot_from.min(a.hot.len());
        let body = if from > 0 { a.hot[from..].iter().find(|h| matches!(h.act, Act::Panel(On::Body))).map(|h| h.r) } else { None };
                let mut covered: Vec<Rect> = vec![];
        // Where the list of each side stands, the one in use first.
        let mut lists = [None; 2];
        for h in &a.hot[from..] {
            if h.r.w <= 1.0 || h.r.h <= 1.0 || matches!(h.act, Act::Drag | Act::Take(_) | Act::Nothing | Act::Grip(_) | Act::Pan | Act::Peek(Peek::Text | Peek::Side) | Act::Panel(On::Shade | On::Body)) { continue; }
            let key = match &h.act { Act::Slide(k, ..) => format!("slide {k}"), Act::Set(k, _) if h.role != Role::Button => format!("set {k} {}", h.name), Act::Item(_) => format!("file {}", a.mine(h)), x => format!("{x:?}") };
            let mine = a.mine(h);
            let mut n = Node { id: id(key), mine, kind: Kind::Button, name: h.name.clone(), key: String::new(), r: h.r, act: Some(h.act.clone()), list: None };
            match (&h.act, h.role) {
                (Act::Item(i), _) => {
                    let far = a.far(&h.r);
                    let (rows, sel) = a.side(far);
                    let Some(it) = rows.get(*i) else { continue };
                    let list = *lists[far as usize].get_or_insert_with(|| { s.nodes.push(Node { id: number("list", far as usize), mine: String::new(), kind: Kind::List, name: if far { a.other.as_ref().map_or(String::new(), |o| a.known_as(&o.place)) } else { a.called() }, key: String::new(), r: h.r, act: None, list: None }); s.nodes.len() - 1 });
                    n.name = a.row_words(it);
                    n.kind = Kind::Row { on: sel.contains(i), at: *i as i32 + 1, of: rows.len() as i32 };
                    n.list = Some(s.nodes[list].id);
                    { let r = &mut s.nodes[list].r; let (x, y) = (r.x.min(h.r.x), r.y.min(h.r.y)); *r = rect(x, y, r.right().max(h.r.right()) - x, r.bottom().max(h.r.bottom()) - y); }
                }
                (Act::Slide(k, lo, hi, ..), _) => { let v = a.slider_at(k).unwrap_or(*lo as f64); n.kind = Kind::Slider(*lo as f64, *hi as f64, v); }
                (_, Role::Switch(on)) => n.kind = Kind::Switch(on),
                (_, Role::Text) => n.kind = Kind::Edit(String::new()),
                _ => {}
            }
            if n.name.is_empty() { n.name = tr(crate::view::says(&h.act).0).into_owned(); }
            let k = if matches!(h.act, Act::Setup(Some(_))) && a.setting.is_some() { "" } else { crate::view::says(&h.act).1 };
            if let (Act::Panel(On::Line(i)), Some(Panel::List(l))) = (&h.act, &a.panel) { if let Some(l) = l.line(*i) { if !l.note.is_empty() { n.name = format!("{}, {}", n.name, tr(&l.note)) } if let Some(on) = l.on { n.kind = Kind::Switch(on) } } }
            n.key = if k.is_empty() { String::new() } else { crate::cmds::key_of(&a.prefs, k) };
            if let (Act::Panel(On::Entry(p, i)), Some(Panel::Menu(m))) = (&h.act, &a.panel) { if let Some(e) = m.entry((*p, *i)) { n.key = e.key.clone(); if matches!(e.does, crate::menu::Does::More(_)) { n.name = format!("{}, {}", n.name, tr("opens more")) } } }
            covered.push(h.r);
            s.nodes.push(n);
        }
        if lists[0].is_none() && from == 0 && a.setting.is_none() && a.area.h > 1.0 { s.nodes.push(Node { id: number("list", 0), mine: String::new(), kind: Kind::List, name: a.called(), key: String::new(), r: a.area, act: None, list: None }); }
        if let Some(g) = &a.g { if let Some(w) = &*g.heard.borrow() {
            for (r, t) in &w.edits {
                let name = a.field_name();
                let mut n = Node { id: number("edit", 0), mine: String::new(), kind: Kind::Edit(t.clone()), name, key: String::new(), r: *r, act: None, list: None };
                if from > 0 && body.is_some_and(|b| !b.has(r.x + 2.0, r.y + r.h / 2.0)) { continue; }
                // Only one field is written in at a time, and the button around it leads nowhere else.
                s.nodes.retain(|x| x.id != n.id && !(x.act == Some(Act::Field) && x.r.has(r.x + 2.0, r.y + r.h / 2.0)));
                if let Some(x) = s.nodes.iter_mut().find(|x| matches!(x.kind, Kind::Edit(_)) && x.r.has(r.x + 2.0, r.y + r.h / 2.0)) { x.kind = n.kind.clone(); n.name = x.name.clone(); continue; }
                s.nodes.push(n);
            }
            for (r, t) in &w.words {
                let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                if a.wordy() && from == 0 && a.setting.is_none() && a.look_at.has(x, y) { continue; }
                if t.trim().is_empty() || !t.chars().any(char::is_alphanumeric) || body.is_some_and(|b| !b.has(x, y)) || from > 0 && body.is_none() && a.batch.is_none() { continue; }
                if covered.iter().any(|c| c.has(x, y)) || w.edits.iter().any(|e| e.0.has(x, y)) { continue; }
                s.nodes.push(Node { id: id(format!("words {t}")), mine: String::new(), kind: Kind::Words, name: t.clone(), key: String::new(), r: *r, act: None, list: None });
            }
        } }
        if from == 0 && a.setting.is_none() && a.wordy() && a.look_at.w > 1.0 {
            let mut t = String::new();
            for p in &a.read.paras { if t.len() > 200_000 { break; } t += &p.text; t.push('\n'); }
            s.nodes.push(Node { id: number("page", 0), mine: String::new(), kind: Kind::Page(t), name: tr("Preview").into_owned(), key: String::new(), r: a.look_at, act: None, list: None });
        }
        s.focus = s.on(a);
        if let Some(t) = &a.toast { s.news.push(tr(&t.0).into_owned()) }
        match &a.panel {
            Some(Panel::Ask(q)) => s.news.push(format!("{} {}", tr(&q.title), tr(&q.help)).trim().into()),
            Some(Panel::List(l)) => s.news.push(tr(l.heading()).into_owned()),
            Some(Panel::Menu(m)) => s.news.push(m.about.clone()),
            Some(Panel::Sheet(_)) => if let Some(b) = body { s.news.push(s.nodes.iter().filter(|n| n.kind == Kind::Words && b.has(n.r.x + 1.0, n.r.y + n.r.h / 2.0)).take(3).map(|n| n.name.clone()).collect::<Vec<_>>().join(". ")) },
            None => {}
        }
        if a.hits.is_some() && !a.more && a.panel.is_none() { s.news.push(tr(&match a.rows().len() { 0 => "Nothing in it".into(), 1 => "1 item".to_string(), n => format!("{n} items") }).into_owned()) }
        s
    }
    /// The one the keyboard is on.
    fn on(&self, a: &App) -> Option<i32> {
        let act = |f: &dyn Fn(&Act) -> bool| self.nodes.iter().find(|n| n.act.as_ref().is_some_and(f)).map(|n| n.id);
        let edit = self.nodes.iter().rev().find(|n| matches!(n.kind, Kind::Edit(_)) && n.act.is_none()).or(self.nodes.iter().rev().find(|n| matches!(&n.kind, Kind::Edit(t) if !t.is_empty()))).map(|n| n.id);
        match &a.panel {
            Some(Panel::List(l)) => return act(&|x| *x == Act::Panel(On::Line(l.at))).or(edit),
            Some(Panel::Menu(m)) => return m.at.and_then(|(p, i)| act(&|x| *x == Act::Panel(On::Entry(p, i)))),
            Some(Panel::Ask(q)) => return if q.edit.is_some() { edit } else { act(&|x| *x == Act::Panel(On::Go)) },
            Some(Panel::Sheet(_)) => return a.focused().and_then(|i| { let h = &a.hot[i]; self.nodes.iter().find(|n| n.r == h.r && n.act.as_ref() == Some(&h.act)).map(|n| n.id) }).or(act(&|x| *x == Act::Panel(On::Go))),
            None => {}
        }
        if let Some(i) = a.focused() { let h = &a.hot[i]; return self.nodes.iter().find(|n| n.r == h.r && n.act.as_ref() == Some(&h.act)).map(|n| n.id); }
        if a.rename.is_some() || a.naming.is_some() || a.batch.is_some() || a.finding() { return edit; }
        // What a search found first is where Enter goes, but somebody who writes stays in the field.
        if a.field && a.setting.is_none() && !(a.hits.is_some() && a.meant) { return edit; }
        if let (Some(c), None, false) = (a.cur, a.setting, a.unseen) { if let Some(n) = self.nodes.iter().find(|n| n.act == Some(Act::Item(c)) && n.list == Some(number("list", 0))) { return Some(n.id); } }
        self.nodes.iter().find(|n| n.id == number("list", 0)).map(|n| n.id)
    }
}
impl App {
    /// The name of where it is. Folders and collections keep their own.
    pub fn called(&self) -> String { self.known_as(&self.place) }
    fn known_as(&self, p: &crate::work::Place) -> String { let t = self.title(p); if matches!(p, crate::work::Place::Dir(_) | crate::work::Place::Coll(_)) { t } else { tr(&t).into_owned() } }
    /// Whether something was drawn on the side that is not in use.
    fn far(&self, r: &Rect) -> bool { self.other.as_ref().is_some_and(|o| o.area.has(r.x + r.w / 2.0, r.y + r.h / 2.0)) }
    /// The files of one side, and which of them are chosen.
    fn side(&self, far: bool) -> (&[tide_core::dir::Item], &std::collections::BTreeSet<usize>) {
        match &self.other { Some(o) if far => (o.hits.as_ref().map_or_else(|| if o.place == crate::work::Place::Home { &self.flat[..] } else { &o.items[..] }, |h| &h[..]), &o.sel), _ => (self.rows(), &self.sel) }
    }
    /// See `Mine`. A line break before it stands for the other side.
    fn mine(&self, h: &Hot) -> Mine {
        let Act::Item(i) = h.act else { return self.asked_of(h) };
        let far = self.far(&h.r);
        self.side(far).0.get(i).map_or(String::new(), |r| format!("{}{}", if far { "\n" } else { "" }, r.path.to_string_lossy()))
    }
    /// A file as it is read out: its name, what it is, how large and how old, and what was marked on it.
    pub fn row_words(&self, it: &tide_core::dir::Item) -> String {
        let mut v = vec![it.name.clone()];
        v.push(if it.dir { tr("Folder").into_owned() } else { size_words(it.size) });
        let t = self.ago(it.time);
        if !t.is_empty() { v.push(t) }
        if !it.note.is_empty() { v.push(tr(&it.note).into_owned()) }
        if let Some(m) = self.mark(&it.path) {
            if m.star { v.push(tr("Starred").into_owned()) }
            v.extend(m.tags.iter().cloned());
        }
        v.join(", ")
    }
    pub fn slider_at(&self, k: &str) -> Option<f64> {
        if k == "@seek" { return self.player().map(|p| { let s = p.state(); if s.long > 0.0 { s.at / s.long * 100_000.0 } else { 0.0 } }); }
        if k.starts_with('@') { return crate::set::own_at(&crate::prefs::Own::read(&self.prefs.own), k).map(f64::from); }
        self.prefs.get(k).parse().ok()
    }
    fn field_name(&self) -> String {
        match &self.panel { Some(Panel::Ask(q)) => return format!("{} {}", tr(&q.title), tr(&q.help)).trim().into(), Some(Panel::List(l)) => return tr(l.heading()).into_owned(), _ => {} }
        tr(if self.rename.is_some() { "Rename" } else if self.naming.is_some() { "Another name" } else if self.setting.is_none() && self.finding() { "Find in this file" } else { "Search, or go to a path" }).into_owned()
    }
    /// What can be clicked now: what a question or a list covers can't.
    fn top_most(&self) -> impl Iterator<Item = &Hot> { self.hot[self.hot_from.min(self.hot.len())..].iter() }
    /// Whether it is still on screen and still what it was when somebody heard of it.
    fn same(&self, x: &Act, mine: &str) -> bool {
        match x { Act::Item(i) if self.rows().get(*i).is_none_or(|r| r.path.to_string_lossy() != mine) => false, Act::Item(_) => self.top_most().any(|h| h.act == *x), _ => self.top_most().any(|h| h.act == *x && self.asked_of(h) == mine) }
    }
    /// The name of a control, and what it answers: "Go on" under one question is not the one under the next.
    fn asked_of(&self, h: &Hot) -> Mine {
        match &self.panel { Some(Panel::Ask(q)) => format!("{}\n{}\n{}", h.name, q.title, q.help), Some(Panel::List(l)) => format!("{}\n{}", h.name, l.heading()), Some(Panel::Sheet(_)) => format!("{}\n{}", h.name, self.panel_words()), Some(Panel::Menu(m)) => format!("{}\n{}", h.name, m.about), None => h.name.clone() }
    }
    /// Does what was asked for, as if it had been clicked.
    pub fn wish(&mut self, mut w: Wish) -> After {
        if let Wish::Press(Act::Item(_), p) | Wish::Pick(_, p, _) | Wish::Go(Act::Item(_), p, ..) = &mut w { if let Some(q) = p.strip_prefix('\n').map(String::from) { *p = q; if self.panel.is_none() { self.flip() } } }
        match w {
            Wish::Press(Act::Item(i), p) => if self.same(&Act::Item(i), &p) { self.pick(i, false, false); return self.act(Act::Open, false, false) },
            Wish::Press(x, n) => if self.same(&x, &n) { if let Some(r) = self.hot.iter().rev().find(|h| h.act == x).map(|h| h.r) { self.mouse = (r.x + r.w / 2.0, r.y + r.h / 2.0); if self.far(&r) && self.panel.is_none() { self.flip() } } return self.act(x, false, false) },
            Wish::Pick(i, p, how) => if self.same(&Act::Item(i), &p) { match how { 0 => self.pick(i, false, false), _ => if (how == 1) != self.sel.contains(&i) { self.pick(i, true, false) } } },
            Wish::Slide(k, v) => if self.top_most().any(|h| matches!(h.act, Act::Slide(x, ..) if x == k)) { self.set(k, &format!("{v:.0}"), true) },
            Wish::Write(t) => { if self.panel.is_none() && self.rename.is_none() && self.naming.is_none() && self.batch.is_none() { self.seek(&t) } else { self.key(0x41, true, false, false); for c in t.chars().filter(|c| !c.is_control()) { self.char(c) } } }
            Wish::Go(Act::Item(i), p, ..) => if self.same(&Act::Item(i), &p) { self.pick(i, false, false) },
            Wish::Go(x, n, a, b) => if self.same(&x, &n) { self.focus = Some((x, a, b)) },
        }
        After::None
    }
}

// ---- what Windows wants to know ----
type Snapped = Rc<Snap>;
/// The things on screen as they were drawn last. While the window is busy, as they were before that.
fn snap(hwnd: isize) -> Snapped {
    if !FRESH.get() || !SNAPS.with(|s| s.borrow().iter().any(|x| x.0 == hwnd)) {
        if let Some(n) = crate::reading(hwnd) { let n = Rc::new(n); SNAPS.with(|s| { let mut s = s.borrow_mut(); s.retain(|x| x.0 != hwnd); s.push((hwnd, n.clone())) }); return n; }
    }
    SNAPS.with(|s| s.borrow().iter().find(|x| x.0 == hwnd).map(|x| x.1.clone())).unwrap_or_default()
}
fn gone() -> Error { Error::from_hresult(HRESULT(0x80040201u32 as i32)) }
fn none<T>() -> Result<T> { Err(Error::empty()) }
fn ids(v: &[i32]) -> Result<*mut SAFEARRAY> { unsafe { let a = SafeArrayCreateVector(VT_I4, 0, v.len() as u32); for (n, x) in v.iter().enumerate() { SafeArrayPutElement(a, &(n as i32), x as *const i32 as *const _)?; } Ok(a) } }
fn ask(hwnd: isize, w: Wish) -> Result<()> { WISHES.with(|v| v.borrow_mut().push((hwnd, w))); unsafe { PostMessageW(Some(HWND(hwnd as _)), DO, WPARAM(0), LPARAM(0)) } }
/// What was asked for since the last time.
pub fn wishes(hwnd: isize) -> Vec<Wish> { WISHES.with(|v| { let mut v = v.borrow_mut(); let (a, b) = std::mem::take(&mut *v).into_iter().partition(|x| x.0 == hwnd); *v = b; let a: Vec<(isize, Wish)> = a; a.into_iter().map(|x| x.1).collect() }) }

/// One thing on screen, or with 0 the window itself.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot, IInvokeProvider, IToggleProvider, IRangeValueProvider, IValueProvider, ISelectionItemProvider, ISelectionProvider, IScrollItemProvider)]
struct Thing { hwnd: isize, id: i32 }
impl Thing {
    fn new(hwnd: isize, id: i32) -> IRawElementProviderFragment { Thing { hwnd, id }.into() }
    fn node(&self) -> Result<(Snapped, usize)> { let s = snap(self.hwnd); let i = s.nodes.iter().position(|n| n.id == self.id).ok_or_else(gone)?; Ok((s, i)) }
    fn kind(&self) -> Result<Kind> { let (s, i) = self.node()?; Ok(s.nodes[i].kind.clone()) }
    fn act(&self) -> Result<(Act, Mine)> { let (s, i) = self.node()?; let n = &s.nodes[i]; Ok((n.act.clone().ok_or_else(gone)?, n.mine.clone())) }
    fn pick(&self, how: u8) -> Result<()> { match self.act()? { (Act::Item(i), p) => ask(self.hwnd, Wish::Pick(i, p, how)), (x, n) => ask(self.hwnd, Wish::Press(x, n)) } }
}
impl IRawElementProviderSimple_Impl for Thing_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading) }
    fn GetPatternProvider(&self, p: UIA_PATTERN_ID) -> Result<IUnknown> {
        if self.id == 0 { return none(); }
        let k = self.kind()?;
        let me: IUnknown = self.to_interface();
        let ok = match k {
            Kind::Button => p == UIA_InvokePatternId,
            Kind::Switch(_) => p == UIA_TogglePatternId,
            Kind::Slider(..) => p == UIA_RangeValuePatternId,
            Kind::Row { .. } => p == UIA_InvokePatternId || p == UIA_SelectionItemPatternId || p == UIA_ScrollItemPatternId,
            Kind::Edit(_) | Kind::Page(_) => p == UIA_ValuePatternId,
            Kind::List => p == UIA_SelectionPatternId,
            Kind::Words => false,
        };
        if ok { Ok(me) } else { none() }
    }
    fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        if self.id == 0 { return Ok(if p == UIA_ControlTypePropertyId { VARIANT::from(UIA_WindowControlTypeId.0) } else { VARIANT::default() }); }
        let (s, i) = self.node()?;
        let n = &s.nodes[i];
        #[allow(non_upper_case_globals)]
        Ok(match p {
            UIA_NamePropertyId => VARIANT::from(n.name.as_str()),
            UIA_ControlTypePropertyId => VARIANT::from(match n.kind { Kind::Button => UIA_ButtonControlTypeId, Kind::Switch(_) => UIA_CheckBoxControlTypeId, Kind::Slider(..) => UIA_SliderControlTypeId, Kind::Row { .. } => UIA_ListItemControlTypeId, Kind::Words => UIA_TextControlTypeId, Kind::Edit(_) => UIA_EditControlTypeId, Kind::List => UIA_ListControlTypeId, Kind::Page(_) => UIA_DocumentControlTypeId }.0),
            UIA_AcceleratorKeyPropertyId if !n.key.is_empty() => VARIANT::from(n.key.as_str()),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(s.focus == Some(n.id)),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(!matches!(n.kind, Kind::Words)),
            UIA_IsEnabledPropertyId | UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_IsOffscreenPropertyId => VARIANT::from(false),
            UIA_PositionInSetPropertyId => match n.kind { Kind::Row { at, .. } => VARIANT::from(at), _ => VARIANT::default() },
            UIA_SizeOfSetPropertyId => match n.kind { Kind::Row { of, .. } => VARIANT::from(of), _ => VARIANT::default() },
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { if self.id == 0 { unsafe { UiaHostProviderFromHwnd(HWND(self.hwnd as _)) } } else { none() } }
}
impl IRawElementProviderFragment_Impl for Thing_Impl {
    #[allow(non_upper_case_globals)]
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let s = snap(self.hwnd);
        let to = |n: Option<&Node>| n.map(|n| Thing::new(self.hwnd, n.id)).ok_or_else(Error::empty);
        if self.id == 0 { return match d { NavigateDirection_FirstChild => to(s.nodes.iter().find(|n| n.list.is_none())), NavigateDirection_LastChild => to(s.nodes.iter().rev().find(|n| n.list.is_none())), _ => none() }; }
        let i = s.nodes.iter().position(|n| n.id == self.id).ok_or_else(gone)?;
        let (id, list) = (s.nodes[i].id, s.nodes[i].list);
        match d {
            NavigateDirection_Parent => if list.is_some() { to(s.nodes.iter().find(|n| Some(n.id) == list)) } else { Ok(Thing::new(self.hwnd, 0)) },
            NavigateDirection_NextSibling => to(s.nodes[i + 1..].iter().find(|n| n.list == list)),
            NavigateDirection_PreviousSibling => to(s.nodes[..i].iter().rev().find(|n| n.list == list)),
            NavigateDirection_FirstChild if s.nodes[i].kind == Kind::List => to(s.nodes.iter().find(|n| n.list == Some(id))),
            NavigateDirection_LastChild if s.nodes[i].kind == Kind::List => to(s.nodes.iter().rev().find(|n| n.list == Some(id))),
            _ => none(),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> { if self.id == 0 { none() } else { ids(&[UiaAppendRuntimeId as i32, self.id]) } }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        if self.id == 0 { return Ok(UiaRect::default()); }
        let (s, i) = self.node()?;
        let (r, k) = (s.nodes[i].r, crate::scale(HWND(self.hwnd as _)) as f64);
        let mut p = POINT::default();
        unsafe { let _ = ClientToScreen(HWND(self.hwnd as _), &mut p); }
        Ok(UiaRect { left: p.x as f64 + r.x as f64 * k, top: p.y as f64 + r.y as f64 * k, width: r.w as f64 * k, height: r.h as f64 * k })
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { none() }
    fn SetFocus(&self) -> Result<()> { if self.id == 0 { return Ok(()); } let (s, i) = self.node()?; let n = &s.nodes[i]; match &n.act { Some(x) => ask(self.hwnd, Wish::Go(x.clone(), n.mine.clone(), n.r.x, n.r.y)), None => Ok(()) } }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Thing::new(self.hwnd, 0).cast() }
}
impl IRawElementProviderFragmentRoot_Impl for Thing_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let mut p = POINT::default();
        unsafe { let _ = ClientToScreen(HWND(self.hwnd as _), &mut p); }
        let k = crate::scale(HWND(self.hwnd as _)) as f64;
        let (x, y) = (((x - p.x as f64) / k) as f32, ((y - p.y as f64) / k) as f32);
        let s = snap(self.hwnd);
        // Later things lie on top, and a list only counts where none of its files is.
        s.nodes.iter().rev().filter(|n| n.r.has(x, y)).min_by_key(|n| matches!(n.kind, Kind::List | Kind::Page(_))).map(|n| Thing::new(self.hwnd, n.id)).ok_or_else(Error::empty)
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> { snap(self.hwnd).focus.map(|i| Thing::new(self.hwnd, i)).ok_or_else(Error::empty) }
}
impl IInvokeProvider_Impl for Thing_Impl { fn Invoke(&self) -> Result<()> { let (x, n) = self.act()?; ask(self.hwnd, Wish::Press(x, n)) } }
impl IToggleProvider_Impl for Thing_Impl {
    fn Toggle(&self) -> Result<()> { let (x, n) = self.act()?; ask(self.hwnd, Wish::Press(x, n)) }
    fn ToggleState(&self) -> Result<ToggleState> { Ok(if self.kind()? == Kind::Switch(true) { ToggleState_On } else { ToggleState_Off }) }
}
impl IRangeValueProvider_Impl for Thing_Impl {
    fn SetValue(&self, v: f64) -> Result<()> { match (self.act()?, self.kind()?) { ((Act::Slide(k, ..), _), Kind::Slider(a, b, _)) if v.is_finite() => ask(self.hwnd, Wish::Slide(k, v.clamp(a.min(b), b.max(a)))), _ => Err(gone()) } }
    fn Value(&self) -> Result<f64> { match self.kind()? { Kind::Slider(_, _, v) => Ok(v), _ => Err(gone()) } }
    fn IsReadOnly(&self) -> Result<BOOL> { Ok(false.into()) }
    fn Maximum(&self) -> Result<f64> { match self.kind()? { Kind::Slider(_, b, _) => Ok(b), _ => Err(gone()) } }
    fn Minimum(&self) -> Result<f64> { match self.kind()? { Kind::Slider(a, _, _) => Ok(a), _ => Err(gone()) } }
    fn LargeChange(&self) -> Result<f64> { match self.kind()? { Kind::Slider(a, b, _) => Ok((b - a) / 5.0), _ => Err(gone()) } }
    fn SmallChange(&self) -> Result<f64> { match self.kind()? { Kind::Slider(a, b, _) => Ok((b - a) / 20.0), _ => Err(gone()) } }
}
impl IValueProvider_Impl for Thing_Impl {
    fn SetValue(&self, v: &PCWSTR) -> Result<()> { if !matches!(self.kind()?, Kind::Edit(_)) { return Err(E_ACCESSDENIED.into()); } let t = unsafe { v.to_string() }.unwrap_or_default(); ask(self.hwnd, Wish::Write(t.chars().take(4000).collect())) }
    fn Value(&self) -> Result<BSTR> { match self.kind()? { Kind::Edit(t) | Kind::Page(t) => Ok(BSTR::from(t)), _ => Err(gone()) } }
    fn IsReadOnly(&self) -> Result<BOOL> { Ok((!matches!(self.kind()?, Kind::Edit(_))).into()) }
}
impl ISelectionItemProvider_Impl for Thing_Impl {
    fn Select(&self) -> Result<()> { self.pick(0) }
    fn AddToSelection(&self) -> Result<()> { self.pick(1) }
    fn RemoveFromSelection(&self) -> Result<()> { self.pick(2) }
    fn IsSelected(&self) -> Result<BOOL> { Ok(matches!(self.kind()?, Kind::Row { on: true, .. }).into()) }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> { let (s, i) = self.node()?; let l = s.nodes[i].list; s.nodes.iter().find(|n| Some(n.id) == l).map(|n| Thing::new(self.hwnd, n.id)).ok_or_else(Error::empty)?.cast() }
}
impl ISelectionProvider_Impl for Thing_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let s = snap(self.hwnd);
        let v: Vec<IUnknown> = s.nodes.iter().filter(|n| n.list == Some(self.id) && matches!(n.kind, Kind::Row { on: true, .. })).filter_map(|n| Thing::new(self.hwnd, n.id).cast().ok()).collect();
        unsafe { let a = SafeArrayCreateVector(VT_UNKNOWN, 0, v.len() as u32); for (n, x) in v.iter().enumerate() { SafeArrayPutElement(a, &(n as i32), x.as_raw())?; } Ok(a) }
    }
    fn CanSelectMultiple(&self) -> Result<BOOL> { Ok(true.into()) }
    fn IsSelectionRequired(&self) -> Result<BOOL> { Ok(false.into()) }
}
impl IScrollItemProvider_Impl for Thing_Impl { fn ScrollIntoView(&self) -> Result<()> { Ok(()) } }

/// The answer to the question whether there is somebody to talk to.
pub fn answer(hwnd: HWND, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if l.0 as i32 != UiaRootObjectId { return None; }
    let root: IRawElementProviderSimple = Thing::new(hwnd.0 as isize, 0).cast().ok()?;
    Some(unsafe { UiaReturnRawElementProvider(hwnd, w, l, &root) })
}
/// Whether anybody listens at all. Cheap enough for every frame.
pub fn heard() -> bool { unsafe { UiaClientsAreListening().as_bool() } }
#[derive(Default, Clone, PartialEq)]
pub struct Last { focus: Option<i32>, state: Option<Kind>, news: Vec<String>, place: String }
/// Says what is different since the last frame. Called while nothing of the window is lent out, because whoever hears of it
/// asks back at once.
pub fn tell(hwnd: HWND, was: &Last, place: String) -> Last {
    FRESH.set(false);
    let h = hwnd.0 as isize;
    let s = snap(h);
    FRESH.set(true);
    let node = s.focus.and_then(|f| s.nodes.iter().find(|n| n.id == f));
    let now = Last { focus: s.focus, state: node.map(|n| n.kind.clone()), news: s.news.clone(), place };
    let of = |id: i32| Thing::new(h, id).cast::<IRawElementProviderSimple>();
    unsafe {
        if now.place != was.place { if let Ok(r) = of(0) { let _ = UiaRaiseStructureChangedEvent(&r, StructureChangeType_ChildrenInvalidated, std::ptr::null_mut(), 0); } }
        if let (true, Some(f)) = (now.focus != was.focus || now.place != was.place, now.focus) { if let Ok(p) = of(f) { let _ = UiaRaiseAutomationEvent(&p, UIA_AutomationFocusChangedEventId); if matches!(now.state, Some(Kind::Row { on: true, .. })) { let _ = UiaRaiseAutomationEvent(&p, UIA_SelectionItem_ElementSelectedEventId); } } }
        else if let (Some(f), true) = (now.focus, now.state != was.state) { if let Ok(p) = of(f) {
            let changed = |id, a: VARIANT, b: VARIANT| { let _ = UiaRaiseAutomationPropertyChangedEvent(&p, id, &a, &b); };
            match (&was.state, &now.state) {
                (_, Some(Kind::Switch(on))) => changed(UIA_ToggleToggleStatePropertyId, VARIANT::from(!on as i32), VARIANT::from(*on as i32)),
                (Some(Kind::Slider(_, _, a)), Some(Kind::Slider(_, _, b))) => changed(UIA_RangeValueValuePropertyId, VARIANT::from(*a), VARIANT::from(*b)),
                (Some(Kind::Edit(a)), Some(Kind::Edit(b))) => changed(UIA_ValueValuePropertyId, VARIANT::from(a.as_str()), VARIANT::from(b.as_str())),
                (_, Some(Kind::Row { on, .. })) => { let _ = UiaRaiseAutomationEvent(&p, if *on { UIA_SelectionItem_ElementAddedToSelectionEventId } else { UIA_SelectionItem_ElementRemovedFromSelectionEventId }); }
                _ => {}
            }
        } }
        for t in now.news.iter().filter(|t| !t.is_empty() && !was.news.contains(t)) { if let Ok(r) = of(0) { let _ = UiaRaiseNotificationEvent(&r, NotificationKind_ActionCompleted, NotificationProcessing_ImportantMostRecent, &BSTR::from(t.as_str()), &BSTR::from("tide")); } }
    }
    now
}
/// The window is gone, so nobody may ask it anything any more.
pub fn over(hwnd: HWND) { SNAPS.with(|s| s.borrow_mut().retain(|x| x.0 != hwnd.0 as isize)); unsafe { let _ = UiaReturnRawElementProvider(hwnd, WPARAM(0), LPARAM(0), None::<&IRawElementProviderSimple>); } }
