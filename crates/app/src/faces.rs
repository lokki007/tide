//! Fonts: what is in a font file, without installing it, and which ones this PC has.
//!
//! The file is read into memory and closed, so it can be deleted while its letters are on screen. Nothing is
//! registered with Windows, and fonts Windows would have to download first are never asked for.
use crate::play::Tap;
use std::path::Path;
use std::sync::OnceLock;
use windows::core::*;
use windows::Win32::Graphics::DirectWrite::*;

/// The largest font file, and the most one may turn into when it is unpacked. The large East Asian ones have about 120 MB.
const LARGEST: u64 = 160 << 20;
/// Styles taken from one file. A font whose weight can be varied counts each one it names.
const MOST: usize = 120;
/// Stretches of letters looked at in one style.
const SPANS: u32 = 20_000;

/// One style in a font file, ready to draw with. Free to use on any thread, also after the file is gone.
#[derive(Clone)]
#[allow(dead_code)] // The checks look at all of it.
pub struct Face {
    /// "Aptos Display"
    pub family: String,
    /// "Bold Italic"
    pub style: String,
    /// 400 is usual, 700 is bold.
    pub weight: i32,
    pub slanted: bool,
    /// Every letter is as wide as the others.
    pub mono: bool,
    /// Pictures instead of letters.
    pub symbols: bool,
    /// How many different letters and signs it has.
    pub letters: u32,
    /// Which ones: first and last of each stretch, in order.
    pub spans: Vec<(u32, u32)>,
    set: IDWriteFontCollection,
    stretch: DWRITE_FONT_STRETCH,
    slant: DWRITE_FONT_STYLE,
}
struct Kit { dw: IDWriteFactory5, mem: IDWriteInMemoryFontFileLoader }
/// The same factory `gfx.rs` uses: Windows gives everyone in a program the one that is shared.
fn kit() -> Option<&'static Kit> {
    static K: OnceLock<Option<Kit>> = OnceLock::new();
    K.get_or_init(|| unsafe {
        let dw: IDWriteFactory5 = DWriteCreateFactory::<IDWriteFactory5>(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let mem = dw.CreateInMemoryFontFileLoader().ok()?;
        dw.RegisterFontFileLoader(&mem).ok()?;
        Some(Kit { dw, mem })
    }).as_ref()
}
const BAD: &str = "This font is damaged.";
fn be(b: &[u8], at: usize, n: usize) -> Option<u64> { Some(b.get(at..at + n)?.iter().fold(0, |a, &x| a << 8 | x as u64)) }

