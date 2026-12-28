//! Drives the real app without a window and writes what it would show to a picture file.
//! `tide --still 1680x980@1.25 wall.bmp "go C:\some\folder" wait shot a.bmp "type review" wait shot b.bmp`
use crate::{app::*, gfx::*, prefs, view, work};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::Ole::OleInitialize;

pub fn run(args: &[String]) -> Result<()> {
    unsafe { OleInitialize(None)?; }
    let (size, scale) = args[0].split_once('@').unwrap();
    let scale: f32 = scale.parse().unwrap();
    let (w, h) = size.split_once('x').unwrap();
    let (w, h) = ((w.parse::<f32>().unwrap() * scale) as u32, (h.parse::<f32>().unwrap() * scale) as u32);
    // TIDE_WORLD=T:\=Sea=120=480;L:\=Laptop=90=250 (name, GB free, GB in all). TIDE_LIVE=1 reads and follows them, too.
    if let Ok(w) = std::env::var("TIDE_WORLD") {
        let gb = |s: &str| s.parse::<u64>().unwrap() << 30;
        let _ = tide_core::walk::WORLD.set(w.split(';').map(|d| d.split('=').collect::<Vec<_>>()).map(|d| tide_core::walk::Drive { root: d[0].into(), label: d[1].into(), free: gb(d[2]), total: gb(d[3]), spins: false, fixed: true }).collect());
    }
    let desk = read(&args[1]);
    let (work, rx) = work::Work::start(std::env::var_os("TIDE_LIVE").is_some()).desk(0, || {});
    let mut p = prefs::Prefs::load();
    let mut a = App::new(0, Gfx::new(scale)?, work, rx, { p.fresh = false; p });
    a.open = Spring::at(1.0);
    let paint = |a: &mut App| -> Result<Pixels> {
        let mut g = a.g.take().unwrap();
        let scale = prefs::scale_in(scale, w as f32, h as f32, a.shape == prefs::View::Pill);
        g.set_scale(scale);
        let r = g.still(w, h, &desk, |g| view::draw(a, g, w as f32 / scale, h as f32 / scale));
        a.g = Some(g);
        r
    };
    let settle = |a: &mut App, ms: u64| -> Result<()> {
        // The time begins when the folder is there: a busy PC takes longer to read it, and a check must not press keys before.
        let (first, mut t) = (Instant::now(), Instant::now());
        loop {
            // What was answered before the last look around is on screen after it, however long a picture took to draw.
            let still = a.work.rests();
            a.news(); a.tick(); paint(a)?; std::thread::sleep(Duration::from_millis(8));
            let s = first.elapsed().as_secs();
            // The time counts from when everything asked for is there. A short one only watches what is under way.
            if a.loading.is_some() && s < 10 || ms >= 100 && s < 15 && !(still && a.work.rests()) { t = Instant::now(); }
            if t.elapsed() >= Duration::from_millis(ms) { return Ok(()); }
        }
    };
    let mut i = 2;
    while i < args.len() {
        let (c, v) = args[i].split_once(' ').unwrap_or((&args[i], ""));
        match c {
            "go" => a.submit(v),
            "place" => { a.act(Act::Go(match v { "landed" => work::Place::Landed, "projects" => work::Place::Projects, "home" => work::Place::Home, id => work::Place::Coll(id.into()) }), false, false); }
            "look" => a.set("look", v, false),
            "set" => { let (k, v) = v.split_once(' ').unwrap(); a.set(k, v, true) }
            "get" => println!("{v}={}", a.prefs.get(v)),
            "setup" => { a.setting = None; a.setup(crate::set::Sec::ALL.into_iter().find(|s| format!("{s:?}").to_lowercase() == v)) }
            "open" => a.opened = Some(v.into()),
            "add" => { let (id, p) = v.split_once(' ').unwrap(); a.add_folders(id, p.split(';').map(Into::into).collect(), false) }
            // The picker for a new collection, closed without picking.
            "cancel" => { let id = a.prefs.colls.last().unwrap().id.clone(); a.add_folders(&id, vec![], true) }
            "colls" => for c in &a.prefs.colls { println!("coll {} {:?} {:?} deep={} {:?}", c.id, c.name, c.only, c.deep, c.from.iter().map(|s| s.path.display().to_string()).collect::<Vec<_>>()) },
            "grips" => for h in &a.hot { if let Act::Grip(g) = &h.act { println!("grip {g:?} {:.0},{:.0}", h.r.x + h.r.w / 2.0, h.r.y + h.r.h / 2.0) } },
            // The first thing on screen whose action is written like this.
            "press" => { let r = a.hot.iter().rev().find(|h| h.r.w > 0.0 && h.r.h > 0.0 && format!("{:?}", h.act).starts_with(v)).map(|h| (h.r.x + h.r.w / 2.0, h.r.y + h.r.h / 2.0)); match r { Some((x, y)) => { a.moved(x, y); a.pressed(x, y, false, false); let r = a.released(x, y, false, false); if r != After::None { println!("after {r:?}") } } None => println!("nothing to press: {v}") } }
            "unseen" => println!("unseen {} sel {:?} fit {}", a.unseen, a.sel, a.fit.len()),
            "view" => a.view_to(prefs::View::ALL[v.parse::<usize>().unwrap() - 1]),
            "flip" => a.flip(),
            "preview" => println!("preview {:?}", a.read.paras.iter().map(|p| p.text.clone()).collect::<Vec<_>>().join("\n")),
            // Where the inside of a file stands.
            "inside" => println!("inside {:.0},{:.0} {:.0}x{:.0}", a.look_at.x, a.look_at.y, a.look_at.w, a.look_at.h),
            "panel" => println!("panel {}", a.panel_words()),
            // Where the keys are, what is being written, and what is on its way.
            "hand" => println!("hand cur {:?} chosen {} bar {:?} {:?} in it {} renaming {:?} thumb {:.0} scroll {:.0}", a.cur.and_then(|c| a.rows().get(c)).map(|r| r.name.clone()), a.sel.len(), a.query.text(), a.query.span(), a.field, a.rename.as_ref().map(|r| (r.1.text(), r.1.span())), a.prefs.thumb, a.scroll.to),
            "focus" => println!("focus {:?}", a.focused().map(|i| (format!("{:?}", a.hot[i].act), a.hot[i].name.clone()))),
            "hot" => for h in a.hot.iter().filter(|h| h.r.w > 0.0 && h.r.h > 0.0 && format!("{:?}", h.act).starts_with(v)) { println!("hot {:?} {:?} {:?} {:.0},{:.0}", h.act, h.name, h.role, h.r.x + h.r.w / 2.0, h.r.y + h.r.h / 2.0) },
            "run" => { let r = a.run(v); finish(&mut a, r) }
            // What the right-click menu would offer for what is selected, and doing one of it.
            "menu" => a.files_menu(a.chosen()),
            // Does the line of the menu that is called this.
            "choose" => { let m = match &a.panel { Some(crate::panel::Panel::Menu(m)) => m, _ => { println!("no menu"); i += 1; continue } }; let find = |v2: &[crate::menu::Entry]| v2.iter().find(|e| e.text == v).map(|e| e.does.clone()); let d = find(&m.strip).or(find(&m.rows)).or_else(|| m.rows.iter().find_map(|e| match &e.does { crate::menu::Does::More(l) => find(l), _ => None })); match d { Some(crate::menu::Does::Go(o)) => { let r = a.menu_goes(o); finish(&mut a, r) } _ => println!("not in the menu: {v}") } }
            "undo" => println!("undo {:?} redo {}", a.undo.borrow().iter().map(|u| u.1.said()).collect::<Vec<_>>(), a.redo.borrow().len()),
            "backup" => std::fs::write(v, crate::keep::backup(&a.prefs)).unwrap(),
            "restore" => a.take_settings(&crate::keep::text(std::path::Path::new(v)).unwrap()),
            "clip" => println!("clip {:?} files {:?} picture {}", crate::shell::clip_text(None), crate::shell::clip_files(), unsafe { windows::Win32::System::DataExchange::IsClipboardFormatAvailable(8).is_ok() }),
            "link" => a.link(v),
            "part" => a.work.part(v),
            "close" => { a.stash_rest(); a.work.close() }
            "looked" => println!("looked {}", a.look_words()),
            "names" => println!("names {:?}", a.rows().iter().map(|r| r.name.clone()).collect::<Vec<_>>()),
            "cuts" => println!("cuts {:?}", crate::shell::cut_now()),
            // Everything somebody hears who has the screen read out.
            "reader" => { a.listens = true; paint(&mut a)?; let s = crate::reader::Snap::of(&a); for n in &s.nodes { println!("reads {}{:?} {:?} {:?}{}", if s.focus == Some(n.id) { "* " } else { "" }, n.kind, n.name, n.key, if n.list.is_some() { " in the list" } else { "" }) } println!("news {:?}", s.news); }
            // Asks through the reader for something that stood on screen before the next command came.
            "late" => { let (x, then) = v.split_once(" | ").unwrap(); a.listens = true; paint(&mut a)?; let s = crate::reader::Snap::of(&a); let Some(n) = s.nodes.iter().find(|n| n.name.starts_with(x)) else { println!("late: not there"); i += 1; continue }; let w = crate::reader::Wish::Press(n.act.clone().unwrap(), n.mine.clone()); if !then.is_empty() { a.go(work::Place::Dir(then.into()), None); settle(&mut a, 400)?; }; paint(&mut a)?; let r = a.wish(w); println!("late {r:?} {:?}", a.place); settle(&mut a, 200)?; }
            "missed" => for m in crate::lang::missed() { println!("missed {m}") },
            "sec" => { let s = crate::set::Sec::ALL[v.parse::<usize>().unwrap()]; a.setting = None; a.setup(Some(s)) }
            "looks" => println!("looks {:?} {:?}", a.view(), a.sheet()),
            "drag" => { let p = |s: &str| { let (x, y) = s.split_once(',').unwrap(); (x.parse::<f32>().unwrap(), y.parse::<f32>().unwrap()) }; let (f, t) = v.split_once(' ').unwrap(); let (f, t) = (p(f), p(t)); a.pressed(f.0, f.1, false, false); a.moved(t.0, t.1); a.moved(t.0, t.1); if !matches!(a.press, Some((_, _, Act::Big, _))) { a.released(t.0, t.1, false, false); } }
            // A drag that has not been let go of yet.
            "hold" => { let p = |s: &str| { let (x, y) = s.split_once(',').unwrap(); (x.parse::<f32>().unwrap(), y.parse::<f32>().unwrap()) }; let (f, t) = v.split_once(' ').unwrap(); let (f, t) = (p(f), p(t)); a.pressed(f.0, f.1, false, false); a.moved(t.0, t.1); }
            "middle" => { let (x, y) = v.split_once(',').unwrap(); println!("after {:?}", a.middle(x.parse().unwrap(), y.parse().unwrap())); }
            "right" => { let (x, y) = v.split_once(',').unwrap(); println!("after {:?}", a.context(x.parse().unwrap(), y.parse().unwrap())); }
            "land" => { let (x, y) = v.split_once(',').unwrap(); println!("lands {:?}", a.landing(x.parse().unwrap(), y.parse().unwrap()).map(|l| l.0)); }
            "pins" => a.prefs.pins = v.split(';').filter(|s| !s.is_empty()).map(|s| s.into()).collect(),
            "type" => for c in v.chars() { a.char(c) },
            "key" => { let mut k = v.split('+').collect::<Vec<_>>(); let n = u16::from_str_radix(k.pop().unwrap(), 16).unwrap(); let r = a.key(n, k.contains(&"ctrl"), k.contains(&"shift"), k.contains(&"alt")); finish(&mut a, r) }
            "pick" => { let n = v.to_lowercase(); if let Some(i) = a.rows().iter().position(|r| r.name.to_lowercase() == n) { a.pick(i, false, false) } else { println!("not there: {v}") } }
            "click" => { let (x, y) = v.split_once(',').unwrap(); let (x, y) = (x.parse().unwrap(), y.parse().unwrap()); a.moved(x, y); a.pressed(x, y, false, false); a.released(x, y, false, false); }
            // The second of two clicks: "click" is the first.
            "double" => { let (x, y) = v.split_once(',').unwrap(); let r = a.double(x.parse().unwrap(), y.parse().unwrap()); println!("after {r:?}") }
            "ctrl" => { let n = v.to_lowercase(); if let Some(i) = a.rows().iter().position(|r| r.name.to_lowercase() == n) { a.pick(i, true, false); println!("cur {:?}", a.cur.and_then(|c| a.rows().get(c)).map(|r| r.name.clone())) } }
            "remove" => { let _ = a.act(Act::Coll(crate::set::CollDo::Remove(v.into())), false, false); }
            "over" => { let (x, y) = v.split_once(',').unwrap(); a.moved(x.parse().unwrap(), y.parse().unwrap()); }
            "wheel" => { let mut f: Vec<&str> = v.split(' ').collect(); let d = f.pop().unwrap().parse().unwrap(); a.wheel(d, f.contains(&"ctrl"), f.contains(&"shift")) }
            // So long, or until this file is there.
            "wait" if v.contains('\\') => { let t = Instant::now(); while !std::path::Path::new(v).exists() && t.elapsed().as_secs() < 20 { std::thread::sleep(Duration::from_millis(5)); } settle(&mut a, 50)? }
            "wait" => settle(&mut a, v.parse().unwrap_or(900))?,
            "ready" => { let t = Instant::now(); while (a.work.status().1 || !a.work.caught_up()) && t.elapsed().as_secs() < 40 { std::thread::sleep(Duration::from_millis(20)); } println!("ready after {:?}", t.elapsed()); a.reload(); }
            // What the window would do with these, without a window.
            "put" | "move" => { let (f, t) = v.split_once('|').unwrap(); let v = f.split(';').map(Into::into).collect(); a.work.push(work::Job::Op(crate::shell::Op::Put(v, t.into(), c == "move"))); }
            "told" => a.told(v),
            "picture" => { let mut d = 40u32.to_le_bytes().to_vec(); for n in [2u32, 2, 1 | 32 << 16, 0, 16, 0, 0, 0, 0] { d.extend(n.to_le_bytes()); } d.extend([200u8, 90, 30, 255].repeat(4)); match crate::pics_win::to_png(&d) { Some(p) => a.work.push(work::Job::Op(crate::shell::Op::Picture(v.into(), p))), None => println!("no picture") } }
            "done" => { let t = Instant::now(); while (a.work.busy.load(std::sync::atomic::Ordering::SeqCst) > 0 || !a.work.rests()) && t.elapsed().as_secs() < 20 { std::thread::sleep(Duration::from_millis(5)); } print!("[{} ms] ", t.elapsed().as_millis()); settle(&mut a, 120)?; }
            "shot" => write(v, &paint(&mut a)?),
            "say" => println!("{v}: {} | {} rows, sel {:?}, {:.1} ms, says {:?}, first {:?}", match &a.place { work::Place::Dir(d) => d.display().to_string(), p => format!("{p:?}") }, a.rows().len(), a.chosen().iter().map(|p| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()).collect::<Vec<_>>(), a.took, a.toast.as_ref().map(|t| &t.0), a.rows().iter().take(5).map(|r| r.name.clone()).collect::<Vec<_>>()),
            "time" => { let t = Instant::now(); for _ in 0..60 { paint(&mut a)?; } println!("{:.2} ms a frame, reading the picture back included", t.elapsed().as_secs_f32() * 1000.0 / 60.0) }
            _ => println!("? {c}"),
        }
        i += 1;
    }
    crate::shell::leave(0)
}
/// As the window does it, with whatever clipboard this session has.
fn finish(a: &mut App, r: After) {
    match r {
        After::None => {}
        After::Clip(v, cut) => match crate::shell::copy(&v, cut) { Ok(()) => if cut { crate::shell::cut_these(v) }, Err(e) => println!("copy: {}", e.message()) },
        After::Paste(d) => { let (v, cut) = crate::shell::clip_files(); if v.is_empty() { return println!("nothing to paste"); } if cut { crate::shell::clip_clear(); } a.work.push(work::Job::Op(crate::shell::Op::Put(v, d, cut))); }
        r => println!("after {r:?}"),
    }
}
/// Plain 32-bit bitmaps, top row first.
fn read(f: &str) -> Pixels {
    let b = std::fs::read(f).expect("desktop picture");
    let n = |i: usize| i32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let (off, w, h) = (n(10) as usize, n(18) as usize, n(22));
    let hh = h.unsigned_abs() as usize;
    let mut data = Vec::with_capacity(w * hh * 4);
    for y in 0..hh { let r = if h > 0 { hh - 1 - y } else { y }; data.extend_from_slice(&b[off + r * w * 4..off + (r + 1) * w * 4]); }
    data.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    Pixels { w: w as u32, h: hh as u32, data }
}
fn write(f: &str, p: &Pixels) {
    let mut b = Vec::with_capacity(54 + p.data.len());
    b.extend_from_slice(b"BM");
    for v in [54 + p.data.len() as u32, 0, 54, 40, p.w, (-(p.h as i32)) as u32, 1 | 32 << 16, 0, p.data.len() as u32, 0, 0, 0, 0] { b.extend_from_slice(&v.to_le_bytes()); }
    b.extend_from_slice(&p.data);
    std::fs::write(f, b).expect("picture");
}
