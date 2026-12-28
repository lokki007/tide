//! Pages of a PDF as pictures, drawn by the reader built into Windows. It fetches nothing and follows no link,
//! and forms and scripts inside do nothing. Everything here belongs on a worker.
use crate::gfx::Pixels;
use crate::play::Tap;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{mpsc, Mutex};
use std::time::Duration;
use windows::core::*;
use windows::Data::Pdf::*;
use windows::Graphics::Imaging::*;
use windows::Storage::Streams::*;
use windows::Win32::System::WinRT::*;
use windows::UI::Color;
use windows_future::{IAsyncAction, IAsyncInfo, IAsyncOperation};

/// Up to here the file is read into memory and closed again. A larger one stays open, but others may still rename or delete it.
const KEEP: u64 = 32 << 20;
/// Larger files are not opened.
const LARGEST: u64 = 4 << 30;
/// A picture of a page is at most this wide and tall, and has at most `DOTS` dots (256 MB).
const SIDE: u32 = 16_384;
const DOTS: u64 = 64 << 20;
/// A page made to take for ever is given up after this long.
const PATIENCE: Duration = Duration::from_secs(20);

pub struct Pdf { doc: PdfDocument, tap: Tap, pages: u32, sizes: Mutex<HashMap<u32, (f32, f32)>> }

