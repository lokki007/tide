//! What git knows about the files of a project. Git itself is asked, the one that is installed, and it is asked
//! in a way that a folder from a stranger can't use: a project may hold settings that start programs or point at
//! another computer, and git would follow them just to answer. So the project is looked over first, and where
//! something in it leads away from this PC, git is not started at all.
use crate::dir;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Mark { New, Changed, Staged, Conflict, Ignored }
impl Mark {
    /// Which one a folder shows when there are several in it.
    fn weight(self) -> u8 { match self { Mark::Ignored => 0, Mark::Staged => 1, Mark::New => 2, Mark::Changed => 3, Mark::Conflict => 4 } }
}

/// Everything together may take so long.
const TIME: Duration = Duration::from_secs(5);
/// Folders that are looked over, and how deep they may lie.
const FOLDERS: usize = 400_000;
const DEEP: usize = 100;
/// Bytes that git may answer, and files it may name.
const ANSWER: u64 = 64 << 20;
const FILES: usize = 400_000;
const SETTINGS: u64 = 1 << 20;
/// What a project may set without git starting something or leaving this PC for it. Some of these would, but `Run`
/// has the last word on them, or `status` never uses them.
const CORE: &str = "abbrev alternaterefscommand alternaterefsprefixes askpass autocrlf bare bigfilethreshold checkroundtripencoding checkstat commentchar commentstring commitgraph compression configlocktimeout createobject deltabasecachelimit disambiguate editor eol filemode filesreflocktimeout fscache fsmonitor fsmonitorhookversion fsync fsyncmethod fsyncobjectfiles gitproxy hidedotfiles hookspath ignorecase ignorestat lockfilepid logallrefupdates longpaths loosecompression maxtreedepth multipackindex notesref packedgitlimit packedgitwindowsize packedrefstimeout pager precomposeunicode prefersymlinkrefs preloadindex protecthfs protectntfs quotepath repositoryformatversion safecrlf sharedrepository sparsecheckout sparsecheckoutcone splitindex sshcommand symlinks trustctime untrackedcache usebuiltinfsmonitor usereplacerefs warnambiguousrefs whitespace worktree";
const EXTRA: &str = "compatobjectformat noop objectformat partialclone preciousobjects refstorage relativeworktrees submodulepathconfig worktreeconfig";
/// Kept in the cloud, see `dir::online`.
const AWAY: u32 = 0x0040_0000 | 0x0004_0000 | 0x1000;