/// The styles in a ttf, otf, ttc, woff or woff2 file. For a worker: it reads the whole file.
pub fn sample(p: &Path) -> std::result::Result<Vec<Face>, String> {
    let k = kit().ok_or("Windows can't show fonts right now.")?;
    let tap = Tap::open(p, 0)?;
    if tap.size() > LARGEST { return Err("This font is too large to show here.".into()); }
    let mut b = vec![0u8; tap.size() as usize];
    let mut n = 0;
    while n < b.len() { match tap.read(n as u64, &mut b[n..]) { Ok(0) => break, Ok(k) => n += k, Err(_) => return Err("The file can't be read.".into()) } }
    tap.shut();
    b.truncate(n);
    let sfnt = |b: &[u8]| matches!(b.get(..4), Some(b"\0\x01\0\0" | b"OTTO" | b"true" | b"ttcf"));
    match b.get(..4) {
        Some(b"wOFF" | b"wOF2") => {
            if grown(&b).ok_or(BAD)? > LARGEST { return Err("This font is too large to show here.".into()); }
            b = unpacked(k, &b).ok_or(BAD)?;
            if !sfnt(&b) { return Err(BAD.into()); }
        }
        _ if sfnt(&b) => {}
        _ => return Err("This is not a font that Windows knows.".into()),
    }
    if b.starts_with(b"ttcf") && be(&b, 8, 4).is_none_or(|n| n == 0 || n > 256) { return Err(BAD.into()); }
    let v = unsafe { faces(k, &b) }.map_err(|_| BAD)?;
    if v.is_empty() { Err(BAD.into()) } else { Ok(v) }
}
/// How large a packed font says it gets, added up from its parts and not only from what the first lines promise.
fn grown(b: &[u8]) -> Option<u64> {
    let (n, said) = (be(b, 12, 2)? as usize, be(b, 16, 4)?);
    let mut sum = 0u64;
    if b.starts_with(b"wOFF") {
        for i in 0..n { sum += be(b, 44 + i * 20 + 12, 4)?; }
        return Some(sum.max(said));
    }
    let mut at = 48;
    // Seven bits at a time, five bytes at most.
    let num = |at: &mut usize| -> Option<u64> {
        let mut v = 0;
        for _ in 0..5 { let x = *b.get(*at)?; *at += 1; v = v << 7 | (x & 0x7f) as u64; if x & 0x80 == 0 { return Some(v); } }
        None
    };
    for _ in 0..n {
        let f = *b.get(at)?;
        at += 1;
        let (tag, way) = (f & 63, f >> 6);
        // Two tables, 10 and 11, are changed before packing unless it says 3; the others only if it says so.
        let mut glyf = tag == 10 || tag == 11;
        if tag == 63 { let t = b.get(at..at + 4)?; glyf = t == b"glyf" || t == b"loca"; at += 4; }
        let orig = num(&mut at)?;
        let packed = if way != if glyf { 3 } else { 0 } { num(&mut at)? } else { 0 };
        sum += orig.max(packed);
    }
    Some(sum.max(said))
}
fn unpacked(k: &Kit, b: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let s = k.dw.UnpackFontFile(k.dw.AnalyzeContainerType(b.as_ptr() as _, b.len() as u32), b.as_ptr() as _, b.len() as u32).ok()?;
        let n = s.GetFileSize().ok()?;
        if n == 0 || n > LARGEST { return None; }
        let (mut at, mut ctx) = (std::ptr::null_mut(), std::ptr::null_mut());
        s.ReadFileFragment(&mut at, 0, n, &mut ctx).ok()?;
        let v = (!at.is_null()).then(|| std::slice::from_raw_parts(at as *const u8, n as usize).to_vec());
        s.ReleaseFileFragment(ctx);
        v
    }
}
unsafe fn faces(k: &Kit, b: &[u8]) -> Result<Vec<Face>> {
    // Without an owner Windows keeps a copy for as long as a style of it is in use.
    let f = k.mem.CreateInMemoryFontFileReference(&k.dw, b.as_ptr() as _, b.len() as u32, None)?;
    let set = k.dw.CreateFontSetBuilder()?;
    set.AddFontFile(&f)?;
    let set: IDWriteFontCollection = k.dw.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?.cast()?;
    let mut out = vec![];
    for i in 0..set.GetFontFamilyCount() {
        let fam = set.GetFontFamily(i)?;
        let family = name(&fam.GetFamilyNames()?, true);
        let first = out.len();
        for j in 0..fam.GetFontCount() {
            if out.len() >= MOST { break; }
            let Ok(f) = fam.GetFont(j).and_then(|f| f.cast::<IDWriteFont1>()) else { continue };
            // Bold or slanted by a trick, not drawn by anybody.
            if f.GetSimulations() != DWRITE_FONT_SIMULATIONS_NONE { continue; }
            let mut n = 0;
            let _ = f.GetUnicodeRanges(None, &mut n);
            let mut r = vec![DWRITE_UNICODE_RANGE::default(); n.min(SPANS) as usize];
            if n > 0 && n <= SPANS && f.GetUnicodeRanges(Some(&mut r), &mut n).is_err() { r.clear(); }
            let spans: Vec<(u32, u32)> = r.iter().filter(|r| r.last >= r.first && r.last <= 0x10ffff).map(|r| (r.first, r.last)).collect();
            out.push(Face {
                family: family.clone(), style: name(&f.GetFaceNames()?, false), weight: f.GetWeight().0, slanted: f.GetStyle() != DWRITE_FONT_STYLE_NORMAL, mono: f.IsMonospacedFont().as_bool(), symbols: f.IsSymbolFont().as_bool(),
                letters: spans.iter().fold(0u32, |a, s| a.saturating_add(s.1 - s.0 + 1)), spans, set: set.clone(), stretch: f.GetStretch(), slant: f.GetStyle(),
            });
        }
        // Light to heavy, family by family.
        out[first..].sort_by_key(|f| (f.weight, f.slanted));
    }
    Ok(out)
}
/// In the person's own language where the font has a name in it and `own` is set, else in English, else whatever comes first.
unsafe fn name(n: &IDWriteLocalizedStrings, own: bool) -> String {
    let mut ways = vec![HSTRING::from("en-us")];
    let mut l = [0u16; 85];
    let k = if own { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut l) } else { 0 };
    if k > 1 { ways.insert(0, HSTRING::from_wide(&l[..k as usize - 1])); }
    let i = ways.iter().find_map(|w| { let (mut i, mut there) = (0, BOOL(0)); n.FindLocaleName(w, &mut i, &mut there).ok()?; there.as_bool().then_some(i) }).unwrap_or(0);
    let Ok(len) = n.GetStringLength(i) else { return String::new() };
    let mut b = vec![0u16; len.min(4096) as usize + 1];
    if len > 4096 || n.GetString(i, &mut b).is_err() { return String::new(); }
    String::from_utf16_lossy(&b[..len as usize]).chars().filter(|c| !c.is_control()).take(200).collect()
}
impl Face {
    /// Fast.
    pub fn has(&self, c: char) -> bool { let c = c as u32; let i = self.spans.partition_point(|s| s.1 < c); self.spans.get(i).is_some_and(|s| s.0 <= c) }
    /// For `CreateTextLayout` or `DrawText`. Only a face taken from the file is used; signs it lacks come from fonts of Windows. Fast.
    pub fn format(&self, size: f32) -> Result<IDWriteTextFormat> {
        let k = kit().ok_or_else(Error::empty)?;
        unsafe { k.dw.CreateTextFormat(&HSTRING::from(self.family.as_str()), &self.set, DWRITE_FONT_WEIGHT(self.weight), self.slant, self.stretch, size.clamp(1.0, 2000.0), w!("en-us")) }
    }
    /// Text ready for `DrawTextLayout`, broken between words at `w`. Keep it, rather than making it for every frame.
    pub fn layout(&self, text: &str, size: f32, w: f32) -> Result<IDWriteTextLayout> {
        let k = kit().ok_or_else(Error::empty)?;
        let u: Vec<u16> = text.encode_utf16().take(20_000).collect();
        unsafe { k.dw.CreateTextLayout(&u, &self.format(size)?, w.max(1.0), 100_000.0) }
    }
    /// A line that this face can write, in a script it was made for.
    pub fn line(&self) -> String {
        const LINES: [&str; 12] = ["The quick brown fox jumps over the lazy dog", "Съешь ещё этих мягких французских булок", "Ξεσκεπάζω την ψυχοφθόρα βδελυγμία", "דג סקרן שט בים מאוכזב", "نص حكيم له سر قاطع", "いろはにほへと ちりぬるを", "天地玄黄 宇宙洪荒", "다람쥐 헌 쳇바퀴에 타고파", "ऋषियों को सताने वाले", "เป็นมนุษย์สุดประเสริฐ", "0123456789", "abc ABC"];
        if let (false, Some(l)) = (self.symbols, LINES.iter().find(|l| l.chars().all(|c| c == ' ' || self.has(c)))) { return l.to_string(); }
        self.spans.iter().flat_map(|s| s.0..=s.1).filter_map(char::from_u32).filter(|c| !c.is_control() && !c.is_whitespace()).take(40).collect()
    }
}
/// The families installed on this PC that can write text, in order, without those made of pictures. The first call takes
/// a while on a PC with many fonts, so it belongs on a worker.
pub fn families() -> Vec<String> {
    let Some(k) = kit() else { return vec![] };
    let mut out = vec![];
    unsafe {
        let mut set = None;
        // `false`: only what is here, not what Windows could fetch. The cast picks the call that can be told so.
        let Ok(f) = k.dw.cast::<IDWriteFactory3>() else { return out };
        if f.GetSystemFontCollection(false, &mut set, false).is_err() { return out; }
        let Some(set) = set else { return out };
        for i in 0..set.GetFontFamilyCount() {
            let Ok(fam) = IDWriteFontCollection::from(set.clone()).GetFontFamily(i) else { continue };
            let Ok(f) = fam.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL) else { continue };
            let has = |c: char| f.HasCharacter(c as u32).is_ok_and(|b| b.as_bool());
            // Emoji have letters, too, but nobody writes with them.
            let emoji = f.cast::<IDWriteFont2>().is_ok_and(|f| f.IsColorFont().as_bool());
            if emoji || f.IsSymbolFont().as_bool() || !['a', 'Z', '0', '.'].iter().all(|&c| has(c)) { continue; }
            if let Ok(n) = fam.GetFamilyNames() { let n = name(&n, true); if !n.is_empty() { out.push(n) } }
        }
    }
    out.sort_by(|a, b| tide_core::dir::natural(a, b));
    out.dedup();
    out
}
