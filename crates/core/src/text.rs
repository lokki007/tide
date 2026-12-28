//! What the bytes of a file say, and signs written as words.

/// The letters from 0x80 on in the old Western writing of Windows. All others there are their own number.
const WEST: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '\u{2013}', '\u{2014}', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ'];
pub fn west(b: &[u8]) -> String { b.iter().map(|&c| if (0x80..0xa0).contains(&c) { WEST[c as usize - 0x80] } else { c as char }).collect() }
/// UTF-16, if the mark at the beginning says that it is. `odd` stands where half a letter is missing.
pub fn wide(b: &[u8], odd: char) -> Option<String> {
    let f = match b.get(..2)? { [0xff, 0xfe] => u16::from_le_bytes, [0xfe, 0xff] => u16::from_be_bytes, _ => return None };
    Some(char::decode_utf16(b[2..].chunks_exact(2).map(|c| f([c[0], c[1]]))).map(|c| c.unwrap_or(odd)).collect())
}
/// What stands between `&` and `;` in XML and in web pages: the five that both know, and those written as numbers.
pub fn sign(w: &str) -> Option<char> {
    Some(match w {
        "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'',
        _ => { let n = w.strip_prefix('#')?; char::from_u32(match n.strip_prefix(['x', 'X']) { Some(h) => u32::from_str_radix(h, 16), None => n.parse() }.ok()?)? }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn letters_and_signs() {
        assert_eq!((wide(b"\xff\xfeA\0\xac\x20", '?'), wide(b"\xfe\xff\0A\xd8\0\0B", '?'), wide(b"\xff\xfe\0", '?')), (Some("A€".into()), Some("A?B".into()), Some(String::new())));
        assert!([&b""[..], b"\xff", b"AB", b"\xef\xbb\xbf"].iter().all(|b| wide(b, '?').is_none()));
        assert_eq!(west(b"\x80 na\xefve \x93x\x94 \x9f\x81"), "€ naïve “x” Ÿ\u{81}");
        for (w, c) in [("amp", Some('&')), ("apos", Some('\'')), ("#65", Some('A')), ("#x20AC", Some('€')), ("#X41", Some('A')), ("nbsp", None), ("#", None), ("#xd800", None), ("#x110000", None), ("", None)] { assert_eq!(sign(w), c, "{w}"); }
    }
}
