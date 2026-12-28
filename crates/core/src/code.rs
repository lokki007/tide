//! Colours for code, one line at a time. What goes on past the end of a line (a long comment, a long text) is
//! carried in `State`, so a file can be coloured from any line whose state is known. It is a careful guess by
//! small rules, not a compiler: wrong code gets wrong colours and never an error.
use std::sync::OnceLock;

/// What a piece of a line is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Ink { Plain, /** A word of the language itself. */ Word, /** What is called or set. */ Name, Text, Number, /** A comment. */ Note, Sign, Type }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub enum Lang { #[default] Plain, Rust, Js, Py, C, Cpp, Cs, Go, Java, Kotlin, Swift, Php, Ruby, Lua, Gd, Sh, Ps, Bat, Sql, Css, Html, Json, Toml, Yaml, Ini, Md, Diff }

/// Only this much of one line gets colours; the rest stays plain. Nobody reads further to the right.
pub const MOST_LINE: usize = 64 << 10;
/// Pieces of code inside a text inside a piece of code: this deep and no deeper.
const HOLES: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum At {
    #[default] Open,
    /// A comment, with how many are open inside each other.
    Note(u8),
    /// The text that number of `Spec::texts` began.
    Long(u8),
    /// Rust's `r##"`, with the number of `#`.
    Raw(u8),
    /// Lua's `[==[`, and whether it is a comment.
    Level(u8, bool),
    /// Up to a line, or a bracket, with a word chosen by the writer. Only a number made from the word is kept.
    Until(u32),
    /// YAML's text by indent: everything further in than this.
    Fold(u16),
    /// Inside `<...>`: the open quote or 0, and what follows the tag.
    Tag(u8, Lang),
}
/// What a line leaves for the next one. The first line starts with `State::default()`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct State { at: At, holes: [u8; HOLES], deep: u8, /** What a web page holds here. */ inside: Lang, /** The sign and the length of a fence. */ fence: (u8, u8), lang: Lang }

