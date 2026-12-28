//! What Windows' own readers and writers do with pictures: the small grey one that likeness is told by, the steps
//! of moving ones, the clipboard, the words in them, turning and making smaller. Everything here reads or writes
//! a whole picture, so all of it belongs on a worker; each function brings what it needs from Windows along.
use crate::gfx::Pixels;
use std::fs::File;
use std::os::windows::fs::{FileTimesExt, MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tide_core::{dir, pics, Sorted};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;

/// Dots of a picture that is read, and of one that is held in memory all at once, four bytes each.
const MOST_READ: u64 = 600_000_000;
const MOST_HELD: u64 = 130_000_000;
/// Bytes of a file that is read whole.
const MOST_FILE: u64 = 1 << 30;
/// Dots of the sheet of a moving picture, and of all its steps together: some seconds of work.
const MOST_SHEET: u64 = 24_000_000;
const MOST_STEPS: u64 = 4_000_000_000;

type Said<T> = std::result::Result<T, String>;
const UNREAD: &str = "Windows can't read this picture";
const LARGE: &str = "This picture is too large";
fn told(what: &str) -> impl Fn(Error) -> String + '_ { move |_| what.to_string() }

/// Works on any thread: one that was not made ready for Windows' parts shares what is kept ready here for as long as
/// the program runs.
fn factory() -> Said<IWICImagingFactory> {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| { let _ = unsafe { CoIncrementMTAUsage() }; });
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.map_err(told("Windows' part for pictures did not start"))
}

