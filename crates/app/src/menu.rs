//! Our own lines on top of the right-click menu of Windows.
use crate::app::*;
use crate::cmds;
use crate::colls;
use crate::lang::tr;
use crate::shell::{self, Op};
use crate::work::{Job, Place};
use std::path::PathBuf;
use tide_core::kind::{self, Kind};

#[derive(Clone, Debug, PartialEq)]
pub enum Own { Line, New, Side(bool), Cmd(&'static str), Path, Explorer, Terminal, Tool(&'static str), Coll(String) }
const PARTS: [&str; 5] = ["Change", "Mark", "Copy as", "List", "Show in"];

/// What fits what was clicked: files, or (when `v` is empty) the folder behind the list.
pub fn lines(a: &App, v: &[PathBuf]) -> (Vec<(Own, String, usize)>, Vec<String>) {
    // Most commands are about what is selected. Something in the side bar or a column gets those that take a path.
    let chosen = !v.is_empty() && v == a.chosen();
    let (dir, one) = (!v.is_empty() && v.iter().all(|p| p.is_dir()), v.len() == 1);
    let folder = dir && one;
    let of = |k: Kind| !v.is_empty() && !dir && v.iter().all(|p| kind::of(&p.file_name().unwrap_or_default().to_string_lossy()) == k);
    let pics = of(Kind::Picture);
    let mut o: Vec<(Own, String, usize)> = vec![];
    let mut add = |sub: usize, ids: &[&'static str]| for id in ids {
        let Some(c) = cmds::cmd(id) else { continue };
        // The key is only true for what is selected.
        let key = if chosen || v.is_empty() { cmds::key_of(&a.prefs, id) } else { String::new() };
        o.push((Own::Cmd(c.id), if key.is_empty() { tr(c.name).into_owned() } else { format!("{}\t{key}", tr(c.name)) }, sub));
    };
    let say = |t: &str| tr(t).into_owned();
    let mut out = vec![];
    if folder || v.is_empty() { out.push((Own::New, say("Open in a new window"), 0)); }
    if v.is_empty() {
        add(0, &["new-folder", "new-text"]);
        add(4, &["groups", "columns", "reverse", "grid", "hidden", "slides"]);
        add(3, &["copy-linux", "copy-tree"]);
        add(2, &["star", "tag", "colour"][2..]);
    } else {
        if chosen {
            if !dir && v.iter().any(|p| tide_core::pack::opens(&p.to_string_lossy())) { add(0, &["unpack"]); }
            if v.len() == 2 && !dir { add(0, &["compare"]); }
            if a.other.is_some() { out.push((Own::Side(false), say("Copy to the other side"), 0)); out.push((Own::Side(true), say("Move to the other side"), 0)); }
        }
        add(0, &["move-to", "copy-to", "stash"]);
        if chosen { add(1, &["twice", "gather"]); }
        add(1, &["zip"]);
        if chosen && pics { add(1, &["turn-right", "turn-left", "convert"]); }
        add(1, &["who"]);
        if chosen { add(1, &["same", "invert"]); add(2, &["star"]); }
        add(2, &["tag"]);
        if one { add(2, &["note"]); }
        if folder { add(2, &["colour"]); add(3, &["copy-tree"]); }
        if chosen { add(3, &["copy-linux"]); if !dir { add(3, &["copy-words"]); } if pics && one { add(3, &["copy-picture", "picture-words"]); } }
    }
    out.push((Own::Path, say("Copy the path"), 0));
    if folder || v.is_empty() {
        if a.prefs.code { for t in crate::tools::found() { out.push((Own::Tool(t.name), say(&format!("Open in {}", t.name)), 0)); } }
        out.push((Own::Terminal, say("Terminal here"), 0));
        if v.is_empty() { out.push((Own::Explorer, say("Open in Windows Explorer"), 0)); }
        let d = v.first().cloned().or_else(|| a.here());
        out.push((Own::Cmd("pin"), say(if d.as_ref().is_some_and(|d| a.prefs.pins.contains(d)) { "Unpin from the side" } else { "Pin to the side" }), 0));
        out.push((Own::Cmd("skip"), say(if d.as_ref().is_some_and(|d| a.prefs.skip.contains(d)) { "Search in this folder again" } else { "Leave this folder out of the search" }), 0));
    }
    if folder { for c in a.prefs.colls.iter().filter(|c| c.ask.is_empty() && !c.from.iter().any(|s| colls::same(&s.path, &v[0]))).take(12) { out.push((Own::Coll(c.id.clone()), if c.name.is_empty() { say("No name") } else { c.name.clone() }, 5)); } }
    // What opens or makes something first, then what the commands do, then the rest.
    let at = out.iter().take_while(|l| l.0 == Own::New).count();
    let tail = out.split_off(at);
    out.extend(o);
    out.extend(tail);
    (out, PARTS.iter().map(|p| tr(p).into_owned()).collect())
}
/// Does what was picked, to what was clicked.
pub fn does(a: &mut App, w: Own, v: Vec<PathBuf>, bg: Option<PathBuf>) -> After {
    let Some(one) = v.first().cloned().or(bg) else { return After::None };
    let chosen = v.is_empty() || v == a.chosen();
    if chosen && !v.is_empty() { a.meant = true; }
    match w {
        Own::Line => {}
        Own::New => return After::New(Place::Dir(one), None),
        Own::Side(cut) => a.send(v, cut),
        Own::Path => a.copy_paths(if v.is_empty() { std::slice::from_ref(&one) } else { &v }),
        Own::Terminal => return a.act(Act::In("Terminal", one), false, false),
        Own::Explorer => { crate::takeover::leave_be(); crate::takeover::explorer(Some(&one)); }
        Own::Tool(t) => a.open_in(t, &one),
        Own::Coll(id) => a.add_folders(&id, v, false),
        Own::Cmd(id) => match id {
            "new-folder" => a.work.push(Job::Op(Op::Folder(one))),
            "new-text" => a.work.push(Job::Op(Op::Text(one))),
            "pin" => a.pin(one), "skip" => a.skip(one), "colour" => a.paint_folder(one), "copy-tree" => a.copy_tree(one),
            _ if chosen => return a.run(id),
            "move-to" | "copy-to" => a.move_to(v, id == "move-to"),
            "stash" => a.stash_add(v), "zip" => a.zip(v), "who" => a.who_holds(v), "tag" => a.tags(v), "note" => a.note(one),
            _ => {}
        },
    }
    After::None
}
/// What else may be picked in the menu of Windows is done here too, so that it can be undone.
pub fn theirs(a: &mut App, c: &shell::Chosen, v: &[PathBuf]) {
    match c {
        shell::Chosen::Delete => a.work.push(Job::Op(Op::Bin(v.to_vec()))),
        shell::Chosen::Rename => if v.len() > 1 && v == a.chosen() { a.many() } else if v.len() == 1 && a.rows().iter().any(|r| r.path == v[0]) { a.start_rename(&v[0]) } else { a.say("Open the folder it is in to rename it", false) },
        shell::Chosen::Theirs => a.outside(),
        _ => {}
    }
}