type Texts = &'static [(&'static str, &'static str, u8, bool)];
/// One language: its words, what starts a comment, and its texts as (start, end, the sign that takes the
/// meaning from the next one, whether it may go on past the line). Longer starts come first.
struct Spec { words: &'static str, types: &'static str, fixed: &'static str, line: &'static [&'static str], block: Option<(&'static str, &'static str)>, texts: Texts, is: u16 }
/// Capitals do not matter.
const CASE: u16 = 1;
/// A name with a capital is a type.
const UPPER: u16 = 2;
/// ... unless it is called.
const CALLS: u16 = 4;
/// `$name` is one name.
const MONEY: u16 = 8;
/// Names may hold `-`.
const DASH: u16 = 16;
/// `#word` at the start of a line belongs to the language.
const HASH: u16 = 32;
/// `@word` is a mark for what follows.
const MARK: u16 = 64;
/// Comments may hold comments.
const NEST: u16 = 128;
/// A text before `:` is a name.
const KEYS: u16 = 256;

const E: u8 = b'\\';
const NONE: Spec = Spec { words: "", types: "", fixed: "", line: &[], block: None, texts: &[], is: 0 };
const SLASH: Option<(&str, &str)> = Some(("/*", "*/"));
const TWO: Texts = &[("\"", "\"", E, false), ("'", "'", E, false)];
const THREE: Texts = &[("\"\"\"", "\"\"\"", E, true), ("\"", "\"", E, false), ("'", "'", E, false)];
const PYS: Texts = &[("\"\"\"", "\"\"\"", E, true), ("'''", "'''", E, true), ("\"", "\"", E, false), ("'", "'", E, false)];

fn spec(l: Lang) -> Spec {
    use Lang::*;
    match l {
        Rust => Spec { words: "as async await break const continue crate dyn else enum extern fn for if impl in let loop macro_rules match mod move mut pub ref return self static struct super trait type union unsafe use where while yield", types: "bool char f32 f64 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize Self", fixed: "true false None", line: &["//"], block: SLASH, texts: &[("\"", "\"", E, true)], is: UPPER | NEST },
        Js => Spec { words: "abstract as asserts async await break case catch class const continue debugger declare default delete do else enum export extends finally for from function get if implements import in infer instanceof interface is keyof let module namespace new of override package private protected public readonly return satisfies set static super switch this throw try type typeof var void while with yield", types: "any bigint boolean never number object string symbol unknown", fixed: "true false null undefined NaN Infinity", line: &["//"], block: SLASH, texts: &[("`", "`", E, true), ("\"", "\"", E, false), ("'", "'", E, false)], is: UPPER | MARK | MONEY },
        Py => Spec { words: "and as assert async await break case class continue def del elif else except finally for from global if import in is lambda match nonlocal not or pass raise return try while with yield", types: "bool bytes dict float frozenset int list object set str tuple", fixed: "True False None self cls", line: &["#"], block: None, texts: PYS, is: UPPER | MARK },
        C => Spec { words: "auto break case const continue default do else enum extern for goto if inline register restrict return sizeof static struct switch typedef union volatile while uniform varying in out inout", types: "bool char double float int long short signed unsigned void size_t ssize_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t uintptr_t intptr_t FILE vec2 vec3 vec4 mat3 mat4 sampler2D", fixed: "NULL true false", line: &["//"], block: SLASH, texts: TWO, is: HASH },
        Cpp => Spec { words: "alignas alignof auto break case catch class co_await co_return co_yield concept const const_cast consteval constexpr constinit continue decltype default delete do dynamic_cast else enum explicit export extern final for friend goto if inline mutable namespace new noexcept operator override private protected public register reinterpret_cast requires return sizeof static static_assert static_cast struct switch template this thread_local throw try typedef typeid typename union using virtual volatile while", types: "bool char char8_t char16_t char32_t double float int long short signed unsigned void wchar_t size_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t uintptr_t string string_view vector", fixed: "NULL nullptr true false", line: &["//"], block: SLASH, texts: TWO, is: HASH | UPPER | CALLS },
        Cs => Spec { words: "abstract as async await base break case catch checked class const continue default delegate do else enum event explicit extern finally fixed for foreach from get goto if implicit in init interface internal is lock namespace new operator orderby out override params partial private protected public readonly record ref required return sealed select set sizeof stackalloc static struct switch this throw try typeof unchecked unsafe using value var virtual volatile when where while with yield", types: "bool byte char decimal double dynamic float int long nint nuint object sbyte short string uint ulong ushort void", fixed: "true false null", line: &["//"], block: SLASH, texts: &[("\"\"\"", "\"\"\"", 0, true), ("@\"", "\"", b'"', true), ("\"", "\"", E, false), ("'", "'", E, false)], is: UPPER | CALLS | HASH },
        Go => Spec { words: "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var", types: "any bool byte complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr", fixed: "true false nil iota", line: &["//"], block: SLASH, texts: &[("`", "`", 0, true), ("\"", "\"", E, false), ("'", "'", E, false)], is: UPPER | CALLS },
        Java => Spec { words: "abstract assert break case catch class const continue def default do else enum extends final finally for goto if implements import in instanceof interface native new non-sealed package permits private protected public record return sealed static strictfp super switch synchronized this throw throws transient try var volatile while yield", types: "boolean byte char double float int long short void", fixed: "true false null", line: &["//"], block: SLASH, texts: THREE, is: UPPER | MARK },
        Kotlin => Spec { words: "abstract actual annotation as break by catch class companion const constructor continue crossinline data do else enum expect external final finally for fun get if import in infix init inline inner interface internal is lateinit noinline object open operator out override package private protected public reified return sealed set super suspend tailrec this throw try typealias val value var vararg when where while", types: "Unit Any Nothing", fixed: "true false null it", line: &["//"], block: SLASH, texts: THREE, is: UPPER | MARK | NEST },
        Swift => Spec { words: "actor as associatedtype async await break case catch class continue convenience default defer deinit do dynamic else enum extension fallthrough fileprivate final for func get guard if import in indirect infix init inout internal is lazy let mutating nonmutating open operator optional override private protocol public repeat required rethrows return self set some static struct subscript super switch throw throws try typealias unowned var weak where while", types: "Self Void", fixed: "true false nil", line: &["//"], block: SLASH, texts: &[("\"\"\"", "\"\"\"", E, true), ("\"", "\"", E, false)], is: UPPER | MARK | NEST | HASH },
        Php => Spec { words: "abstract and as break callable case catch class clone const continue declare default do echo else elseif empty enddeclare endfor endforeach endif endswitch endwhile enum extends final finally fn for foreach function global goto if implements include include_once instanceof insteadof interface isset list match namespace new or print private protected public readonly require require_once return static switch throw trait try unset use var while xor yield", types: "array bool float int iterable mixed never object parent self string void", fixed: "true false null", line: &["//", "#"], block: SLASH, texts: &[("\"", "\"", E, true), ("'", "'", E, true)], is: CASE | UPPER | MONEY },
        Ruby => Spec { words: "alias and begin break case class def defined? do else elsif end ensure for if in module next not or redo rescue retry return super then undef unless until when while yield require require_relative attr_accessor attr_reader attr_writer include extend private protected public raise lambda proc", types: "", fixed: "true false nil self __FILE__ __LINE__", line: &["#"], block: None, texts: &[("\"", "\"", E, true), ("'", "'", E, true), ("`", "`", E, false)], is: UPPER | MARK },
        Lua => Spec { words: "and break do else elseif end for function goto if in local not or repeat return then until while", types: "", fixed: "true false nil self", line: &["--"], block: None, texts: TWO, is: 0 },
        Gd => Spec { words: "and as assert await break breakpoint class class_name const continue elif else enum extends for func if in is match not or pass return signal static super var void when while yield export onready tool", types: "bool int float String Array Dictionary", fixed: "true false null self PI TAU INF NAN", line: &["#"], block: None, texts: PYS, is: UPPER | MARK | MONEY },
        Sh => Spec { words: "alias break case cd continue declare do done echo elif else esac eval exec exit export fi for function if in local printf read readonly return select set shift source then trap unset until while", types: "", fixed: "true false", line: &["#"], block: None, texts: &[("\"", "\"", E, true), ("'", "'", 0, true), ("`", "`", E, false)], is: MONEY },
        Ps => Spec { words: "begin break catch class continue data do dynamicparam else elseif end enum exit filter finally for foreach from function hidden if in param process return static switch throw trap try until using while", types: "bool byte char datetime double hashtable int long object string", fixed: "$true $false $null", line: &["#"], block: Some(("<#", "#>")), texts: &[("@\"", "\"@", 0, true), ("@'", "'@", 0, true), ("\"", "\"", b'`', true), ("'", "'", b'\'', true)], is: CASE | MONEY | DASH },
        Bat => Spec { words: "call cd cls copy defined del do echo else endlocal equ errorlevel exist exit for geq goto gtr if in leq lss md mkdir move neq nul off on pause popd pushd rd ren rmdir set setlocal shift start title type xcopy", types: "", fixed: "", line: &["::"], block: None, texts: &[("\"", "\"", 0, false)], is: CASE },
        Sql => Spec { words: "add all alter analyze and as asc begin between by cascade case check collate column commit constraint create cross database declare default delete desc distinct do drop each else end except execute exists explain false for foreign from full function grant group having if ilike in index inner insert intersect into is join key left like limit loop materialized natural not of offset on or order outer over partition policy primary procedure references replace returning returns revoke right rollback row rows schema select sequence set table then to trigger union unique update using values view when where while window with", types: "bigint bigserial blob boolean bytea char date datetime decimal double float int integer interval json jsonb numeric real serial smallint text time timestamp timestamptz uuid varchar", fixed: "true false null", line: &["--"], block: SLASH, texts: &[("'", "'", b'\'', true), ("\"", "\"", b'"', false), ("`", "`", 0, false)], is: CASE | NEST },
        Json => Spec { fixed: "true false null", line: &["//"], block: SLASH, texts: TWO, is: KEYS, ..NONE },
        Toml => Spec { fixed: "true false inf nan", line: &["#"], texts: &[("\"\"\"", "\"\"\"", E, true), ("'''", "'''", 0, true), ("\"", "\"", E, false), ("'", "'", 0, false)], ..NONE },
        Css => Spec { line: &["//"], block: SLASH, texts: TWO, ..NONE },
        _ => NONE,
    }
}
const LANGS: usize = Lang::Diff as usize + 1;
struct Ready { s: Spec, list: Vec<(&'static str, Ink)> }
/// The words in order, made once for each language.
fn ready(l: Lang) -> &'static Ready {
    static T: [OnceLock<Ready>; LANGS] = [const { OnceLock::new() }; LANGS];
    T[l as usize].get_or_init(|| {
        let s = spec(l);
        let mut list: Vec<_> = [(s.words, Ink::Word), (s.types, Ink::Type), (s.fixed, Ink::Number)].into_iter().flat_map(|(w, k)| w.split_ascii_whitespace().map(move |w| (w, k))).collect();
        list.sort_by_key(|e| e.0);
        Ready { s, list }
    })
}

impl Lang {
    /// From a path or a name, or from the first line of a file whose name says nothing. Fast.
    pub fn of(s: &str) -> Lang {
        use Lang::*;
        let s = s.trim_start_matches('\u{feff}').trim();
        if let Some(r) = s.strip_prefix("#!") {
            let mut w = r.split_ascii_whitespace().map(|w| w.rsplit('/').next().unwrap_or(w)).filter(|w| !w.starts_with('-') && *w != "env");
            let w = w.next().unwrap_or("").trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
            return match w { "python" | "pypy" => Py, "node" | "deno" | "bun" | "ts-node" | "tsx" => Js, "ruby" => Ruby, "php" => Php, "lua" | "luajit" => Lua, "pwsh" | "powershell" => Ps, "sh" | "bash" | "zsh" | "dash" | "ksh" | "ash" | "fish" => Sh, _ => Plain };
        }
        let head = |p: &str| s.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p));
        if s.starts_with('<') { return if head("<?php") || head("<?=") { Php } else if head("<?xml") || head("<!") || s[1..].starts_with(|c: char| c.is_ascii_alphabetic()) { Html } else { Plain }; }
        let name = s.rsplit(['/', '\\']).next().unwrap_or(s).to_lowercase();
        let by = match crate::kind::ext(&name) {
            "rs" => Rust,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts" => Js,
            "py" | "pyw" | "pyi" => Py,
            "c" | "m" | "glsl" | "hlsl" | "vert" | "frag" | "gdshader" | "shader" => C,
            "h" | "hpp" | "hh" | "hxx" | "cpp" | "cc" | "cxx" | "mm" | "ino" => Cpp,
            "cs" | "csx" => Cs, "go" => Go, "java" | "gradle" | "groovy" => Java, "kt" | "kts" => Kotlin, "swift" => Swift,
            "php" | "phtml" => Php, "rb" | "rake" | "gemspec" => Ruby, "lua" => Lua, "gd" => Gd,
            "sh" | "bash" | "zsh" | "fish" | "ksh" => Sh, "ps1" | "psm1" | "psd1" => Ps, "bat" | "cmd" => Bat, "sql" => Sql,
            "css" | "scss" | "less" => Css,
            "html" | "htm" | "xhtml" | "xml" | "svg" | "vue" | "svelte" | "astro" | "xaml" | "csproj" | "props" | "targets" | "plist" | "xsd" | "xsl" | "rss" | "cshtml" | "razor" => Html,
            "json" | "jsonc" | "json5" | "jsonl" | "ndjson" | "webmanifest" | "ipynb" | "map" | "geojson" => Json,
            "toml" => Toml, "yaml" | "yml" => Yaml,
            "ini" | "cfg" | "conf" | "properties" | "env" | "inf" | "reg" | "url" | "desktop" | "tscn" | "tres" | "import" | "godot" => Ini,
            "md" | "markdown" | "mdx" => Md, "diff" | "patch" => Diff,
            _ => match name.as_str() {
                ".gitignore" | ".gitattributes" | ".gitconfig" | ".gitmodules" | ".editorconfig" | ".npmrc" | ".env" | ".dockerignore" => Ini,
                ".bashrc" | ".zshrc" | ".profile" | ".bash_profile" | "dockerfile" | "makefile" => Sh,
                "gemfile" | "rakefile" => Ruby, "cargo.lock" | "poetry.lock" | "uv.lock" => Toml,
                _ => Plain,
            },
        };
        if by != Plain { by } else if s.starts_with("diff --git ") || s.starts_with("--- a/") { Diff } else if s.starts_with("{\"") || s == "{" || s.starts_with("[{") { Json } else { Plain }
    }
    pub fn word(self) -> &'static str {
        ["Text", "Rust", "JavaScript", "Python", "C", "C++", "C#", "Go", "Java", "Kotlin", "Swift", "PHP", "Ruby", "Lua", "GDScript", "Shell", "PowerShell", "Batch", "SQL", "CSS", "HTML", "JSON", "TOML", "YAML", "Settings", "Markdown", "Changes"][self as usize]
    }
}