/// A picture that was opened. The file may still be renamed or deleted while it is.
struct Pic { frame: IWICBitmapFrameDecode, w: u32, h: u32, turned: u8, facts: Option<pics::Facts>, jpg: bool, _file: File }
fn local(p: &Path) -> Said<File> {
    if dir::leads_out(p) { return Err(if dir::here(p) { "This is a link to another computer" } else { "It is not there any more" }.into()); }
    if dir::online(p) { return Err("This picture is only online. Open it once, then try again".into()); }
    File::open(dir::exact(p)).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "It is not there any more".into() } else { "This picture can't be opened. Another program may be using it".into() })
}
fn whole(p: &Path) -> Said<Vec<u8>> {
    use std::io::Read;
    let f = local(p)?;
    if f.metadata().map_or(0, |m| m.len()) > MOST_FILE { return Err(LARGE.into()); }
    let mut b = vec![];
    f.take(MOST_FILE + 1).read_to_end(&mut b).map_err(|_| "This picture can't be read")?;
    if b.len() as u64 > MOST_FILE { return Err(LARGE.into()); }
    Ok(b)
}
fn open(w: &IWICImagingFactory, p: &Path) -> Said<Pic> {
    let facts = pics::facts(p);
    let file = local(p)?;
    unsafe {
        let d = w.CreateDecoderFromFileHandle(file.as_raw_handle() as usize, std::ptr::null(), WICDecodeMetadataCacheOnDemand).map_err(told(UNREAD))?;
        let kind = d.GetContainerFormat().unwrap_or_default();
        // The largest one, where an icon has several.
        let n = if kind == GUID_ContainerFormatIco { d.GetFrameCount().unwrap_or(1).clamp(1, 64) } else { 1 };
        let mut best: Option<(IWICBitmapFrameDecode, u32, u32)> = None;
        for i in 0..n {
            let Ok(f) = d.GetFrame(i) else { continue };
            let (mut x, mut y) = (0, 0);
            if f.GetSize(&mut x, &mut y).is_err() || x == 0 || y == 0 { continue; }
            if best.as_ref().is_none_or(|b| x as u64 * y as u64 > b.1 as u64 * b.2 as u64) { best = Some((f, x, y)); }
        }
        let (frame, x, y) = best.ok_or(UNREAD)?;
        if x as u64 * y as u64 > MOST_READ { return Err(LARGE.into()); }
        // HEIC and AVIF arrive already turned. So do some raw photos, depending on who reads them; then they are as wide as they should be.
        let done = |f: &pics::Facts| kind != GUID_ContainerFormatJpeg && (kind == GUID_ContainerFormatHeif || f.turned < 5 || (x > y) == (f.w > f.h));
        let turned = facts.as_ref().map_or(1, |f| if done(f) { 1 } else { f.turned });
        Ok(Pic { frame, w: x, h: y, turned, facts, jpg: kind == GUID_ContainerFormatJpeg, _file: file })
    }
}
/// Any kind of dots as this one kind.
fn plain(w: &IWICImagingFactory, s: &IWICBitmapSource, to: &GUID) -> Result<IWICBitmapSource> {
    unsafe {
        if s.GetPixelFormat()? == *to { return Ok(s.clone()); }
        let c = w.CreateFormatConverter()?;
        c.Initialize(s, to, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        c.cast()
    }
}
fn sized(w: &IWICImagingFactory, s: &IWICBitmapSource, x: u32, y: u32, mode: WICBitmapInterpolationMode) -> Result<IWICBitmapSource> {
    unsafe {
        let c = w.CreateBitmapScaler()?;
        c.Initialize(s, x, y, mode)?;
        c.cast()
    }
}
fn dots(s: &IWICBitmapSource) -> Said<(Vec<u8>, u32, u32)> {
    unsafe {
        let (mut x, mut y) = (0, 0);
        s.GetSize(&mut x, &mut y).map_err(told(UNREAD))?;
        if x as u64 * y as u64 > MOST_HELD { return Err(LARGE.into()); }
        let mut b = vec![0; x as usize * y as usize * 4];
        s.CopyPixels(std::ptr::null(), x * 4, &mut b).map_err(told("This picture is damaged"))?;
        Ok((b, x, y))
    }
}
/// Colours stay as they are when the picture has a table for them that a copy can carry. Otherwise they are worked out
/// for an ordinary screen, `None` for the table. `keep`: whether carrying is possible at all.
fn colours(w: &IWICImagingFactory, f: &IWICBitmapFrameDecode, keep: bool) -> (Option<IWICBitmapSource>, Option<IWICColorContext>) {
    unsafe {
        // Asked for the number only. The usual way hands over an empty list, which Windows takes for a real one and writes into.
        let mut n = 0;
        if (f.vtable().GetColorContexts)(f.as_raw(), 0, std::ptr::null_mut(), &mut n).is_err() || n == 0 { return (None, None); }
        let mut v: Vec<Option<IWICColorContext>> = (0..n.min(8)).map(|_| w.CreateColorContext().ok()).collect();
        if v.iter().any(|c| c.is_none()) || f.GetColorContexts(&mut v, &mut n).is_err() { return (None, None); }
        for c in v.into_iter().flatten() {
            match c.GetType() {
                Ok(k) if k == WICColorContextProfile => {
                    let mut size = 0;
                    if (c.vtable().GetProfileBytes)(c.as_raw(), 0, std::ptr::null_mut(), &mut size).is_err() || !(128..4 << 20).contains(&size) { continue; }
                    let mut b = vec![0; size as usize];
                    if c.GetProfileBytes(&mut b, &mut size).is_err() { continue; }
                    if keep && &b[16..20] == b"RGB " { return (None, Some(c)); }
                }
                // The other one is Adobe's; 1 is the ordinary.
                Ok(k) if k == WICColorContextExifColorSpace && c.GetExifColorSpace() == Ok(2) => {}
                _ => continue,
            }
            let s = (|| -> Result<IWICBitmapSource> {
                let to = w.CreateColorContext()?;
                to.InitializeFromExifColorSpace(1)?;
                let t = w.CreateColorTransformer()?;
                t.Initialize(f, &c, &to, &GUID_WICPixelFormat32bppBGRA)?;
                t.cast()
            })();
            if let Ok(s) = s { return (Some(s), None); }
        }
        (None, None)
    }
}


/// Every step of a moving GIF, WebP or PNG as a whole picture, and how long it stays. Empty when it does not move
/// or can't be read. They take `most` bytes together at the utmost: if they would not fit they are made smaller, down to a quarter
/// of their width, and if that is not enough the last ones are left out. Up to some seconds; `stop` ends it early,
/// with what there is.
pub fn frames(p: &Path, most: usize, stop: &AtomicBool) -> Vec<(Pixels, u32)> {
    let (Ok(w), Ok(b)) = (factory(), whole(p)) else { return vec![] };
    let Some(m) = pics::moves(&b) else { return vec![] };
    let sheet = m.w as u64 * m.h as u64;
    if sheet > MOST_SHEET || most == 0 { return vec![]; }
    let by = (most as f64 / (m.steps.len() as f64 * sheet as f64 * 4.0)).sqrt().clamp(0.25, 1.0);
    let (x, y) = (((m.w as f64 * by) as u32).max(1), ((m.h as f64 * by) as u32).max(1));
    let mut stage = pics::Stage::new(m.w, m.h);
    let (mut out, mut used, mut work): (Vec<(Pixels, u32)>, usize, u64) = (vec![], 0, 0);
    for (i, s) in m.steps.iter().enumerate() {
        let one = x as usize * y as usize * 4;
        let own = s.w as u64 * s.h as u64;
        work += sheet + own;
        if stop.load(Ordering::Relaxed) || used + one > most || work > MOST_STEPS { break; }
        // One bad step is left out; the others still show.
        let px = if own == 0 || own > MOST_SHEET { None } else { one_step(&w, &m.one(&b, i), s.w, s.h) };
        if px.is_none() && i == 0 { return vec![]; }
        stage.put(s, &px.unwrap_or_default());
        used += one;
        out.push((Pixels { w: x, h: y, data: if (x, y) == (m.w, m.h) { stage.data.clone() } else { smaller(&stage.data, m.w, m.h, x, y) } }, s.ms));
    }
    out
}
fn one_step(w: &IWICImagingFactory, file: &[u8], x: u32, y: u32) -> Option<Vec<u8>> {
    unsafe {
        let s = w.CreateStream().ok()?;
        s.InitializeFromMemory(file).ok()?;
        let f = w.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        // It says how large it is a second time, and only now it would be unpacked.
        let (mut u, mut v) = (0, 0);
        f.GetSize(&mut u, &mut v).ok()?;
        if (u, v) != (x, y) { return None; }
        let (b, u, v) = dots(&plain(w, &f.cast().ok()?, &GUID_WICPixelFormat32bppPBGRA).ok()?).ok()?;
        ((u, v) == (x, y)).then_some(b)
    }
}
/// Each new dot is the mean of the old ones it covers.
fn smaller(b: &[u8], w: u32, h: u32, x: u32, y: u32) -> Vec<u8> {
    let (w, h, x, y) = (w as usize, h as usize, x as usize, y as usize);
    let mut out = Vec::with_capacity(x * y * 4);
    let edge = |i: usize, to: usize, from: usize| i * from / to;
    for j in 0..y {
        let (a, z) = (edge(j, y, h), edge(j + 1, y, h).max(edge(j, y, h) + 1));
        for i in 0..x {
            let (l, r) = (edge(i, x, w), edge(i + 1, x, w).max(edge(i, x, w) + 1));
            let mut sum = [0u32; 4];
            for v in a..z { for c in b[(v * w + l) * 4..(v * w + r) * 4].chunks_exact(4) { for k in 0..4 { sum[k] += c[k] as u32; } } }
            let n = ((z - a) * (r - l)) as u32;
            out.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    out
}

/// Whether there is anything to see through, for dots with the see-through channel last.
fn clear(b: &[u8]) -> bool { b.chunks_exact(4).any(|c| c[3] != 255) }
/// All dots, the right way up, in the colours of an ordinary screen, not premultiplied.
fn upright(w: &IWICImagingFactory, pic: &Pic) -> Said<Pixels> {
    let s = match colours(w, &pic.frame, false).0 { Some(s) => s, None => pic.frame.cast().map_err(told(UNREAD))? };
    let (b, x, y) = dots(&plain(w, &s, &GUID_WICPixelFormat32bppBGRA).map_err(told(UNREAD))?)?;
    if pic.turned == 1 { return Ok(Pixels { w: x, h: y, data: b }); }
    let (b, x, y) = pics::spin(&b, x as usize, y as usize, 32, x as usize * 4, 1, pic.turned);
    Ok(Pixels { w: x as u32, h: y as u32, data: b })
}
/// `jpg`: the quality; otherwise a PNG. `px` as `upright` gives it.
fn write(w: &IWICImagingFactory, px: &Pixels, jpg: Option<u8>, table: Option<IWICColorContext>) -> Said<Vec<u8>> {
    let see = clear(&px.data);
    // Three bytes to a dot, on white where one could see through.
    let (bits, data, fmt) = if see && jpg.is_none() { (4, std::borrow::Cow::Borrowed(&px.data), GUID_WICPixelFormat32bppBGRA) } else {
        let on = |c: u8, a: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32) + 127) / 255) as u8;
        (3, std::borrow::Cow::Owned(px.data.chunks_exact(4).flat_map(|c| [on(c[0], c[3]), on(c[1], c[3]), on(c[2], c[3])]).collect::<Vec<u8>>()), GUID_WICPixelFormat24bppBGR)
    };
    encode(w, if jpg.is_some() { &GUID_ContainerFormatJpeg } else { &GUID_ContainerFormatPng }, &|o| {
        let Some(q) = jpg else { return Ok(()) };
        let set = |name: PCWSTR, v: windows::Win32::System::Variant::VARIANT| unsafe { o.Write(1, &StructuredStorage::PROPBAG2 { pstrName: PWSTR(name.0 as _), ..Default::default() }, &v) };
        set(w!("ImageQuality"), (q.clamp(1, 100) as f32 / 100.0).into())?;
        // Colours at full size where somebody asked for the best.
        set(w!("JpegYCrCbSubsampling"), (if q >= 90 { WICJpegYCrCbSubsampling444 } else { WICJpegYCrCbSubsampling420 }.0 as u8).into())
    }, &|f| unsafe {
        shape(f, px.w, px.h, &fmt)?;
        if table.is_some() { f.SetColorContexts(&[table.clone()])?; }
        f.WritePixels(px.h, px.w * bits, &data)
    }).map_err(told("The new picture could not be made"))
}
/// Has Windows write one picture and gives the bytes of the file. `ask` says how it is to be packed, `fill` hands over the
/// size, the kind and the dots, in this order: Windows wants it so.
fn encode(w: &IWICImagingFactory, kind: &GUID, ask: &dyn Fn(&StructuredStorage::IPropertyBag2) -> Result<()>, fill: &dyn Fn(&IWICBitmapFrameEncode) -> Result<()>) -> Result<Vec<u8>> { unsafe {
    let out = StructuredStorage::CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
    let e = w.CreateEncoder(kind, std::ptr::null())?;
    e.Initialize(&out, WICBitmapEncoderNoCache)?;
    let (mut f, mut o) = (None, None);
    e.CreateNewFrame(&mut f, &mut o)?;
    let f = f.ok_or_else(Error::empty)?;
    if let Some(o) = &o { ask(o)?; }
    f.Initialize(o.as_ref())?;
    fill(&f)?;
    f.Commit()?;
    e.Commit()?;
    taken(&out)
} }
/// Fails where Windows would write another kind of dots than these.
fn shape(f: &IWICBitmapFrameEncode, x: u32, y: u32, want: &GUID) -> Result<()> { unsafe {
    f.SetSize(x, y)?;
    let mut fmt = *want;
    f.SetPixelFormat(&mut fmt)?;
    if fmt == *want { Ok(()) } else { Err(Error::empty()) }
} }
/// `dib`: a bitmap without its file header, as the clipboard keeps it. Read by Windows itself.
pub fn to_png(dib: &[u8]) -> Option<Vec<u8>> {
    let n = |i: usize| dib.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let (head, bits, pack, used) = (n(0)?, n(12)? >> 16, n(16)?, n(32)?);
    if head < 40 || head > 200 || dib.len() > 1 << 30 { return None; }
    let table = if bits <= 8 { if used == 0 { 1u32 << bits } else { used.min(256) } } else { 0 } * 4 + if pack == 3 && head == 40 { 12 } else { 0 };
    let mut f = b"BM".to_vec();
    for v in [14 + dib.len() as u32, 0, 14 + head + table] { f.extend(v.to_le_bytes()); }
    f.extend_from_slice(dib);
    let w = factory().ok()?;
    let from = first(&w, &f).ok()?.0;
    encode(&w, &GUID_ContainerFormatPng, &|_| Ok(()), &|f| unsafe { f.WriteSource(&from, std::ptr::null()) }).ok()
}

