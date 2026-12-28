//! Everything Tide can do, by name, each with the key it goes by. The command box, the hints, the list of keys and a
//! person's own keys all come from this one table.
use crate::app::*;
use crate::look::Seen;
use crate::prefs::{Prefs, Sheet, View};
use crate::set::Sec;
use crate::shell::Op;
use crate::work::{Job, Place};
use std::path::PathBuf;
use tide_core::dir::{self, Sort};
use tide_core::kind::Kind;

pub struct Cmd { pub id: &'static str, pub name: &'static str, pub key: &'static str, pub part: usize }
const fn c(part: usize, id: &'static str, name: &'static str, key: &'static str) -> Cmd { Cmd { id, name, key, part } }
pub const PARTS: [&str; 7] = ["Finding", "Moving around", "Files", "Marks and copying", "Pictures and previews", "Looking", "Tools"];
pub const CMDS: [Cmd; 97] = [
    c(0, "box", "All commands", "Ctrl+Shift+P"), c(0, "bar", "Write in the bar", "Ctrl+L"), c(0, "find", "Find, or find in the preview", "Ctrl+F"), c(0, "inside", "Search inside files", "Ctrl+Shift+F"), c(0, "keep-search", "Keep this search as a collection", "Ctrl+S"), c(0, "asked", "Recent searches", ""),
    c(1, "back", "Back", "Alt+Left"), c(1, "forward", "Forward", "Alt+Right"), c(1, "up", "Up", "Alt+Up"), c(1, "past", "Folders from before", "Alt+Down"), c(1, "home", "Home", "Alt+Home"), c(1, "recent", "Recent folders", "Ctrl+Shift+R"), c(1, "beside", "Folders beside this one", ""), c(1, "new-window", "New window", "Ctrl+N"), c(1, "close", "Close the window", "Ctrl+W"), c(1, "reopen", "Bring back a closed window", "Ctrl+Shift+T"),
    c(1, "landed", "Just landed", ""), c(1, "projects", "Projects", ""), c(1, "starred", "Starred", ""), c(1, "agents", "What agents made today", ""), c(1, "bin", "Recycle Bin", ""), c(1, "large-old", "Large old files", ""),
    c(1, "pin1", "First pinned folder", "Alt+1"), c(1, "pin2", "Second pinned folder", "Alt+2"), c(1, "pin3", "Third pinned folder", "Alt+3"), c(1, "pin4", "Fourth pinned folder", "Alt+4"), c(1, "pin5", "Fifth pinned folder", "Alt+5"), c(1, "pin6", "Sixth pinned folder", "Alt+6"), c(1, "pin7", "Seventh pinned folder", "Alt+7"), c(1, "pin8", "Eighth pinned folder", "Alt+8"), c(1, "pin9", "Ninth pinned folder", "Alt+9"),
    c(2, "rename", "Rename, also many at once", "F2"), c(2, "delete", "To the Recycle Bin", "Delete"), c(2, "open-with", "Open with", ""), c(2, "props", "Properties", "Alt+Enter"), c(2, "undo", "Undo", "Ctrl+Z"), c(2, "redo", "Redo", "Ctrl+Y"), c(2, "done", "What can be undone", "Ctrl+Alt+Z"), c(2, "copy", "Copy", "Ctrl+C"), c(2, "cut", "Cut", "Ctrl+X"), c(2, "paste", "Paste, or go to a copied path", "Ctrl+V"), c(2, "new-folder", "New folder", "Ctrl+Shift+N"), c(2, "gather", "New folder with what is selected", "Ctrl+Shift+G"), c(2, "new-text", "New text file", "Ctrl+Alt+N"), c(2, "twice", "Duplicate", "Ctrl+Shift+D"), c(2, "move-to", "Move to", "Ctrl+M"), c(2, "copy-to", "Copy to", "Ctrl+Shift+M"), c(2, "unpack", "Unpack here", "Ctrl+U"), c(2, "zip", "Put in a zip", "Ctrl+Shift+K"), c(2, "send", "Copy to the other side", ""), c(2, "send-cut", "Move to the other side", ""), c(2, "who", "What holds this file", ""), c(2, "sort-downloads", "Sort Downloads by kind", ""), c(2, "empty-bin", "Empty the Recycle Bin", ""), c(2, "put-back", "Put back from the Recycle Bin", ""),
    c(3, "star", "Star", "Ctrl+B"), c(3, "tag", "Tags", "Ctrl+Shift+L"), c(3, "stash", "Put in the stash", "Ctrl+D"), c(3, "copy-path", "Copy as path", "Ctrl+Shift+C"), c(3, "copy-linux", "Copy the path in Linux style", ""), c(3, "copy-tree", "Copy the folder's layout as text", ""), c(3, "copy-words", "Copy what is in the file", "Ctrl+Alt+C"),
    c(4, "copy-picture", "Copy the picture", "Ctrl+Alt+P"), c(4, "picture-words", "Copy the text in the picture", "Ctrl+Alt+T"), c(4, "turn-right", "Turn to the right", ""), c(4, "turn-left", "Turn to the left", ""), c(4, "convert", "Another size or format", ""), c(4, "play", "Play or pause", "Ctrl+P"), c(4, "plain", "Plain text or set out nicely", ""), c(4, "big", "A large look", ""),
    c(5, "view1", "Preview view", "Ctrl+1"), c(5, "view2", "List view", "Ctrl+2"), c(5, "pane", "Preview on or off", "Alt+P"), c(5, "view3", "Columns view", "Ctrl+3"), c(5, "view4", "Two folders", "Ctrl+4"), c(5, "view5", "Picture wall", "Ctrl+5"), c(5, "view6", "Timeline", "Ctrl+6"), c(5, "view7", "Project board", "Ctrl+7"), c(5, "view8", "Only the bar", "Ctrl+8"), c(5, "grid", "Rows or a grid", "Ctrl+G"), c(5, "reverse", "Turn the order around", ""), c(5, "groups", "Group by", ""), c(5, "columns", "Choose the columns", ""), c(5, "hidden", "Hidden files", "Ctrl+H"), c(5, "refresh", "Read again", "F5"),
    c(6, "terminal", "Terminal here", "Ctrl+Shift+J"), c(6, "editor", "Open in the code editor", "Ctrl+Shift+E"), c(6, "t3", "Open in T3 Code", "Ctrl+J"), c(6, "this-pc", "This PC in Windows Explorer", ""), c(6, "network", "Network in Windows Explorer", ""), c(6, "skip", "Leave this folder out of the search", ""), c(6, "settings", "Settings", "Ctrl+,"), c(6, "keys", "All keys", "F1"), c(6, "tour", "A short tour", ""), c(6, "save-settings", "Keep a copy of the settings", ""), c(6, "load-settings", "Take settings from a file", ""), c(6, "pin", "Pin or unpin this folder", ""),
];
/// Little ones that are on buttons and need no line in a list.
pub const QUIET: [(&str, &str); 6] = [("found-before", "Shift+Enter"), ("found-next", "Enter"), ("found-close", "Esc"), ("page-before", "PageUp"), ("page-next", "PageDown"), ("mute", "")];
/// Keys that always mean the same.
pub const FIXED: [(&str, &str); 14] = [("Any letter", "Search every drive"), ("Enter", "Open"), ("Ctrl+Enter", "Open in a new window"), ("Backspace", "Back"), ("Space", "A large look"), ("Esc", "Leave the search"), ("Tab", "The next button, or the other side"), ("Ctrl+Tab", "The next button with two folders"), ("Tab while renaming", "The next file"), ("F6 and Shift+F6", "The next part of the window"), ("Ctrl+wheel", "Larger or smaller"), ("Ctrl+plus, Ctrl+minus", "Everything larger or smaller"), ("Ctrl+Shift+Z", "Redo"), ("Page keys", "Turn the page of a PDF")];

/// What hands know from Windows Explorer and the browser means the same here, beside the keys above.
pub const ALSO: [(&str, &str); 8] = [("Shift+Delete", "delete"), ("Ctrl+R", "refresh"), ("F3", "find"), ("Ctrl+E", "find"), ("Alt+D", "bar"), ("F4", "recent"), ("Ctrl+T", "new-window"), ("Ctrl+Shift+Z", "redo")];

/// Places that only Windows has, by the names people know them by, as Explorer wants to hear them. Nothing that could start a program.
pub fn of_windows(t: &str) -> Option<String> {
    let t = t.trim();
    let s = match t.to_lowercase().as_str() { "this pc" | "my computer" => "MyComputerFolder", "network" => "NetworkPlacesFolder", "control panel" => "ControlPanelFolder", _ => return t.get(..6).filter(|s| s.eq_ignore_ascii_case("shell:") && t.len() > 6 && t.len() < 90 && t[6..].chars().all(|c| c.is_ascii_alphanumeric() || " :{}-".contains(c))).map(|_| t.into()) };
    Some(format!("shell:{s}"))
}

pub fn cmd(id: &str) -> Option<&'static Cmd> { CMDS.iter().find(|c| c.id == id) }
/// The key a command goes by now.
pub fn key_of(p: &Prefs, id: &str) -> String { p.binds.iter().find(|b| b.0 == id).map(|b| b.1.clone()).or_else(|| cmd(id).map(|c| c.key.into())).or_else(|| QUIET.iter().find(|q| q.0 == id).map(|q| q.1.into())).unwrap_or_default() }
/// What this key means now: a person's own choice before ours, and a key they took away means nothing.
pub fn by_key(p: &Prefs, k: &str) -> Option<&'static str> {
    if let Some(b) = p.binds.iter().find(|b| b.1 == k) { return cmd(&b.0).map(|c| c.id); }
    CMDS.iter().find(|c| c.key == k && !p.binds.iter().any(|b| b.0 == c.id)).map(|c| c.id).or_else(|| ALSO.iter().find(|a| a.0 == k).map(|a| a.1))
}
/// A key as people write it, when it may stand for a command: F-keys, Delete, or something with Ctrl or Alt.
pub fn chord(k: u16, ctrl: bool, shift: bool, alt: bool) -> Option<String> {
    let name = match k {
        0x41..=0x5A | 0x30..=0x39 => (k as u8 as char).to_string(),
        0x60..=0x69 => format!("Num{}", k - 0x60),
        0x70..=0x87 => format!("F{}", k - 0x6F),
        0x25 => "Left".into(), 0x26 => "Up".into(), 0x27 => "Right".into(), 0x28 => "Down".into(), 0x24 => "Home".into(), 0x23 => "End".into(), 0x2D => "Insert".into(), 0x2E => "Delete".into(), 0x08 => "Backspace".into(), 0x21 => "PageUp".into(), 0x22 => "PageDown".into(), 0x20 => "Space".into(), 0x0D if alt && !ctrl && !shift => "Enter".into(),
        0xBC => ",".into(), 0xBE => ".".into(), 0xBA => ";".into(), 0xBF => "/".into(), 0xDB => "[".into(), 0xDD => "]".into(), 0xDC => "\\".into(), 0xDE => "'".into(), 0xC0 => "`".into(),
        _ => return None,
    };
    if !(ctrl || alt || matches!(k, 0x70..=0x87 | 0x2E | 0x2D)) { return None; }
    Some(format!("{}{}{}{name}", if ctrl { "Ctrl+" } else { "" }, if alt { "Alt+" } else { "" }, if shift { "Shift+" } else { "" }))
}
/// Keys that can't be given away: they are needed for writing and moving, or Windows takes them.
pub fn taken(k: &str) -> bool { matches!(k, "Ctrl+A" | "Alt+F4" | "Ctrl+Space" | "Alt+Space" | "Ctrl+Left" | "Ctrl+Right" | "Ctrl+Up" | "Ctrl+Down" | "Ctrl+Backspace" | "Ctrl+Delete" | "Ctrl+0" | "Ctrl+Home" | "Ctrl+End") || k.starts_with("Ctrl+Num") }
/// Whether a file may give this command that key: both are known, and the key is not needed for writing. No key at all is fine.
pub fn may(id: &str, key: &str) -> bool {
    if cmd(id).is_none() && !QUIET.iter().any(|q| q.0 == id) { return false; }
    let (c, a, s) = (key.contains("Ctrl+"), key.contains("Alt+"), key.contains("Shift+"));
    key.is_empty() || !taken(key) && (8..=0xDE).any(|k| chord(k, c, s, a).as_deref() == Some(key))
}

impl App {
    /// What the selection is made of, with nothing in it that is no file.
    pub fn picked(&self) -> Vec<dir::Item> { if self.unseen { return vec![]; } self.sel.iter().filter_map(|&i| self.rows().get(i)).filter(|i| !unreal(&i.path)).cloned().collect() }
    /// The same when it may change files: nothing that lies in the Recycle Bin.
    fn work_on(&mut self) -> Vec<dir::Item> {
        // The best search result is not something a person chose.
        if !self.query.s.is_empty() && !self.meant || self.in_bin() { return vec![]; }
        self.picked()
    }
    pub fn in_bin(&self) -> bool { self.place == Place::Bin && self.hits.is_none() }
    fn need(&mut self, v: Vec<dir::Item>, words: &str) -> Option<Vec<PathBuf>> { if v.is_empty() { self.say(words, false); None } else { Some(v.into_iter().map(|i| i.path).collect()) } }
    pub fn run(&mut self, id: &str) -> After {
        const FIRST: &str = "Select something first";
        let paths = |v: Vec<dir::Item>| v.into_iter().map(|i| i.path).collect::<Vec<_>>();
        match id {
            "box" => self.command_box(),
            "bar" => self.address(),
            "find" => if self.wordy() && (self.peeking || self.big) && self.setting.is_none() { if self.read.find.is_none() { self.read.find = Some(Edit::default()) } } else { if self.untouched() { self.query = Edit::default() } (self.setting, self.field, self.meant) = (None, true, false) },
            "inside" => { if self.untouched() { self.query = Edit::default() } self.setting = None; self.field = true; let q = self.query.text(); if !q.contains("inside:") { let t = if q.trim().is_empty() { "inside:".to_string() } else { format!("{} inside:", q.trim()) }; self.query = Edit::new(&t); } }
            "keep-search" => self.keep_search(),
            "asked" => self.old_searches(),
            "found-next" => self.find_next(false),
            "found-before" => self.find_next(true),
            "found-close" => { self.read.find = None; self.read_key(0x1B, false, false); self.read.key = Default::default(); }
            "page-next" => self.leaf(1),
            "page-before" => self.leaf(-1),
            "mute" => { let v = if self.prefs.loud >= 1.0 { self.loud_was = self.prefs.loud; 0.0 } else { self.loud_was.max(20.0) }; self.set("loud", &v.to_string(), true) }
            "back" => return self.act(Act::Back, false, false),
            "forward" => return self.act(Act::Forward, false, false),
            "up" => return self.act(Act::Up, false, false),
            "past" => self.past(true),
            "home" => self.go(Place::Home, None),
            "recent" => self.recents(),
            "beside" => if let Some(Place::Dir(d)) = Some(self.place.clone()).filter(|p| matches!(p, Place::Dir(_))) { self.neighbours(d) },
            "new-window" => return After::New(self.place.clone(), None),
            "close" => return After::Close,
            "reopen" => return After::Again,
            "landed" => self.go(Place::Landed, None), "projects" => self.go(Place::Projects, None), "starred" => self.go(Place::Starred, None), "bin" => self.go(Place::Bin, None),
            "agents" => { if !self.prefs.makers { self.say("Switch on “Say which AI agent made a file” in the settings under Privacy first", false) } else { self.go(Place::Agents, None) } }
            "large-old" => self.go(Place::Clear(3), None),
            "rename" => if self.sel.len() > 1 { if !self.in_bin() { self.many() } } else if let Some(p) = self.sel.first().copied().or(self.cur).and_then(|c| self.rows().get(c)).map(|i| i.path.clone()).filter(|p| !unreal(p) && p.parent().is_some()) { if self.in_bin() { self.say("Put it back first", false) } else { self.start_rename(&p) } },
            "delete" => { let v = self.meant_ones(); if v.is_empty() {} else if self.in_bin() { self.for_good(v) } else { self.work.push(Job::Op(Op::Bin(v))) } }
            "open-with" => { let v: Vec<_> = self.work_on().into_iter().filter(|i| !i.dir).collect(); if let Some(v) = self.need(v, "Select a file first") { return After::With(v[0].clone()) } }
            "props" => { let v = match self.chosen() { v if v.is_empty() => self.here().into_iter().collect(), v => v }; if !v.is_empty() && !self.in_bin() { return After::Props(v) } }
            "undo" => if self.query.s.is_empty() || self.offers().is_some() { self.undo_last(None) },
            "redo" => self.redo_last(),
            "done" => self.history(),
            "copy" | "cut" => { if self.in_bin() { self.say("Put it back first", false); return After::None; } let v = if id == "cut" { self.meant_ones() } else { self.chosen() }; if !v.is_empty() { self.say(&format!("{} {}", if v.len() == 1 { v[0].file_name().unwrap_or_default().to_string_lossy().into_owned() } else { format!("{} items", v.len()) }, if id == "copy" { "copied" } else { "ready to move" }), false); return After::Clip(v, id == "cut") } }
            "paste" => return self.paste(),
            "new-folder" => return self.act(Act::NewFolder, false, false),
            "new-text" => return self.into(|a, d| { a.work.push(Job::Op(Op::Text(d))); After::None }),
            "gather" => { let v = self.work_on(); if let Some(v) = self.need(v, FIRST) { self.work.push(Job::Op(Op::Gather(v))) } }
            "twice" => { let v = self.work_on(); if let Some(v) = self.need(v, FIRST) { self.swap = Some(self.chosen()); self.work.push(Job::Op(Op::Copy2(v))) } }
            "move-to" | "copy-to" => { let v = self.work_on(); if let Some(v) = self.need(v, FIRST) { self.move_to(v, id == "move-to") } }
            "unpack" => { let v = self.work_on(); let v: Vec<_> = v.into_iter().filter(|i| !i.dir && tide_core::pack::opens(&i.name)).collect(); if let Some(v) = self.need(v, "Select a zip first") { for p in v { self.work.push(Job::Op(Op::Unpack(p))) } } }
            "zip" => { let v = self.work_on(); if let Some(v) = self.need(v, FIRST) { self.zip(v) } }
            "send" | "send-cut" => return self.act(Act::Across(id == "send-cut"), false, false),
            "who" => { let v = self.work_on(); if let Some(v) = self.need(v, FIRST) { self.who_holds(v) } }
            "sort-downloads" => self.sort_down(),
            "empty-bin" => self.empty_bin(),
            "put-back" => if self.in_bin() { self.put_back() } else { self.go(Place::Bin, None) },
            "star" => { let v = paths(self.picked()); if v.is_empty() || self.in_bin() { self.say(FIRST, false) } else { let on = !v.iter().all(|p| self.mark(p).is_some_and(|m| m.star)); let n = v.len(); self.work.mark(move |m| for p in &v { m.star(p, on); }); self.say(&match (on, n) { (true, 1) => "Starred".to_string(), (true, n) => format!("{n} starred"), _ => "No star any more".into() }, false) } }
            "tag" => { let v = paths(self.picked()); if v.is_empty() || self.in_bin() { self.say(FIRST, false) } else { self.tags(v) } }
            "stash" => return self.act(Act::Stash, false, false),
            "copy-path" => return self.act(Act::CopyPath, false, false),
            "copy-linux" => { let v = match self.chosen() { v if v.is_empty() => self.here().into_iter().collect(), v => v }; let wsl = self.prefs.linux != "short"; let t: Vec<String> = v.iter().map(|p| tide_core::tree::linux(p, wsl)).collect(); if !t.is_empty() { self.clip(&t.join("\n"), if t.len() == 1 { "Path copied" } else { "Paths copied" }) } }
            "copy-tree" => match self.target() { Some(d) => self.copy_tree(d), None => self.say("Open a folder first", false) },
            "copy-words" => { let v: Vec<_> = self.picked().into_iter().filter(|i| !i.dir).collect(); if let Some(v) = self.need(v, "Select a file first") { self.copy_inside(v) } }
            "copy-picture" => if let Some(p) = self.one_picture() { self.work.later(move |_| crate::pics_win::to_clipboard(&p), |a, r| match r { Ok(()) => a.say("The picture is copied", false), Err(e) => a.say(&e, false) }) },
            "picture-words" => if let Some(p) = self.one_picture() { self.say("Reading", false); self.work.later(move |_| crate::pics_win::words_in(&p), |a, r| match r { Ok(t) if t.trim().is_empty() => a.say("There is no text in this picture", false), Ok(t) => a.clip(&t, "The text is copied"), Err(e) => a.say(&e, false) }) },
            "turn-right" | "turn-left" => { let v: Vec<_> = self.work_on().into_iter().filter(|i| i.kind == Kind::Picture).collect(); if let Some(v) = self.need(v, "Select a picture first") { for p in v { self.work.push(Job::Op(Op::Turn(p, id == "turn-right"))) } } }
            "convert" => { let v: Vec<_> = self.work_on().into_iter().filter(|i| i.kind == Kind::Picture).collect(); if let Some(v) = self.need(v, "Select a picture first") { self.convert(v) } }
            "play" => { if matches!(self.look, Some((_, Seen::Media(..)))) { self.play() } else { self.say("Select a film or a sound first", false) } }
            "plain" => { let v = if self.prefs.plain { "no" } else { "yes" }; self.set("plain", v, true); self.read.key = Default::default() }
            "big" => return self.act(Act::Big, false, false),
            "grid" => return self.act(Act::Grid, false, false),
            "pane" => self.pane_on(),
            "reverse" => { let s = self.order(); return self.act(Act::Order(s), false, false) }
            "groups" => self.groups_menu(),
            "columns" => self.columns_menu(),
            "hidden" => { let h = !self.prefs.hidden; self.set("hidden", if h { "yes" } else { "no" }, true); self.say(if h { "Showing hidden files" } else { "Hidden files are out of sight" }, false) }
            "refresh" => { self.look_drives(); self.sums.clear(); self.reload_all() }
            "this-pc" => return After::Windows("shell:MyComputerFolder".into()), "network" => return After::Windows("shell:NetworkPlacesFolder".into()),
            "terminal" => return self.act(Act::Terminal, false, false),
            "editor" => if let Some(t) = crate::tools::editor() { return self.act(Act::OpenIn(t.name), false, false) },
            "t3" => if crate::tools::found().iter().any(|t| t.name == "T3 Code") { return self.act(Act::OpenIn("T3 Code"), false, false) },
            "skip" => match self.target() { Some(d) => self.skip(d), None => self.say("Select a folder first", false) },
            "settings" => self.setup(Some(self.setting.unwrap_or(Sec::Look))),
            "keys" => self.setup(Some(Sec::Keys)),
            "tour" => self.tour(),
            "save-settings" => return After::SaveSettings,
            "load-settings" => return After::LoadSettings,
            "save-look" => return After::SaveLook,
            "load-look" => return After::LoadLook,
            "name-look" => self.name_look(),
            "drop-look" => self.drop_look(),
            "font" => self.font_menu(),
            "pin" => match self.target() { Some(d) => self.pin(d), None => self.say("Select a folder first", false) },
            _ => if let Some(n) = id.strip_prefix("view").and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=8).contains(n)) { self.view_to(View::ALL[n - 1]) }
                else if let Some(n) = id.strip_prefix("pin").and_then(|n| n.parse::<usize>().ok()) { if let Some(p) = self.pins_shown().get(n - 1).cloned() { self.go(Place::Dir(p), None) } else { self.say("No folder is pinned there", false) } },
        }
        After::None
    }
    fn one_picture(&mut self) -> Option<PathBuf> { let p = self.cur.and_then(|c| self.rows().get(c)).filter(|i| i.kind == Kind::Picture).map(|i| i.path.clone()); if p.is_none() { self.say("Select a picture first", false) } p }
    /// Another order. The one that is there already turns around.
    pub fn order_by(&mut self, s: Sort) {
        if self.hits.is_some() { let q = &mut self.hit_order; *q = if *q == Some(s) { None } else { Some(s) }; self.asks(); return; }
        let now = self.order();
        let t = self.tag();
        self.prefs.keep(&t, |k| if s == now { k.turn = !k.turn } else { k.sort = Some(s); k.turn = false });
        self.arrange();
        self.scroll.to = 0.0;
        let _ = Sheet::Rows;
    }
}
/// A line of ours that is no file: a pile of things to clear out.
pub fn unreal(p: &std::path::Path) -> bool { p.starts_with("tide:clear") }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places_of_windows_are_no_programs() {
        assert_eq!(of_windows(" This PC ").as_deref(), Some("shell:MyComputerFolder"));
        assert_eq!(of_windows("shell:startup").as_deref(), Some("shell:startup"));
        for t in ["", "shell:", "shell", "shell:AppsFolder\\x", "shell:a/b", "shell:\"", "this pcs", "\u{448}\u{448}\u{448}\u{448}"] { assert!(of_windows(t).is_none(), "{t}"); }
    }
    #[test]
    fn every_key_means_one_thing() {
        let mut had = std::collections::HashMap::new();
        for c in &CMDS { if !c.key.is_empty() { assert!(!taken(c.key), "{}", c.id); if let Some(o) = had.insert(c.key, c.id) { panic!("{} is both {o} and {}", c.key, c.id) } } }
        for (k, id) in ALSO { assert!(cmd(id).is_some() && !taken(k)); if let Some(o) = had.insert(k, id) { panic!("{k} is both {o} and {id}") } }
        let ids: std::collections::HashSet<_> = CMDS.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), CMDS.len());
    }
    #[test]
    fn a_person_gives_keys_their_own_meaning() {
        let mut p = Prefs::default();
        assert_eq!(by_key(&p, "Ctrl+D"), Some("stash"));
        p.binds = vec![("star".into(), "Ctrl+D".into())];
        assert_eq!((by_key(&p, "Ctrl+D"), by_key(&p, "Ctrl+B")), (Some("star"), None), "the old key of it is free again");
        p.binds.push(("stash".into(), String::new()));
        assert_eq!(key_of(&p, "stash"), "");
        assert_eq!(chord(0x44, true, true, false).unwrap(), "Ctrl+Shift+D");
        assert_eq!(chord(0x54, true, false, true).unwrap(), "Ctrl+Alt+T");
        assert!(chord(0x44, false, true, false).is_none(), "a letter is for writing");
        for c in &CMDS { if !c.key.is_empty() && !p.binds.iter().any(|b| b.0 == c.id || b.1 == c.key) { assert_eq!(by_key(&p, c.key), Some(c.id)); } }
    }
}