#[derive(Default)]
struct Runs(Vec<(usize, Ink)>);
impl Runs {
    fn put(&mut self, n: usize, k: Ink) {
        if n == 0 { return; }
        match self.0.last_mut() { Some(l) if l.1 == k => l.0 += n, _ => self.0.push((n, k)) }
    }
}

/// The pieces of one line as (how many bytes, what it is), which together are exactly as long as the line, and
/// what the next line has to know. `line` comes without its line break. Fast: about 10 µs for a line of code.
pub fn colour(lang: Lang, line: &str, state: State) -> (Vec<(usize, Ink)>, State) {
    let mut out = Runs::default();
    let mut end = line.len().min(MOST_LINE);
    while !line.is_char_boundary(end) { end -= 1; }
    let st = one(lang, &line[..end], state, &mut out);
    out.put(line.len() - end, Ink::Plain);
    (out.0, st)
}
fn one(lang: Lang, s: &str, st: State, out: &mut Runs) -> State {
    match lang {
        Lang::Plain => { out.put(s.len(), Ink::Plain); st }
        Lang::Html | Lang::Php => page(s, st, out),
        Lang::Css => css(s, st, out),
        Lang::Toml | Lang::Ini => keyed(lang, s, st, out),
        Lang::Yaml => yaml(s, st, out),
        Lang::Md => md(s, st, out),
        Lang::Diff => {
            out.put(s.len(), match s.as_bytes().first() { _ if s.starts_with("+++") || s.starts_with("---") || s.starts_with("diff ") || s.starts_with("index ") => Ink::Name, Some(b'+') => Ink::Text, Some(b'-') => Ink::Word, Some(b'@') => Ink::Type, _ => Ink::Plain });
            st
        }
        _ => code(lang, s, st, out),
    }
}
fn ident(c: u8) -> bool { c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80 }
fn hash(b: &[u8]) -> u32 { b.iter().fold(0x811c_9dc5u32, |h, &c| (h ^ c as u32).wrapping_mul(0x0100_0193)) }
/// Where the text that began ends (after its end), or nothing. `esc` takes the meaning from the byte after it; the
/// same sign as the end means that two of them stand for one.
fn close(b: &[u8], mut i: usize, end: &[u8], esc: u8) -> Option<usize> {
    while i < b.len() {
        if b[i] == end[0] && b[i..].starts_with(end) {
            if esc == end[0] && b.get(i + 1) == Some(&esc) { i += 2; continue; }
            return Some(i + end.len());
        }
        i += if esc != 0 && b[i] == esc && esc != end[0] { 2 } else { 1 };
    }
    None
}
/// The signs of a number, with its unit or kind.
fn number(b: &[u8], mut i: usize) -> usize {
    let hex = b[i] == b'0' && matches!(b.get(i + 1), Some(b'x' | b'X'));
    while i < b.len() {
        let c = b[i];
        let more = c.is_ascii_alphanumeric() || c == b'_' || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) || (!hex && matches!(c, b'+' | b'-') && matches!(b[i - 1], b'e' | b'E') && b.get(i + 1).is_some_and(u8::is_ascii_digit));
        if !more { break; }
        i += 1;
    }
    i
}
fn blank(b: &[u8], mut i: usize) -> usize { while i < b.len() && (b[i] == b' ' || b[i] == b'\t') { i += 1 } i }