/// Puts the picture itself on the clipboard, for programs that take PNG and for all others. Only what is seen
/// goes there: no names, places or other notes from the file.
pub fn to_clipboard(p: &Path) -> Said<()> {
    use windows::Win32::Graphics::Gdi::{BITMAPV5HEADER, BI_BITFIELDS};
    use windows::Win32::System::{DataExchange::*, Memory::*, Ole::CF_DIBV5};
    let w = factory()?;
    let px = upright(&w, &open(&w, p)?)?;
    let png = write(&w, &px, None, None)?;
    // An sRGB picture with the see-through part last, from the bottom up as old programs expect.
    let h = BITMAPV5HEADER { bV5Size: size_of::<BITMAPV5HEADER>() as u32, bV5Width: px.w as i32, bV5Height: px.h as i32, bV5Planes: 1, bV5BitCount: 32, bV5Compression: BI_BITFIELDS, bV5SizeImage: px.data.len() as u32, bV5RedMask: 0xff_0000, bV5GreenMask: 0xff00, bV5BlueMask: 0xff, bV5AlphaMask: 0xff00_0000, bV5CSType: 0x7352_4742, bV5Intent: 4, ..Default::default() };
    let mut dib = Vec::with_capacity(124 + px.data.len());
    dib.extend_from_slice(unsafe { std::slice::from_raw_parts(&h as *const _ as *const u8, size_of::<BITMAPV5HEADER>()) });
    for r in px.data.chunks_exact(px.w as usize * 4).rev() { dib.extend_from_slice(r); }
    drop(px);
    unsafe {
        let hold = |b: &[u8]| -> Result<HGLOBAL> {
            let g = GlobalAlloc(GMEM_MOVEABLE, b.len())?;
            let to = GlobalLock(g) as *mut u8;
            if to.is_null() { let _ = GlobalFree(Some(g)); return Err(Error::empty()); }
            std::ptr::copy_nonoverlapping(b.as_ptr(), to, b.len());
            let _ = GlobalUnlock(g);
            Ok(g)
        };
        let both = [(RegisterClipboardFormatW(w!("PNG")), hold(&png)), (CF_DIBV5.0 as u32, hold(&dib))];
        // Another program may have it open for a moment.
        let open = both.iter().all(|b| b.1.is_ok()) && (0..20).any(|i| { if i > 0 { std::thread::sleep(std::time::Duration::from_millis(15)); } OpenClipboard(None).is_ok() });
        let mut good = open && EmptyClipboard().is_ok();
        for (f, g) in both { if let Ok(g) = g { if !good || SetClipboardData(f, Some(HANDLE(g.0))).is_err() { good = false; let _ = GlobalFree(Some(g)); } } }
        if open { let _ = CloseClipboard(); }
        if good { Ok(()) } else { Err("The clipboard is in use by another program. Try again".into()) }
    }
}

/// The words in a picture, line by line as a person would read them; empty when there are none. The reader is the one built
/// into Windows, on this PC. About 0.1 to 1 s.
pub fn words_in(p: &Path) -> Said<String> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    let w = factory()?;
    let pic = open(&w, p)?;
    let e = crate::words::engine().ok_or("Windows has no reader for your language. It can be added in Windows' settings under Language")?;
    let most = OcrEngine::MaxImageDimension().unwrap_or(2600).clamp(64, 10_000);
    let long = pic.w.max(pic.h);
    // Small writing is read far better at twice its size.
    let by = if long > most { most as f64 / long as f64 } else if long <= 1400 && long * 2 <= most { 2.0 } else { 1.0 };
    let size = |v: u32| ((v as f64 * by) as u32).clamp(1, most);
    let (b, x, y) = (|| -> Result<_> {
        let s = plain(&w, &pic.frame.cast()?, &GUID_WICPixelFormat32bppPBGRA)?;
        if by == 1.0 { Ok(s) } else { sized(&w, &s, size(pic.w), size(pic.h), if by > 1.0 { WICBitmapInterpolationModeCubic } else { WICBitmapInterpolationModeFant }) }
    })().map_err(told(UNREAD)).and_then(|s| dots(&s))?;
    // See-through parts count as white; dark writing on nothing would be gone otherwise.
    let b: Vec<u8> = b.chunks_exact(4).flat_map(|c| { let n = 255 - c[3]; [c[0].saturating_add(n), c[1].saturating_add(n), c[2].saturating_add(n), 255] }).collect();
    let (b, x, y) = pics::spin(&b, x as usize, y as usize, 32, x as usize * 4, 1, pic.turned);
    let lines = (|| -> Result<Vec<Line>> {
        let d = DataWriter::new()?;
        d.WriteBytes(&b)?;
        let b = SoftwareBitmap::CreateCopyFromBuffer(&d.DetachBuffer()?, BitmapPixelFormat::Bgra8, x as i32, y as i32)?;
        let mut v = vec![];
        for l in e.RecognizeAsync(&b)?.join()?.Lines()? {
            let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for w in l.Words()? { let b = w.BoundingRect()?; r = [r[0].min(b.X), r[1].min(b.Y), r[2].max(b.X + b.Width), r[3].max(b.Y + b.Height)]; }
            v.push((r, l.Text()?.to_string()));
        }
        Ok(v)
    })().map_err(told("Windows could not read the words in this picture"))?;
    Ok(in_order(lines))
}
/// Left, top, right and bottom of a line, and what it says.
type Line = ([f32; 4], String);
/// Windows finds the lines but mixes up what stands side by side. Read are: blocks with much room between them from the top down; in a
/// block, columns from left to right when there is a clear gap between them; otherwise what is level belongs to one line.
fn in_order(mut v: Vec<Line>) -> String {
    v.retain(|l| l.0.iter().all(|c| c.is_finite()) && l.0[0] <= l.0[2] && l.0[1] <= l.0[3]);
    let mut high: Vec<f32> = v.iter().map(|l| l.0[3] - l.0[1]).collect();
    high.sort_by(f32::total_cmp);
    let Some(line) = high.get(high.len() / 2).copied().filter(|h| *h > 0.0) else { return v.into_iter().map(|l| l.1).collect::<Vec<_>>().join("\n") };
    let mut out = vec![];
    cut(v, line, 0, &mut out);
    out.join("\n")
}
/// Parts of `v` that have nothing between them for longer than `gap`; `k` is 0 for left to right, 1 for down.
fn apart(mut v: Vec<Line>, k: usize, gap: f32) -> Vec<Vec<Line>> {
    v.order(&mut |a, b| a.0[k].total_cmp(&b.0[k]));
    let (mut out, mut end): (Vec<Vec<Line>>, f32) = (vec![], f32::MIN);
    for l in v { let e = l.0[k + 2]; if out.is_empty() || l.0[k] - end > gap { out.push(vec![]); } end = if out.last().unwrap().is_empty() { e } else { end.max(e) }; out.last_mut().unwrap().push(l); }
    out
}
fn cut(v: Vec<Line>, line: f32, deep: u32, out: &mut Vec<String>) {
    if deep < 12 && v.len() > 1 {
        let far = apart(v, 1, line * 2.5);
        if far.len() > 1 { for r in far { cut(r, line, deep + 1, out); } return; }
        let cols = apart(far.into_iter().flatten().collect(), 0, line * 1.5);
        // Two short things side by side are a label and what belongs to it, not columns.
        if cols.len() > 1 && cols.iter().all(|c| c.len() >= 3) { for c in cols { cut(c, line, deep + 1, out); } return; }
        let rows = apart(cols.into_iter().flatten().collect(), 1, line * 1.2);
        if rows.len() > 1 { for r in rows { cut(r, line, deep + 1, out); } return; }
        return level(rows.into_iter().flatten().collect(), out);
    }
    level(v, out)
}
fn level(mut v: Vec<Line>, out: &mut Vec<String>) {
    let mid = |l: &Line| (l.0[1] + l.0[3]) / 2.0;
    v.order(&mut |a, b| mid(a).total_cmp(&mid(b)));
    let mut rows: Vec<Vec<Line>> = vec![];
    for l in v { match rows.last_mut() { Some(r) if mid(&l) < r[0].0[3] && mid(&r[0]) > l.0[1] => r.push(l), _ => rows.push(vec![l]) } }
    for mut r in rows { r.order(&mut |a, b| a.0[0].total_cmp(&b.0[0])); out.push(r.into_iter().map(|l| l.1).collect::<Vec<_>>().join("  ")); }
}

