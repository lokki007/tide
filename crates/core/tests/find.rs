//! Finding things: what typed words mean, the list of names, slips of the finger, sizes, and words inside files.
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use tide_core::{ask::*, grep::*, index::*, kind::{Group, Kind}};

const DAY: u32 = 86_400;
/// Midnight, in London, on the 15th of May 2025.
const MID: u32 = 1_747_267_200;
fn ask(q: &str) -> Ask { Ask::parse_in(q, MID, MID + 3600 * 9, &|_, _, _| None) }
/// The first moment of a day there.
fn d(y: u32, m: u32) -> u32 { let days = |y: u32| (1970..y).map(|y| if y % 4 == 0 { 366 } else { 365 }).sum::<u32>(); (days(y) + [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][m as usize - 1] + (m > 2 && y % 4 == 0) as u32) * DAY }

struct Made(Volume);
impl Made {
    fn new() -> Made { Made(Volume::new("Z:\\")) }
    fn dir(&mut self, up: u32, n: &str) -> u32 { self.0.add(up, New { name: n, flags: flags_for(n, true, 0), size: 0, landed: 1000 }) }
    fn file(&mut self, up: u32, n: &str, size: u64, landed: u32) -> u32 { self.0.add(up, New { name: n, flags: 0, size, landed }) }
    fn has(&self, a: &Ask) -> Vec<String> { self.0.search(a, 50, MID).into_iter().map(|(_, i)| self.0.name(i)).collect() }
    fn all(&self, q: &str) -> Vec<String> { let mut v = self.has(&ask(q)); v.sort(); v }
}
const GB: u64 = 1 << 30;
const MB: u64 = 1 << 20;

