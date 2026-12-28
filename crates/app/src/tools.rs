//! Other programs Tide can hand a folder to. Each is started by its full path, with the folder as one plain
//! argument or as the place it starts in: names of folders never pass through a command line that could read
//! something else into them.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Tool { pub name: &'static str, pub glyph: &'static str, exe: PathBuf, first: Vec<&'static str> }

fn at(var: &str, rest: &str) -> Option<PathBuf> { std::env::var_os(var).map(|v| PathBuf::from(v).join(rest)).filter(|p| p.is_file()) }
/// The editors on this PC, looked for once.
pub fn found() -> &'static [Tool] {
    static T: OnceLock<Vec<Tool>> = OnceLock::new();
    T.get_or_init(|| {
        let code = |name, dir: &str, exe: &str| ["LOCALAPPDATA\\Programs", "ProgramFiles"].into_iter().find_map(|r| { let (v, sub) = r.split_once('\\').unwrap_or((r, "")); at(v, &format!("{sub}\\{dir}\\{exe}").trim_start_matches('\\').to_string()) }).map(|exe| Tool { name, glyph: "\u{E943}", exe, first: vec![] });
        let mut v: Vec<Tool> = [code("VS Code", "Microsoft VS Code", "Code.exe"), code("Cursor", "cursor", "Cursor.exe"), code("Windsurf", "Windsurf", "Windsurf.exe"), code("VSCodium", "VSCodium", "VSCodium.exe"), code("Zed", "Zed", "Zed.exe"), code("Sublime Text", "Sublime Text", "sublime_text.exe")].into_iter().flatten().take(1).collect();
        // A script, which Windows can only run through its command prompt. Rust refuses names it can't hand over safely.
        v.extend(at("USERPROFILE", r".t3\bin\t3.cmd").map(|exe| Tool { name: "T3 Code", glyph: "\u{E8F2}", exe, first: vec!["app"] }));
        v
    })
}
pub fn editor() -> Option<&'static Tool> { found().iter().find(|t| t.name != "T3 Code") }
pub fn open(name: &str, p: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    let Some(t) = found().iter().find(|t| t.name == name) else { return false };
    std::process::Command::new(&t.exe).args(&t.first).arg(p).current_dir(system()).creation_flags(0x0800_0000).spawn().is_ok()
}
pub fn system() -> PathBuf { std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| r"C:\Windows".into()) }
/// The terminal starts in the folder, so the folder's name is never part of a command. Windows Terminal
/// would take a semicolon in it for the start of another one.
pub fn terminal(d: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    let go = |exe: PathBuf, args: &[&str], flags: u32| std::process::Command::new(exe).args(args).current_dir(d).creation_flags(flags).spawn().is_ok();
    let wt = std::env::var_os("LOCALAPPDATA").map(|v| PathBuf::from(v).join(r"Microsoft\WindowsApps\wt.exe")).filter(|p| std::fs::symlink_metadata(p).is_ok());
    if let Some(wt) = wt { if go(wt, &["-d", "."], 0) { return true; } }
    // With a console of its own, as Tide has none.
    go(system().join(r"System32\WindowsPowerShell\v1.0\powershell.exe"), &["-NoLogo"], 0x10)
}
pub fn explorer(p: Option<&Path>) { let _ = std::process::Command::new(system().join("explorer.exe")).args(p).current_dir(system()).spawn(); }
/// The project's page, in the browser. The only addresses Tide ever opens are the ones written here.
pub fn page(what: &str) { crate::shell::web(match what { "news" => "https://github.com/lokki007/tide/releases", "tip" => "https://xt3.gumroad.com/l/tide", _ => "https://github.com/lokki007/tide" }); }