/// The marks of all files below `root` that have one, by their full path, and of the folders they lie in up to
/// `root`. `None`: no project, not on this PC, git is missing or refuses, or it took too long.
///
/// A folder that is new or ignored as a whole is one entry, with a second one for `folder\*`; ask with `of`, which
/// knows about that. Belongs on a worker: usually 100 to 500 ms, and never much over 5 seconds. On a very busy PC
/// that can be too little, so keep the marks there were when none come.
pub fn marks(root: &Path, stop: &AtomicBool) -> Option<HashMap<PathBuf, Mark>> {
    let until = Instant::now() + TIME;
    let (top, at) = project(root)?;
    let git = git().filter(|g| !g.starts_with(&top))?;
    let home = sound(&at).ok()??;
    std::fs::metadata(dir::exact(&home.join("HEAD"))).ok()?;
    let mut run = Run { git, top: &top, set: vec![], until, stop };
    // Everything that is set, by its name and where: only git itself reads its settings right.
    let (code, names) = run.ask(&["config", "-z", "--show-scope", "--name-only", "--list"], None)?;
    if code != 0 { return None; }
    let names = String::from_utf8(names).ok()?;
    let names: Vec<&str> = names.split_terminator('\0').collect();
    // An old git does not listen to what it is told here, and would do all of it.
    if names.len() % 2 != 0 || !names.chunks(2).any(|c| c == ["command", "status.renames"]) { return None; }
    let mut seen = std::collections::BTreeSet::new();
    for c in names.chunks(2) {
        let (first, last) = (c[1].split('.').next()?, c[1].rsplit('.').next()?);
        // Programs that git runs over files to compare them, and at certain moments. They have names of their own.
        if matches!(first, "filter" | "hook") && c[1].matches('.').count() > 1 { seen.insert(c[1].rsplit_once('.')?.0); }
        // Settings of the project that this was not written for could mean anything.
        if matches!(c[0], "local" | "worktree") && match first { "core" => !CORE.split(' ').any(|k| k == last), "diff" => last == "orderfile", "extensions" => !EXTRA.split(' ').any(|k| k == last), "include" | "includeif" | "fsmonitor" | "gvfs" => true, _ => false } { return None; }
    }
    if seen.len() > 100 || seen.iter().map(|n| n.len()).sum::<usize>() > 4000 { return None; }
    for n in seen {
        if n.starts_with("hook") { run.set.push((format!("{n}.enabled"), "false")); continue; }
        for (k, v) in [("clean", ""), ("smudge", ""), ("process", ""), ("required", "false")] { run.set.push((format!("{n}.{k}"), v)); }
    }
    look_over(root, &run)?;
    // Git goes to every file its list names, also where such a name leads out of the project.
    let (code, list) = run.ask(&["--no-pager", "ls-files", "-z", "--cached"], None)?;
    if code != 0 || !list.split(|&c| c == 0).filter(|n| !n.is_empty()).all(tame) { return None; }
    let below = root.strip_prefix(&top).ok()?.to_str()?.replace('\\', "/");
    let mut args = vec!["--no-pager", "--literal-pathspecs", "status", "--porcelain=v2", "-z", "--untracked-files=normal", "--ignored=matching", "--ignore-submodules=all", "--no-renames"];
    if !below.is_empty() { args.extend(["--", below.as_str()]); }
    let (code, said) = run.ask(&args, None)?;
    if code != 0 { return None; }
    read(&said, &top, root)
}
/// Whether a name in git's list can only mean something inside the project.
fn tame(n: &[u8]) -> bool {
    !n.iter().any(|c| matches!(c, b'\\' | b':')) && n.split(|&c| c == b'/').all(|p| !p.is_empty() && !p.iter().all(|&c| c == b'.' || c == b' '))
}
/// The mark of one file or folder: its own, or that of a folder around it that has one as a whole. Fast.
pub fn of(marks: &HashMap<PathBuf, Mark>, p: &Path) -> Option<Mark> {
    marks.get(p).copied().or_else(|| p.ancestors().skip(1).find_map(|a| marks.get(&a.join("*")).copied()))
}
/// The name of the branch, or the first letters of the state when there is none. Reads two small files at most.
pub fn branch(root: &Path) -> Option<String> {
    let (_, at) = project(root)?;
    let home = folder(&at).ok()??;
    let t = dir::note(&home.join("HEAD"))?;
    let t = t.lines().next()?.trim();
    let b = match t.strip_prefix("ref:") { Some(r) => { let r = r.trim(); r.strip_prefix("refs/heads/").unwrap_or(r) } None => t.get(..7).filter(|_| t.len() >= 40 && t.bytes().all(|c| c.is_ascii_hexdigit()))? };
    // Git's own word for "look elsewhere".
    (!b.is_empty() && b != ".invalid").then(|| b.chars().filter(|c| !c.is_control()).take(200).collect())
}