fn code(lang: Lang, s: &str, mut st: State, out: &mut Runs) -> State {
    let r = ready(lang);
    let (b, n, is) = (s.as_bytes(), s.len(), r.s.is);
    let has = |f: u16| is & f != 0;
    // The last thing that was not a space: a sign as itself, `a` for a name, `1` for a number or text.
    let (mut i, mut last, mut prev) = (0, 0u8, "");
    // Which quotes were looked for to the end of the line and are not there. Without it, a line of
    // nothing but open quotes would be read again for each of them.
    let mut gone = 0u32;
    let mut until = None;
    if let At::Until(h) = st.at {
        if lang != Lang::Cpp {
            let t = s.trim();
            let word = &t[..t.bytes().position(|c| !ident(c)).unwrap_or(t.len())];
            let last = hash(word.as_bytes()) == h && !word.is_empty() && (lang == Lang::Php || word.len() == t.len());
            if last { st.at = At::Open; }
            out.put(n, if last { Ink::Word } else { Ink::Text });
            return st;
        }
    }
    while i < n {
        let from = i;
        match st.at {
            At::Note(mut d) => {
                let (a, z) = r.s.block.unwrap_or(("/*", "*/"));
                let (a, z) = (a.as_bytes(), z.as_bytes());
                while i < n && d > 0 {
                    if b[i] == z[0] && b[i..].starts_with(z) { d -= 1; i += z.len(); } else if has(NEST) && b[i] == a[0] && b[i..].starts_with(a) { d = d.saturating_add(1); i += a.len(); } else { i += 1; }
                }
                st.at = if d == 0 { At::Open } else { At::Note(d) };
                out.put(i - from, Ink::Note);
            }
            At::Long(k) => {
                let Some(&(open, end, esc, _)) = r.s.texts.get(k as usize) else { st.at = At::Open; continue };
                if lang == Lang::Js && open == "`" {
                    // A template, which may hold code in `${ }`.
                    while i < n && b[i] != b'`' && !(b[i] == b'$' && b.get(i + 1) == Some(&b'{') && (st.deep as usize) < HOLES) { i += if b[i] == b'\\' { 2 } else { 1 }; }
                    let mut i2 = i.min(n);
                    if i2 < n && b[i2] == b'`' { i2 += 1; st.at = At::Open; }
                    else if i2 < n { out.put(i2 - from, Ink::Text); out.put(2, Ink::Sign); i = i2 + 2; st.holes[st.deep as usize] = 0; st.deep += 1; st.at = At::Open; last = b'{'; continue; }
                    out.put(i2 - from, Ink::Text);
                    i = i2;
                } else {
                    match close(b, i, end.as_bytes(), esc) { Some(e) => { i = e; st.at = At::Open; } None => i = n }
                    out.put(i - from, Ink::Text);
                }
                last = b'1';
            }
            At::Raw(h) => {
                loop {
                    match memchr::memchr(b'"', &b[i..]) {
                        None => { i = n; break }
                        Some(k) => { i += k + 1; if b[i..].len() >= h as usize && b[i..i + h as usize].iter().all(|&c| c == b'#') { i += h as usize; st.at = At::Open; break } }
                    }
                }
                out.put(i - from, Ink::Text);
                last = b'1';
            }
            At::Level(h, note) => {
                while i < n {
                    if b[i] != b']' { i += 1; continue; }
                    let mut e = i + 1;
                    while e < n && b[e] == b'=' { e += 1; }
                    let full = e - i - 1 == h as usize && b.get(e) == Some(&b']');
                    // The bracket that ends one try may begin the next.
                    i = if full { e + 1 } else { e };
                    if full { st.at = At::Open; break; }
                }
                out.put(i - from, if note { Ink::Note } else { Ink::Text });
            }
            // C++: up to `)word"`.
            At::Until(h) => {
                i = n;
                let mut k = from;
                while let Some(p) = memchr::memchr(b')', &b[k..]) {
                    let a = k + p + 1;
                    let e = a + b[a..].iter().take(16).take_while(|&&c| c != b'"' && c != b')').count();
                    if b.get(e) == Some(&b'"') && hash(&b[a..e]) == h { i = e + 1; st.at = At::Open; break; }
                    k = a;
                }
                out.put(i - from, Ink::Text);
                last = b'1';
            }
            At::Fold(_) | At::Tag(..) => st.at = At::Open,
            At::Open => {
                let c = b[i];
                if c == b' ' || c == b'\t' { i = blank(b, i); out.put(i - from, Ink::Plain); continue; }
                let start = last == 0;
                // Names, and what begins like one.
                let money = c == b'$' && has(MONEY) && b.get(i + 1).is_some_and(|&d| ident(d) || lang == Lang::Js);
                if (ident(c) && !c.is_ascii_digit()) || money {
                    i += 1;
                    while i < n && (ident(b[i]) || (b[i] == b'-' && has(DASH) && !money && b.get(i + 1).is_some_and(u8::is_ascii_alphabetic)) || (b[i] == b'$' && lang == Lang::Js)) { i += 1; }
                    let w = &s[from..i];
                    let next = b.get(i).copied().unwrap_or(0);
                    if lang == Lang::Rust && matches!(w, "r" | "br" | "cr") && matches!(next, b'"' | b'#') {
                        let h = b[i..].iter().take(255).take_while(|&&c| c == b'#').count();
                        if b.get(i + h) == Some(&b'"') { i += h + 1; out.put(i - from, Ink::Text); st.at = At::Raw(h as u8); continue; }
                    }
                    if lang == Lang::Cpp && matches!(w, "R" | "LR" | "uR" | "UR" | "u8R") && next == b'"' {
                        let e = i + 1 + b[i + 1..].iter().take(16).take_while(|&&c| c != b'(').count();
                        if b.get(e) == Some(&b'(') { st.at = At::Until(hash(&b[i + 1..e])); i = e + 1; out.put(i - from, Ink::Text); continue; }
                    }
                    if w.len() < 4 && matches!(next, b'"' | b'\'') && (lang == Lang::Py && w.bytes().all(|c| b"rRbBfFuUtT".contains(&c)) || lang == Lang::Rust && matches!(w, "b" | "c") || matches!(lang, Lang::C | Lang::Cpp) && matches!(w, "L" | "u" | "U" | "u8")) { out.put(i - from, Ink::Text); continue; }
                    if lang == Lang::Bat && w.eq_ignore_ascii_case("rem") && matches!(last, 0 | b'@' | b'&' | b'(' | b')') { out.put(n - from, Ink::Note); return st; }
                    let known = if w.len() > 20 { None } else if has(CASE) { let l = w.to_ascii_lowercase(); find(r, &l) } else { find(r, w) };
                    // `x.type` is somebody's own name.
                    let known = if last == b'.' && w != "await" { None } else { known };
                    let after = blank(b, i);
                    let called = b.get(after) == Some(&b'(') || (lang == Lang::Rust && next == b'!' && b.get(i + 1) != Some(&b'='));
                    let big = has(UPPER) && w.as_bytes()[0].is_ascii_uppercase() && (w.len() == 1 || w.bytes().any(|c| c.is_ascii_lowercase()));
                    let k = match known {
                        Some(k) => k,
                        None if matches!(prev, "class" | "struct" | "enum" | "trait" | "interface" | "type" | "protocol" | "record" | "typealias") => Ink::Type,
                        None if matches!(prev, "fn" | "def" | "func" | "function" | "fun" | "sub") => Ink::Name,
                        None if money && lang != Lang::Js => Ink::Name,
                        None if big && !(called && has(CALLS)) => Ink::Type,
                        None if called || (has(DASH) && w.contains('-')) => Ink::Name,
                        None if has(KEYS) && b.get(after) == Some(&b':') => Ink::Name,
                        None => Ink::Plain,
                    };
                    out.put(i - from, k);
                    prev = if k == Ink::Word { w } else { "" };
                    last = if k == Ink::Word && matches!(w, "return" | "typeof" | "case" | "in" | "of" | "yield" | "await" | "delete" | "void" | "else" | "do") { b'=' } else { b'a' };
                    continue;
                }
                let was = std::mem::take(&mut prev);
                if c.is_ascii_digit() { i = number(b, i); out.put(i - from, Ink::Number); last = b'1'; continue; }
                // Comments.
                if let Some((a, _)) = r.s.block { if b[i..].starts_with(a.as_bytes()) { i += a.len(); out.put(i - from, Ink::Note); st.at = At::Note(1); prev = was; continue; } }
                if lang == Lang::Lua && (c == b'[' || b[i..].starts_with(b"--[")) {
                    let a = i + if c == b'[' { 1 } else { 3 };
                    let h = b[a..].iter().take(255).take_while(|&&c| c == b'=').count();
                    if b.get(a + h) == Some(&b'[') { i = a + h + 1; let note = c == b'-'; out.put(i - from, if note { Ink::Note } else { Ink::Text }); st.at = At::Level(h as u8, note); continue; }
                }
                if r.s.line.iter().any(|l| b[i..].starts_with(l.as_bytes())) {
                    let free = i == 0 || matches!(b[i - 1], b' ' | b'\t' | b';' | b'(' | b')');
                    let not = match lang { Lang::Sh => !free, Lang::Php => b[i..].starts_with(b"#["), Lang::Bat => !start, _ => false };
                    if !not { out.put(n - from, Ink::Note); i = n; continue; }
                }
                if c == b'#' && has(HASH) && start {
                    i = blank(b, i + 1);
                    while i < n && ident(b[i]) { i += 1; }
                    out.put(i - from, Ink::Word);
                    let w = s[from + 1..i].trim();
                    last = b'#';
                    if matches!(w, "include" | "import") { let e = s[i..].find("//").map_or(n, |k| i + k); out.put(e - i, Ink::Text); i = e; }
                    continue;
                }
                if c == b'@' && has(MARK) && b.get(i + 1).is_some_and(|&d| ident(d)) { i += 1; while i < n && (ident(b[i]) || b[i] == b'.') { i += 1; } out.put(i - from, Ink::Type); last = b'a'; continue; }
                // `'a` is a lifetime and `'a'` a letter.
                if lang == Lang::Rust && c == b'\'' {
                    let e = if b.get(i + 1) == Some(&b'\\') { close(&b[..n.min(i + 14)], i + 1, b"'", E) } else { s[i + 1..].chars().next().map(|c| i + 1 + c.len_utf8()).filter(|&e| b.get(e) == Some(&b'\'')).map(|e| e + 1) };
                    if let Some(e) = e { i = e; out.put(i - from, Ink::Text); last = b'1'; } else { i += 1; while i < n && ident(b[i]) { i += 1; } out.put(i - from, Ink::Type); last = b'a'; }
                    continue;
                }
                // Texts.
                if let Some((k, &(a, z, esc, over))) = r.s.texts.iter().enumerate().find(|(_, t)| b[i..].starts_with(t.0.as_bytes())) {
                    if over { i += a.len(); out.put(i - from, Ink::Text); st.at = At::Long(k as u8); continue; }
                    let end = if gone & 1 << k != 0 { None } else { close(b, i + a.len(), z.as_bytes(), esc) };
                    match end {
                        Some(e) => { i = e; let key = has(KEYS) && b.get(blank(b, i)) == Some(&b':'); out.put(i - from, if key { Ink::Name } else { Ink::Text }); last = b'1'; }
                        // In a page made of code and words, that is an apostrophe.
                        None if lang == Lang::Js => { gone |= 1 << k; i += 1; out.put(1, Ink::Sign); last = b'a'; }
                        None => { out.put(n - from, Ink::Text); i = n; }
                    }
                    continue;
                }
                if lang == Lang::Js && c == b'/' && gone & 1 << 31 == 0 && !matches!(last, b'a' | b'1' | b')' | b']' | b'}' | b'<') {
                    match regex(b, i) { Some(e) => { i = e; out.put(i - from, Ink::Text); last = b'1'; continue; } None => gone |= 1 << 31 }
                }
                if c == b'<' && until.is_none() && b.get(i + 1) == Some(&b'<') && matches!(lang, Lang::Sh | Lang::Php | Lang::Ruby) && last != b'1' {
                    if let Some((h, e)) = here(lang, b, i) { until = Some(h); out.put(2, Ink::Sign); out.put(e - i - 2, Ink::Word); i = e; last = b'1'; continue; }
                }
                if c == b'$' && lang == Lang::Sh { i += if b.get(i + 1).is_some_and(|c| b"?#@*$!-0123456789".contains(c)) { 2 } else { 1 }; out.put(i - from, Ink::Name); last = b'a'; continue; }
                if lang == Lang::Js && st.deep > 0 {
                    let h = &mut st.holes[st.deep as usize - 1];
                    if c == b'{' { *h = h.saturating_add(1); }
                    if c == b'}' { if *h == 0 { st.deep -= 1; st.at = At::Long(0); } else { *h -= 1; } }
                }
                i += 1;
                out.put(1, Ink::Sign);
                last = c;
            }
        }
    }
    if let (Some(h), At::Open) = (until, st.at) { st.at = At::Until(h); }
    st
}
fn find(r: &Ready, w: &str) -> Option<Ink> { r.list.binary_search_by(|e| e.0.cmp(w)).ok().map(|k| r.list[k].1) }
/// The end of `/.../flags`.
fn regex(b: &[u8], from: usize) -> Option<usize> {
    let (mut i, mut set) = (from + 1, false);
    if matches!(b.get(i), None | Some(b'/' | b'*' | b' ' | b'=')) { return None; }
    while i < b.len() {
        match b[i] { b'\\' => i += 1, b'[' => set = true, b']' => set = false, b'/' if !set => { i += 1; while i < b.len() && b[i].is_ascii_alphabetic() { i += 1; } return Some(i) } _ => {} }
        i += 1;
    }
    None
}
/// `<<WORD`: the number of the word that ends it, and where the word is over.
fn here(lang: Lang, b: &[u8], from: usize) -> Option<(u32, usize)> {
    let mut i = from + 2;
    match lang { Lang::Php => { if b.get(i) != Some(&b'<') { return None; } i = blank(b, i + 1); } _ => { let dash = matches!(b.get(i), Some(b'-' | b'~')); if dash { i += 1; } if lang == Lang::Sh { i = blank(b, i); } else if !dash && !b.get(i).is_some_and(|c| c.is_ascii_uppercase() || matches!(c, b'"' | b'\'')) { return None; } } }
    let q = b.get(i).copied().filter(|c| matches!(c, b'"' | b'\''));
    if q.is_some() { i += 1; }
    let a = i;
    while i < b.len() && ident(b[i]) { i += 1; }
    if i == a || b[a].is_ascii_digit() { return None; }
    let h = hash(&b[a..i]);
    if let Some(q) = q { if b.get(i) != Some(&q) { return None; } i += 1; }
    Some((h, i))
}