/// Turns the picture a quarter, in its own file, without losing anything: a JPEG by its note about which way is up, a PNG,
/// TIFF or BMP by moving its dots, because Windows shows those as they are stored. Every other note stays, and so do its times. Turning the other way takes it back. The
/// new file is written beside the old one, looked at again, and only then takes its place.
pub fn turn(p: &Path, right: bool) -> Said<()> {
    if dir::is_link(p) { return Err("This is only a link to a picture. Turn the picture itself".into()); }
    let was = dir::itself(p).map_err(|_| "It is not there any more")?;
    if was.is_dir() { return Err("This is a folder".into()); }
    if was.file_attributes() & FILE_ATTRIBUTE_READONLY.0 != 0 { return Err("This picture is protected against changes".into()); }
    let b = whole(p)?;
    let new = match pics::sort_in(&b) {
        // Raw photos are built like one, but only their maker knows all of what is in them.
        Some(pics::Sort::Tif) if pics::raw(p) => return Err("Raw photos can't be turned without loss".into()),
        Some(pics::Sort::Jpg | pics::Sort::Bmp) => pics::turn(b, right)?,
        Some(pics::Sort::Tif) => turn_tif(&b, right)?,
        Some(pics::Sort::Png) => turn_png(&b, right)?,
        Some(pics::Sort::Gif) => return Err("A GIF can't be turned without loss".into()),
        Some(pics::Sort::Webp) => return Err("A WebP picture can't be turned without loss".into()),
        Some(pics::Sort::Heic) => return Err("HEIC and AVIF pictures can't be turned without loss".into()),
        Some(pics::Sort::Svg) => return Err("A drawing can't be turned here".into()),
        _ => return Err("This kind of picture can't be turned".into()),
    };
    swap(p, &new, &was)
}
/// The dots exactly as they are stored, whatever their kind.
struct Own { fmt: GUID, bits: usize, x: usize, y: usize, row: usize, px: Vec<u8> }
impl Own {
    fn of(w: &IWICImagingFactory, f: &IWICBitmapFrameDecode) -> Said<Own> { unsafe {
        let (mut x, mut y) = (0, 0);
        f.GetSize(&mut x, &mut y).map_err(told(UNREAD))?;
        let fmt = f.GetPixelFormat().map_err(told(UNREAD))?;
        let bits = w.CreateComponentInfo(&fmt).and_then(|i| i.cast::<IWICPixelFormatInfo>()?.GetBitsPerPixel()).map_err(told(UNREAD))? as usize;
        let row = (x as usize * bits).div_ceil(8);
        if row as u64 * y as u64 > MOST_HELD * 4 { return Err(LARGE.into()); }
        let mut px = vec![0; row * y as usize];
        f.CopyPixels(std::ptr::null(), row as u32, &mut px).map_err(told("This picture is damaged"))?;
        Ok(Own { fmt, bits, x: x as usize, y: y as usize, row, px })
    } }
}
fn first(w: &IWICImagingFactory, b: &[u8]) -> Result<(IWICBitmapFrameDecode, u32)> { unsafe {
    let s = w.CreateStream()?;
    s.InitializeFromMemory(b)?;
    let d = w.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
    Ok((d.GetFrame(0)?, d.GetFrameCount()?))
} }
fn turn_png(b: &[u8], right: bool) -> Said<Vec<u8>> {
    if pics::facts_in(b).ok_or(UNREAD)?.frames { return Err("This PNG moves, and turning it would leave one picture of it".into()); }
    move_dots(b, right, &GUID_ContainerFormatPng, "This kind of PNG can't be turned without loss", pics::png_dots)
}
fn turn_tif(b: &[u8], right: bool) -> Said<Vec<u8>> { move_dots(b, right, &GUID_ContainerFormatTiff, "This kind of TIFF can't be turned without loss", pics::tif_dots) }
/// Has Windows write the turned dots as the same kind of dots, puts them into the old file with `join`, and reads that once more.
fn move_dots(b: &[u8], right: bool, kind: &GUID, odd: &str, join: fn(&[u8], &[u8]) -> Said<Vec<u8>>) -> Said<Vec<u8>> {
    let w = factory()?;
    let (old, n) = first(&w, b).map_err(told(UNREAD))?;
    if n > 1 { return Err("This picture has several pages, and only all of them could be turned together".into()); }
    let o = Own::of(&w, &old)?;
    let (px, x, y) = pics::spin(&o.px, o.x, o.y, o.bits, o.row, 1, if right { 6 } else { 8 });
    let made = encode(&w, kind, &|_| Ok(()), &|f| unsafe {
        shape(f, x as u32, y as u32, &o.fmt)?;
        let table = w.CreatePalette()?;
        if old.CopyPalette(&table).is_ok() { f.SetPalette(&table)?; }
        f.WritePixels(y as u32, (x * o.bits).div_ceil(8) as u32, &px)
    }).map_err(told(odd))?;
    let new = join(b, &made)?;
    // This file replaces the only one there is, so every dot is compared, both as stored and as seen.
    let again = first(&w, &new).map_err(told(odd))?.0;
    let got = Own::of(&w, &again)?;
    if got.fmt != o.fmt || (got.x, got.y) != (x, y) || got.px != px { return Err(odd.into()); }
    drop((got, px, o));
    let look = |f: &IWICBitmapFrameDecode| dots(&f.cast().and_then(|s| plain(&w, &s, &GUID_WICPixelFormat32bppBGRA)).map_err(told(odd))?);
    let (was, u, v) = look(&old)?;
    if pics::spin(&was, u as usize, v as usize, 32, u as usize * 4, 1, if right { 6 } else { 8 }).0 != look(&again)?.0 { return Err(odd.into()); }
    Ok(new)
}
/// Everything that was written into it.
fn taken(out: &IStream) -> Result<Vec<u8>> { unsafe {
    let mut st = STATSTG::default();
    out.Stat(&mut st, STATFLAG_NONAME)?;
    let mut v = vec![0u8; st.cbSize as usize];
    out.Seek(0, STREAM_SEEK_SET, None)?;
    let mut n = 0;
    out.Read(v.as_mut_ptr() as _, v.len() as u32, Some(&mut n)).ok()?;
    if n as usize == v.len() { Ok(v) } else { Err(Error::empty()) }
} }
/// A name beside `p` that nobody uses, and the empty file that holds it.
fn beside(p: &Path) -> Said<(PathBuf, File)> {
    let d = p.parent().ok_or("There is no folder for it")?;
    for i in 0..100 {
        let t = dir::exact(&d.join(format!(".tide-{}-{i}.tmp", std::process::id())));
        match std::fs::OpenOptions::new().write(true).create_new(true).share_mode(0).open(&t) {
            Ok(f) => return Ok((t, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(if e.kind() == std::io::ErrorKind::PermissionDenied { "Nothing can be written in this folder" } else { "The new picture could not be written. The disk may be full" }.into()),
        }
    }
    Err("The new picture could not be written".into())
}
fn times(m: &std::fs::Metadata) -> std::io::Result<std::fs::FileTimes> { Ok(std::fs::FileTimes::new().set_modified(m.modified()?).set_accessed(m.accessed()?).set_created(m.created()?)) }
fn fill(p: &Path, b: &[u8], like: Option<&std::fs::Metadata>) -> Said<PathBuf> {
    use std::io::Write;
    let (t, mut f) = beside(p)?;
    let r = f.write_all(b).and_then(|_| {
        if let Some(m) = like { f.set_times(times(m)?)?; }
        // On the disk for good before the old one goes.
        f.sync_all()
    });
    drop(f);
    if r.is_err() { let _ = std::fs::remove_file(&t); return Err("The new picture could not be written. The disk may be full".into()); }
    Ok(t)
}
/// `new` in the place of `p`, with everything that hangs on the file and not on what is in it: times, who may read
/// it, where it was downloaded from. Until the very last step the old file is untouched.
fn swap(p: &Path, new: &[u8], was: &std::fs::Metadata) -> Said<()> {
    let t = fill(p, new, Some(was))?;
    let own = dir::exact(p);
    let same = dir::itself(p).is_ok_and(|m| m.len() == was.len() && m.last_write_time() == was.last_write_time());
    let r = if !same { Err("The picture was changed by another program just now. Try again".to_string()) } else {
        let (a, b) = (HSTRING::from(own.as_os_str()), HSTRING::from(t.as_os_str()));
        // The old one gets a name of our own for that moment, so that it can be brought back whatever happens.
        let old = PathBuf::from(format!("{}.old", t.display()));
        match unsafe { ReplaceFileW(&a, &b, &HSTRING::from(old.as_os_str()), REPLACE_FILE_FLAGS(0), None, None) } {
            Ok(()) => {
                let _ = std::fs::remove_file(&old);
                // Bringing along where it was downloaded from counted as a change.
                if let Ok(f) = std::fs::OpenOptions::new().access_mode(FILE_WRITE_ATTRIBUTES.0).open(&own) { let _ = times(was).and_then(|t| f.set_times(t)); }
                Ok(())
            }
            Err(_) if dir::here(&old) => Err(if !dir::here(&own) && over(&old, &own) { "The picture could not be replaced, so it stays as it was".into() } else { lost(&old) }),
            Err(e) if [ERROR_SHARING_VIOLATION, ERROR_ACCESS_DENIED, ERROR_UNABLE_TO_REMOVE_REPLACED].iter().any(|x| e.code() == x.to_hresult()) => Err("This picture is in use by another program, or can't be changed".into()),
            // Some sticks and cards don't know how to do that in one step. They also know nothing of who may read a file or where
            // it came from; a disk that does would lose it that way.
            Err(_) if knows(&own) => Err("The picture could not be replaced, so it stays as it was".into()),
            Err(_) => aside(&own, &t),
        }
    };
    // Should even the old one be gone, the new one is all there is.
    if r.is_err() && dir::here(&own) { let _ = std::fs::remove_file(&t); }
    r
}
fn over(a: &Path, b: &Path) -> bool { unsafe { MoveFileExW(&HSTRING::from(a.as_os_str()), &HSTRING::from(b.as_os_str()), MOVE_FILE_FLAGS(0)) }.is_ok() }
fn lost(old: &Path) -> String { format!("The picture could not be replaced. It is unharmed and is called {} now", old.file_name().unwrap_or_default().to_string_lossy()) }
/// Whether the disk keeps rights and marks beside a file. One that does not say is taken for one that does.
fn knows(p: &Path) -> bool {
    use windows::Win32::Storage::FileSystem::{GetVolumeInformationW, GetVolumePathNameW};
    let (mut root, mut flags) = ([0u16; 300], 0u32);
    unsafe {
        if GetVolumePathNameW(&HSTRING::from(p.as_os_str()), &mut root).is_err() { return true; }
        if GetVolumeInformationW(windows::core::PCWSTR(root.as_ptr()), None, None, None, Some(&mut flags), None).is_err() { return true; }
    }
    // Rights, and streams beside the content.
    flags & (0x8 | 0x40000) != 0
}
/// The same in steps that can be taken back: the old one steps aside, the new one comes, the old one goes.
fn aside(own: &Path, new: &Path) -> Said<()> {
    let no = "This picture is in use by another program, or can't be changed";
    let old = PathBuf::from(format!("{}.old", new.display()));
    if !over(own, &old) { return Err(no.into()); }
    if !over(new, own) { return Err(if over(&old, own) { no.into() } else { lost(&old) }); }
    let _ = std::fs::remove_file(&old);
    Ok(())
}

/// What a new picture is written as. Windows has no writer for WebP, HEIC or AVIF.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { /// How good, 1 to 100; 85 is a good one.
    Jpg(u8), Png }
impl Kind { pub fn ending(self) -> &'static str { match self { Kind::Jpg(_) => "jpg", Kind::Png => "png" } } }
/// A copy of the picture at `into`, no longer than `longest` on its longer side (never larger than it is), as `to` or, if that is not said,
/// as what it is; what Windows can't write becomes a JPEG, or a PNG when one can see through it. It stands
/// upright and keeps its colours, when it was taken and with what; where it was taken only with `place`. Gives the path it
/// wrote, whose ending is always the right one. Never writes over a file. Up to some seconds for a large photo.
pub fn resize(p: &Path, longest: Option<u32>, to: Option<Kind>, into: PathBuf, place: bool) -> Said<PathBuf> {
    if longest == Some(0) { return Err("The new size has to be at least 1".into()); }
    let w = factory()?;
    let pic = open(&w, p)?;
    if pic.facts.as_ref().is_some_and(|f| f.frames) { return Err("This picture moves, and a copy would hold only the start of it".into()); }
    let (s, table) = colours(&w, &pic.frame, true);
    let long = pic.w.max(pic.h);
    let by = longest.map_or(1.0, |l| (l as f64 / long as f64).min(1.0));
    let size = |v: u32| ((v as f64 * by).round() as u32).max(1);
    let (x, y) = (size(pic.w), size(pic.h));
    if x as u64 * y as u64 > MOST_HELD { return Err(LARGE.into()); }
    let px = (|| -> Result<IWICBitmapSource> {
        let own = s.is_none();
        let s = match s { Some(s) => s, None => pic.frame.cast()? };
        // Mixed only as premultiplied dots, or the colour of what can't be seen would creep in at the edges.
        let pre = |s: &IWICBitmapSource| plain(&w, s, &GUID_WICPixelFormat32bppPBGRA);
        let s = if by == 1.0 { s } else if pic.jpg && own { pre(&sized(&w, &s, x, y, WICBitmapInterpolationModeHighQualityCubic)?)? } else { sized(&w, &pre(&s)?, x, y, WICBitmapInterpolationModeHighQualityCubic)? };
        plain(&w, &s, &GUID_WICPixelFormat32bppBGRA)
    })().map_err(told(UNREAD))?;
    let (b, ..) = dots(&px)?;
    let (b, x, y) = if pic.turned == 1 { (b, x as usize, y as usize) } else { pics::spin(&b, x as usize, y as usize, 32, x as usize * 4, 1, pic.turned) };
    let px = Pixels { w: x as u32, h: y as u32, data: b };
    let kind = to.unwrap_or_else(|| match tide_core::kind::ext(&p.to_string_lossy()).to_lowercase().as_str() {
        "png" | "bmp" | "tif" | "tiff" | "gif" | "ico" => Kind::Png,
        _ if clear(&px.data) => Kind::Png,
        _ => Kind::Jpg(90),
    });
    let mut new = write(&w, &px, if let Kind::Jpg(q) = kind { Some(q) } else { None }, table)?;
    if let Some(n) = pics::notes_for(p, px.w, px.h, place) { new = pics::with_notes(new, &n); }
    drop(px);
    let end = tide_core::kind::ext(&into.to_string_lossy()).to_lowercase();
    let into = if end == kind.ending() || end == "jpeg" && matches!(kind, Kind::Jpg(_)) { into } else if tide_core::kind::of(&into.to_string_lossy()) == tide_core::kind::Kind::Picture { into.with_extension(kind.ending()) } else { let mut n = into.into_os_string(); n.push("."); n.push(kind.ending()); PathBuf::from(n) };
    let name = into.file_name().ok_or("A name is needed")?.to_string_lossy().into_owned();
    if let Some(e) = tide_core::rename::wrong(&name) { return Err(e); }
    let taken = || format!("There is already a file called {name}");
    if dir::here(&into) { return Err(taken()); }
    let t = fill(&into, &new, None)?;
    // Windows itself refuses if somebody was quicker.
    let r = unsafe { MoveFileExW(&HSTRING::from(t.as_os_str()), &HSTRING::from(dir::exact(&into).as_os_str()), MOVE_FILE_FLAGS(0)) };
    if r.is_err() { let _ = std::fs::remove_file(&t); return Err(if dir::here(&into) { taken() } else { "The new picture could not be written".into() }); }
    Ok(into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tide_core::pics::facts;

    macro_rules! small { ($n:literal) => { include_bytes!(concat!("../../core/tests/pics/", $n)) as &[u8] } }
    struct Room(PathBuf);
    impl Room {
        fn new(n: &str) -> Room { let d = std::env::temp_dir().join(format!("tide-pics-win-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); Room(d) }
        fn put(&self, n: &str, b: &[u8]) -> PathBuf { let p = self.0.join(n); std::fs::write(&p, b).unwrap(); p }
        /// Whatever is in there, by name.
        fn all(&self) -> Vec<String> { let mut v: Vec<String> = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect(); v.sort(); v }
    }
    impl Drop for Room { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    fn draw(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Pixels { Pixels { w, h, data: (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect() } }
    fn file(px: &Pixels, jpg: Option<u8>) -> Vec<u8> { write(&factory().unwrap(), px, jpg, None).unwrap() }
    fn seen(p: &Path) -> Pixels { let w = factory().unwrap(); let o = open(&w, p).unwrap(); upright(&w, &o).unwrap() }
    fn near(a: &[u8], b: &[u8], by: u8) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= by) }
    /// Whether this PC has the reader for it; Windows gets those for WebP and AVIF from its store.
    fn reads(b: &[u8]) -> bool { let r = Room::new(&format!("reads{}", b.len())); let p = r.put("a", b); let w = factory().unwrap(); let Ok(o) = open(&w, &p) else { return false }; dots(&plain(&w, &o.frame.cast().unwrap(), &GUID_WICPixelFormat32bppBGRA).unwrap()).is_ok() }

    /// What is seen, in grey, as 32 by 32 dots.
    fn grey(p: &Path) -> Vec<u8> {
        let s = seen(p);
        let (w, h) = (s.w as usize, s.h as usize);
        (0..1024).map(|i| {
            let (x, y) = (i % 32, i / 32);
            let (mut sum, mut n) = (0u32, 0u32);
            for y in y * h / 32..((y + 1) * h).div_ceil(32) { for x in x * w / 32..((x + 1) * w).div_ceil(32) { sum += s.data[(y * w + x) * 4..][..3].iter().map(|v| *v as u32).sum::<u32>() / 3; n += 1; } }
            (sum / n) as u8
        }).collect()
    }
    #[test]
    fn the_right_way_up() {
        let r = Room::new("grey");
        // Dark at the top, light at the bottom, and a bright mark at the top left, whoever wrote it.
        let up = draw(800, 1200, |x, y| if x < 200 && y < 300 { [255; 4] } else { let v = (y * 200 / 1200) as u8; [v, v, v, 255] });
        let want = grey(&r.put("up.png", &file(&up, None)));
        assert!(want[0] > 240 && want[31] < 10 && want[32 * 31] > 180);
        for o in 1..=8u8 {
            // Stored the way a camera held like that would.
            let back = match o { 6 => 8, 8 => 6, o => o };
            let (d, w, h) = pics::spin(&up.data, 800, 1200, 32, 3200, 1, back);
            let px = Pixels { w: w as u32, h: h as u32, data: d };
            let mut notes = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\0\0\0\0\0\0\0\0".to_vec();
            notes[18] = o;
            let p = r.put(&format!("{o}.jpg"), &pics::with_notes(file(&px, Some(95)), &notes));
            assert_eq!(facts(&p).map(|f| (f.turned, f.w, f.h)), Some((o, 800, 1200)));
            let g = grey(&p);
            let off: u32 = g.iter().zip(&want).map(|(a, b)| a.abs_diff(*b) as u32).sum();
            assert!(off < 1024 * 2, "{o} {off}");
            let s = seen(&p);
            assert_eq!((s.w, s.h), (800, 1200));
        }
        // The same small picture from two writers, which Windows turns differently.
        for (n, b) in [("t.webp", small!("turned.webp")), ("t.avif", small!("turned.avif"))] {
            if !reads(b) { println!("no reader for {n} here"); continue; }
            let p = r.put(n, b);
            let s = seen(&p);
            assert_eq!((s.w, s.h), if n == "t.avif" { (16, 24) } else { (24, 16) }, "{n}");
        }
    }
    /// What a program put on the clipboard as a bitmap: with colours of its own, with a table of them, or nonsense.
    #[test]
    fn bitmaps_without_a_beginning() {
        let r = Room::new("dib");
        let head = |w: u32, h: u32, bits: u32, used: u32| [40, w, h, 1 | bits << 16, 0, 0, 0, 0, used, 0].iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
        // From the bottom up, and every row ends at a whole four bytes.
        let full = [head(2, 2, 24, 0), vec![1, 2, 3, 4, 5, 6, 0, 0, 7, 8, 9, 10, 11, 12, 0, 0]].concat();
        let table = [head(2, 2, 8, 2), vec![9, 8, 7, 0, 60, 50, 40, 0], vec![1, 0, 0, 0, 0, 1, 0, 0]].concat();
        for (n, dib, want) in [("full", &full, [7, 8, 9, 255, 10, 11, 12, 255, 1, 2, 3, 255, 4, 5, 6, 255]), ("table", &table, [9, 8, 7, 255, 60, 50, 40, 255, 60, 50, 40, 255, 9, 8, 7, 255])] {
            let p = to_png(dib).unwrap();
            assert_eq!(pics::sort_in(&p), Some(pics::Sort::Png));
            let s = seen(&r.put(n, &p));
            assert_eq!((s.w, s.h, &s.data[..]), (2, 2, &want[..]), "{n}");
        }
        for bad in [&[][..], &full[..30], &full[..44], &[255; 60]] { assert!(to_png(bad).is_none()); }
    }
    #[test]
    fn every_step_of_what_moves() {
        let r = Room::new("frames");
        let go = AtomicBool::new(false);
        for (n, b) in [("a.gif", small!("moves.gif")), ("a.png", small!("moves.png")), ("a.webp", small!("moves.webp"))] {
            if n == "a.webp" && !reads(b) { println!("no reader for {n} here"); continue; }
            let p = r.put(n, b);
            let v = frames(&p, 1 << 20, &go);
            assert_eq!(v.iter().map(|f| f.1).collect::<Vec<_>>(), [50, 100, 150, 200], "{n}");
            for (k, (px, _)) in v.iter().enumerate() {
                let want = draw(20, 12, |x, y| if (k as u32 * 4..=k as u32 * 4 + 5).contains(&x) && (2..=8).contains(&y) { if k % 2 == 1 { [0, 0, 255, 255] } else { [255, 0, 0, 255] } } else { [0; 4] });
                assert!(near(&px.data, &want.data, 2) && px.w == 20, "{n} {k}");
            }
            // Less room: smaller first, and then fewer.
            let v = frames(&p, 2000, &go);
            assert!(v.len() == 4 && v[0].0.w < 20 && v.iter().map(|f| f.0.data.len()).sum::<usize>() <= 2000, "{n}");
            let v = frames(&p, 130, &go);
            assert_eq!((v.len(), v[0].0.w, v[0].0.h), (2, 5, 3));
            assert!(frames(&p, 0, &go).is_empty() && frames(&p, 1 << 20, &AtomicBool::new(true)).is_empty());
        }
        assert!(frames(&r.put("still.jpg", small!("turned.jpg")), 1 << 20, &go).is_empty());
        // One step that makes no sense costs only itself.
        let mut b = small!("moves.png").to_vec();
        let at = b.windows(4).rposition(|w| w == b"fdAT").unwrap();
        for c in &mut b[at + 8..at + 20] { *c = 0x55; }
        assert!(frames(&r.put("hurt.png", &b), 1 << 20, &go).len() == 4);
    }
    #[test]
    fn stays_free_while_it_is_open() {
        let r = Room::new("free");
        let p = r.put("a.png", &file(&draw(30, 30, |x, _| [x as u8, 0, 0, 255]), None));
        let o = open(&factory().unwrap(), &p).unwrap();
        std::fs::rename(&p, r.0.join("b.png")).unwrap();
        std::fs::remove_file(r.0.join("b.png")).unwrap();
        assert_eq!((o.w, o.h), (30, 30));
    }

    // The clipboard. A program without a desktop has one of its own, so what the person at this PC copied stays where it is.
    windows::core::link!("user32.dll" "system" fn CreateWindowStationW(name: PCWSTR, flags: u32, access: u32, how: *const core::ffi::c_void) -> *mut core::ffi::c_void);
    windows::core::link!("user32.dll" "system" fn SetProcessWindowStation(s: *mut core::ffi::c_void) -> i32);
    #[test]
    fn a_picture_on_the_clipboard() {
        let r = Room::new("clip");
        let px = draw(5, 3, |x, y| [x as u8 * 50, y as u8 * 100, 200, if x == 4 { 100 } else { 255 }]);
        let p = r.put("a.png", &file(&px, None));
        let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["pics_win::tests::alone", "--exact", "--ignored", "--nocapture"]).env("TIDE_CLIP", &p).output().unwrap();
        let t = String::from_utf8_lossy(&o.stdout);
        assert!(o.status.success() && t.contains("1 passed"), "{} {t}{}", o.status, String::from_utf8_lossy(&o.stderr));
    }
    #[test]
    #[ignore = "started by the one before, in a program of its own"]
    fn alone() {
        use windows::Win32::System::{DataExchange::*, Memory::*};
        let Some(p) = std::env::var_os("TIDE_CLIP").map(PathBuf::from) else { return };
        unsafe {
            let s = CreateWindowStationW(PCWSTR::null(), 0, 0x37f, std::ptr::null());
            assert!(!s.is_null() && SetProcessWindowStation(s) != 0, "{:?}", Error::from_thread());
            to_clipboard(&p).unwrap();
            let was = seen(&p);
            OpenClipboard(None).unwrap();
            let get = |f: u32| { let g = HGLOBAL(GetClipboardData(f).unwrap().0);  let v = std::slice::from_raw_parts(GlobalLock(g) as *const u8, GlobalSize(g)).to_vec(); let _ = GlobalUnlock(g); v };
            let png = get(RegisterClipboardFormatW(w!("PNG")));
            let dib = get(17);
            // Old programs ask for this one, and Windows makes it.
            let old = get(8);
            CloseClipboard().unwrap();
            let q = p.with_file_name("b.png");
            std::fs::write(&q, png).unwrap();
            assert_eq!(seen(&q).data, was.data);
            assert_eq!((dib[0], dib[4], dib[8], dib.len()), (124, 5, 3, 124 + 60));
            assert_eq!(dib[124..144], was.data[40..]);
            assert_eq!((old[0], old[4]), (40, 5));
        }
    }

    /// Writing on white, drawn into memory.
    fn page(w: i32, h: i32, high: i32, t: &[(i32, i32, &str)]) -> Pixels {
        use windows::Win32::Graphics::Gdi::*;
        unsafe {
            let dc = CreateCompatibleDC(None);
            let i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let b = CreateDIBSection(Some(dc), &i, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let f = CreateFontW(-high, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"));
            let (o, g) = (SelectObject(dc, b.into()), SelectObject(dc, f.into()));
            std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize).fill(255);
            for (x, y, s) in t { let _ = TextOutW(dc, *x, *y, &s.encode_utf16().collect::<Vec<_>>()); }
            let _ = GdiFlush();
            let mut data = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            data.chunks_exact_mut(4).for_each(|c| c[3] = 255);
            SelectObject(dc, o);
            SelectObject(dc, g);
            let _ = (DeleteObject(b.into()), DeleteObject(f.into()), DeleteDC(dc));
            Pixels { w: w as u32, h: h as u32, data }
        }
    }
    #[test]
    fn words_in_the_order_they_are_read() {
        if crate::words::engine().is_none() { println!("no reader for words here"); return; }
        let r = Room::new("words");
        let px = page(900, 420, 24, &[(40, 20, "The title goes over both of them"), (40, 120, "First line on the left"), (40, 160, "second line on the left"), (40, 200, "third line on the left"), (520, 120, "First line on the right"), (520, 160, "second line on the right"), (520, 200, "third line on the right"), (40, 340, "And this stands at the end")]);
        let p = r.put("a.png", &file(&px, None));
        let t = words_in(&p).unwrap();
        println!("{t}");
        let low = t.to_lowercase();
        let at = |s: &str| low.find(s).unwrap_or_else(|| panic!("{s} is missing in {t}"));
        assert!(at("title") < at("first line on the left") && at("third line on the left") < at("first line on the right") && at("third line on the right") < at("at the end"));
        assert_eq!(t.lines().count(), 8);
        // Lying on its side, with the note that says so.
        let (d, w, h) = pics::spin(&px.data, 900, 420, 32, 3600, 1, 8);
        let mut notes = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        notes[18] = 6;
        let p = r.put("b.jpg", &pics::with_notes(file(&Pixels { w: w as u32, h: h as u32, data: d }, Some(95)), &notes));
        assert!(words_in(&p).unwrap().to_lowercase().contains("second line on the left"));
        let e = r.put("empty.png", &file(&draw(100, 100, |_, _| [255; 4]), None));
        assert_eq!(words_in(&e), Ok(String::new()));
        assert_eq!(words_in(&r.0.join("none.png")), Err("It is not there any more".into()));
    }
    #[test]
    fn blocks_columns_and_labels() {
        let l = |x: f32, y: f32, w: f32, s: &str| ([x, y, x + w, y + 10.0], s.to_string());
        assert_eq!(in_order(vec![l(200., 0., 40., "Ann"), l(0., 1., 50., "Name"), l(0., 14., 50., "Town"), l(200., 13., 40., "Riga")]), "Name  Ann\nTown  Riga");
        let two = vec![l(100., 0., 50., "d"), l(0., 0., 50., "a"), l(100., 12., 50., "e"), l(0., 12., 50., "b"), l(100., 24., 50., "f"), l(0., 24., 50., "c")];
        assert_eq!(in_order(two), "a\nb\nc\nd\ne\nf");
        assert_eq!(in_order(vec![]), "");
        assert_eq!(in_order(vec![([f32::NAN; 4], "x".into()), l(0., 0., 0., "y")]), "y");
        let many = (0..5000).map(|i| l((i % 70) as f32 * 30.0, (i / 70) as f32 * 11.0, 20.0, "w")).collect();
        assert!(in_order(many).len() > 9000);
    }

    fn stream(p: &Path, n: &str) -> PathBuf { let mut s = p.as_os_str().to_owned(); s.push(n); PathBuf::from(s) }
    #[test]
    fn turning_keeps_everything_else() {
        let r = Room::new("turn");
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
        let px = draw(31, 17, |x, y| [x as u8 * 8, y as u8 * 15, 77, if x < 9 { 128 } else { 255 }]);
        // Words and colours of its own, and something nobody has heard of.
        let mut png = file(&px, None);
        let extra = |k: &[u8; 4], v: &[u8]| { let mut o = (v.len() as u32).to_be_bytes().to_vec(); o.extend(k); o.extend(v); let c = !o[4..].iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ c >> 1 } else { c >> 1 })); o.extend(c.to_be_bytes()); o };
        let more = [extra(b"tEXt", b"Comment\0made for a test"), extra(b"pHYs", &[0, 0, 1, 0, 0, 0, 2, 0, 1]), extra(b"prVt", b"mine")].concat();
        png.splice(33..33, more);
        let bmp = { let mut b = b"BM".to_vec(); for v in [54 + 24 * 2i32, 0, 54, 40, 7, 2, 24 << 16 | 1, 0, 0, 0, 0, 0, 0] { b.extend(v.to_le_bytes()); } b.extend((0..48).map(|i| if i % 24 < 21 { i as u8 * 5 } else { 0 })); b };
        for (n, b) in [("a.jpg", small!("turned.jpg").to_vec()), ("a.tif", small!("plain.tif").to_vec()), ("a.png", png), ("a.bmp", bmp)] {
            let p = r.put(n, &b);
            std::fs::write(stream(&p, ":Zone.Identifier"), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
            std::fs::OpenOptions::new().write(true).open(&p).unwrap().set_times(std::fs::FileTimes::new().set_modified(old).set_created(old)).unwrap();
            unsafe { SetFileAttributesW(&HSTRING::from(p.as_os_str()), FILE_ATTRIBUTE_HIDDEN).unwrap(); }
            let was = seen(&p);
            for right in [true, false] {
                let was = seen(&p);
                turn(&p, right).unwrap();
                let now = seen(&p);
                let (want, w, h) = pics::spin(&was.data, was.w as usize, was.h as usize, 32, was.w as usize * 4, 1, if right { 6 } else { 8 });
                assert!((now.w as usize, now.h as usize) == (w, h) && now.data == want, "{n} {right}");
                let m = std::fs::metadata(&p).unwrap();
                assert_eq!((m.modified().unwrap(), m.created().unwrap(), m.file_attributes() & 2), (old, old, 2), "{n}");
                assert!(std::fs::read_to_string(stream(&p, ":Zone.Identifier")).unwrap().contains("ZoneId=3"));
            }
            assert_eq!(seen(&p).data, was.data);
            let now = std::fs::read(&p).unwrap();
            if n == "a.jpg" || n == "a.bmp" { assert!(now == b, "{n}"); } else if n == "a.png" {
                let has = |w: &[u8]| now.windows(w.len()).any(|x| x == w);
                assert!(has(b"made for a test") && has(b"prVtmine") && has(&[0, 0, 1, 0, 0, 0, 2, 0, 1]));
            }
        }
        assert_eq!(r.all(), ["a.bmp", "a.jpg", "a.png", "a.tif"]);
    }
    #[test]
    fn png_of_every_depth() {
        let r = Room::new("depth");
        let w = factory().unwrap();
        for (fmt, bits) in [(GUID_WICPixelFormat1bppIndexed, 1), (GUID_WICPixelFormat2bppIndexed, 2), (GUID_WICPixelFormat4bppIndexed, 4), (GUID_WICPixelFormat8bppIndexed, 8), (GUID_WICPixelFormatBlackWhite, 1), (GUID_WICPixelFormat2bppGray, 2), (GUID_WICPixelFormat4bppGray, 4), (GUID_WICPixelFormat8bppGray, 8), (GUID_WICPixelFormat16bppGray, 16), (GUID_WICPixelFormat24bppBGR, 24), (GUID_WICPixelFormat48bppRGB, 48), (GUID_WICPixelFormat64bppRGBA, 64)] {
            let (x, y) = (13u32, 9u32);
            let row = (x * bits).div_ceil(8);
            let px: Vec<u8> = (0..row * y).map(|i| (i * 37 + 11) as u8).collect();
            let b = (|| -> Result<Vec<u8>> { unsafe {
                let p = r.0.join("made.png");
                let s = w.CreateStream()?;
                s.InitializeFromFilename(&HSTRING::from(p.as_os_str()), GENERIC_WRITE.0)?;
                let e = w.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
                e.Initialize(&s, WICBitmapEncoderNoCache)?;
                let (mut f, mut o) = (None, None);
                e.CreateNewFrame(&mut f, &mut o)?;
                let f = f.unwrap();
                f.Initialize(None)?;
                f.SetSize(x, y)?;
                let mut got = fmt;
                f.SetPixelFormat(&mut got)?;
                assert_eq!(got, fmt);
                let t = w.CreatePalette()?;
                let c: Vec<u32> = (0..1u32 << bits.min(8)).map(|i| 0xff00_0000 | i * 0x01_0305 | if i % 3 == 0 { 0 } else { 0x40 }).collect();
                t.InitializeCustom(&c)?;
                f.SetPalette(&t)?;
                f.WritePixels(y, row, &px)?;
                f.Commit()?;
                e.Commit()?;
                drop((f, e, s));
                Ok(std::fs::read(&p).unwrap())
            } })().unwrap();
            let p = r.put("a.png", &b);
            let was = seen(&p);
            turn(&p, true).unwrap_or_else(|e| panic!("{bits} {fmt:?} {e}"));
            let (want, ..) = pics::spin(&was.data, 13, 9, 32, 52, 1, 6);
            assert!(seen(&p).data == want, "{bits} {fmt:?}");
            // The same depth and kind as before.
            assert_eq!(std::fs::read(&p).unwrap()[24..26], b[24..26], "{fmt:?}");
            turn(&p, false).unwrap();
            assert!(seen(&p).data == was.data);
        }
    }
    #[test]
    fn what_is_refused_stays_as_it_was() {
        let r = Room::new("refuse");
        for n in ["moves.gif", "moves.png", "moves.webp", "turned.avif", "turned.webp"] {
            let b = match n { "moves.gif" => small!("moves.gif"), "moves.png" => small!("moves.png"), "moves.webp" => small!("moves.webp"), "turned.avif" => small!("turned.avif"), _ => small!("turned.webp") };
            let p = r.put(n, b);
            let e = turn(&p, true).unwrap_err();
            assert!(e.contains("can't be turned") || e.contains("moves"), "{e}");
            assert_eq!(std::fs::read(&p).unwrap(), b);
        }
        let p = r.put("raw.dng", small!("plain.tif"));
        assert!(turn(&p, true).unwrap_err().contains("Raw"));
        let p = r.put("bad.png", &small!("moves.png")[..60]);
        assert!(turn(&p, true).is_err());
        // Another program holds it.
        let p = r.put("held.jpg", small!("turned.jpg"));
        let f = std::fs::OpenOptions::new().read(true).share_mode(1).open(&p).unwrap();
        assert!(turn(&p, true).unwrap_err().contains("in use"));
        drop(f);
        assert_eq!(std::fs::read(&p).unwrap(), small!("turned.jpg"));
        // Protected against changes.
        let mut m = std::fs::metadata(&p).unwrap().permissions();
        m.set_readonly(true);
        std::fs::set_permissions(&p, m.clone()).unwrap();
        assert!(turn(&p, true).unwrap_err().contains("protected"));
        #[allow(clippy::permissions_set_readonly_false)]
        m.set_readonly(false);
        std::fs::set_permissions(&p, m).unwrap();
        assert!(turn(&r.0, true).is_err() && turn(&r.0.join("none.jpg"), true).is_err());
        assert!(r.all().iter().all(|n| !n.contains("tide")), "{:?}", r.all());
        // The way for sticks that can't swap in one step.
        let n = r.put(".tide-new", b"new");
        aside(&p, &n).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"new");
        assert!(aside(&p, &r.0.join("not there")).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"new");
        assert!(r.all().iter().all(|n| !n.contains("tide")));
    }
    #[test]
    fn smaller_copies() {
        let r = Room::new("size");
        let p = r.put("a.jpg", small!("turned.jpg"));
        let q = resize(&p, Some(12), None, r.0.join("b"), false).unwrap();
        assert_eq!(q, r.0.join("b.jpg"));
        let (a, b) = (facts(&p).unwrap(), facts(&q).unwrap());
        assert_eq!((b.w, b.h, b.turned), (8, 12, 1));
        assert_eq!((b.taken, b.camera, b.lens, b.exposure), (a.taken, a.camera, a.lens, a.exposure));
        let place = |p: &Path| std::fs::read(p).unwrap().windows(4).any(|w| w == [0x25, 0x88, 4, 0] || w == [0x88, 0x25, 0, 4]);
        assert!(place(&p) && !place(&q));
        assert!(place(&resize(&p, Some(12), None, r.0.join("with.jpg"), true).unwrap()));
        // The same thing is seen, only smaller.
        assert!(near(&grey(&q), &grey(&p), 40));
        // Never over another file, whatever it is called.
        assert_eq!(resize(&p, Some(5), None, r.0.join("b.jpg"), false), Err("There is already a file called b.jpg".into()));
        assert_eq!(resize(&p, Some(5), Some(Kind::Jpg(80)), r.0.join("b.png"), false), Err("There is already a file called b.jpg".into()));
        assert_eq!(facts(&q).unwrap().h, 12);
        // Never larger; another kind.
        let c = resize(&p, Some(5000), Some(Kind::Png), r.0.join("c.jpg"), false).unwrap();
        assert_eq!((c.clone(), facts(&c).map(|f| (f.w, f.h, f.taken))), (r.0.join("c.png"), Some((16, 24, a.taken))));
        // See-through stays in a PNG and is white in a JPEG. The colour of what can't be seen stays out of it.
        let px = draw(400, 200, |x, _| if x < 200 { [0, 255, 0, 0] } else { [0, 0, 255, 255] });
        let h = r.put("hole.png", &file(&px, None));
        let s = seen(&resize(&h, Some(100), None, r.0.join("h1"), false).unwrap());
        assert!((s.w, s.h) == (100, 50) && s.data[3] == 0 && s.data.chunks_exact(4).all(|c| c[3] < 8 || c[1] < 12));
        let s = seen(&resize(&h, None, Some(Kind::Jpg(95)), r.0.join("h2"), false).unwrap());
        assert!((s.w, s.h) == (400, 200) && near(&s.data[..4], &[255; 4], 2));
        // Very long and thin.
        let t = r.put("thin.png", &file(&draw(3000, 1, |x, _| [x as u8, 0, 0, 255]), None));
        assert_eq!(facts(&resize(&t, Some(10), None, r.0.join("thin2"), false).unwrap()).map(|f| (f.w, f.h)), Some((10, 1)));
        for (n, b) in [("m.gif", small!("moves.gif")), ("x.jpg", b"\xff\xd8\xff nonsense" as &[u8])] { assert!(resize(&r.put(n, b), Some(5), None, r.0.join("never"), false).is_err()); }
        assert!(resize(&p, Some(0), None, r.0.join("never"), false).is_err() && resize(&p, Some(5), None, r.0.join("con"), false).is_err() && resize(&p, Some(5), None, r.0.join("no folder").join("x"), false).is_err());
        assert!(r.all().iter().all(|n| !n.contains("tide") && !n.contains("never")), "{:?}", r.all());
        if reads(small!("turned.avif")) { let q = resize(&r.put("a.avif", small!("turned.avif")), None, None, r.0.join("v"), false).unwrap(); assert_eq!((q, facts(&r.0.join("v.jpg")).map(|f| (f.w, f.h, f.taken))), (r.0.join("v.jpg"), Some((16, 24, a.taken)))); }
    }
    #[test]
    fn colours_come_along() {
        // A table with three colours that is none of the usual ones: red and green change places.
        let r = Room::new("colour");
        let icc = swapped();
        let px = draw(40, 40, |_, _| [0, 0, 255, 255]);
        let mut png = file(&px, None);
        let w = factory().unwrap();
        let c = unsafe { let c = w.CreateColorContext().unwrap(); c.InitializeFromMemory(&icc).unwrap(); c };
        png = { let _ = png; write(&w, &px, None, Some(c)).unwrap() };
        assert!(png.windows(4).any(|w| w == b"iCCP"));
        let p = r.put("a.png", &png);
        // On the clipboard there is no table, so the dots themselves have to be right: what is stored as red is seen as green.
        let s = seen(&p);
        assert!(s.data[1] > 200 && s.data[2] < 60, "{:?}", &s.data[..4]);
        for k in [Kind::Png, Kind::Jpg(95)] {
            let q = resize(&p, Some(20), Some(k), r.0.join(k.ending()), false).unwrap();
            let s = seen(&q);
            assert!(s.data[1] > 200 && s.data[2] < 60, "{k:?} {:?}", &s.data[..4]);
        }
        turn(&p, true).unwrap();
        assert!(seen(&p).data[1] > 200);
    }
    /// The smallest table of colours Windows takes, written out by hand.
    fn swapped() -> Vec<u8> {
        let n = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
        let xyz = |v: [f64; 3]| [b"XYZ \0\0\0\0".to_vec(), v.iter().flat_map(|v| n(*v)).collect()].concat();
        let (r, g, b) = ([0.4361, 0.2225, 0.0139], [0.3851, 0.7169, 0.0971], [0.1431, 0.0606, 0.7141]);
        let curve = [b"curv\0\0\0\0\0\0\0\x01\x02\x33\0\0".to_vec()].concat();
        let desc = [b"desc\0\0\0\0\0\0\0\x05test\0".to_vec(), vec![0; 90]].concat();
        let text = b"text\0\0\0\0none\0\0\0\0".to_vec();
        let parts: Vec<(&[u8; 4], Vec<u8>)> = vec![(b"desc", desc), (b"cprt", text), (b"wtpt", xyz([0.9642, 1.0, 0.8249])), (b"rXYZ", xyz(g)), (b"gXYZ", xyz(r)), (b"bXYZ", xyz(b)), (b"rTRC", curve.clone()), (b"gTRC", curve.clone()), (b"bTRC", curve)];
        let mut o = vec![0u8; 128];
        o[8..12].copy_from_slice(&[2, 0x10, 0, 0]);
        o[12..24].copy_from_slice(b"mntrRGB XYZ ");
        o[24..36].copy_from_slice(&[7, 0xd0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
        o[36..40].copy_from_slice(b"acsp");
        for (i, v) in [0.9642, 1.0, 0.8249].iter().enumerate() { o[68 + i * 4..72 + i * 4].copy_from_slice(&n(*v)); }
        o.extend((parts.len() as u32).to_be_bytes());
        let mut at = 132 + 12 * parts.len();
        for (k, v) in &parts { o.extend(*k); o.extend((at as u32).to_be_bytes()); o.extend((v.len() as u32).to_be_bytes()); at += v.len().next_multiple_of(4); }
        for (_, v) in &parts { o.extend(v); o.resize(o.len().next_multiple_of(4), 0); }
        let n = o.len() as u32;
        o[..4].copy_from_slice(&n.to_be_bytes());
        o
    }
    #[test]
    fn nonsense_from_strangers() {
        let r = Room::new("odd");
        let mut s = 0x1234_5678_9abc_def1u64;
        let mut d = move |n: usize| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s % n as u64) as usize };
        let go = AtomicBool::new(false);
        for b in [small!("turned.jpg"), small!("plain.tif"), small!("moves.gif"), small!("moves.png"), small!("moves.webp")] {
            for i in 0..60 {
                let mut v = b.to_vec();
                for _ in 0..1 + d(4) { let k = d(v.len()); v[k] = d(256) as u8; }
                let p = r.put(&format!("{i}"), &v);
                let w = factory().unwrap();
                let _ = (open(&w, &p).is_ok_and(|o| upright(&w, &o).is_ok()), frames(&p, 1 << 20, &go).len());
                if turn(&p, true).is_err() { assert_eq!(std::fs::read(&p).unwrap(), v); }
                std::fs::remove_file(&p).unwrap();
            }
        }
        assert!(r.all().is_empty(), "{:?}", r.all());
    }
}