/// The folder of the project that `root` lies in, and its `.git`.
fn project(root: &Path) -> Option<(PathBuf, PathBuf)> {
    if !local(root) || root.components().any(|c| c.as_os_str().eq_ignore_ascii_case(".git")) { return None; }
    let top = root.ancestors().find(|a| dir::here(&a.join(".git")))?;
    Some((top.to_path_buf(), top.join(".git")))
}
/// Whether a path begins with a drive of this PC and no part of the way leads to another one. What is not there
/// counts as local: nobody has to be asked for it.
fn local(p: &Path) -> bool {
    let mut c = p.components();
    let Some(Component::Prefix(d)) = c.next() else { return false };
    let std::path::Prefix::Disk(d) = d.kind() else { return false };
    if c.next() != Some(Component::RootDir) || c.any(|c| !matches!(c, Component::Normal(_))) { return false; }
    let name = [d as u16, 58, 92, 0];
    // 2 for sticks, 3 for disks, 6 for memory. 4 is another computer.
    if !matches!(unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(name.as_ptr()) }, 2 | 3 | 6) { return false; }
    let v: Vec<&Path> = p.ancestors().collect();
    for a in v.into_iter().rev().skip(1) { if !dir::here(a) { return !a.to_string_lossy().ends_with(['.', ' ']); } if dir::leads_out(a) { return false; } }
    true
}
/// A path written in one of git's files, seen from `base`. Only ways that stay on this PC.
fn way(base: &Path, s: &str) -> Result<PathBuf, ()> {
    let s = s.trim_end_matches(['\r', '\n']).replace('/', "\\");
    let b = s.as_bytes();
    let full = b.len() > 2 && b[0].is_ascii_alphabetic() && &b[1..3] == b":\\";
    // Another computer, the top of whatever drive, a stream, or letters that can't be read.
    if b.is_empty() || b[0] == b'\\' || s[if full { 2 } else { 0 }..].contains([':', '\u{fffd}', '"']) || s.chars().any(char::is_control) { return Err(()); }
    let mut out = PathBuf::new();
    for c in base.join(&s).components() { match c { Component::ParentDir => { if out.parent().is_some() { out.pop(); } } Component::CurDir => {} c => out.push(c) } }
    if local(&out) { Ok(out) } else { Err(()) }
}
/// Whether a link ends on this PC. One whose end is gone does as well, as long as it was here.
fn stays(p: &Path) -> bool {
    if !dir::leads_out(p) { return true; }
    let Ok(to) = std::fs::read_link(dir::exact(p)) else { return false };
    let to = to.to_string_lossy();
    p.parent().is_some_and(|d| way(d, to.strip_prefix(r"\\?\").unwrap_or(&to)).is_ok())
}
/// A small file, if it is there and can be read without asking anybody.
fn small(p: &Path, most: u64) -> Result<Option<String>, ()> {
    use std::io::Read;
    if !dir::here(p) { return Ok(None); }
    if dir::leads_out(p) || dir::online(p) { return Err(()); }
    let mut b = vec![];
    std::fs::File::open(dir::exact(p)).and_then(|f| f.take(most + 1).read_to_end(&mut b)).map_err(|_| ())?;
    if b.len() as u64 > most { return Err(()); }
    Ok(Some(String::from_utf8_lossy(&b).into_owned()))
}
/// The folder behind a `.git`, which is that folder itself or a file that names it. `Ok(None)`: neither.
fn folder(at: &Path) -> Result<Option<PathBuf>, ()> {
    if !local(at) { return Err(()); }
    let Ok(m) = std::fs::metadata(dir::exact(at)) else { return Ok(None) };
    if m.is_dir() { return Ok(Some(at.to_path_buf())); }
    let Some(t) = small(at, 64 << 10)? else { return Ok(None) };
    let Some(t) = t.strip_prefix("gitdir:") else { return Ok(None) };
    way(at.parent().ok_or(())?, t.trim_start()).map(Some)
}
/// The same, after looking whether everything git reads in there stays on this PC.
fn sound(at: &Path) -> Result<Option<PathBuf>, ()> {
    let Some(d) = folder(at)? else { return Ok(None) };
    plain(&d)?;
    if let Some(t) = small(&d.join("commondir"), 64 << 10)? { plain(&way(&d, &t)?)?; }
    Ok(Some(d))
}
fn plain(d: &Path) -> Result<(), ()> {
    no_links(d, 0)?;
    for f in ["config", "config.worktree"] {
        let Some(t) = small(&d.join(f), SETTINGS)? else { continue };
        let t = t.to_ascii_lowercase().replace("\\\r\n", "").replace("\\\n", "");
        // Files that git would open wherever they lie. The rest is settled in `marks` and `Run`.
        if ["[include", "excludesfile", "attributesfile", "orderfile", "virtualfilesystem"].iter().any(|w| t.contains(w)) || t.lines().any(|l| l.contains("refstorage") && l.contains('/')) { return Err(()); }
    }
    stores(&d.join("objects"), 0)
}
/// Where the content lies may name further places, and those again.
fn stores(d: &Path, level: u8) -> Result<(), ()> {
    if level > 5 { return Err(()); }
    let Some(t) = small(&d.join("info\\alternates"), 64 << 10)? else { return Ok(()) };
    for l in t.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) { let o = way(d, l)?; no_links(&o, 0)?; stores(&o, level + 1)?; }
    Ok(())
}
/// Git makes no links in its own folder.
fn no_links(d: &Path, level: u8) -> Result<(), ()> {
    if level > 40 { return Err(()); }
    let (mut dirs, mut bad) = (vec![], false);
    if !dir::here(d) { return Ok(()); }
    let _ = dir::each(d, |r| {
        bad |= r.attrs & AWAY != 0;
        if r.is_link() || r.is_dir() {
            let name = <OsString as std::os::windows::ffi::OsStringExt>::from_wide(r.name);
            // Parts of other projects, which are looked at when their turn comes, and what `status` never reads.
            let other = level == 0 && ["modules", "worktrees", "lfs"].iter().any(|w| name.eq_ignore_ascii_case(w));
            let p = d.join(name);
            if r.is_link() && dir::is_link(&p) { bad = true; } else if !other && r.is_dir() { dirs.push(p); }
        }
    });
    if bad { return Err(()); }
    dirs.iter().try_for_each(|p| no_links(p, level + 1))
}

/// Goes through the folders git will go through. In each of them it looks for a `.git`, and follows what is
/// written there. `None`: something leads away, or there is too much.
fn look_over(root: &Path, run: &Run) -> Option<()> {
    // The rules in the folders above count as well.
    for a in root.ancestors().skip(1).take_while(|a| a.starts_with(run.top)) { for f in [".gitignore", ".gitattributes"] { let p = a.join(f); if dir::here(&p) && (dir::leads_out(&p) || dir::online(&p)) { return None; } } }
    let w = Walk { run, bad: AtomicBool::new(false), count: AtomicUsize::new(0), later: Mutex::new(vec![]) };
    // Threads of its own: a slow disk must not hold up a search.
    let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().ok()?;
    pool.scope(|s| w.folder(s, root.to_path_buf(), 0, true));
    let later = std::mem::take(&mut *w.later.lock().ok()?);
    if w.bad.load(Relaxed) { return None; }
    if later.is_empty() { return Some(()); }
    // Large folders that usually are ignored. Git does not go into those that are.
    let names: Vec<String> = later.iter().map(|p| p.0.strip_prefix(run.top).ok().and_then(|p| p.to_str()).map(|p| p.replace('\\', "/"))).collect::<Option<_>>()?;
    let (code, said) = run.ask(&["check-ignore", "-z", "--stdin"], Some(names.join("\0").into_bytes()))?;
    let said = if code == 0 { String::from_utf8_lossy(&said).into_owned() } else { String::new() };
    let out: std::collections::HashSet<&str> = said.split('\0').collect();
    pool.scope(|s| for ((p, level), n) in later.into_iter().zip(&names) { if !out.contains(n.as_str()) { w.folder(s, p, level, false); } });
    (!w.bad.load(Relaxed)).then_some(())
}
struct Walk<'a> { run: &'a Run<'a>, bad: AtomicBool, count: AtomicUsize, later: Mutex<Vec<(PathBuf, usize)>> }
impl<'a> Walk<'a> {
    /// `ask`: put off what is probably ignored.
    fn folder<'s>(&'s self, s: &rayon::Scope<'s>, p: PathBuf, level: usize, ask: bool) {
        if self.bad.load(Relaxed) { return; }
        if level > DEEP || self.count.fetch_add(1, Relaxed) > FOLDERS || self.run.over() { self.bad.store(true, Relaxed); return; }
        let (mut dirs, mut bad) = (vec![], false);
        let _ = dir::each(&p, |r| {
            // Git may read any file to compare it, and that would fetch this one.
            bad |= r.attrs & AWAY != 0;
            let git = r.name.first() == Some(&46) && r.name.len() < 16 && r.name.get(1).is_some_and(|c| matches!(c, 71 | 103));
            if !r.is_dir() && !git { return; }
            let name = String::from_utf16_lossy(r.name).to_lowercase();
            let full = p.join(<OsString as std::os::windows::ffi::OsStringExt>::from_wide(r.name));
            if name == ".git" { if p != self.run.top { bad |= sound(&full).is_err(); } return; }
            let link = r.is_link() && dir::is_link(&full);
            if link && (r.is_dir() || matches!(name.as_str(), ".gitignore" | ".gitattributes")) && dir::leads_out(&full) { bad |= !stays(&full); return; }
            // Git goes through the older kind of link and not through the newer one.
            if r.is_dir() && !(link && !junction(&full)) { dirs.push((full, crate::kind::pruned(&name) || matches!(name.as_str(), "target" | "dist" | "build" | "out" | "vendor" | "bin" | "obj"))); }
        });
        if bad { self.bad.store(true, Relaxed); return; }
        for (d, big) in dirs {
            if big && ask {
                if sound(&d.join(".git")).is_err() { self.bad.store(true, Relaxed); return; }
                if let Ok(mut l) = self.later.lock() { l.push((d, level + 1)); }
            } else { s.spawn(move |s| self.folder(s, d, level + 1, ask)); }
        }
    }
}
fn junction(p: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::*;
    unsafe {
        let mut d: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileW(dir::wide(p, "").as_ptr(), &mut d);
        if h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE { return true; }
        FindClose(h);
        d.dwReserved0 != 0xA000_000C
    }
}

/// The installed git, looked for once: a full path from PATH, and never a name that some folder could fill.
fn git() -> Option<&'static Path> {
    static G: OnceLock<Option<PathBuf>> = OnceLock::new();
    G.get_or_init(|| {
        let p = std::env::split_paths(&std::env::var_os("PATH")?).filter(|d| local(d)).map(|d| d.join("git.exe")).find(|p| p.is_file())?;
        // The one in PATH often only starts the real one, which would then go on when the first is stopped.
        let real = p.parent().filter(|d| d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("cmd") || n.eq_ignore_ascii_case("bin"))).and_then(Path::parent).and_then(|d| ["ucrt64", "mingw64", "clangarm64", "mingw32"].iter().map(|m| d.join(m).join("bin\\git.exe")).find(|p| p.is_file()));
        Some(real.unwrap_or(p))
    }).as_deref()
}
struct Run<'a> { git: &'a Path, top: &'a Path, set: Vec<(String, &'static str)>, until: Instant, stop: &'a AtomicBool }
impl Run<'_> {
    fn over(&self) -> bool { self.stop.load(Relaxed) || Instant::now() > self.until }
    /// Starts git without a window, and gives how it ended and what it said.
    fn ask(&self, args: &[&str], tell: Option<Vec<u8>>) -> Option<(i32, Vec<u8>)> {
        use std::io::{Read, Write};
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        if self.over() { return None; }
        let mut c = Command::new(self.git);
        // Git starts beside itself, so that a part of it that is missing is not looked for among the files.
        c.current_dir(self.git.parent()?).args(["-c", "core.fsmonitor=false", "-c", "core.hooksPath=NUL"]).arg("-C").arg(self.top).args(args).creation_flags(0x0800_0000);
        for (k, _) in std::env::vars_os() { if k.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") { c.env_remove(k); } }
        let set = [
            // What starts programs.
            ("core.fsmonitor", "false"), ("core.useBuiltinFSMonitor", "false"), ("core.hooksPath", "NUL"), ("core.askPass", ""), ("credential.helper", ""), ("core.pager", ""), ("gc.auto", "0"), ("maintenance.auto", "false"),
            // What goes online, for instance to fetch content that is missing here.
            ("protocol.allow", "never"),
            // Projects inside this one bring settings of their own.
            ("diff.ignoreSubmodules", "all"), ("submodule.recurse", "false"), ("status.submoduleSummary", "false"),
            // A folder that only looks like the inside of `.git`.
            ("safe.bareRepository", "explicit"),
            ("core.untrackedCache", "false"), ("core.longPaths", "true"), ("status.renames", "false"),
        ];
        let set = set.iter().map(|(k, v)| (*k, *v)).chain(self.set.iter().map(|(k, v)| (k.as_str(), *v)));
        let mut n = 0;
        for (k, v) in set { c.env(format!("GIT_CONFIG_KEY_{n}"), k).env(format!("GIT_CONFIG_VALUE_{n}"), v); n += 1; }
        let above = self.top.parent().map(|p| p.as_os_str().to_owned()).unwrap_or_default();
        // Git would take the rest for another folder.
        if above.to_string_lossy().contains(';') { return None; }
        c.env("GIT_CONFIG_COUNT", n.to_string()).env("GIT_OPTIONAL_LOCKS", "0").env("GIT_NO_LAZY_FETCH", "1").env("GIT_ALLOW_PROTOCOL", "none").env("GIT_TERMINAL_PROMPT", "0").env("GIT_ASKPASS", "").env("SSH_ASKPASS", "")
            // This folder and no other: not one further up, and not one that the settings name.
            .env("GIT_CEILING_DIRECTORIES", above).env("GIT_WORK_TREE", self.top);
        let mut child = c.stdin(if tell.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        if let (Some(t), Some(mut i)) = (tell, child.stdin.take()) { std::thread::spawn(move || { let _ = i.write_all(&t); }); }
        let out = child.stdout.take()?;
        let (send, get) = std::sync::mpsc::channel();
        std::thread::spawn(move || { let mut b = vec![]; let ok = out.take(ANSWER + 1).read_to_end(&mut b).is_ok() && b.len() as u64 <= ANSWER; let _ = send.send(ok.then_some(b)); });
        let mut said = None;
        loop {
            if said.is_none() {
                match get.recv_timeout(Duration::from_millis(10)) { Ok(Some(b)) => said = Some(b), Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {} _ => { let _ = child.kill(); let _ = child.wait(); return None; } }
            }
            if said.is_some() { match child.try_wait() { Ok(Some(s)) => return Some((s.code()?, said?)), Ok(None) => std::thread::sleep(Duration::from_millis(1)), Err(_) => return None } }
            if self.over() { let _ = child.kill(); let _ = child.wait(); return None; }
        }
    }
}
/// Git's answer, one entry after the other with a zero between them.
fn read(said: &[u8], top: &Path, root: &Path) -> Option<HashMap<PathBuf, Mark>> {
    let mut out: HashMap<PathBuf, Mark> = HashMap::new();
    let mut it = said.split(|&c| c == 0);
    let mut n = 0;
    while let Some(e) = it.next() {
        let e = String::from_utf8_lossy(e);
        let (kind, rest) = e.split_once(' ').unwrap_or((&e, ""));
        let xy = rest.as_bytes();
        let (mark, skip) = match kind {
            "?" => (Mark::New, 0),
            "!" => (Mark::Ignored, 0),
            "u" => (Mark::Conflict, 9),
            "1" | "2" if xy.len() > 1 => {
                if kind == "2" { it.next(); }
                (match (xy[0], xy[1]) { (_, b'A') => Mark::New, (_, b'.') => Mark::Staged, _ => Mark::Changed }, if kind == "2" { 8 } else { 7 })
            }
            _ => continue,
        };
        let Some(name) = rest.splitn(skip + 1, ' ').nth(skip) else { continue };
        let whole = name.ends_with('/');
        let rel = PathBuf::from(name.trim_end_matches('/').replace('/', "\\"));
        if rel.as_os_str().is_empty() || rel.components().any(|c| !matches!(c, Component::Normal(_))) { continue; }
        n += 1;
        if n > FILES { return None; }
        let p = top.join(rel);
        if whole { out.insert(p.join("*"), mark); }
        if mark != Mark::Ignored {
            for a in p.ancestors().skip(1).take_while(|a| a.starts_with(root)) {
                match out.get_mut(a) { Some(m) if m.weight() >= mark.weight() => break, Some(m) => *m = mark, None => { out.insert(a.to_path_buf(), mark); } }
            }
        }
        out.insert(p, mark);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_that_lead_out_of_the_project() {
        for n in ["a", "a/b.txt", ".gitignore", "a/..b/c.", "ä/ö ü"] { assert!(super::tame(n.as_bytes()), "{n}"); }
        for n in ["//far/share/x", "/x", "a//b", "a/", "..", "a/../b", "./a", "a\\b", "C:/x", "a:b", "a/.. /b"] { assert!(!super::tame(n.as_bytes()), "{n}"); }
    }
}