/// Web pages and everything else written with `<...>`, with the code that lies in them.
fn page(s: &str, mut st: State, out: &mut Runs) -> State {
    let (b, n) = (s.as_bytes(), s.len());
    let mut i = 0;
    let mut value = false;
    while i < n {
        let from = i;
        if st.inside != Lang::Plain {
            let end = match st.inside { Lang::Php => s[i..].find("?>").map(|k| (i + k, i + k + 2)), l => { let w: &[u8] = if l == Lang::Css { b"</style" } else { b"</script" }; let mut k = i; loop { match memchr::memchr(b'<', &b[k..]) { None => break None, Some(p) => { k += p; if b.len() >= k + w.len() && b[k..k + w.len()].eq_ignore_ascii_case(w) { break Some((k, k)); } k += 1; } } } } };
            let e = end.map_or(n, |e| e.0);
            let l = st.inside;
            st = if l == Lang::Css { css(&s[i..e], st, out) } else { code(l, &s[i..e], st, out) };
            let Some((_, z)) = end else { return st };
            out.put(z - e, Ink::Sign);
            st = State { fence: st.fence, lang: st.lang, ..Default::default() };
            i = z;
            if z == n { return st; }
            continue;
        }
        match st.at {
            At::Note(_) => { match s[i..].find("-->") { Some(k) => { i += k + 3; st.at = At::Open; } None => i = n } out.put(i - from, Ink::Note); }
            At::Long(_) => { match s[i..].find("]]>") { Some(k) => { i += k + 3; st.at = At::Open; } None => i = n } out.put(i - from, Ink::Text); }
            At::Tag(0, next) => {
                let c = b[i];
                if c == b' ' || c == b'\t' { i = blank(b, i); out.put(i - from, Ink::Plain); }
                else if c == b'>' { i += 1; out.put(1, Ink::Sign); st.at = At::Open; if i < 2 || b[i - 2] != b'/' { st.inside = next; } }
                else if c == b'"' || c == b'\'' { i += 1; out.put(1, Ink::Text); st.at = At::Tag(c, next); value = false; }
                else if c == b'=' { i += 1; out.put(1, Ink::Sign); value = true; }
                else if value { while i < n && !matches!(b[i], b' ' | b'\t' | b'>') { i += 1; } out.put(i - from, Ink::Text); value = false; }
                else if ident(c) || matches!(c, b':' | b'@' | b'#' | b'.' | b'-' | b'*') { while i < n && !matches!(b[i], b' ' | b'\t' | b'>' | b'=' | b'/' | b'"' | b'\'') { i += 1; } out.put(i - from, Ink::Name); }
                else { i += 1; out.put(1, Ink::Sign); }
            }
            At::Tag(q, next) => { match memchr::memchr(q, &b[i..]) { Some(k) => { i += k + 1; st.at = At::Tag(0, next); } None => i = n } out.put(i - from, Ink::Text); }
            _ => {
                let r = &s[i..];
                if r.starts_with("<!--") { i += 4; out.put(4, Ink::Note); st.at = At::Note(1); }
                else if r.starts_with("<![CDATA[") { i += 9; out.put(9, Ink::Sign); st.at = At::Long(0); }
                else if r.starts_with("<?") && !r.starts_with("<?xml") { let k = if r.starts_with("<?php") { 5 } else if r.starts_with("<?=") { 3 } else { 2 }; i += k; out.put(k, Ink::Sign); st.inside = Lang::Php; st.at = At::Open; if i == n { return st; } }
                else if b[i] == b'<' && b.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'/' | b'!' | b'?')) {
                    i += if b[i + 1].is_ascii_alphabetic() { 1 } else { 2 };
                    let shut = b[from + 1] == b'/';
                    out.put(i - from, Ink::Sign);
                    let a = i;
                    while i < n && (ident(b[i]) || matches!(b[i], b'-' | b':' | b'.')) { i += 1; }
                    out.put(i - a, Ink::Word);
                    let w = &s[a..i];
                    st.at = At::Tag(0, if shut { Lang::Plain } else if w.eq_ignore_ascii_case("script") { Lang::Js } else if w.eq_ignore_ascii_case("style") { Lang::Css } else { Lang::Plain });
                    value = false;
                }
                else if b[i] == b'&' { let k = b[i + 1..].iter().take(12).take_while(|c| c.is_ascii_alphanumeric() || **c == b'#').count(); let full = k > 0 && b.get(i + 1 + k) == Some(&b';'); i += if full { k + 2 } else { 1 }; out.put(i - from, if full { Ink::Number } else { Ink::Plain }); }
                else { i += 1; i += memchr::memchr2(b'<', b'&', &b[i..]).unwrap_or(n - i); out.put(i - from, Ink::Plain); }
            }
        }
    }
    st
}

