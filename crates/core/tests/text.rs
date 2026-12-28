use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tide_core::code::{colour, tongue, Ink, Lang, State};
use tide_core::notes::{self, Block, Mark as Dot, Side};
use tide_core::{diff, git, table, tree};

const NO: AtomicBool = AtomicBool::new(false);
/// A folder of our own that goes away again.
struct Dir(PathBuf);
impl Dir {
    fn new() -> Dir { static N: AtomicU32 = AtomicU32::new(0); let p = std::env::temp_dir().join(format!("tide-text-{}-{}", std::process::id(), N.fetch_add(1, Relaxed))); std::fs::create_dir_all(&p).unwrap(); Dir(p) }
    fn put(&self, n: &str, t: impl AsRef<[u8]>) -> PathBuf { let p = self.0.join(n); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(&p, t).unwrap(); p }
}
impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
/// The same numbers every time, so that a failure can be looked at again.
struct Dice(u64);
impl Dice { fn roll(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 % n as u64) as usize } }
/// Tests are built without the compiler's help in making them fast.
fn quick(what: &str, most: u64, f: impl FnOnce()) { let t = Instant::now(); f(); let e = t.elapsed(); println!("{what}: {e:?}"); assert!(e < Duration::from_millis(if cfg!(debug_assertions) { most * 25 } else { most }), "{what} took {e:?}"); }

const LANGS: [Lang; 27] = [Lang::Plain, Lang::Rust, Lang::Js, Lang::Py, Lang::C, Lang::Cpp, Lang::Cs, Lang::Go, Lang::Java, Lang::Kotlin, Lang::Swift, Lang::Php, Lang::Ruby, Lang::Lua, Lang::Gd, Lang::Sh, Lang::Ps, Lang::Bat, Lang::Sql, Lang::Css, Lang::Html, Lang::Json, Lang::Toml, Lang::Yaml, Lang::Ini, Lang::Md, Lang::Diff];
/// Every piece of a text with its colour, without the plain ones and the signs.
fn inks(l: Lang, t: &str) -> Vec<(String, Ink)> {
    let (mut st, mut out) = (State::default(), vec![]);
    for line in t.lines() {
        let (r, s) = colour(l, line, st);
        st = s;
        let mut at = 0;
        for (n, k) in r { if !matches!(k, Ink::Plain | Ink::Sign) { out.push((line[at..at + n].to_string(), k)); } at += n; }
        assert_eq!(at, line.len());
    }
    out
}
fn has(l: Lang, t: &str, want: &[(&str, Ink)]) { let v = inks(l, t); for w in want { assert!(v.iter().any(|(s, k)| (s.as_str(), *k) == *w), "{l:?}: {w:?} is not in {v:?}"); } }

