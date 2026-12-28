//! "the signed pdf from last week": words, a kind of file and a time, taken from plain speech.
use crate::kind::{Group, Kind};
use std::path::PathBuf;

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Ask { pub words: Vec<String>, pub kind: Option<Kind>, pub since: u32, pub until: u32, pub group: Group,
    /// Only what lies in this folder, however deep.
    pub within: Option<PathBuf> }
impl Ask {
    pub fn plain(q: &str) -> Ask { Ask { words: q.split_whitespace().map(String::from).collect(), until: u32::MAX, ..Default::default() } }
    /// `midnight`: when today began here. `None` when there is nothing but names in it.
    pub fn speech(q: &str, midnight: u32) -> Option<Ask> {
        let low = q.to_lowercase();
        let w: Vec<&str> = low.split(|c: char| c.is_whitespace() || c == ',').filter(|s| !s.is_empty()).collect();
        let day = 86_400;
        let mut a = Ask { until: u32::MAX, ..Default::default() };
        let mut left = Vec::new();
        let mut time = false;
        let mut i = 0;
        while i < w.len() {
            let two = (w[i], w.get(i + 1).copied().unwrap_or(""));
            let (since, until, used) = match two {
                ("today", _) => (midnight, u32::MAX, 1),
                ("yesterday", _) => (midnight - day, midnight, 1),
                ("this", "week") | ("past", "week") => (midnight - 6 * day, u32::MAX, 2),
                // Said on a Tuesday, "last week" may mean anything from a day to two weeks ago.
                ("last", "week") => (midnight - 13 * day, midnight, 2),
                ("this", "month") | ("past", "month") => (midnight - 30 * day, u32::MAX, 2),
                ("last", "month") => (midnight - 61 * day, midnight - 7 * day, 2),
                ("this", "year") => (midnight - 365 * day, u32::MAX, 2),
                ("last", "year") => (midnight - 730 * day, midnight - 90 * day, 2),
                _ => (0, 0, 0),
            };
            if used > 0 && !time { a.since = since; a.until = until; time = true; i += used; continue; }
            left.push(w[i]);
            i += 1;
        }
        let kind = |s: &str| Some(match s {
            "pdf" | "pdfs" => Kind::Pdf,
            "video" | "videos" | "movie" | "clip" | "clips" => Kind::Video,
            "picture" | "pictures" | "photo" | "photos" | "image" | "images" | "screenshot" | "screenshots" => Kind::Picture,
            "song" | "songs" | "audio" | "recording" | "recordings" => Kind::Audio,
            "document" | "documents" | "doc" | "docs" => Kind::Document,
            "spreadsheet" | "spreadsheets" | "sheet" | "sheets" | "excel" => Kind::Sheet,
            "presentation" | "presentations" | "slides" | "deck" => Kind::Slides,
            "folder" | "folders" => Kind::Folder,
            "zip" | "zips" | "archive" | "archives" => Kind::Archive,
            "installer" | "installers" | "program" | "programs" => Kind::Program,
            "page" | "pages" | "webpage" | "html" => Kind::Page,
            _ => return None,
        });
        // "music" alone is a name; "beach video" is a wish for a video.
        if time || left.len() > 1 { if let Some(p) = left.iter().rposition(|s| kind(s).is_some()) { a.kind = kind(left[p]); left.remove(p); } }
        if !time && a.kind.is_none() { return None; }
        left.retain(|s| !matches!(*s, "the" | "a" | "an" | "my" | "that" | "from" | "of" | "with" | "in" | "i" | "made" | "about" | "called" | "all" | "any" | "file" | "files" | "new"));
        a.words = left.into_iter().map(String::from).collect();
        Some(a)
    }
}