fn css(s: &str, mut st: State, out: &mut Runs) -> State {
    let (b, n) = (s.as_bytes(), s.len());
    let mut i = 0;
    let mut gone = [false; 2];
    // Before the colon a word is a property, after it a value.
    let mut value = false;
    while i < n {
        let from = i;
        if let At::Note(_) = st.at { match s[i..].find("*/") { Some(k) => { i += k + 2; st.at = At::Open; } None => i = n } out.put(i - from, Ink::Note); continue; }
        let c = b[i];
        let word = |mut i: usize| { while i < n && (ident(b[i]) || b[i] == b'-') { i += 1; } i };
        let first = |i: usize| b.get(i).is_some_and(|&c| ident(c) || c == b'-');
        if c == b' ' || c == b'\t' { i = blank(b, i); out.put(i - from, Ink::Plain); }
        else if b[i..].starts_with(b"/*") { i += 2; out.put(2, Ink::Note); st.at = At::Note(1); }
        else if b[i..].starts_with(b"//") && (i == 0 || b[i - 1] != b':') { i = n; out.put(i - from, Ink::Note); }
        else if c == b'"' || c == b'\'' {
            let g = (c == b'"') as usize;
            match if gone[g] { None } else { close(b, i + 1, &[c], E) } { Some(e) => { i = e; out.put(i - from, Ink::Text); } None => { gone[g] = true; i += 1; out.put(1, Ink::Sign); } }
        }
        else if c == b'@' && first(i + 1) { i = word(i + 1); out.put(i - from, Ink::Word); value = true; }
        else if c == b'$' && first(i + 1) { i = word(i + 1); out.put(i - from, Ink::Name); }
        else if c == b'#' && first(i + 1) { i = word(i + 1); out.put(i - from, if value || b[from + 1..i].iter().all(u8::is_ascii_hexdigit) { Ink::Number } else { Ink::Type }); }
        else if c == b'.' && first(i + 1) && !b[i + 1].is_ascii_digit() { i = word(i + 1); out.put(i - from, Ink::Type); }
        else if c.is_ascii_digit() || (matches!(c, b'.' | b'-') && b.get(i + 1).is_some_and(u8::is_ascii_digit)) { i = number(b, i + (!c.is_ascii_digit()) as usize); if b.get(i) == Some(&b'%') { i += 1; } out.put(i - from, Ink::Number); }
        else if first(i) {
            i = word(i);
            let next = b.get(blank(b, i)).copied();
            // `a:hover` has no space after the colon, and `color:red;` ends before any bracket opens.
            let prop = !value && next == Some(b':') && b[i..].iter().take(200).find(|c| matches!(c, b';' | b'{' | b'}')) != Some(&b'{');
            out.put(i - from, if prop || next == Some(b'(') { Ink::Name } else if value { Ink::Plain } else { Ink::Word });
        }
        else { match c { b':' => value = true, b';' | b'{' | b'}' => value = false, _ => {} } i += 1; out.put(1, Ink::Sign); }
    }
    st
}