#[test]
fn colours_the_usual() {
    use Ink::*;
    has(Lang::Rust, "pub fn go<'a>(x: &'a str) -> u8 { b'\\'' as u8 + 0x1f } // end", &[("pub", Word), ("go", Name), ("'a", Type), ("str", Type), ("b'\\''", Text), ("0x1f", Number), ("// end", Note)]);
    has(Lang::Rust, "let s = r#\"one \"two\"\nthree\"# + 1.5e-3; 0..9", &[("r#\"one \"two\"", Text), ("three\"#", Text), ("1.5e-3", Number), ("0", Number), ("9", Number)]);
    has(Lang::Rust, "/* a /* b */ still\nhere */ let x = 1;", &[("/* a /* b */ still", Note), ("here */", Note), ("let", Word)]);
    has(Lang::C, "/* a /* b */ int x;", &[("/* a /* b */", Note), ("int", Type)]);
    has(Lang::C, "#include <stdio.h> // in", &[("#include", Word), (" <stdio.h> ", Text), ("// in", Note)]);
    has(Lang::Cpp, "auto s = R\"x(a )\" b\nc)x\"; return;", &[("R\"x(a )\" b", Text), ("c)x\"", Text), ("return", Word)]);
    has(Lang::Js, "const a = `x ${b({c: 'd'})} y`; a / 2 / 3; s.replace(/[/\"]+/g, '')", &[("const", Word), ("`x ", Text), ("'d'", Text), (" y`", Text), ("/[/\"]+/g", Text), ("replace", Name), ("2", Number)]);
    has(Lang::Js, "<p>Don't</p>; return x", &[("return", Word)]);
    has(Lang::Py, "def f(a):\n  '''long\n  text''' # no\n  return f\"{a}\" if None else @x", &[("f", Name), ("'''long", Text), ("  text'''", Text), ("# no", Note), ("None", Number)]);
    has(Lang::Go, "func (a *T) Go(s []string) { x := `raw\n\\` }", &[("Go", Name), ("string", Type), ("`raw", Text), ("\\`", Text)]);
    has(Lang::Cs, "var a = @\"C:\\\"; string b = \"c\"; Console.WriteLine(b);", &[("@\"C:\\\"", Text), ("string", Type), ("Console", Type), ("WriteLine", Name)]);
    has(Lang::Sh, "cat <<'END' > x\nif $a\nEND\nif [ $# -gt 1 ]; then echo \"${x#y}\" # note", &[("if $a", Text), ("END", Word), ("if", Word), ("$#", Name), ("# note", Note)]);
    has(Lang::Ps, "Get-ChildItem $home -Filter *.txt <# a\nb #> | % { \"`\"x\" }", &[("Get-ChildItem", Name), ("$home", Name), ("<# a", Note), ("b #>", Note), ("\"`\"x\"", Text)]);
    has(Lang::Bat, "@REM hello\nset a=\"b\"\nremove x", &[("REM hello", Note), ("set", Word), ("\"b\"", Text)]);
    has(Lang::Sql, "SELECT 'it''s' FROM t -- c", &[("SELECT", Word), ("'it''s'", Text), ("-- c", Note)]);
    has(Lang::Lua, "--[[ a\n]] local x = [==[ ]] ]==] -- b", &[("--[[ a", Note), ("]]", Note), ("local", Word), ("[==[ ]] ]==]", Text), ("-- b", Note)]);
    has(Lang::Php, "<b>x</b><?php echo $a; ?><i>", &[("b", Word), ("echo", Word), ("$a", Name), ("i", Word)]);
    has(Lang::Ruby, "def go\n  x = <<~END\n    if\n  END\nend", &[("go", Name), ("    if", Text), ("  END", Word), ("end", Word)]);
    has(Lang::Css, "a:hover{color:#fff;margin:-2px}\n.b { background: url(x) } /* c", &[("a", Word), ("color", Name), ("#fff", Number), ("margin", Name), ("-2px", Number), (".b", Type), ("background", Name), ("/* c", Note)]);
    has(Lang::Html, "<!-- a\nb --><p class=\"c\">x &amp; y</p><script>let a = '</p>'\nlet b</script><style>p{color:red}</style>", &[("b -->", Note), ("p", Word), ("class", Name), ("\"c\"", Text), ("&amp;", Number), ("let", Word), ("'</p>'", Text), ("script", Word), ("color", Name)]);
    has(Lang::Json, "{\"a b\": \"c\", \"d\": [1, -2.5, true]}", &[("\"a b\"", Name), ("\"c\"", Text), ("2.5", Number), ("true", Number)]);
    has(Lang::Toml, "[a.b]\nc = \"d\" # e\nf = '''x\ny'''", &[("[a.b]", Type), ("c ", Name), ("\"d\"", Text), ("# e", Note), ("y'''", Text)]);
    has(Lang::Yaml, "a: |\n  b: c\nd: 'e' # f\n- g: true", &[("a", Name), ("  b: c", Text), ("d", Name), ("'e'", Text), ("# f", Note), ("g", Name), ("true", Number)]);
    has(Lang::Ini, "; a\n[b]\nc=on", &[("; a", Note), ("[b]", Type), ("c", Name), ("on", Number)]);
    has(Lang::Md, "# T\n```rust\nlet a;\n```\nlet `b`", &[("# T", Word), ("let", Word), ("`b`", Text)]);
    has(Lang::Diff, "@@ -1 @@\n+a\n-b", &[("@@ -1 @@", Type), ("+a", Text), ("-b", Word)]);
    has(Lang::Kotlin, "fun a() = \"\"\"x\ny\"\"\"", &[("fun", Word), ("a", Name), ("y\"\"\"", Text)]);
    has(Lang::Gd, "@onready var a: Vector2 = $Node", &[("@onready", Type), ("var", Word), ("Vector2", Type), ("$Node", Name)]);
}
#[test]
fn knows_the_language() {
    for (s, l) in [("C:\\a\\b.RS", Lang::Rust), ("x.tsx", Lang::Js), ("a/.bashrc", Lang::Sh), ("Cargo.lock", Lang::Toml), ("#!/usr/bin/env -S python3.11 -u", Lang::Py), ("#!/bin/sh", Lang::Sh), ("<?php", Lang::Php), ("<!DOCTYPE html>", Lang::Html), ("<?xml version='1.0'?>", Lang::Html), ("diff --git a/x b/x", Lang::Diff), ("{\"a\":1}", Lang::Json), ("hello there", Lang::Plain), ("", Lang::Plain), ("<", Lang::Plain), ("é", Lang::Plain)] { assert_eq!(Lang::of(s), l, "{s}"); }
    for (s, l) in [("ts", Lang::Js), ("C++", Lang::Cpp), ("rust,ignore", Lang::Rust), ("", Lang::Plain), ("../x", Lang::Plain), ("json5 title=x", Lang::Json)] { assert_eq!(tongue(s), l, "{s}"); }
    for l in LANGS { assert!(!l.word().is_empty()); }
}
#[test]
fn colours_fit_whatever_comes() {
    const BITS: &[&str] = &["\"", "'", "`", "\\", "/*", "*/", "//", "#", "<", ">", "</", "<!--", "-->", "<script", "</script>", "<style>", "<?php", "?>", "${", "{", "}", "$", "@", "\"\"\"", "'''", "r#\"", "\"#", "R\"x(", ")x\"", "[[", "]]", "--[==[", "]==]", "<<EOF", "EOF", "<<<", "|", ":", ": |", "- ", "=", "[", "]", "```", "~~~rust", "é", "日本", "🙂", " ", "\t", "0x", "1e", "1.", "a", "let", "fn", "class", "&amp;", "rem ", "::", "\u{0}", "\u{a0}", "%", "(", ")", ";", ","];
    let mut d = Dice(7);
    for l in LANGS {
        for _ in 0..400 {
            let mut st = State::default();
            for _ in 0..12 {
                let s: String = (0..d.roll(14)).map(|_| BITS[d.roll(BITS.len())]).collect();
                let (r, next) = colour(l, &s, st);
                let mut at = 0;
                for (n, _) in &r { assert!(*n > 0); at += n; assert!(s.is_char_boundary(at), "{l:?} {s:?}"); }
                assert_eq!(at, s.len(), "{l:?} {s:?}");
                // The same answer for the same question: a window may colour any line again.
                assert_eq!(colour(l, &s, st).1, next);
                st = next;
            }
        }
    }
}
#[test]
fn colours_are_quick() {
    let code = include_str!("../src/index.rs");
    let mut t = String::new();
    while t.len() < 1 << 20 { t.push_str(code); }
    let _ = colour(Lang::Rust, "x", State::default());
    quick("1 MB of code", 200, || { let mut st = State::default(); for l in t.lines() { st = colour(Lang::Rust, l, st).1; } });
    // One line without an end, made to be looked at again and again.
    for l in LANGS { for w in ["'", "\"a", "`${", "<a \"", "/[", "](", "](<", "<<A ", "[=", "R\"", "r#", "&", "| ", "a:", "a-", "$", "@", "<?", "<!--", "{{", "/x", "`", "``", "é\"", "日/"] {
        let s = w.repeat((1 << 20) / w.len());
        quick(&format!("{l:?} {w}"), 150, || { let (r, st) = colour(l, &s, State::default()); assert_eq!(r.iter().map(|r| r.0).sum::<usize>(), s.len()); colour(l, &s, st); });
    } }
}