#[test]
fn sizes_in_words() {
    for (q, min, max, said) in [
        ("over 1 GB", GB + 1, u64::MAX, "over 1 GB"), ("bigger than 1gb", GB + 1, u64::MAX, "over 1 GB"), (">1gb", GB + 1, u64::MAX, "over 1 GB"), ("> 1 gb", GB + 1, u64::MAX, "over 1 GB"), (">=1gb", GB, u64::MAX, "over 1 GB"),
        ("under 5 MB", 0, 5 * MB - 1, "under 5 MB"), ("smaller than 5 megabytes", 0, 5 * MB - 1, "under 5 MB"), ("<5mb", 0, 5 * MB - 1, "under 5 MB"), ("at least 2 tb", 2048 * GB, u64::MAX, "at least 2 TB"),
        ("between 10 and 50 mb", 10 * MB, 50 * MB, "10 to 50 MB"), ("between 50mb and 10mb", 10 * MB, 50 * MB, "50 to 10 MB"), ("between 500 kb and 1.5 gb", 500 << 10, 3 << 29, "500 KB to 1.5 GB"),
        ("over 1,5 gb", (3 << 29) + 1, u64::MAX, "over 1.5 GB"), ("over 1,000 kb", (1000 << 10) + 1, u64::MAX, "over 1000 KB"), ("over 99999999999999 tb", u64::MAX, u64::MAX, "over 99999999999999 TB"),
    ] { let a = ask(q); assert_eq!((a.min, a.max, a.words.len(), a.said()), (min, max, 0, vec![said.to_string()]), "{q}"); }
    // Without a unit it is a name.
    for q in ["over 50", "between 10 and 50", "over the hill", "under", "bigger than", "over 5 cats", "between", "over 5 m"] { let a = ask(q); assert_eq!((a.min, a.max, a.words.join(" ").as_str(), a.said().len()), (0, u64::MAX, q, 0), "{q}"); }
    let a = ask("over 10 mb holiday videos under 1 gb");
    assert_eq!((a.min, a.max, a.kind, a.words), (10 * MB + 1, GB - 1, Some(Kind::Video), vec!["holiday".to_string()]));
}
#[test]
fn months_and_years() {
    for (q, from, to, said) in [
        ("march", d(2025, 3), d(2025, 4), "March 2025"), ("May 2025", d(2025, 5), d(2025, 6), "May 2025"), ("in may", d(2025, 5), d(2025, 6), "May 2025"), ("june", d(2024, 6), d(2024, 7), "June 2024"),
        ("2024", d(2024, 1), d(2025, 1), "2024"), ("in 2024", d(2024, 1), d(2025, 1), "2024"), ("december 2023", d(2023, 12), d(2024, 1), "December 2023"), ("feb 2024", d(2024, 2), d(2024, 3), "February 2024"), ("2024 february", d(2024, 2), d(2024, 3), "February 2024"), ("from sept, 2020", d(2020, 9), d(2020, 10), "September 2020"),
    ] { let a = ask(q); assert_eq!((a.since, a.until, a.words.len(), a.said()), (from, to, 0, vec![said.to_string()]), "{q}"); }
    for q in ["may", "dec", "2077", "1066", "march 2077", "mar", "20250", "may report"] { let a = ask(q); assert_eq!((a.since, a.words.join(" ").as_str()), (0, q), "{q}"); }
    // A clock elsewhere: the month begins when it does there.
    for ahead in [-10i64, -8, -5, 0, 1, 9, 12, 13] {
        let m = (MID as i64 - ahead * 3600) as u32;
        let a = Ask::parse_in("march", m, m + 100, &|_, _, _| None);
        assert_eq!((a.since as i64, a.until as i64), (d(2025, 3) as i64 - ahead * 3600, d(2025, 4) as i64 - ahead * 3600), "{ahead}");
    }
    // Summer time: 15 May is two hours ahead of London, 1 March only one, and 1 April two again.
    let zone = |y: i64, m: u32, day: i64| Some(d(y as u32, m) + (day as u32 - 1) * DAY - if (4..11).contains(&m) { 7200 } else { 3600 });
    let a = Ask::parse_in("march 2025", MID - 7200, MID, &zone);
    assert_eq!((a.since, a.until), (d(2025, 3) - 3600, d(2025, 4) - 7200));
    // A clock that says something else about today is not believed.
    assert_eq!(Ask::parse_in("march", MID - 9 * 3600, MID, &zone).since, d(2025, 3) - 9 * 3600);
    // The program has run since April, and nobody told it that days went by.
    assert_eq!(Ask::parse_in("april", MID - 40 * DAY, MID + 100, &|_, _, _| None).since, d(2025, 4));
    assert_eq!(Ask::parse_in("today", MID - 40 * DAY, MID + 100, &|_, _, _| None).since, MID);
    for (m, n) in [(0, 0), (0, u32::MAX), (u32::MAX, 0), (u32::MAX, u32::MAX), (5, 3)] { for q in ["march", "last year", "2024", "december 1999", "yesterday"] { Ask::parse(q, m, n); } }
}
#[test]
fn a_month_never_hides_a_name() {
    let mut v = Made::new();
    let a = v.dir(NONE, "Papers");
    v.file(a, "March of the penguins.txt", 1, d(2020, 7));
    v.file(a, "report march.pdf", 1, d(2024, 7));
    v.file(a, "report.pdf", 1, d(2025, 3) + 5);
    v.file(a, "Budget 2025.pdf", 1, d(2023, 1));
    v.file(a, "last of it.pdf", 1, d(2025, 4));
    assert_eq!(v.has(&ask("march")), ["report.pdf", "March of the penguins.txt", "report march.pdf"].map(String::from), "what came then first, names after it");
    assert_eq!(v.has(&ask("report from march")), ["report.pdf", "report march.pdf"]);
    assert_eq!(v.has(&ask("budget 2025")), ["Budget 2025.pdf"]);
    assert_eq!(v.has(&ask("march pdf"))[..2], ["report.pdf", "report march.pdf"]);
    // Even when more came in that month than are asked for.
    for i in 0..500 { v.file(a, &format!("x{i}.dat"), 1, d(2025, 3) + i); }
    let h = v.has(&ask("march"));
    assert_eq!(h.len(), 50);
    assert!(h.contains(&"March of the penguins.txt".into()) && h.contains(&"report march.pdf".into()));
    let h = find(&[&v.0], &[ask("march")], 20, MID);
    assert!(h.len() == 20 && h.windows(2).all(|w| w[0].score >= w[1].score) && h.iter().filter(|h| h.reading == 1).count() == 2);
}
#[test]
fn leaving_out_and_patterns() {
    let mut v = Made::new();
    let a = v.dir(NONE, "Work");
    let old = v.dir(a, "Old draft");
    for n in ["Report.pdf", "Report draft.pdf", "report.tmp", "IMG_0001.jpg", "IMG_00012.jpg", "IMG_ä001.JPG", "Logo.PSD", "Logo.psd.txt", "Tax return 2024.pdf", "return of the tax.pdf"] { v.file(a, n, 10, 1000); }
    v.file(old, "Report 1.pdf", 10, 1000);
    assert_eq!(v.all("report -draft"), ["Report.pdf", "report.tmp"], "a folder with that name counts, as it does for finding");
    assert_eq!(v.all("report -*.tmp"), ["Report 1.pdf", "Report draft.pdf", "Report.pdf"]);
    assert_eq!(v.all("report -\"old draft\""), ["Report draft.pdf", "Report.pdf", "report.tmp"]);
    assert_eq!(v.all("*.psd"), ["Logo.PSD"]);
    assert_eq!(v.all("IMG_????.jpg"), ["IMG_0001.jpg", "IMG_ä001.JPG"], "one sign is one letter, not one byte");
    assert_eq!(v.all("*.pdf work -tax -old"), ["Report draft.pdf", "Report.pdf"], "a word may name the folder of what fits");
    assert_eq!(v.all("\"tax return\""), ["Tax return 2024.pdf"]);
    assert_eq!(v.all("tax return").len(), 2);
    assert_eq!(v.all("????"), ["Work"]);
    assert_eq!(v.all("\u{201c}tax return\u{201d}"), ["Tax return 2024.pdf"], "quotes that a program made pretty");
    assert!(v.all("*.nothing").is_empty() && v.all("-report -*").is_empty());
    let a = ask("report -draft -\"two words\" \"exact phrase\" *.pdf");
    assert_eq!(a.said(), ["not draft", "not \"two words\"", "\"exact phrase\"", "*.pdf"]);
    assert_eq!((a.not.len(), a.like.len(), a.words), (2, 1, vec!["report".to_string(), "exact phrase".to_string()]));
    // A dash between words is only a dash, and quotes keep a word from being understood.
    assert_eq!(ask("Band - Album").words, ["Band", "-", "Album"]);
    assert_eq!((ask("\"march\"").since, ask("the \"video\"").kind), (0, None));
    // In a folder called so, everything would be left out otherwise.
    let mut w = ask("report -work");
    w.within = Some("Z:\\Work".into());
    assert_eq!(v.has(&w).len(), 4);
}
#[test]
fn patterns_take_no_time() {
    let mut v = Made::new();
    let a = v.dir(NONE, "x");
    for i in 0..2000 { v.file(a, &format!("{}{i}", "a".repeat(240)), 1, 1000); }
    let t = std::time::Instant::now();
    assert!(v.all(&format!("{}b", "*a".repeat(400))).is_empty());
    assert!(v.all("*?*?*?*?*?*?*?*?*?*?*?*?*?*?*z").is_empty());
    assert!(t.elapsed().as_millis() < 3000, "{:?}", t.elapsed());
}
#[test]
fn pictures_marks_and_inside() {
    let a = ask("wallpaper wider than 1920 taller than 1000px");
    assert_eq!((a.words.join(" "), a.said()), ("wallpaper".into(), vec!["wider than 1920".into(), "taller than 1000".into()]));
    assert!(a.dims_ok(2560, 1440) && !a.dims_ok(1920, 1080) && !a.dims_ok(2560, 1000) && !a.dims_ok(1440, 2560));
    let a = ask("4k wallpaper");
    assert!(a.dims_ok(3840, 2160) && a.dims_ok(2160, 3840) && !a.dims_ok(3840, 1000) && !a.dims_ok(1920, 1080));
    assert_eq!((a.words.join(" "), a.also[0].words.join(" "), a.also[0].dims), ("wallpaper".into(), "4k wallpaper".into(), None), "it may be the name as well");
    for q in ["1920x1080", "1920 x 1080", "1920X1080px"] { let a = ask(q); assert!(a.dims_ok(1920, 1080) && !a.dims_ok(1921, 1080) && a.words.is_empty(), "{q}"); }
    for q in ["4x4", "10x15", "0x1f", "x", "1x", "wider than", "wider than 99999999999"] { assert_eq!(ask(q).dims, None, "{q}"); }
    assert!(ask("x").dims_ok(1, 1));
    let a = ask("tag:red #Blue starred note:\"call back\" bill");
    assert_eq!(a.marks, [Mark::Tag("red".into()), Mark::Note("call back".into()), Mark::Tag("Blue".into()), Mark::Star]);
    assert_eq!((a.words.join(" "), a.said()), ("bill".into(), ["tagged red", "tagged Blue", "starred", "note: call back"].map(String::from).to_vec()));
    assert_eq!(a.also[0].words.join(" "), "#Blue starred bill");
    assert!(ask("C# #").marks.is_empty() && ask("tag:").marks.is_empty());
    let i = |q: &str| ask(q).inside;
    assert_eq!(i("inside: tax return").as_deref(), Some("tax return"));
    assert_eq!(i("inside:Tax").as_deref(), Some("Tax"));
    assert_eq!(i("inside: \"two words\" more").as_deref(), Some("\"two words\" more"));
    assert_eq!(i("inside: march #define what?").as_deref(), Some("march #define what?"));
    assert_eq!(i("inside:"), None);
    let a = ask("pdf last week inside: iban number over 1 MB -draft");
    assert_eq!((a.kind, a.inside.as_deref(), a.min, a.not.len(), a.since, a.words.len()), (Some(Kind::Pdf), Some("iban number"), MB + 1, 1, MID - 13 * DAY, 0));
    let a = ask("inside:\"over 1 GB\" notes");
    assert_eq!((a.inside.as_deref(), a.words.join(" "), a.min), (Some("\"over 1 GB\""), "notes".into(), 0));
    let mut v = Made::new();
    for n in ["Wall.jpg", "wall.txt", "wall.mp4", "4k wall.txt"] { v.file(NONE, n, 1, 1000); }
    v.dir(NONE, "Wall");
    assert_eq!(v.all("4k wall"), ["4k wall.txt", "Wall.jpg", "wall.mp4"]);
    assert_eq!(v.all("wall wider than 5"), ["Wall.jpg", "wall.mp4"]);
}
/// What was understood before is understood the same way.
#[test]
fn plain_speech_stays() {
    let a = ask("the signed PDF from last week");
    assert_eq!((a.words.join(" "), a.kind, a.since, a.until), ("signed".into(), Some(Kind::Pdf), MID - 13 * DAY, MID));
    assert_eq!((ask("music").said().len(), ask("video").kind, ask("video -draft").kind, ask("pictures tag:red").kind), (0, None, None, Some(Kind::Picture)));
    assert_eq!(ask("Smith, John").words, ["Smith", "John"]);
    assert_eq!(Ask::speech("review notes", MID), None);
    let mut v = Made::new();
    v.file(NONE, "clip.mp4", 1, 1000);
    v.file(NONE, "beach.mp4", 1, 1000);
    v.file(NONE, "beach video.txt", 1, 1000);
    assert_eq!(v.has(&ask("beach video")), ["beach video.txt", "beach.mp4"], "the name first, then what it may mean");
    // Whatever is typed on the way there, and whatever is pasted, there is an answer.
    for q in ["over 1 GB march 2025 -draft \"exact phrase\" *.psd wider than 1920 4k inside: a \"b c\" tag:red #x note:y between 10 and 50 mb", "-\"", "\"", "-", "--", ",,,", "tag:\"", "inside:\"\"", "\"\"", "- -", "<", ">=", "?", "*", "İ -İ ẞ* 日本 #日", "1,", "1,2,3 mb", "over .5 mb", "over 5. mb", "in", "from may", ">\u{e4}"] {
        for n in 0..=q.len() { if q.is_char_boundary(n) { let a = ask(&q[..n]); a.said(); v.has(&a); v.0.near(&a, 5, MID); } }
    }
    let long = ask(&"word ".repeat(9000));
    assert!(long.words.len() <= 16);
    v.0.near(&Ask::plain(&"word ".repeat(100)), 5, MID);
}
#[test]
fn sizes_in_the_list() {
    let mut v = Made::new();
    let a = v.dir(NONE, "Films");
    let b = v.dir(a, "2020");
    v.file(b, "one.mp4", 2 * GB, 1000);
    v.file(a, "two.mp4", 10, 1000);
    v.file(NONE, "three.iso", 3 * GB, 1000);
    let w = v.dir(NONE, "Windows");
    v.file(w, "big.dll", 9 * GB, 1000);
    assert_eq!(v.all("over 1 gb"), ["one.mp4", "three.iso"]);
    assert_eq!(v.all("films over 1 gb"), Vec::<String>::new(), "a folder only counts when one is asked for");
    assert_eq!(v.all("folders over 1 gb"), ["2020", "Films"], "with what is in them");
    assert_eq!(v.all("folder under 1 kb"), Vec::<String>::new());
    let mut q = ask("films over 1 gb");
    q.group = Group::Folders;
    assert_eq!(v.has(&q), ["Films"]);
    assert_eq!(v.all("videos under 1 mb"), ["two.mp4"]);
    // Folders that are left out, with all below them. One that doesn't exist changes nothing.
    let mut q = ask("over 1 gb");
    q.skip = vec!["Z:\\films\\2020".into(), "Z:\\nowhere".into(), "Q:\\".into()];
    assert_eq!(v.has(&q), ["three.iso"]);
    let mut q = ask("two");
    q.skip = vec!["Z:\\Films".into()];
    assert!(v.has(&q).is_empty() && v.0.near(&Ask { words: vec!["fimls".into()], ..q.clone() }, 5, MID).is_empty());
    q.within = Some("Z:\\Films".into());
    assert_eq!(v.has(&q), ["two.mp4"], "who looks in there wants to see it");
    q.within = None;
    q.skip = vec!["Z:\\".into()];
    assert!(v.has(&q).is_empty());
}
#[test]
fn what_is_left_out_leaves_room() {
    let mut v = Made::new();
    let (a, b) = (v.dir(NONE, "aa"), v.dir(NONE, "bb"));
    for i in 0..3000 { v.file(a, "note", 1, MID); if i % 100 == 0 { v.file(b, &format!("a long name with a note in it {i}"), 1, 5); } }
    let mut q = ask("note");
    q.skip = vec!["Z:\\aa".into()];
    assert_eq!(v.0.search(&q, 10, MID).len(), 10, "better ones that are left out take nobody's place");
    // A deleted folder takes what is in it along.
    v.0.flags[a as usize] |= DEAD;
    assert_eq!(v.0.search(&ask("note"), 10, MID).len(), 10);
}
#[test]
fn slips_of_the_finger() {
    let mut v = Made::new();
    let a = v.dir(NONE, "House");
    let n = v.dir(a, "Nora");
    for f in ["Invoice 2025.pdf", "holiday.jpg", "Резюме Анна.docx", "Budget.xlsx", "photos.zip", "notes.txt", "Presentation final.pptx", "myinvoice-old.txt"] { v.file(a, f, 1, 1000); }
    v.file(n, "plan.txt", 1, 1000);
    let near = |q: &str| -> Vec<String> { v.0.near(&ask(q), 10, MID).into_iter().map(|(_, i)| v.0.name(i)).collect() };
    for (q, w) in [("invioce", "Invoice 2025.pdf"), ("invoce", "Invoice 2025.pdf"), ("invvoice", "Invoice 2025.pdf"), ("inboice", "Invoice 2025.pdf"), ("onvoice", "Invoice 2025.pdf"), ("holyday", "holiday.jpg"), ("Резмюе", "Резюме Анна.docx"), ("резюмэ", "Резюме Анна.docx"), ("bugdet", "Budget.xlsx"), ("phtos", "photos.zip"), ("hpotos", "photos.zip"), ("ntoes", "notes.txt"), ("presnetaton", "Presentation final.pptx"), ("bisentation", "Presentation final.pptx"), ("noar", "Nora")] { assert_eq!(near(q).first().map(|s| s.as_str()), Some(w), "{q}"); }
    assert_eq!(near("invioce 2025"), ["Invoice 2025.pdf"]);
    assert_eq!(near("noar plan"), ["plan.txt"], "the slip may be in the folder");
    assert_eq!(near("invioce 2024"), Vec::<String>::new(), "another year is no slip");
    // Two letters off is too far for a short word, and short ones have to be there.
    for q in ["invxxce", "bdgte", "zzzz", "pla", "cat", "2052", "x"] { assert!(near(q).is_empty(), "{q}: {:?}", near(q)); }
    // What was found anyway is not said twice.
    let q = ask("invoice");
    let had: Vec<u32> = v.0.search(&q, 50, MID).into_iter().map(|x| x.1).collect();
    assert_eq!(had.len(), 2);
    assert!(v.0.near(&q, 50, MID).iter().all(|x| !had.contains(&x.1)));
    let f = find(&[&v.0], &[ask("invioce")], 50, MID);
    assert!(!f.is_empty() && f.iter().all(|f| f.guess));
    assert!(find(&[&v.0], &[ask("invoice")], 50, MID).iter().filter(|f| !f.guess).count() == 2);
    let mut q = ask("invioce");
    q.min = 100;
    assert!(v.0.near(&q, 5, MID).is_empty());
}
/// Letter for letter the same as the slow way, which is plain enough to be believed.
#[test]
fn slips_are_counted_right() {
    let mut s = 88172645463325252u64;
    let mut next = |n: usize| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s % n as u64) as usize };
    // The fewest slips to turn the word into some part of the name.
    fn slow(w: &[char], n: &[char]) -> usize {
        let mut d = vec![vec![0usize; n.len() + 1]; w.len() + 1];
        for i in 1..=w.len() { d[i][0] = i; for j in 1..=n.len() {
            d[i][j] = (d[i - 1][j - 1] + (w[i - 1] != n[j - 1]) as usize).min(d[i - 1][j] + 1).min(d[i][j - 1] + 1);
            if i > 1 && j > 1 && w[i - 1] == n[j - 2] && w[i - 2] == n[j - 1] { d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1); }
        } }
        *d[w.len()].iter().min().unwrap()
    }
    let abc: Vec<char> = "abcäб".chars().collect();
    let (mut hit, mut miss) = (0, 0);
    for _ in 0..3000 {
        let w: Vec<char> = (0..6 + next(5)).map(|_| abc[next(5)]).collect();
        let mut n: Vec<char> = (0..1 + next(12)).map(|_| abc[next(5)]).collect();
        // Half of them hold the word, with a few things done to it.
        if next(2) == 0 {
            let mut x = w.clone();
            for _ in 0..next(4) { let i = next(x.len() - 1); match next(4) { 0 => x[i] = abc[next(5)], 1 => { x.remove(i); } 2 => x.insert(i, abc[next(5)]), _ => x.swap(i, i + 1) } }
            let at = next(n.len() + 1);
            n.splice(at..at, x);
        }
        let mut v = Made::new();
        v.file(NONE, &n.iter().collect::<String>(), 1, 1000);
        let k = slow(&w, &n);
        let got = !v.0.near(&Ask::plain(&w.iter().collect::<String>()), 5, MID).is_empty();
        assert_eq!(got, k > 0 && k <= if w.len() >= 8 { 2 } else { 1 }, "{w:?} in {n:?}: {k}");
        if got { hit += 1 } else { miss += 1 }
    }
    assert!(hit > 300 && miss > 300, "{hit} {miss}");
}
#[test]
fn what_folders_hold() {
    let mut v = Made::new();
    let a = v.dir(NONE, "a");
    let b = v.dir(a, "b");
    let c = v.dir(b, "c");
    let gone = v.dir(a, "gone");
    v.file(a, "1", 5, 1000);
    v.file(c, "2", 7, 1000);
    v.file(gone, "3", 100, 1000);
    let dead = v.file(b, "4", 100, 1000);
    let top = v.file(NONE, "5", 1, 1000);
    v.dir(c, "node_modules");
    let e = v.dir(NONE, "e");
    v.0.flags[gone as usize] |= DEAD;
    v.0.flags[dead as usize] |= DEAD;
    let t = v.0.totals();
    let of = |i| { let t = t.of(i); (t.bytes, t.files, t.part) };
    assert_eq!([of(a), of(b), of(c), of(gone), of(e), of(NONE), of(top)], [(12, 2, true), (7, 1, true), (7, 1, true), (0, 0, false), (0, 0, false), (13, 3, true), (0, 0, false)]);
    // The same drive, listed the other way round.
    let n = v.0.len() as u32;
    let mut r = Volume::new("Z:\\");
    for i in (0..n).rev() { r.add(NONE, New { name: &v.0.name(i), flags: v.0.flags[i as usize], size: v.0.size(i), landed: 1 }); }
    for i in 0..n { let p = v.0.parent[i as usize]; r.parent[(n - 1 - i) as usize] = if p == NONE { NONE } else { n - 1 - p }; }
    let u = r.totals();
    for i in 0..n { assert_eq!(u.of(n - 1 - i), t.of(i), "{i}"); }
    assert_eq!(u.of(NONE), t.of(NONE));
    // Nonsense comes to an end.
    r.parent[0] = 1; r.parent[1] = 0; r.parent[2] = 999;
    r.totals();
    assert_eq!(Volume::new("Z:\\").totals().of(NONE), Total::default());
}
#[test]
fn what_can_be_tidied() {
    let mut v = Made::new();
    let a = v.dir(NONE, "Stuff");
    let old = v.file(a, "old film.mkv", 9 * GB, 1000);
    v.file(a, "new film.mkv", 9 * GB, MID);
    let older = v.file(a, "disc.iso", 3 * GB, 1000);
    let repo = v.dir(a, "Game");
    v.dir(repo, ".git");
    let deep = v.dir(repo, "art");
    v.file(deep, "raw.bin", 9 * GB, 1000);
    v.dir(repo, "nothing");
    let app = v.dir(NONE, "AppData");
    v.file(app, "store.db", 9 * GB, 1000);
    v.dir(app, "bare");
    let hid = v.0.add(NONE, New { name: "secret", flags: flags_for("secret", true, 2), size: 0, landed: 1 });
    v.file(hid, "x.bin", 9 * GB, 1000);
    v.dir(hid, "bare too");
    let bare = v.dir(a, "New folder");
    let below = v.dir(bare, "in it");
    v.dir(below, "deeper");
    let part = v.dir(a, "web");
    v.dir(part, "node_modules");
    let u = v.dir(NONE, "Users");
    let me = v.dir(u, "me");
    v.dir(me, "Music");
    v.file(me, "hello.txt", 1, 1000);
    v.dir(NONE, "PerfLogs");
    assert_eq!(v.0.large_old(GB, MID, 10), [old, older]);
    assert_eq!(v.0.large_old(GB, MID, 1), [old]);
    assert_eq!(v.0.empty_dirs(10), [bare], "only the topmost, and none that is somebody else's or was not looked into");
}
/// The list is only a file. Whatever stands in it, every question has an answer.
#[test]
fn a_changed_list_never_breaks_anything() {
    let d = Dir::new("fuzz");
    let t = d.0.join("x.idx");
    let mut v = Made::new();
    let a = v.dir(NONE, "House Work");
    let b = v.dir(a, "Nora");
    v.file(b, "Год review.pdf", GB, 1000);
    v.file(a, "IMG_1.jpg", 5, MID);
    v.dir(b, "bare");
    v.dir(a, ".git");
    v.0.save(&t).unwrap();
    let good = std::fs::read(&t).unwrap();
    let mut s = 88172645463325252u64;
    let mut next = |n: usize| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s % n as u64) as usize };
    let asks = ["review", "revieu", "folders over 1 kb -nora", "*?.*", "march 2025 4k", "nroa -*.pdf", "-x"].map(ask);
    let mut taken = 0;
    for _ in 0..1200 {
        let mut b = good.clone();
        for _ in 0..1 + next(3) { let i = next(b.len()); b[i] = next(256) as u8; }
        std::fs::write(&t, &b).unwrap();
        if let Some(v) = Volume::load(&t) {
            taken += 1;
            find(&[&v], &asks, 5, MID);
            for a in &asks { v.search(a, 3, 0); }
            for i in v.large_old(0, u32::MAX, 9).into_iter().chain(v.empty_dirs(9)) { v.path(i); }
        }
    }
    assert!(taken > 100);
}
struct Dir(PathBuf);
impl Dir { fn new(n: &str) -> Dir { let d = std::env::temp_dir().join(format!("tide-find-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); Dir(d) } }
impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
#[test]
fn empty_is_asked_of_the_disk() {
    let d = Dir::new("empty");
    for p in ["bare/one/two", "link", "full/deep", "real"] { std::fs::create_dir_all(d.0.join(p)).unwrap(); }
    std::fs::write(d.0.join("full/deep/x"), "x").unwrap();
    std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(d.0.join("link").join("j")).arg(d.0.join("real")).output().unwrap();
    let r = d.0.to_string_lossy().into_owned();
    let mut v = tide_core::walk::scan(&r, 2, &Default::default(), &AtomicBool::new(false)).unwrap();
    let names = |v: &Volume| { let mut n: Vec<String> = v.empty_dirs(9).into_iter().map(|i| v.name(i)).collect(); n.sort(); n };
    // It lies in a folder that is quiet on a real drive, but here that is the root.
    assert_eq!(names(&v), ["bare", "real"], "a link is not an empty folder, nor is one that holds a link");
    std::fs::create_dir_all(d.0.join("later/on")).unwrap();
    v.refresh("later");
    assert_eq!(names(&v), ["bare", "later", "real"]);
    let no = AtomicBool::new(false);
    for (p, w) in [("bare", true), ("full", false), ("link", false), ("link/j", false), ("not there", false)] { assert_eq!(still_empty(&d.0.join(p), &no), w, "{p}"); }
    assert!(!still_empty(&d.0.join("bare"), &AtomicBool::new(true)));
}
fn look(files: Vec<PathBuf>, words: &str) -> Vec<Hit> {
    let mut v = Vec::new();
    grep(files.into_iter(), words, &AtomicBool::new(false), &mut |h| v.push(h));
    v.sort_by(|a, b| a.path.cmp(&b.path));
    v
}
#[test]
fn words_inside_files() {
    let d = Dir::new("grep");
    let put = |n: &str, b: &[u8]| { let p = d.0.join(n); std::fs::write(&p, b).unwrap(); p };
    let wide = |s: &str, le: bool| -> Vec<u8> { let mut b = if le { vec![0xff, 0xfe] } else { vec![0xfe, 0xff] }; b.extend(s.encode_utf16().flat_map(|c| if le { c.to_le_bytes() } else { c.to_be_bytes() })); b };
    let one = |p: &Path, w: &str| look(vec![p.to_path_buf()], w).pop().map(|h| (h.line, h.text, h.count));
    let a = put("a.txt", "first\r\n\tThe Tax Return\u{7} of 2024\r\nreturn the tax\r\ntax return\r\n".as_bytes());
    assert_eq!(one(&a, "tax return"), Some((2, "The Tax Return  of 2024".into(), 2)));
    assert_eq!(one(&a, "return tax"), Some((2, "The Tax Return  of 2024".into(), 3)), "any order, on one line");
    assert_eq!(one(&a, "\"return tax\""), None);
    assert_eq!(one(&a, "first 2024"), Some((1, "first".into(), 1)), "on two lines");
    assert_eq!((one(&a, "tax missing"), one(&a, " "), one(&a, "\"\"")), (None, None, None));
    // Every way of writing, and capitals beyond the plain letters.
    for (n, b) in [("u8", "x\nSchöne GRÜSSE Привет".as_bytes().to_vec()), ("le", wide("x\nSchöne GRÜSSE Привет", true)), ("be", wide("x\nSchöne GRÜSSE Привет", false)), ("mark", [b"\xef\xbb\xbf".as_slice(), "x\nSchöne GRÜSSE Привет".as_bytes()].concat())] {
        let p = put(n, &b);
        assert_eq!((one(&p, "grüsse").map(|h| h.0), one(&p, "ПРИВЕТ").map(|h| h.1)), (Some(2), Some("Schöne GRÜSSE Привет".into())), "{n}");
    }
    assert_eq!(one(&put("old", b"caf\xe9 \x80 5"), "CAFÉ").map(|h| h.1).as_deref(), Some("café € 5"));
    // No texts.
    for (n, b) in [("zero", b"needle\0".to_vec()), ("pdf", b"%PDF-1.4 needle".to_vec()), ("odd", [vec![1u8; 100], b"needle".to_vec()].concat()), ("none", vec![])] { assert_eq!(one(&put(n, &b), "needle"), None, "{n}"); }
    let mut b = vec![b'a'; MOST as usize - 6];
    b.extend_from_slice(b"needle");
    let p = put("just", &b);
    let h = one(&p, "NEEDLE").unwrap();
    assert!(h.1.chars().count() == WIDE && h.1.starts_with('\u{2026}') && h.1.ends_with("needle"), "{h:?}");
    b.push(b'a');
    assert_eq!(one(&put("more", &b), "needle"), None);
    let h = one(&put("mid", format!("{}ü needle ü{}", "é".repeat(900), "ñ".repeat(900)).as_bytes()), "needle").unwrap().1;
    assert!(h.chars().count() == WIDE && h.contains("ü needle ü") && h.ends_with('\u{2026}'));
    assert_eq!(one(&put("trick", "good\u{202e}needle\u{2066}".as_bytes()), "needle").unwrap().1, "goodneedle");
    assert!(look(vec![d.0.clone(), d.0.join("nowhere"), PathBuf::new(), PathBuf::from(r"\\.\pipe\x"), PathBuf::from("a:b:c")], "needle").is_empty());
    // Links to another PC, for the file or a folder on the way. Making them needs a right not everybody has.
    use std::os::windows::fs::{symlink_dir, symlink_file};
    if symlink_file(r"\\no-such-pc-here\x\y", d.0.join("far.txt")).is_ok() {
        symlink_dir(r"\\no-such-pc-here\x", d.0.join("far")).unwrap();
        let t = std::time::Instant::now();
        assert!(look(vec![d.0.join("far.txt"), d.0.join("far/a/b.txt"), d.0.join("far/c.txt")], "needle").is_empty());
        assert!(t.elapsed().as_millis() < 500, "nobody was asked");
    }
}
#[test]
fn many_files_and_a_stop() {
    let d = Dir::new("many");
    let all: Vec<PathBuf> = (0..1500).map(|i| { let p = d.0.join(format!("{i:04}.txt")); std::fs::write(&p, format!("line\nneedle {i}\n")).unwrap(); p }).collect();
    let h = look(all.clone(), "needle");
    assert_eq!(h.len(), 1500);
    assert!(h.iter().zip(&all).all(|(h, p)| h.path == *p && h.line == 2));
    // More questions than anybody waits for: it ends soon after it is told to.
    let stop = AtomicBool::new(false);
    let mut n = 0;
    grep(all.iter().cloned().cycle(), "needle", &stop, &mut |_| { n += 1; if n == 10 { stop.store(true, std::sync::atomic::Ordering::Relaxed); } });
    assert!(n >= 10);
    let gone = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| grep(all.iter().cloned(), "needle", &AtomicBool::new(false), &mut |_| panic!("on purpose"))));
    assert!(gone.is_err(), "a mistake elsewhere does not leave it waiting");
}
/// `cargo test --release --test find -- --ignored --nocapture`
#[test]
#[ignore]
fn five_million_names() {
    let parts = ["report", "invoice", "holiday", "budget", "photo", "notes", "final", "draft", "music", "track", "backup", "index", "config", "module", "helper", "screen", "march", "garden", "letter", "scan"];
    let ends = ["jpg", "txt", "pdf", "js", "png", "mp4", "docx", "dll", "json", "zip"];
    let mut s = 88172645463325252u64;
    let mut next = |n: usize| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s >> 8) as usize % n };
    let mut v = Volume::new("Z:\\");
    let now = MID;
    let mut dirs = vec![NONE];
    while v.len() < 5_000_000 {
        let up = dirs[next(dirs.len())];
        let n = format!("{} {}", parts[next(20)], next(100_000));
        let id = v.add(up, New { name: &n, flags: flags_for(&n, true, 0), size: 0, landed: now - next(300_000_000) as u32 });
        dirs.push(id);
        for _ in 0..next(20) { let n = format!("{}_{}{:x}.{}", parts[next(20)], parts[next(20)], next(1 << 30), ends[next(10)]); v.add(id, New { name: &n, flags: 0, size: 1 << next(33), landed: now - next(300_000_000) as u32 }); }
    }
    println!("{} names, {} folders, {} MB, {} threads", v.len(), dirs.len(), v.bytes() >> 20, std::thread::available_parallelism().unwrap());
    let ms = |f: &mut dyn FnMut() -> usize| { let mut best = f64::MAX; let mut n = 0; for _ in 0..5 { let t = std::time::Instant::now(); n = f(); best = best.min(t.elapsed().as_secs_f64() * 1000.0); } format!("{best:>7.1} ms {n:>5}") };
    for q in ["invoice", "invoice budget", "a", "e", "zebra", "invoice 2024", "march", "2024", "over 1 gb", "photo over 1 gb -draft", "holiday videos", "*.pdf", "photo*.jpg", "????", "report -draft -*.txt", "folders over 10 gb", "4k photo", "the holiday video from last week"] {
        let a = ask(q);
        println!("{}  search {q}", ms(&mut || v.search(&a, 200, now).len()));
    }
    for q in ["invoice", "invoice budget", "a", "e", "zebra", "invoice photo 2024", "report -draft"] { let a = Ask::plain(q); println!("{}  plain {q}", ms(&mut || v.search(&a, 200, now).len())); }
    let mut a = ask("invoice");
    a.skip = v.search(&ask("backup folder"), 5, now).iter().map(|x| v.path(x.1)).collect();
    println!("{}  search invoice, {} folders left out", ms(&mut || v.search(&a, 200, now).len()), a.skip.len());
    for q in ["invioce", "hloiday bugdet", "abcdefgh ijklmnop", "invioce 2024", "letter from grandma about gardenning"] { let a = ask(q); println!("{}  near {q}", ms(&mut || v.near(&a, 200, now).len())); }
    println!("{}  totals", ms(&mut || v.totals().of(NONE).files as usize));
    println!("{}  large and old", ms(&mut || v.large_old(1 << 30, now - 100_000_000, 200).len()));
    println!("{}  empty", ms(&mut || v.empty_dirs(200).len()));
}