/// `name = value`, with `[parts]`.
fn keyed(lang: Lang, s: &str, st: State, out: &mut Runs) -> State {
    if st.at != At::Open { return code(Lang::Toml, s, st, out); }
    let t = s.trim_start();
    let lead = s.len() - t.len();
    if lang == Lang::Ini && (t.starts_with([';', '#']) || t.starts_with("//")) { out.put(s.len(), Ink::Note); return st; }
    out.put(lead, Ink::Plain);
    if t.starts_with('[') && (lang == Lang::Ini || !t.starts_with("[[") || t.contains("]]")) && !t.ends_with(',') { let e = t.rfind(']').map_or(t.len(), |k| k + 1); out.put(e, Ink::Type); out.put(t.len() - e, Ink::Note); return st; }
    let sep = t.find('=').or_else(|| if lang == Lang::Ini { t.find(':') } else { None });
    let Some(k) = sep.filter(|_| !t.starts_with(['#', ']', '}', ','])) else { if lang == Lang::Ini { out.put(t.len(), Ink::Plain); return st; } return code(Lang::Toml, t, st, out) };
    out.put(k, Ink::Name);
    out.put(1, Ink::Sign);
    if lang == Lang::Toml { return code(lang, &t[k + 1..], st, out); }
    let v = t[k + 1..].trim();
    out.put(t.len() - k - 1, if matches!(v.to_ascii_lowercase().as_str(), "true" | "false" | "yes" | "no" | "on" | "off") || (!v.is_empty() && v.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-'))) { Ink::Number } else { Ink::Text });
    st
}

fn yaml(s: &str, mut st: State, out: &mut Runs) -> State {
    let (b, n) = (s.as_bytes(), s.len());
    let mut i = b.iter().take_while(|&&c| c == b' ').count();
    if let At::Fold(d) = st.at { if s.trim().is_empty() || i > d as usize { out.put(n, Ink::Text); return st; } st.at = At::Open; }
    let indent = i.min(u16::MAX as usize) as u16;
    out.put(i, Ink::Plain);
    if s.starts_with("---") || s.starts_with("...") { out.put(n, Ink::Sign); return st; }
    while i < n && b[i] == b'-' && matches!(b.get(i + 1), None | Some(b' ')) { out.put(1, Ink::Sign); let e = blank(b, i + 1); out.put(e - i - 1, Ink::Plain); i = e; }
    // The name: up to a colon with a space or nothing after it.
    let note = |i: usize| b[i] == b'#' && (i == 0 || matches!(b[i - 1], b' ' | b'\t'));
    let mut k = i;
    let mut q = 0u8;
    while k < n {
        let c = b[k];
        if q != 0 { if c == q { q = 0; } } else if (c == b'"' || c == b'\'') && k == i { q = c; } else if note(k) || matches!(c, b'{' | b'[') { k = n; break; } else if c == b':' && matches!(b.get(k + 1), None | Some(b' ' | b'\t')) { break; }
        k += 1;
    }
    if k < n { out.put(k - i, Ink::Name); out.put(1, Ink::Sign); i = k + 1; }
    let (mut gone, mut fresh) = (false, true);
    while i < n {
        let from = i;
        let c = b[i];
        if c == b' ' || c == b'\t' { i = blank(b, i); out.put(i - from, Ink::Plain); continue; }
        if note(i) { out.put(n - i, Ink::Note); return st; }
        let first = std::mem::take(&mut fresh);
        if (c == b'"' || c == b'\'') && !gone { match close(b, i + 1, &[c], if c == b'"' { E } else { c }) { Some(e) => { i = e; out.put(i - from, Ink::Text); } None => { gone = true; i += 1; out.put(1, Ink::Sign); } } continue; }
        if first && (c == b'|' || c == b'>') && s[i + 1..].split('#').next().unwrap_or("").trim().trim_matches(['+', '-']).bytes().all(|c| c.is_ascii_digit()) { out.put(1, Ink::Sign); st.at = At::Fold(indent); out.put(n - i - 1, Ink::Sign); return st; }
        if matches!(c, b'{' | b'}' | b'[' | b']' | b',') { i += 1; out.put(1, Ink::Sign); continue; }
        if matches!(c, b'&' | b'*' | b'!') { while i < n && !matches!(b[i], b' ' | b',' | b']' | b'}') { i += 1; } out.put(i - from, Ink::Type); continue; }
        while i < n && !matches!(b[i], b',' | b']' | b'}' | b' ') { i += 1; }
        let w = &s[from..i];
        out.put(i - from, if matches!(w, "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "~") || (c.is_ascii_digit() || c == b'-') && w.trim_start_matches('-').bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'x')) { Ink::Number } else { Ink::Plain });
    }
    st
}

fn md(s: &str, mut st: State, out: &mut Runs) -> State {
    let t = s.trim_start();
    let c = t.as_bytes().first().copied().unwrap_or(0);
    let run = t.bytes().take_while(|&x| x == c).count();
    if st.fence.1 > 0 {
        if c == st.fence.0 && run >= st.fence.1 as usize && t[run..].trim().is_empty() { out.put(s.len(), Ink::Sign); return State::default(); }
        let (f, l) = (st.fence, st.lang);
        st = one(if l == Lang::Md { Lang::Plain } else { l }, s, st, out);
        return State { fence: f, lang: l, ..st };
    }
    if (c == b'`' && run >= 3 && !t[run..].contains('`')) || (c == b'~' && run >= 3) {
        let w = t[run..].trim();
        out.put(s.len() - t.len() + run, Ink::Sign);
        out.put(t.len() - run, Ink::Type);
        return State { fence: (c, run.min(255) as u8), lang: tongue(w), inside: if tongue(w) == Lang::Php { Lang::Php } else { Lang::Plain }, ..Default::default() };
    }
    let mut i = s.len() - t.len();
    if c == b'#' && run < 7 && matches!(t.as_bytes().get(run), None | Some(b' ')) { out.put(s.len(), Ink::Word); return st; }
    out.put(i, Ink::Plain);
    let b = s.as_bytes();
    if c == b'>' || (matches!(c, b'-' | b'*' | b'+') && t.as_bytes().get(1) == Some(&b' ')) { out.put(1, Ink::Sign); i += 1; }
    let mut gone = false;
    while i < b.len() {
        let from = i;
        match b[i] {
            b'`' if !gone => match memchr::memchr(b'`', &b[i + 1..]) { Some(k) => { i += k + 2; out.put(i - from, Ink::Text); } None => { gone = true; i += 1; out.put(1, Ink::Sign); } },
            b'*' | b'`' | b'[' | b'|' => { i += 1; out.put(1, Ink::Sign); }
            b']' => { i += 1; out.put(1, Ink::Sign); if b.get(i) == Some(&b'(') { let k = b[i..].iter().take(300).position(|&c| c == b')').map_or(1, |k| k + 1); out.put(k, Ink::Name); i += k; } }
            _ => { i += 1; while i < b.len() && !matches!(b[i], b'`' | b'*' | b'[' | b']' | b'|') { i += 1; } out.put(i - from, Ink::Plain); }
        }
    }
    st
}
/// The language behind the word people write after a fence.
pub fn tongue(w: &str) -> Lang {
    let w = w.split(|c: char| c.is_whitespace() || matches!(c, ',' | '{' | ':')).next().unwrap_or("").to_ascii_lowercase();
    match w.as_str() {
        "rust" => Lang::Rust, "javascript" | "typescript" | "node" => Lang::Js, "python" | "python3" => Lang::Py, "c++" => Lang::Cpp, "csharp" | "c#" => Lang::Cs, "golang" => Lang::Go, "kotlin" => Lang::Kotlin, "ruby" => Lang::Ruby, "gdscript" => Lang::Gd,
        "shell" | "console" | "shellsession" => Lang::Sh, "powershell" | "pwsh" => Lang::Ps, "batch" | "dos" => Lang::Bat, "markdown" => Lang::Md, "xml" => Lang::Html,
        "" => Lang::Plain,
        w if w.bytes().all(|c| c.is_ascii_alphanumeric()) => Lang::of(&format!("x.{w}")),
        _ => Lang::Plain,
    }
}