fn plain(r: &[notes::Run]) -> String { r.iter().map(|r| r.text.as_str()).collect() }
/// Runs in short: `*` strong, `/` slanted, `#` code, `-` struck, `>` with an address.
fn brief(r: &[notes::Run]) -> String { r.iter().map(|r| { let mut s = String::new(); for (on, c) in [(r.strong, '*'), (r.slanted, '/'), (r.code, '#'), (r.struck, '-')] { if on { s.push(c); } } s += &r.text; if let Some(l) = &r.link { s += &format!(">{l}"); } format!("[{s}]") }).collect() }
fn para(t: &str) -> String { match &notes::read(t)[..] { [Block::Para(r)] => brief(r), b => panic!("{t:?}: {b:?}") } }

#[test]
fn notes_have_their_looks() {
    for (t, w) in [
        ("a **b** *c* ~~d~~ `e`", "[a ][*b][ ][/c][ ][-d][ ][#e]"), ("***a** b*", "[*/a][/ b]"), ("**a *b* c**", "[*a ][*/b][* c]"),
        ("snake_case_name and 2 * 3 * 4", "[snake_case_name and 2 * 3 * 4]"), ("_a_ __b__", "[/a][ ][*b]"), ("*a", "[*a]"), ("a\\*b\\*", "[a*b*]"), ("**", "[**]"),
        ("[a *b*](c.md \"t\") d", "[a >c.md][/b>c.md][ d]"), ("[a](<b c>)", "[a>b c]"), ("[a](b(c)d)", "[a>b(c)d]"), ("[a] (b)", "[[a] (b)]"), ("[a](b", "[[a](b]"),
        ("see https://x.org/a_b_(c). End", "[see ][https://x.org/a_b_(c)>https://x.org/a_b_(c)][. End]"), ("<https://x.org>", "[https://x.org>https://x.org]"),
        ("`` a`b ``", "[#a`b]"), ("`a", "[`a]"), ("&lt;b&gt; &amp;amp; &nope; &#65; &#0;", "[<b> &amp; &nope; A &#0;]"),
        ("a<br>b <b>c</b> <!-- no --> d", "[a\nb c  d]"), ("Vec<String> and <your name>", "[Vec<String> and <your name>]"), ("1 < 2 <3", "[1 < 2 <3]"), ("one  \ntwo\nthree\\\nfour", "[one\ntwo three\nfour]"),
        ("[a][x] [x] [y]\n\n[X]: z.md", "[a>z.md][ ][x>z.md][ [y]]"), ("<a href=\"javascript:x\">hi</a>", "[hi]"), ("x ![a](b.png) y", "[x a y]"),
    ] { assert_eq!(para(t), w, "{t:?}"); }
}
#[test]
fn notes_have_their_blocks() {
    let b = notes::read("---\ntitle: x\n---\n# One #\nTwo\n---\n\ntext\nmore\n\n- a\n  goes on\n  - b\n\n    more b\n- [x] c\n\n3. d\n3. e\n\n> q *r*\n> > s\nlazy\n\n```rust x\nfn a() {}\n\n```\n    \n\n    code\n\n      in\n\nend\n\n***\n![p](q.png) ![r](s.png)\n");
    let s: Vec<String> = b.iter().map(|b| match b {
        Block::Head(n, r) => format!("h{n} {}", plain(r)), Block::Para(r) => format!("p {}", plain(r)), Block::Item { depth, mark, runs } => format!("i{depth} {} {}", match mark { Dot::Dot => "•".into(), Dot::Number(n) => format!("{n}."), Dot::Box(b) => format!("{b}"), Dot::On => "+".into() }, plain(runs)),
        Block::Quote(n, r) => format!("q{n} {}", plain(r)), Block::Code(l, v) => format!("c {l} {v:?}"), Block::Rule => "-".into(), Block::Picture(a, l) => format!("pic {a} {l}"), Block::Table { .. } => "t".into(),
    }).collect();
    assert_eq!(s, ["c yaml [\"title: x\"]", "h1 One", "h2 Two", "p text more", "i0 • a goes on", "i1 • b", "i1 + more b", "i0 true c", "i0 3. d", "i0 4. e", "q1 q r", "q2 s lazy", "c rust x [\"fn a() {}\", \"\"]", "c  [\"code\", \"\", \"  in\"]", "p end", "-", "pic p q.png", "pic r s.png"]);
    let b = notes::read("a | b | c\n:-- | :-: | --:\n1 | `x` \\| y\n| | 5 | 6 | 7 |\n\nafter");
    let Block::Table { rows, sides } = &b[0] else { panic!("{b:?}") };
    assert_eq!(sides, &[Side::Left, Side::Middle, Side::Right]);
    assert_eq!(rows.iter().map(|r| r.iter().map(|c| plain(c)).collect::<Vec<_>>()).collect::<Vec<_>>(), [vec!["a", "b", "c"], vec!["1", "x | y"], vec!["", "5", "6"]]);
    assert_eq!(b.len(), 2);
    let b = notes::read("<script>\nsteal()\n</script>\n<div align=\"center\">\n  <h1>T</h1>\n  <img src=\"http://x/y.png\" alt=\"A > b\">\n</div>\n\n<!--\nno\n--> yes");
    assert_eq!(b.iter().map(|b| if let Block::Para(r) = b { plain(r) } else { panic!("{b:?}") }).collect::<Vec<_>>(), ["T\nA > b", "yes"]);
    let b = notes::read("> [!WARNING]\n> mind *it*\n> - one\n> ## Two");
    assert_eq!(b.iter().map(|b| if let Block::Quote(1, r) = b { brief(r) } else { panic!("{b:?}") }).collect::<Vec<_>>(), ["[*Warning]", "[mind ][/it]", "[• one]", "[*Two]"]);
    assert!(notes::read("").is_empty() && notes::read("\n \n\t\n").is_empty());
}
#[test]
fn notes_take_whatever_comes() {
    const BITS: &[&str] = &["*", "**", "_", "~~", "`", "```", "[", "]", "(", ")", "![", "](", "<", ">", "<!--", "-->", "<b>", "</b>", "<br>", "&", ";", "&#x", "\\", "|", "|-|", "-", "- ", "1. ", "# ", "\n", "\n\n", "\n    ", "  ", "\t", "> ", "=", "---", "é", "日", "🙂", "http://", "a", "b c", "[x]: y", "\"", "'", "\r\n", "\u{a0}", "[ ]", "~~~"];
    let mut d = Dice(3);
    for _ in 0..30_000 { let s: String = (0..d.roll(30)).map(|_| BITS[d.roll(BITS.len())]).collect(); notes::read(&s); }
    for w in ["*", "*a ", "**a*", "_a*b", "*a**b", "[", "[a](", "![", "[a]", "](<", "`", "`a", "`` ` ", "<a \"", "<!--", "<", "<a x='", "> ", ">", "- ", "|", "|-", "a|b\n-|-\n", "\\", "&#", "http://", "http://)", "~~a", "* *", "    ", "\t", "[a]: b\n", "# \n", "```\n", "1. a\n", "<script>", "x\n===\n", "a\n\n", "`a``b```c", "***a", "a***"] {
        let s = w.repeat((1 << 20) / w.len());
        quick(&format!("notes {w:?}"), 1500, || { notes::read(&s); });
        let s = format!("[a]: {}\n\n{}", "z".repeat(1900), w.repeat(1 << 18).chars().take(1 << 18).collect::<String>());
        quick(&format!("notes with a long address {w:?}"), 1500, || { notes::read(&s); });
    }
    // A long address used often is not copied without end.
    let b = notes::read(&format!("[a]: {}\n\n{}", "z".repeat(1900), "[a] ![a]\n\n".repeat(90_000)));
    let all: usize = b.iter().map(|b| match b { Block::Para(r) => r.iter().map(|r| r.link.as_ref().map_or(0, String::len)).sum(), _ => 0 }).sum();
    assert!(all <= 8 << 20, "{all}");
    // Different lengths of `, each looked for in vain.
    let s: String = (1..1000).map(|n| "`".repeat(n) + "a").collect();
    quick("notes with many fences", 300, || { notes::read(&s); });
}

