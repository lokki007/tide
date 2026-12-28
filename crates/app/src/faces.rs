//! Which fonts this PC has. Fonts Windows would have to download first are never asked for.
use windows::core::*;
use windows::Win32::Graphics::DirectWrite::*;

/// In the person's own language where the font has a name in it, else in English, else whatever comes first.
unsafe fn name(n: &IDWriteLocalizedStrings) -> String {
    let mut ways = vec![HSTRING::from("en-us")];
    let mut l = [0u16; 85];
    let k = windows::Win32::Globalization::GetUserDefaultLocaleName(&mut l);
    if k > 1 { ways.insert(0, HSTRING::from_wide(&l[..k as usize - 1])); }
    let i = ways.iter().find_map(|w| { let (mut i, mut there) = (0, BOOL(0)); n.FindLocaleName(w, &mut i, &mut there).ok()?; there.as_bool().then_some(i) }).unwrap_or(0);
    let Ok(len) = n.GetStringLength(i) else { return String::new() };
    let mut b = vec![0u16; len.min(4096) as usize + 1];
    if len > 4096 || n.GetString(i, &mut b).is_err() { return String::new(); }
    String::from_utf16_lossy(&b[..len as usize]).chars().filter(|c| !c.is_control()).take(200).collect()
}
/// The families installed on this PC that can write text, in order, without those made of pictures. The first call takes
/// a while on a PC with many fonts, so it belongs on a worker.
pub fn families() -> Vec<String> {
    let Ok(f) = (unsafe { DWriteCreateFactory::<IDWriteFactory3>(DWRITE_FACTORY_TYPE_SHARED) }) else { return vec![] };
    let mut out = vec![];
    unsafe {
        let mut set = None;
        // `false`: only what is here, not what Windows could fetch.
        if f.GetSystemFontCollection(false, &mut set, false).is_err() { return out; }
        let Some(set) = set else { return out };
        for i in 0..set.GetFontFamilyCount() {
            let Ok(fam) = IDWriteFontCollection::from(set.clone()).GetFontFamily(i) else { continue };
            let Ok(f) = fam.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL) else { continue };
            let has = |c: char| f.HasCharacter(c as u32).is_ok_and(|b| b.as_bool());
            // Emoji have letters, too, but nobody writes with them.
            let emoji = f.cast::<IDWriteFont2>().is_ok_and(|f| f.IsColorFont().as_bool());
            if emoji || f.IsSymbolFont().as_bool() || !['a', 'Z', '0', '.'].iter().all(|&c| has(c)) { continue; }
            if let Ok(n) = fam.GetFamilyNames() { let n = name(&n); if !n.is_empty() { out.push(n) } }
        }
    }
    out.sort_by(|a, b| tide_core::dir::natural(a, b));
    out.dedup();
    out
}