/// Waits, but not for ever.
fn wait<T>(info: Result<IAsyncInfo>, start: impl FnOnce(mpsc::Sender<Result<T>>) -> Result<()>) -> std::result::Result<T, Option<Error>> {
    let (tx, rx) = mpsc::channel();
    start(tx).map_err(Some)?;
    match rx.recv_timeout(PATIENCE) { Ok(r) => r.map_err(Some), Err(_) => { if let Ok(i) = info { let _ = i.Cancel(); } Err(None) } }
}
fn result<T: RuntimeType + Send + 'static>(op: Result<IAsyncOperation<T>>) -> std::result::Result<T, Option<Error>> {
    let op = op.map_err(Some)?;
    wait(op.cast(), |tx| op.when(move |r| { let _ = tx.send(r); }))
}
fn done(op: Result<IAsyncAction>) -> std::result::Result<(), Option<Error>> {
    let op = op.map_err(Some)?;
    wait(op.cast(), |tx| op.when(move |r| { let _ = tx.send(r); }))
}
fn words(e: Option<Error>) -> String {
    match e.map(|e| e.code().0 as u32) {
        None => "This PDF takes too long to read.",
        // Wrong password, which is what no password counts as.
        Some(0x8007_052B) => "This PDF is locked with a password.",
        Some(0x8007_000E) => "There is not enough memory for this PDF.",
        Some(0x8004_0154) => "This Windows comes without a reader for PDF.",
        _ => "This PDF is damaged.",
    }.into()
}
impl Pdf {
    pub fn open(p: &Path) -> std::result::Result<Pdf, String> {
        let tap = Tap::open(p, KEEP)?;
        if tap.size() > LARGEST { return Err("This PDF is too large to show here.".into()); }
        let mut b = [0u8; 1024];
        let n = tap.read(0, &mut b).map_err(|_| "The file can't be read.")?;
        // A little may come before it, as every reader allows.
        if memchr::memmem::find(&b[..n], b"%PDF-").is_none() { return Err("This is not a PDF.".into()); }
        // SAFETY: a plain call with a stream of our own.
        let s: IRandomAccessStream = unsafe { CreateRandomAccessStreamOverStream(&tap.stream(), BSOS_DEFAULT) }.map_err(|e| words(Some(e)))?;
        let doc = result(PdfDocument::LoadFromStreamAsync(&s)).map_err(words)?;
        let pages = doc.PageCount().map_err(|e| words(Some(e)))?;
        if pages == 0 { return Err("This PDF has no pages.".into()); }
        let d = Pdf { doc, tap, pages, sizes: Default::default() };
        d.size(0);
        Ok(d)
    }
    /// Fast.
    pub fn pages(&self) -> u32 { self.pages }
    /// Width and height of a page as it is shown, turned if it says so, in 1/96 of an inch. Remembered, so only the
    /// first question about a page takes time. An A4 page stands in for one that is broken.
    pub fn size(&self, i: u32) -> (f32, f32) {
        if let Some(&s) = self.sizes.lock().unwrap_or_else(|e| e.into_inner()).get(&i) { return s; }
        if i >= self.pages { return (793.7, 1122.5); }
        let s = self.doc.GetPage(i).and_then(|p| { let s = p.Size(); let _ = p.Close(); s });
        let s = s.ok().filter(|s| s.Width.is_finite() && s.Height.is_finite() && s.Width >= 1.0 && s.Height >= 1.0).map_or((793.7, 1122.5), |s| (s.Width, s.Height));
        self.sizes.lock().unwrap_or_else(|e| e.into_inner()).insert(i, s);
        s
    }
    /// One page on white paper, `wide` dots across. Smaller than asked where it would get too large.
    pub fn draw(&self, i: u32, wide: u32) -> std::result::Result<Pixels, String> {
        if i >= self.pages { return Err("This page is not there.".into()); }
        let (w, h) = fit(self.size(i), wide);
        let page = self.doc.GetPage(i).map_err(|e| words(Some(e)))?;
        let r = shot(&page, w, h);
        let _ = page.Close();
        // The window asks for these next, and must not wait for the disk.
        for n in [i + 1, i.saturating_sub(1)] { self.size(n); }
        r.map_err(words)
    }
}
// Windows may hold on to its document a little longer than we do.
impl Drop for Pdf { fn drop(&mut self) { self.tap.shut() } }
fn fit((w, h): (f32, f32), wide: u32) -> (u32, u32) {
    let (wide, tall) = (wide.clamp(1, SIDE) as f64, h as f64 / w as f64);
    let k = (SIDE as f64 / (wide * tall)).min((DOTS as f64 / (wide * wide * tall)).sqrt()).min(1.0);
    (((wide * k) as u32).max(1), ((wide * k * tall).round() as u32).clamp(1, SIDE))
}
fn shot(page: &PdfPage, w: u32, h: u32) -> std::result::Result<Pixels, Option<Error>> {
    let (s, o) = (InMemoryRandomAccessStream::new().map_err(Some)?, PdfPageRenderOptions::new().map_err(Some)?);
    let set = || -> Result<()> {
        // Windows takes these for dots of a screen of old, and makes them larger where everything is shown larger.
        let k = unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() }.max(96) as f32 / 96.0;
        let to = |n: u32| ((n as f32 / k).round() as u32).max(1);
        o.SetDestinationWidth(to(w))?;
        o.SetDestinationHeight(to(h))?;
        o.SetBackgroundColor(Color { A: 255, R: 255, G: 255, B: 255 })?;
        // The page as it is, also where Windows is set to white on black.
        o.SetIsIgnoringHighContrast(true)?;
        // Not packed: it is unpacked again at once.
        o.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId()?)
    };
    set().map_err(Some)?;
    done(page.RenderWithOptionsToStreamAsync(&s, &o))?;
    s.Seek(0).map_err(Some)?;
    let d = result(BitmapDecoder::CreateAsync(&s))?;
    let (w, h) = (d.PixelWidth().map_err(Some)?, d.PixelHeight().map_err(Some)?);
    if w as u64 * h as u64 > DOTS + SIDE as u64 { return Err(Some(Error::empty())); }
    let t = BitmapTransform::new().map_err(Some)?;
    let p = result(d.GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &t, ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage))?;
    let data = p.DetachPixelData().map_err(Some)?.to_vec();
    if data.len() as u64 != w as u64 * h as u64 * 4 { return Err(Some(Error::empty())); }
    Ok(Pixels { w, h, data })
}