fn grid(t: &table::Table) -> Vec<Vec<&str>> { t.rows.iter().map(|r| r.iter().map(String::as_str).collect()).collect() }
#[test]
fn tables_find_their_signs() {
    let g = |b: &[u8], w: &[&[&str]]| assert_eq!(grid(&table::csv(b)), w, "{}", String::from_utf8_lossy(b));
    g(b"a,b\r\n\"x, \"\"y\"\"\nz\",2\r\n", &[&["a", "b"], &["x, \"y\"\nz", "2"]]);
    g(b"name;price\nA;1,5\nB;2,5\n", &[&["name", "price"], &["A", "1,5"], &["B", "2,5"]]);
    g(b"1,5;2,5\n3,5;4,5", &[&["1,5", "2,5"], &["3,5", "4,5"]]);
    g(b"a\tb, c\nd\te", &[&["a", "b, c"], &["d", "e"]]);
    g(b"a|b\nc|d", &[&["a", "b"], &["c", "d"]]);
    g(b"sep=;\r\na,b;c\r\n", &[&["a,b", "c"]]);
    g(b"one\ntwo", &[&["one"], &["two"]]);
    g(b"a,b,\n,,\n", &[&["a", "b", ""], &["", "", ""]]);
    g(b"a,", &[&["a", ""]]);
    g(b"a,\"b\nc,d", &[&["a", "\"b"], &["c", "d"]]);
    g(b"a\rb,c\r", &[&["a"], &["b", "c"]]);
    g(b"", &[]);
    g("a,é".as_bytes(), &[&["a", "é"]]);
    g(b"\xef\xbb\xbfa,b", &[&["a", "b"]]);
    g(b"caf\xe9,\x80", &[&["café", "€"]]);
    let u: Vec<u8> = [0xff, 0xfe].into_iter().chain("ж\tб\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
    g(&u, &[&["ж", "б"]]);
    let u: Vec<u8> = [0xfe, 0xff].into_iter().chain("a,b".encode_utf16().flat_map(u16::to_be_bytes)).chain([7]).collect();
    g(&u, &[&["a", "b"]]);
    assert_eq!(table::widths(&table::csv("a,жук\nlong,b\nlonger still,c".as_bytes()), 2), [4, 3]);
    assert!(table::texty(b"hello\n") && table::texty(b"caf\xe9") && !table::texty(b"\x89PNG\r\n\x1a\n\0\0") && !table::texty(b"\xff\xd8\xff\x01") && table::texty(b""));
}
#[test]
fn tables_have_an_end() {
    let t = table::csv("a,b\n".repeat(30_000).as_bytes());
    assert!(t.cut && t.rows.len() == table::ROWS);
    let t = table::csv(",".repeat(500).as_bytes());
    assert!(t.cut && t.rows[0].len() == table::COLUMNS);
    let t = table::csv(format!("{},b", "é".repeat(3000)).as_bytes());
    assert!(t.cut && t.rows[0][0].chars().count() == table::LETTERS && t.rows[0][1] == "b");
    let t = table::csv(format!("\"{}\",b", "\"\"".repeat(1500)).as_bytes());
    assert!(!t.cut && t.rows[0][0] == "\"".repeat(1500));
    let wide = ",".repeat(299) + "\n";
    quick("a table of nothing but commas", 1500, || { let t = table::csv(wide.repeat(20_000).as_bytes()); assert!(t.cut && t.rows.iter().map(Vec::len).sum::<usize>() <= table::CELLS + 300); });
    for w in ["\"", "\"a,", ",\"", "\"\n", "\"\"\"", "a\"b,", "\r", ";,|\t"] { let b = w.repeat((8 << 20) / w.len()); quick(&format!("table {w:?}"), 800, || { table::csv(b.as_bytes()); }); }
    let mut d = Dice(5);
    for _ in 0..20_000 { let b: Vec<u8> = (0..d.roll(40)).map(|_| b"\",;\t|\r\n a\xc3\xa9\xff\xfe\0="[d.roll(15)]).collect(); let t = table::csv(&b); table::widths(&t, 9); }
}

fn lines(s: &str) -> Vec<String> { s.lines().map(String::from).collect() }
/// Every line is there once and in order, and only what is the same says so.
fn fits(a: &[String], b: &[String], r: &[diff::Row]) {
    assert_eq!(r.iter().filter_map(|r| r.left).collect::<Vec<_>>(), (0..a.len()).collect::<Vec<_>>());
    assert_eq!(r.iter().filter_map(|r| r.right).collect::<Vec<_>>(), (0..b.len()).collect::<Vec<_>>());
    for r in r { match (r.left, r.right) { (Some(i), Some(j)) => assert_eq!(r.same, a[i] == b[j], "{i} {j}"), (None, None) => panic!(), _ => assert!(!r.same) } }
}
#[test]
fn differences_are_the_smallest() {
    let (a, b) = (lines("one\ntwo\nthree\nfour\nfive"), lines("zero\none\nthree\nfour and more\nfive"));
    let r = diff::diff(&a, &b);
    fits(&a, &b, &r);
    let short: Vec<_> = r.iter().map(|r| (r.left, r.right, r.same)).collect();
    assert_eq!(short, [(None, Some(0), false), (Some(0), Some(1), true), (Some(1), None, false), (Some(2), Some(2), true), (Some(3), Some(3), false), (Some(4), Some(4), true)]);
    // The changed line finds its partner among the new ones.
    let (a, b) = (lines("let total = 5;"), lines("// a note\nfn other() {}\nlet total = 6;"));
    assert_eq!(diff::diff(&a, &b)[2], diff::Row { left: Some(0), right: Some(2), same: false });
    fits(&[], &a, &diff::diff(&[], &a));
    assert!(diff::diff(&[], &[]).is_empty());
    let mut d = Dice(11);
    for _ in 0..4000 {
        let k = 1 + d.roll(5);
        let mut make = |n: usize| (0..d.roll(n)).map(|_| ["a", "b", "c", "d", "e"][d.roll(k)].to_string()).collect::<Vec<_>>();
        let (a, b) = (make(14), make(14));
        let r = diff::diff(&a, &b);
        fits(&a, &b, &r);
        let mut t = vec![vec![0; b.len() + 1]; a.len() + 1];
        for i in 0..a.len() { for j in 0..b.len() { t[i + 1][j + 1] = if a[i] == b[j] { t[i][j] + 1 } else { t[i][j + 1].max(t[i + 1][j]) }; } }
        assert_eq!(r.iter().filter(|r| r.same).count(), t[a.len()][b.len()], "{a:?} {b:?}");
    }
}
#[test]
fn differences_come_to_an_end() {
    let many = |s: &str, n: usize| (0..n).map(|i| format!("{s} {i}")).collect::<Vec<_>>();
    let mut d = Dice(9);
    let mut few = |n: usize, k: usize| (0..n).map(|_| format!("  {}", d.roll(k))).collect::<Vec<_>>();
    let (x, y, z, w) = (few(50_000, 3), few(50_000, 3), few(50_000, 300), few(50_000, 300));
    let old = many("line", 50_000);
    let mut new = old.clone();
    for i in (0..50_000).step_by(20) { new[i] = format!("line {i} changed"); }
    new.splice(20_000..20_000, many("put in", 5000));
    for (what, a, b) in [("unrelated", &old, &many("other", 50_000)), ("three kinds", &x, &y), ("300 kinds", &z, &w), ("changed", &old, &new), ("all the same line", &vec!["}".into(); 50_000], &vec!["}".into(); 40_000])] {
        quick(&format!("diff, {what}"), 1500, || { let r = diff::diff(a, b); fits(a, b, &r); if what == "changed" { assert_eq!(r.iter().filter(|r| r.same).count(), 47_500); } });
    }
}
#[test]
fn words_that_changed() {
    let w = |a: &str, b: &str| { let (x, y) = diff::words(a, b); (x.into_iter().map(|r| a[r].to_string()).collect::<Vec<_>>(), y.into_iter().map(|r| b[r].to_string()).collect::<Vec<_>>()) };
    assert_eq!(w("let total = 5;", "let total = 6;"), (vec!["5".to_string()], vec!["6".to_string()]));
    assert_eq!(w("say good bye now", "say hello now"), (vec!["good bye".to_string()], vec!["hello".to_string()]));
    assert_eq!(w("abc", "abc"), (vec![], vec![]));
    assert_eq!(w("été a", "été b").1, ["b"]);
    assert_eq!(w("alpha beta (x)", "(omega) years").0, ["alpha beta (x)"]);
    let (a, b) = ("é".repeat(20_000) + "1", "é".repeat(20_000) + "è");
    assert_eq!(w(&a, &b), (vec!["1".into()], vec!["è".into()]));
    let (a, b): (String, String) = ((0..9000).map(|i| format!("{} ", i % 7)).collect(), (0..9000).map(|i| format!("{} ", i % 5)).collect());
    quick("words", 200, || { diff::words(&a, &b); });
}

#[test]
fn folders_as_a_tree() {
    let d = Dir::new();
    for f in ["b.txt", "a 10.txt", "a 9.txt", "src/main.rs", "src/deep/er/x.rs", "node_modules/p/i.js", ".git/HEAD"] { d.put(f, "x"); }
    for i in 0..30 { d.put(&format!("many/f{i}.txt"), ""); }
    assert!(Command::new("attrib").args(["+h"]).arg(d.0.join("b.txt")).status().unwrap().success());
    let (t, cut) = tree::layout(&d.0, 2, 100, &NO);
    let t = t.split_once('\n').unwrap().1.to_string();
    assert!(!cut);
    assert!(t.ends_with("├── src/\n│   ├── deep/\n│   └── main.rs\n├── a 9.txt\n├── a 10.txt\n└── … 3 more\n"), "{t}");
    assert!(t.starts_with("├── many/\n│   ├── f0.txt\n│   ├── f1.txt\n│   ├── f2.txt\n"), "{t}");
    let (t, cut) = tree::layout(&d.0, 9, 17, &NO);
    assert!(cut && t.contains("main.rs") && t.contains("more\n") && t.lines().count() <= 17 + 4, "{t}");
    assert!(Command::new("cmd").args(["/c", "mklink", "/J"]).arg(d.0.join("src\\up")).arg(&d.0).output().unwrap().status.success());
    let (t, _) = tree::layout(&d.0, 50, 1000, &NO);
    assert!(t.contains("├── up/ (link)\n") && t.matches("main.rs").count() == 1, "{t}");
    assert!(tree::layout(&d.0, 5, 1000, &AtomicBool::new(true)).1);
    assert_eq!(tree::layout(&d.0.join("gone"), 5, 10, &NO), ("gone\n".into(), false));
}
#[test]
fn files_as_one_text() {
    let d = Dir::new();
    let (a, b, c, e) = (d.put("a.rs", "fn a() {}\r\n"), d.put("b.md", "````\nx\n````"), d.put("c.png", b"\x89PNG\0\0"), d.put("big.txt", "x".repeat(5000)));
    let u = d.put("u.txt", [0xff, 0xfe, b'h', 0, b'i', 0]);
    let (t, not) = tree::bundle(&[a.clone(), b.clone(), c.clone(), e.clone(), d.0.clone(), d.0.join("gone.txt"), u.clone()], 1000);
    assert_eq!(t, format!("{}\n```rs\nfn a() {{}}\n```\n\n{}\n`````md\n````\nx\n````\n`````\n\n{}\n```txt\nhi\n```\n", a.display(), b.display(), u.display()));
    assert_eq!(not, [c, e, d.0.clone(), d.0.join("gone.txt")]);
    assert!(tree::bundle(&[a.clone()], 10).0.is_empty());
    assert!(tree::bundle(&[a], usize::MAX).1.is_empty());
}
#[test]
fn paths_for_linux() {
    for (p, w, g) in [(r"G:\a\b.txt", "/mnt/g/a/b.txt", "/g/a/b.txt"), (r"C:\", "/mnt/c/", "/c/"), (r"C:\a b\it's $x", r"'/mnt/c/a b/it'\''s $x'", r"'/c/a b/it'\''s $x'"), (r"\\pc\share\x", "//pc/share/x", "//pc/share/x"), (r"\\?\C:\x", "/mnt/c/x", "/c/x"), (r"\\?\UNC\pc\s", "//pc/s", "//pc/s"), (r"C:\Имя", "/mnt/c/Имя", "/c/Имя"), ("-rf", "./-rf", "./-rf"), ("C:\\a;b", "'/mnt/c/a;b'", "'/c/a;b'"), ("C:\\~a", "'/mnt/c/~a'", "'/c/~a'")] {
        assert_eq!((tree::linux(Path::new(p), true).as_str(), tree::linux(Path::new(p), false).as_str()), (w, g), "{p}");
    }
}

/// The git on this PC, as a person would use it, with nothing taken from that person's settings.
fn git_does(d: &Path, a: &[&str]) -> bool {
    Command::new("git").arg("-C").arg(d).args(["-c", "user.name=x", "-c", "user.email=x@example.com", "-c", "core.autocrlf=false", "-c", "init.defaultBranch=main", "-c", "protocol.file.allow=always"]).args(a).output().is_ok_and(|o| o.status.success())
}
/// A project with one file in it, or nothing where there is no git.
fn project() -> Option<Dir> {
    let d = Dir::new();
    if !git_does(&d.0, &["init", "-q"]) { eprintln!("no git here"); return None; }
    d.put("a.txt", "a\n");
    d.put("in/b.txt", "b\n");
    d.put("in/clean/c.txt", "c\n");
    assert!(git_does(&d.0, &["add", "."]) && git_does(&d.0, &["commit", "-qm", "x"]));
    Some(d)
}
/// Asks again when a busy PC needed more than the time there is. An answer that comes at once is the answer.
fn marks(p: &Path) -> Option<std::collections::HashMap<PathBuf, git::Mark>> {
    for _ in 0..8 { let t = Instant::now(); let m = git::marks(p, &NO); if m.is_some() || t.elapsed() < Duration::from_millis(4900) { return m; } eprintln!("too slow, once more"); }
    None
}
#[test]
fn git_says_what_changed() {
    let Some(d) = project() else { return };
    assert_eq!(marks(&d.0), Some(Default::default()));
    assert_eq!(git::branch(&d.0.join("in")).as_deref(), Some("main"));
    d.put("in/b.txt", "changed\n");
    d.put("in/new one.txt", "");
    d.put("fresh/deep/x.txt", "");
    d.put("staged.txt", "");
    assert!(git_does(&d.0, &["add", "staged.txt"]));
    d.put(".gitignore", "*.log\nbuilt/\nnode_modules\n");
    d.put("built/x", "");
    d.put("node_modules/p/x.js", "");
    d.put("Имя.log", "");
    let m = marks(&d.0).unwrap();
    let is = |p: &str| git::of(&m, &d.0.join(p));
    use git::Mark::*;
    for (p, w) in [("a.txt", None), ("in/b.txt", Some(Changed)), ("in/new one.txt", Some(New)), ("in", Some(Changed)), ("in/clean", None), ("in/clean/c.txt", None), ("fresh", Some(New)), ("fresh/deep/x.txt", Some(New)), ("staged.txt", Some(Staged)), (".gitignore", Some(New)), ("built", Some(Ignored)), ("built/x", Some(Ignored)), ("node_modules/p", Some(Ignored)), ("Имя.log", Some(Ignored)), ("", Some(Changed))] { assert_eq!(is(p), w, "{p}"); }
    // Asked for a part, it speaks of that part.
    let m = marks(&d.0.join("in")).unwrap();
    assert_eq!((m.get(&d.0.join("in/b.txt")), m.get(&d.0.join("staged.txt")), m.get(&d.0.join("in")), m.get(&d.0)), (Some(&Changed), None, Some(&Changed), None));
    assert_eq!(git::of(&marks(&d.0.join("built")).unwrap(), &d.0.join("built/x")), Some(Ignored));
    assert!(git_does(&d.0, &["checkout", "-q", "--detach"]) && git::branch(&d.0).unwrap().len() == 7);
    assert!(git::marks(&d.0, &AtomicBool::new(true)).is_none());
    // Two who changed the same line.
    assert!(git_does(&d.0, &["checkout", "-q", "-f", "-b", "feature/x"]));
    d.put("a.txt", "one\n");
    git_does(&d.0, &["commit", "-qam", "1"]);
    git_does(&d.0, &["checkout", "-q", "main"]);
    d.put("a.txt", "two\n");
    git_does(&d.0, &["commit", "-qam", "2"]);
    assert!(!git_does(&d.0, &["merge", "-q", "feature/x"]));
    let m = marks(&d.0).unwrap();
    assert_eq!((m.get(&d.0.join("a.txt")), m.get(&d.0)), (Some(&Conflict), Some(&Conflict)));
    // An extra working copy keeps its state elsewhere.
    let two = Dir::new();
    assert!(git_does(&d.0, &["worktree", "add", "-q", "-f", &two.0.join("w").to_string_lossy(), "feature/x"]));
    two.put("w/more.txt", "");
    assert_eq!(marks(&two.0.join("w")).unwrap().get(&two.0.join("w/more.txt")), Some(&New));
    assert_eq!(git::branch(&two.0.join("w")).as_deref(), Some("feature/x"));
    let none = Dir::new();
    // The temporary folder itself may lie in a project.
    if !none.0.ancestors().any(|a| a.join(".git").exists()) { assert!(marks(&none.0).is_none() && git::branch(&none.0).is_none()); }
    assert!(marks(Path::new(r"\\127.0.0.1\none\x")).is_none() && marks(Path::new("in")).is_none());
}
#[test]
fn git_starts_nothing_for_a_stranger() {
    let Some(d) = project() else { return };
    let out = Dir::new();
    let flag = out.0.join("ran");
    let say = format!("sh -c 'echo x >> {}; cat'", flag.to_string_lossy().replace('\\', "/"));
    let hook = format!("#!/bin/sh\necho x >> '{}'\n", flag.to_string_lossy().replace('\\', "/"));
    d.put(".gitattributes", "*.txt filter=evil=x\n*.md filter=lfs\n");
    d.put("a.md", "x");
    git_does(&d.0, &["add", "a.md"]);
    for k in ["filter.evil=x.clean", "filter.evil=x.process", "core.fsmonitor", "lfs.extension.a.clean", "core.sshCommand", "core.pager", "credential.helper", "filter.lfs.clean"] { assert!(git_does(&d.0, &["config", k, &say])); }
    assert!(git_does(&d.0, &["config", "filter.evil=x.required", "true"]));
    d.put(".git/hooks/post-index-change", &hook);
    // As long as before, so that only the content can tell.
    d.put("a.txt", "b\n");
    d.put("a.md", "y");
    // First that the trap works at all.
    git_does(&d.0, &["status"]);
    assert!(flag.exists(), "the trap itself does nothing");
    std::fs::remove_file(&flag).unwrap();
    d.put("a.txt", "c\n");
    d.put("a.md", "z");
    let m = marks(&d.0).unwrap();
    assert_eq!(m.get(&d.0.join("a.txt")), Some(&git::Mark::Changed));
    assert!(!flag.exists(), "something was started");
}
#[test]
fn git_is_not_led_away() {
    // Every one of these would make git ask another computer. The address belongs to nobody.
    const FAR: &str = "//192.0.2.1/x";
    let tries: &[(&str, String)] = &[
        (".git/objects/info/alternates", format!("{FAR}/objects\n")),
        (".git/commondir", FAR.into()),
        (".git/config", format!("[core]\n\trepositoryformatversion = 0\n[INCLUDE]\n\tpath = {FAR}\n")),
        (".git/config", format!("[core]\n\texcludesFile = {FAR}\n")),
        (".git/config", format!("[diff]\n\torderFile = {FAR}\n")),
        (".git/config", "[core]\n\tvirtualFilesystem = sh -c x\n".into()),
        (".git/config", "[core]\n\tsomethingNew = x\n".into()),
        (".git/config", format!("[extensions]\n\trefStorage = \\\n files:{FAR}\n")),
        ("sub/.git", format!("gitdir: {FAR}\n")),
        ("sub/.git", "gitdir: \\\\192.0.2.1\\x\n".into()),
        ("sub/.git", "gitdir: C:/a/../../../..//192.0.2.1:x\n".into()),
        ("sub/.git/commondir", FAR.into()),
        ("node_modules/.git", format!("gitdir: {FAR}\n")),
        ("node_modules/p/.git", format!("gitdir: {FAR}\n")),
        ("sub/.git", "gitdir: ../hop\n".into()),
    ];
    for (f, t) in tries {
        let Some(d) = project() else { return };
        d.put("hop/HEAD", "ref: refs/heads/main\n");
        d.put("hop/commondir", FAR);
        if f.contains("alternates") { assert!(marks(&d.0).is_some(), "without it all is well"); }
        d.put(f, t);
        quick(f, 4000, || assert!(marks(&d.0).is_none(), "{f} {t}"));
    }
    let Some(d) = project() else { return };
    // Git does not go into what is ignored, so nothing in there matters.
    d.put(".gitignore", "node_modules\n");
    d.put("node_modules/p/.git", format!("gitdir: {FAR}\n"));
    assert!(marks(&d.0).is_some());
    // An older kind of link, which git does follow.
    let e = Dir::new();
    e.put(".git", format!("gitdir: {FAR}\n"));
    assert!(Command::new("cmd").args(["/c", "mklink", "/J"]).arg(d.0.join("link")).arg(&e.0).output().unwrap().status.success());
    assert!(marks(&d.0).is_none());
    // The project itself.
    assert!(marks(&e.0).is_none() && git::branch(&e.0).is_none());
    // A `.git` with nothing in it does not make git look further up, or take the folder itself for one.
    let f = Dir::new();
    assert!(git_does(&f.0, &["init", "-q"]) && git_does(&f.0, &["init", "-q", "--bare", "in"]));
    f.put("in/.git/x", "");
    assert!(marks(&f.0.join("in")).is_none());
    // A folder that the settings name instead of this one.
    let Some(d) = project() else { return };
    assert!(git_does(&d.0, &["config", "core.worktree", FAR]));
    d.put("n.txt", "");
    assert_eq!(marks(&d.0).unwrap().get(&d.0.join("n.txt")), Some(&git::Mark::New));
}
