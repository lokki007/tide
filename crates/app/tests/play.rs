//! Films, sound, PDF and fonts, tried without a window and without a sound: the films made here are silent,
//! and the player is told to stay mute whatever is asked.
#![allow(dead_code)]
#[path = "../src/gfx.rs"]
mod gfx;
#[path = "../src/faces.rs"]
mod faces;
#[path = "../src/pdf.rs"]
mod pdf;
#[path = "../src/play.rs"]
mod play;
use play::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;

/// One at a time, or the times below mean nothing on a small PC.
static TURN: Mutex<()> = Mutex::new(());
/// A folder of its own for each test, gone afterwards.
struct Dir(PathBuf, MutexGuard<'static, ()>);
impl Dir {
    fn new(name: &str) -> Dir { let turn = TURN.lock().unwrap_or_else(|e| e.into_inner()); let d = std::env::temp_dir().join(format!("tide-play-{name}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); Dir(d, turn) }
    fn file(&self, name: &str, b: &[u8]) -> PathBuf { let p = self.0.join(name); std::fs::write(&p, b).unwrap(); p }
}
impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

struct Card { d3d: ID3D11Device, dc: ID2D1DeviceContext }
fn card(kind: D3D_DRIVER_TYPE) -> Option<Card> {
    unsafe {
        let mut d = None;
        // Made exactly as gfx.rs does.
        D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, None).ok()?;
        let d3d = d?;
        let f: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
        let dc = f.CreateDevice(&d3d.cast::<IDXGIDevice>().unwrap()).unwrap().CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).unwrap();
        dc.SetDpi(144.0, 144.0);
        Some(Card { d3d, dc })
    }
}
fn any() -> Card { card(D3D_DRIVER_TYPE_HARDWARE).or_else(|| card(D3D_DRIVER_TYPE_WARP)).unwrap() }
/// Draws the picture as the window would and reads it back: blue, green, red, whole.
fn read(c: &Card, b: &ID2D1Bitmap1) -> (u32, u32, Vec<u8>) {
    unsafe {
        let s = b.GetPixelSize();
        let p = |o| D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 144.0, dpiY: 144.0, bitmapOptions: o, ..Default::default() };
        let to = c.dc.CreateBitmap(s, None, 0, &p(D2D1_BITMAP_OPTIONS_TARGET)).unwrap();
        c.dc.SetTarget(&to);
        c.dc.BeginDraw();
        c.dc.Clear(None);
        c.dc.DrawBitmap(b, None, 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
        c.dc.EndDraw(None, None).unwrap();
        c.dc.SetTarget(None);
        let r = c.dc.CreateBitmap(s, None, 0, &p(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)).unwrap();
        r.CopyFromBitmap(None, &to, None).unwrap();
        let m = r.Map(D2D1_MAP_OPTIONS_READ).unwrap();
        let mut v = vec![];
        for y in 0..s.height as usize { v.extend_from_slice(std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), s.width as usize * 4)); }
        r.Unmap().unwrap();
        (s.width, s.height, v)
    }
}
/// Asks in the middle of drawing something else, as a window does.
fn during<T>(c: &Card, f: impl FnOnce() -> T) -> T {
    unsafe {
        let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 144.0, dpiY: 144.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
        c.dc.SetTarget(&c.dc.CreateBitmap(D2D_SIZE_U { width: 64, height: 64 }, None, 0, &p).unwrap());
        c.dc.BeginDraw();
        c.dc.Clear(None);
        let v = f();
        c.dc.EndDraw(None, None).unwrap();
        c.dc.SetTarget(None);
        v
    }
}
/// The colour at a place given in parts of the whole, as red, green, blue.
fn at(p: &(u32, u32, Vec<u8>), x: f32, y: f32) -> [u8; 3] {
    let i = ((p.1 as f32 * y) as usize * p.0 as usize + (p.0 as f32 * x) as usize) * 4;
    assert_eq!(p.2[i + 3], 255, "a film is never see-through");
    [p.2[i + 2], p.2[i + 1], p.2[i]]
}
fn near(a: [u8; 3], b: [u8; 3]) -> bool { a.iter().zip(b).all(|(&a, b)| a.abs_diff(b) < 30) }

const RED: [u8; 3] = [230, 20, 20];
const GREEN: [u8; 3] = [20, 200, 20];
const BLUE: [u8; 3] = [20, 20, 230];
const WHITE: [u8; 3] = [235, 235, 235];
/// The upper left is red, then green, then blue, a second each; upper right green, lower left blue, lower right white.
fn paint(w: usize, h: usize, sec: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(w * h * 4);
    for y in 0..h { for x in 0..w {
        let c = match (x < w / 2, y < h / 2) { (true, true) => [RED, GREEN, BLUE][sec % 3], (false, true) => GREEN, (true, false) => BLUE, _ => WHITE };
        v.extend([c[2], c[1], c[0], 255]);
    } }
    v
}
/// A part of Windows that some editions lack, so it is looked up instead of named.
unsafe fn part(d: PCWSTR, f: PCSTR) -> Option<unsafe extern "system" fn() -> isize> { GetProcAddress(LoadLibraryExW(d, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?, f) }
macro_rules! call { ($d:literal, $f:literal, $t:ty, $out:ty $(, $a:expr)*) => {{ let f: $t = std::mem::transmute(part(w!($d), s!($f))?); let mut raw = std::ptr::null_mut(); f($($a,)* &mut raw).ok().ok()?; <$out>::from_raw(raw) }} }
type Raw = *mut core::ffi::c_void;
/// Writes a film of three seconds, 25 pictures each, with a sound track of pure silence. `None` where Windows can't.
fn film(p: &Path, w: u32, h: u32, turn: u32, sound: bool) -> Option<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let start: unsafe extern "system" fn(u32, u32) -> HRESULT = std::mem::transmute(part(w!("mfplat.dll"), s!("MFStartup"))?);
        start(MF_VERSION, MFSTARTUP_NOSOCKET).ok().ok()?;
        let name = HSTRING::from(p);
        let to = call!("mfreadwrite.dll", "MFCreateSinkWriterFromURL", unsafe extern "system" fn(PCWSTR, Raw, Raw, *mut Raw) -> HRESULT, IMFSinkWriter, PCWSTR(name.as_ptr()), std::ptr::null_mut(), std::ptr::null_mut());
        let kind = || -> Option<IMFMediaType> { Some(call!("mfplat.dll", "MFCreateMediaType", unsafe extern "system" fn(*mut Raw) -> HRESULT, IMFMediaType)) };
        let pair = |a: u32, b: u32| (a as u64) << 32 | b as u64;
        let video = |sub: &GUID| -> Option<IMFMediaType> {
            let t = kind()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
            t.SetGUID(&MF_MT_SUBTYPE, sub).ok()?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, 2).ok()?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h)).ok()?;
            t.SetUINT64(&MF_MT_FRAME_RATE, pair(25, 1)).ok()?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1)).ok()?;
            Some(t)
        };
        let out = video(&MFVideoFormat_H264)?;
        out.SetUINT32(&MF_MT_AVG_BITRATE, 2_000_000).ok()?;
        if turn > 0 { out.SetUINT32(&MF_MT_VIDEO_ROTATION, turn).ok()?; }
        let v = to.AddStream(&out).ok()?;
        let input = video(&MFVideoFormat_RGB32)?;
        input.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4).ok()?;
        to.SetInputMediaType(v, &input, None).ok()?;
        let audio = |sub: &GUID, rate: u32, block: u32| -> Option<IMFMediaType> {
            let t = kind()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).ok()?;
            t.SetGUID(&MF_MT_SUBTYPE, sub).ok()?;
            for (k, x) in [(MF_MT_AUDIO_BITS_PER_SAMPLE, 16), (MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000), (MF_MT_AUDIO_NUM_CHANNELS, 2), (MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate), (MF_MT_AUDIO_BLOCK_ALIGNMENT, block)] { t.SetUINT32(&k, x).ok()?; }
            Some(t)
        };
        let a = if sound { let a = to.AddStream(&audio(&MFAudioFormat_AAC, 12000, 1)?).ok()?; to.SetInputMediaType(a, &audio(&MFAudioFormat_PCM, 192000, 4)?, None).ok()?; Some(a) } else { None };
        to.BeginWriting().ok()?;
        let put = |s: u32, b: &[u8], when: i64, long: i64| -> Option<()> {
            let m = call!("mfplat.dll", "MFCreateMemoryBuffer", unsafe extern "system" fn(u32, *mut Raw) -> HRESULT, IMFMediaBuffer, b.len() as u32);
            let mut at = std::ptr::null_mut();
            m.Lock(&mut at, None, None).ok()?;
            std::ptr::copy_nonoverlapping(b.as_ptr(), at, b.len());
            m.Unlock().ok()?;
            m.SetCurrentLength(b.len() as u32).ok()?;
            let x = call!("mfplat.dll", "MFCreateSample", unsafe extern "system" fn(*mut Raw) -> HRESULT, IMFSample);
            x.AddBuffer(&m).ok()?;
            x.SetSampleTime(when).ok()?;
            x.SetSampleDuration(long).ok()?;
            to.WriteSample(s, &x).ok()
        };
        for i in 0..75 {
            put(v, &paint(w as usize, h as usize, i / 25), i as i64 * 400_000, 400_000)?;
            if let Some(a) = a { put(a, &[0u8; 7680], i as i64 * 400_000, 400_000)?; }
        }
        to.Finalize().ok()
    }
}
/// Uncompressed, written by hand: for a Windows that can't make films.
fn avi(w: u32, h: u32) -> Vec<u8> {
    let u = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let chunk = |id: &[u8], b: &[u8]| { let mut v = id.to_vec(); v.extend((b.len() as u32).to_le_bytes()); v.extend(b); if b.len() % 2 == 1 { v.push(0) } v };
    let list = |id: &[u8], parts: &[Vec<u8>]| { let mut b = id.to_vec(); for p in parts { b.extend(p) } chunk(b"LIST", &b) };
    let size = w * h * 4;
    let avih = u(&[40_000, size * 25, 0, 0x10, 75, 0, 1, size, w, h, 0, 0, 0, 0]);
    let mut strh = b"vids\0\0\0\0".to_vec();
    strh.extend(u(&[0, 0, 0, 1, 25, 0, 75, size, u32::MAX, 0, 0, w | h << 16]));
    let strf = u(&[40, w, h, 1 | 32 << 16, 0, size, 0, 0, 0, 0]);
    let hdrl = list(b"hdrl", &[chunk(b"avih", &avih), list(b"strl", &[chunk(b"strh", &strh), chunk(b"strf", &strf)])]);
    let mut frames = vec![];
    let mut idx = vec![];
    for i in 0..75 {
        // From the bottom up, as in a .bmp.
        let p = paint(w as usize, h as usize, i as usize / 25);
        idx.extend(b"00db");
        idx.extend(u(&[0x10, 4 + i * (size + 8), size]));
        frames.push(chunk(b"00db", &p.chunks((w * 4) as usize).rev().flatten().copied().collect::<Vec<u8>>()));
    }
    let mut all = b"AVI ".to_vec();
    all.extend(hdrl);
    all.extend(list(b"movi", &frames));
    all.extend(chunk(b"idx1", &idx));
    chunk(b"RIFF", &all)
}
struct Try { p: Player, woke: Arc<AtomicUsize> }
fn open(c: &Card, p: &Path) -> Try {
    let woke = Arc::new(AtomicUsize::new(0));
    let w = woke.clone();
    Try { p: Player::silent(p, &c.d3d, Box::new(move || { w.fetch_add(1, SeqCst); })).unwrap(), woke }
}
/// Never too fast. A busy PC may be behind, which is said but proves nothing.
fn pace(gone: f64, t: Instant) { let real = t.elapsed().as_secs_f64(); assert!(gone < real + 0.15, "{gone} s of film in {real} s"); if gone < real - 0.15 { eprintln!("BEHIND: {gone} s of film in {real} s") } }
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() { assert!(t.elapsed() < Duration::from_secs(60), "waited too long: {what}"); std::thread::sleep(Duration::from_millis(3)); }
}
impl Try {
    fn ready(&self) -> State { until("ready", || { let s = self.p.state(); s.ready || s.wrong.is_some() }); self.p.state() }
    fn wrong(&self) -> String { let s = self.ready(); assert!(!s.ready, "it was played"); s.wrong.unwrap() }
    /// Waits until the upper left has this colour.
    fn shows(&self, c: &Card, col: [u8; 3]) -> (u32, u32, Vec<u8>) {
        let mut last = (0, 0, vec![]);
        until(&format!("{col:?}, {:?}", self.p.state()), || { let Some(b) = during(c, || self.p.frame(&c.dc)) else { return false }; last = read(c, &b); near(at(&last, 0.25, 0.25), col) });
        last
    }
}
fn quarters(p: &(u32, u32, Vec<u8>)) -> [[u8; 3]; 4] { [at(p, 0.25, 0.25), at(p, 0.75, 0.25), at(p, 0.25, 0.75), at(p, 0.75, 0.75)] }
fn same(p: &(u32, u32, Vec<u8>), want: [[u8; 3]; 4]) { let q = quarters(p); assert!(q.iter().zip(want).all(|(&a, b)| near(a, b)), "{q:?} instead of {want:?}"); }

#[test]
fn a_film_from_beginning_to_end() {
    let d = Dir::new("film");
    let f = d.0.join("made.mp4");
    if film(&f, 320, 240, 0, true).is_none() { eprintln!("NOT CHECKED: this Windows can't write an mp4"); return; }
    for c in [card(D3D_DRIVER_TYPE_HARDWARE), card(D3D_DRIVER_TYPE_WARP)].into_iter().flatten() {
        let t = Instant::now();
        let p = open(&c, &f);
        assert!(t.elapsed() < Duration::from_millis(200), "opening made the window wait {:?}", t.elapsed());
        let s = p.ready();
        assert!(s.ready && s.has_picture && !s.playing && !s.ended && s.wrong.is_none(), "{s:?}");
        assert!((s.long - 3.0).abs() < 0.1 && (s.w, s.h) == (320, 240), "{s:?}");
        // It lies there with its first picture and does not start by itself.
        same(&p.shows(&c, RED), [RED, GREEN, BLUE, WHITE]);
        std::thread::sleep(Duration::from_millis(400));
        let s = p.p.state();
        assert!(!s.playing && s.at < 0.05, "{s:?}");
        // Nothing new: the same picture, at once, and nobody is woken.
        let (a, n) = (p.p.frame(&c.dc).unwrap(), p.woke.load(SeqCst));
        let t = Instant::now();
        for _ in 0..1000 { assert!(p.p.frame(&c.dc).unwrap() == a); }
        assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(p.woke.load(SeqCst), n);
        // Jumps while paused, forwards and back.
        p.p.seek(2.5);
        assert_eq!(p.p.state().at, 2.5);
        p.shows(&c, BLUE);
        p.p.seek(1.5);
        p.shows(&c, GREEN);
        for i in 0..200 { p.p.seek(i as f64 / 70.0); }
        p.p.seek(0.2);
        p.shows(&c, RED);
        until("the jump", || (p.p.state().at - 0.2).abs() < 0.05);
        assert!(!p.p.state().playing);
        p.p.seek(f64::NAN);
        p.p.seek(-7.0);
        // Runs, at the right speed, asked for sound it still may not make.
        p.p.mute(false);
        p.p.loud(0.0);
        p.p.play();
        until("playing", || p.p.state().at > 0.1);
        let (t, from) = (Instant::now(), p.p.state().at);
        p.shows(&c, GREEN);
        std::thread::sleep(Duration::from_millis(300));
        let gone = p.p.state().at - from;
        pace(gone, t);
        p.p.pause();
        until("paused", || !p.p.state().playing);
        let x = p.p.state().at;
        std::thread::sleep(Duration::from_millis(200));
        assert!((p.p.state().at - x).abs() < 0.05);
        // To the end, and from there from the beginning.
        p.p.seek(2.7);
        p.p.play();
        until("the end", || p.p.state().ended);
        let s = p.p.state();
        assert!(!s.playing && (s.at - 3.0).abs() < 0.1, "{s:?}");
        p.p.seek(1.5);
        p.shows(&c, GREEN);
        std::thread::sleep(Duration::from_millis(200));
        assert!(!p.p.state().playing, "a jump back after the end started it again");
        p.p.seek(2.8);
        p.p.play();
        until("the end again", || p.p.state().ended);
        p.p.play();
        p.shows(&c, RED);
        // While it runs the file can be renamed; closed, it can be deleted, and its name is free at once.
        let other = d.0.join("renamed.mp4");
        std::fs::rename(&f, &other).unwrap();
        std::fs::rename(&other, &f).unwrap();
        let copy = d.0.join("copy.mp4");
        std::fs::copy(&f, &copy).unwrap();
        let q = open(&c, &copy);
        q.ready();
        q.p.play();
        let t = Instant::now();
        q.p.close();
        assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());
        // Without any sharing: nobody else has it open.
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&copy).unwrap();
        std::fs::remove_file(&copy).unwrap();
        assert!(!copy.exists() && q.p.frame(&c.dc).is_none());
        let n = q.woke.load(SeqCst);
        std::thread::sleep(Duration::from_millis(200));
        assert!(q.woke.load(SeqCst) <= n + 1);
    }
}
/// As on a PC without speakers: the same film, but its sound is left alone.
#[test]
fn a_film_without_its_sound() {
    let d = Dir::new("deaf");
    let f = d.0.join("made.mp4");
    if film(&f, 320, 240, 0, true).is_none() { eprintln!("NOT CHECKED: this Windows can't write an mp4"); return; }
    let c = any();
    let p = Try { p: Player::start(&f, &c.d3d, Box::new(|| {}), Sound::None).unwrap(), woke: Default::default() };
    let s = p.ready();
    assert!(s.ready && s.has_picture && (s.long - 3.0).abs() < 0.1, "{s:?}");
    p.shows(&c, RED);
    p.p.play();
    until("playing", || p.p.state().at > 0.1);
    let (t, from) = (Instant::now(), p.p.state().at);
    p.shows(&c, GREEN);
    let gone = p.p.state().at - from;
    pace(gone, t);
    p.p.seek(2.5);
    p.shows(&c, BLUE);
    until("the end", || p.p.state().ended);
}
#[test]
fn a_film_held_upright() {
    let d = Dir::new("turned");
    let f = d.0.join("phone.mp4");
    if film(&f, 320, 240, 90, false).is_none() { eprintln!("NOT CHECKED: this Windows can't write an mp4"); return; }
    let c = any();
    let p = open(&c, &f);
    let s = p.ready();
    let b = { until("a picture", || p.p.frame(&c.dc).is_some()); read(&c, &p.p.frame(&c.dc).unwrap()) };
    assert_eq!((s.w, s.h, b.0, b.1), (240, 320, 240, 320));
    // A quarter turn to the right: what was below on the left is now above.
    same(&b, [BLUE, RED, WHITE, GREEN]);
}
#[test]
fn a_film_that_was_never_packed() {
    let d = Dir::new("avi");
    let f = d.file("by hand.avi", &avi(160, 120));
    let c = any();
    let p = open(&c, &f);
    let s = p.ready();
    if s.wrong.as_deref().is_some_and(|w| w.contains("comes without")) { eprintln!("NOT CHECKED: no Media Foundation here"); return; }
    assert!(s.ready && (s.w, s.h) == (160, 120) && (s.long - 3.0).abs() < 0.1, "{s:?}");
    same(&p.shows(&c, RED), [RED, GREEN, BLUE, WHITE]);
    p.p.seek(2.5);
    p.shows(&c, BLUE);
}
/// Five seconds of nothing at all.
fn hush() -> Vec<u8> {
    let n = 48_000u32 * 4 * 5;
    let mut v = b"RIFF".to_vec();
    v.extend((36 + n).to_le_bytes());
    v.extend(b"WAVEfmt ");
    for x in [16u32, 1 | 2 << 16, 48_000, 192_000, 4 | 16 << 16] { v.extend(x.to_le_bytes()) }
    v.extend(b"data");
    v.extend(n.to_le_bytes());
    v.resize(v.len() + n as usize, 0);
    v
}
#[test]
fn a_sound_moves_the_hand() {
    let d = Dir::new("sound");
    // The name says nothing about what is in it.
    let f = d.file("odd name.mp4", &hush());
    let c = any();
    let p = open(&c, &f);
    let s = p.ready();
    if s.wrong.as_deref().is_some_and(|w| w.contains("comes without")) { eprintln!("NOT CHECKED: no Media Foundation here"); return; }
    if s.wrong.as_deref().is_some_and(|w| w.contains("no speaker")) { eprintln!("NOT CHECKED: no speaker here"); return; }
    assert!(s.ready && !s.has_picture && (s.long - 5.0).abs() < 0.1, "{s:?}");
    assert!(p.p.frame(&c.dc).is_none());
    let n = p.woke.load(SeqCst);
    p.p.play();
    until("one second", || p.p.state().at > 1.0);
    let n = p.woke.load(SeqCst) - n;
    assert!((3..=16).contains(&n), "woken {n} times in a second");
    p.p.seek(4.0);
    until("the jump", || p.p.state().at > 4.1);
}
#[test]
fn nothing_ever_calls_out() {
    let d = Dir::new("lists");
    let ear = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    ear.set_nonblocking(true).unwrap();
    let a = format!("http://{}/x", ear.local_addr().unwrap());
    let c = any();
    let lists = [
        format!("#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:9\n#EXTINF:9,\n{a}.ts\n#EXT-X-ENDLIST\n"),
        format!("\u{feff}#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\n{a}.m3u8\n"),
        format!("{a}.mp3\n"),
        format!("<asx version=\"3.0\"><entry><ref href=\"{a}.wmv\"/></entry></asx>"),
        format!("[Reference]\nRef1={a}.wmv\n"),
        format!("<?wpl version=\"1.0\"?><smil><body><seq><media src=\"{a}.mp3\"/></seq></body></smil>"),
        format!("[playlist]\nFile1={a}.mp3\nNumberOfEntries=1\n"),
        format!("v=0\no=- 0 0 IN IP4 127.0.0.1\ns=x\nu={a}\nc=IN IP4 127.0.0.1\nt=0 0\nm=video 5004 RTP/AVP 96\n"),
        format!("[Address]\nName=x\nNSC Format Version=3.0\nMulticast Adapter={a}\n"),
        format!("<MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\"><BaseURL>{a}</BaseURL></MPD>"),
        format!("<SAMI><BODY><SYNC Start=0><P>{a}</SAMI>"),
        "\0".repeat(5000),
        "Just words.".into(),
    ];
    for (i, l) in lists.iter().enumerate() {
        for e in ["mp4", "mp3", "wmv", "asf", "m3u8", "asx", "nsc", "ts"] {
            let f = d.file(&format!("{i}.{e}"), l.as_bytes());
            let w = open(&c, &f).wrong();
            assert!(w.contains("not a film"), "{w}");
        }
    }
    // Behind a tag, where a sound would be.
    let tag = d.file("tag.mp3", &[b"ID3\x04\0\0\0\0\0\x05\0\0\0\0\0".as_slice(), lists[0].as_bytes()].concat());
    open(&c, &tag).wrong();
    // A film that says its pictures lie elsewhere.
    let f = d.0.join("whole.mp4");
    if film(&f, 64, 64, 0, false).is_some() {
        let b = std::fs::read(&f).unwrap();
        let far = [&(12 + a.len() as u32 + 1).to_be_bytes()[..], b"url \0\0\0\0", a.as_bytes(), b"\0"].concat();
        let b = widen(&b, &[*b"moov", *b"trak", *b"mdia", *b"minf", *b"dinf", *b"dref"], &far);
        assert!(memchr::memmem::find(&b, a.as_bytes()).is_some());
        let p = open(&c, &d.file("elsewhere.mp4", &b));
        p.ready();
        p.p.play();
        std::thread::sleep(Duration::from_millis(700));
    }
    assert!(ear.accept().is_err(), "somebody called");
}
/// Puts another entry in place of the one in `dref`, and makes the boxes around it as much larger.
fn widen(b: &[u8], way: &[[u8; 4]], new: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    let mut at = 0;
    while at + 8 <= b.len() {
        let n = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        let n = if n < 8 { b.len() - at } else { n.min(b.len() - at) };
        let one = &b[at..at + n];
        if way.first().is_some_and(|w| one[4..8] == w[..]) {
            let body = if way.len() == 1 { [&one[8..16], new].concat() } else { widen(&one[8..], &way[1..], new) };
            out.extend((body.len() as u32 + 8).to_be_bytes());
            out.extend(&one[4..8]);
            out.extend(body);
        } else { out.extend(one) }
        at += n;
    }
    out
}
#[test]
fn what_can_not_be_played_says_why() {
    let d = Dir::new("wrong");
    let c = any();
    assert!(open(&c, &d.0.join("none.mp4")).wrong().contains("gone"));
    assert!(open(&c, &d.0).wrong().len() > 5);
    assert!(open(&c, &d.file("empty.mp4", b"")).wrong().contains("empty"));
    assert!(open(&c, Path::new(r"\\.\pipe\tide-none")).wrong().len() > 5);
    let mut asf = vec![0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11, 0xa6, 0xd9, 0, 0xaa, 0, 0x62, 0xce, 0x6c];
    asf.extend([0; 99]);
    asf.extend([0xfb, 0xb3, 0x11, 0x22, 0x23, 0xbd, 0xd2, 0x11, 0xb4, 0xb7, 0, 0xa0, 0xc9, 0x55, 0xfc, 0x6e]);
    assert!(open(&c, &d.file("bought.wmv", &asf)).wrong().contains("protected"));
    for b in [&b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom"[..], b"OggS\0\x02\0\0", b"RIFF\xff\xff\xff\xffAVI LIST", &[0x1a, 0x45, 0xdf, 0xa3, 0xff], b"\xff\xfb\x90\0", b"fLaC\0\0\0\x22"] {
        let w = open(&c, &d.file("broken.mp4", b)).wrong();
        assert!(!w.is_empty() && w.ends_with('.'), "{w}");
    }
}
#[test]
fn broken_and_hurried() {
    let d = Dir::new("broken");
    let c = any();
    let whole = { let f = d.0.join("whole.mp4"); if film(&f, 96, 64, 0, true).is_some() { std::fs::read(&f).unwrap() } else { avi(64, 48) } };
    let mut r = 7u64;
    let mut dice = |n: usize| { r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (r >> 33) as usize % n };
    for i in 0..24 {
        let mut b = whole.clone();
        if i % 4 == 0 { let n = dice(b.len()); b.truncate(n.max(64)); }
        // The part that says how the rest is laid out is at one of the ends.
        for _ in 0..12 { let n = b.len(); let k = dice(3000.min(n)); let k = if dice(2) == 0 { k } else { n - 1 - k }; b[k] = dice(256) as u8; }
        let f = d.file("bad", &b);
        let p = open(&c, &f);
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(1500) { let s = p.p.state(); if s.ready || s.wrong.is_some() { break; } std::thread::sleep(Duration::from_millis(3)); }
        p.p.play();
        std::thread::sleep(Duration::from_millis(60));
        p.p.frame(&c.dc);
        p.p.close();
        std::fs::remove_file(&f).unwrap();
    }
    // Somebody holds down an arrow key: each one is opened and closed at once.
    let f = d.file("good", &whole);
    let handles = || unsafe { let mut n = 0; windows::Win32::System::Threading::GetProcessHandleCount(windows::Win32::System::Threading::GetCurrentProcess(), &mut n).unwrap(); n };
    let many = || {
        for i in 0..40 { let p = open(&c, &f); if i % 5 == 0 { p.p.play(); std::thread::sleep(Duration::from_millis(30)); } }
        let p = open(&c, &f);
        assert!(p.ready().ready);
        until("a picture", || p.p.frame(&c.dc).is_some());
        drop(p);
        std::thread::sleep(Duration::from_millis(1500));
    };
    many();
    let n = handles();
    many();
    many();
    let m = handles();
    println!("handles {n} then {m}");
    assert!(m < n + 60, "handles left behind: {n} then {m}");
}
#[test]
fn kinds() {
    let k = |b: &[u8]| kind(b).map(|k| k.1);
    assert_eq!(k(b"\0\0\0\x20ftypM4A "), Some("m4a"));
    assert_eq!(k(b"\0\0\0\x20ftypheic"), None);
    assert_eq!(k(b"\0\0\0\x08wide\0\0"), Some("mp4"));
    assert_eq!(k(&[0, 0, 0, 0xff, 0xfb, 0x90, 0x64]), Some("mp3"));
    assert_eq!(k(&[0xff, 0xf1, 0x50, 0x80]), Some("aac"));
    // UTF-16 text begins with the same byte.
    assert_eq!(k(&[0xff, 0xfe, b'#', 0, b'E', 0]), None);
    let mut ts = vec![0u8; 800];
    for i in 0..4 { ts[i * 188] = 0x47 }
    assert_eq!(k(&ts), Some("ts"));
    for n in 0..20 { let _ = kind(&[0xff; 20][..n]); let _ = kind(&b"RIFF1234AVI ftypftypftyp"[..n]); }
    assert_eq!(k(b""), None);
}

/// A PDF with these pages: width, height, what is drawn, and more entries for the page. `lock` goes into the end of the file.
fn made_pdf(pages: &[(u32, u32, &str, &str)], lock: &str) -> Vec<u8> {
    let mut o: Vec<String> = vec!["<</Type/Catalog/Pages 2 0 R>>".into(), format!("<</Type/Pages/Count {}/Kids[{}]>>", pages.len(), (0..pages.len()).map(|i| format!("{} 0 R ", 3 + i * 2)).collect::<String>())];
    for (i, (w, h, draw, more)) in pages.iter().enumerate() {
        o.push(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {w} {h}]/Contents {} 0 R/Resources<<>>{more}>>", 4 + i * 2));
        o.push(format!("<</Length {}>>\nstream\n{draw}\nendstream", draw.len()));
    }
    let mut b = b"%PDF-1.4\n".to_vec();
    let mut at = vec![];
    for (i, x) in o.iter().enumerate() { at.push(b.len()); b.extend(format!("{} 0 obj\n{x}\nendobj\n", i + 1).bytes()); }
    let x = b.len();
    b.extend(format!("xref\n0 {}\n0000000000 65535 f \n", o.len() + 1).bytes());
    for a in at { b.extend(format!("{a:010} 00000 n \n").bytes()); }
    b.extend(format!("trailer\n<</Size {}/Root 1 0 R{lock}>>\nstartxref\n{x}\n%%EOF\n", o.len() + 1).bytes());
    b
}
fn dot(p: &gfx::Pixels, x: f32, y: f32) -> [u8; 3] { let i = ((p.h as f32 * y) as usize * p.w as usize + (p.w as f32 * x) as usize) * 4; assert_eq!(p.data[i + 3], 255); [p.data[i + 2], p.data[i + 1], p.data[i]] }
#[test]
fn pages_of_a_pdf() {
    let d = Dir::new("pdf");
    // Red above on the left, blue below on the right; the second page is long and lies on its side.
    let f = d.file("two.pdf", &made_pdf(&[(300, 400, "1 0 0 rg 0 200 150 200 re f 0 0 1 rg 150 0 150 200 re f", ""), (200, 600, "0 1 0 rg 0 300 200 300 re f", "/Rotate 90")], ""));
    let t = Instant::now();
    let p = pdf::Pdf::open(&f).unwrap();
    println!("opened in {:?}", t.elapsed());
    // The file is free while the pages are still being looked at.
    use std::os::windows::fs::OpenOptionsExt;
    drop(std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&f).unwrap());
    std::fs::remove_file(&f).unwrap();
    let round = |i| { let s = p.size(i); (s.0.round(), s.1.round()) };
    assert_eq!((p.pages(), round(0), round(1)), (2, (400.0, 533.0), (800.0, 267.0)));
    let t = Instant::now();
    let a = p.draw(0, 600).unwrap();
    println!("drawn in {:?}", t.elapsed());
    assert_eq!((a.w, a.h, a.data.len()), (600, 800, 600 * 800 * 4));
    assert_eq!([dot(&a, 0.2, 0.2), dot(&a, 0.8, 0.2), dot(&a, 0.2, 0.8), dot(&a, 0.8, 0.8)], [[255, 0, 0], [255; 3], [255; 3], [0, 0, 255]]);
    // Turned to the right: what was above is now on the right.
    let b = p.draw(1, 300).unwrap();
    assert_eq!((b.w, b.h, dot(&b, 0.8, 0.5), dot(&b, 0.2, 0.5)), (300, 100, [0, 255, 0], [255; 3]));
    assert!(p.draw(2, 300).is_err());
    let z = p.draw(0, 0).unwrap();
    assert_eq!((z.w, z.h), (1, 1));
    // Asked for far too much, it gives what is allowed.
    let big = p.draw(0, u32::MAX).unwrap();
    assert!(big.w as u64 * big.h as u64 <= 65 << 20 && big.w > 6000, "{} {}", big.w, big.h);
    // A page like a thread.
    let p = pdf::Pdf::open(&d.file("thin.pdf", &made_pdf(&[(3, 14000, "1 0 0 rg 0 0 3 14000 re f", ""), (14000, 3, "", "")], ""))).unwrap();
    let t = p.draw(0, 2000).unwrap();
    assert!(t.h <= 16384 && t.w >= 1, "{} {}", t.w, t.h);
    p.draw(1, 2000).unwrap();
}
#[test]
fn a_pdf_that_can_not_be_shown() {
    let d = Dir::new("nopdf");
    let say = |n: &str, b: &[u8]| pdf::Pdf::open(&d.file(n, b)).err().unwrap_or_default();
    let key = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
    let lock = format!("/Encrypt<</Filter/Standard/V 1/R 2/Length 40/P -4/O<{key}>/U<{key}>>>/ID[<{0}><{0}>]", &key[..32]);
    assert_eq!(say("locked.pdf", &made_pdf(&[(100, 100, "", "")], &lock)), "This PDF is locked with a password.");
    assert_eq!(say("words.pdf", b"Just words."), "This is not a PDF.");
    assert!(say("empty.pdf", b"").contains("empty"));
    assert!(say("cut.pdf", b"%PDF-1.7\n1 0 obj <</Type").contains("damaged"));
    // Pages that contain themselves, and one with too much on it.
    say("ring.pdf", b"%PDF-1.4\n1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n2 0 obj\n<</Type/Pages/Count 9/Kids[2 0 R 2 0 R]>>\nendobj\ntrailer\n<</Root 1 0 R>>\n%%EOF");
    let good = made_pdf(&[(300, 400, "1 0 0 rg 0 200 150 200 re f", ""), (200, 200, "q Q", "")], "");
    let mut r = 3u32;
    for _ in 0..60 {
        let mut b = good.clone();
        for _ in 0..4 { r = r.wrapping_mul(1664525).wrapping_add(1013904223); let k = (r >> 8) as usize % b.len(); b[k] = (r >> 3) as u8; }
        if let Ok(p) = pdf::Pdf::open(&d.file("bad.pdf", &b)) { for i in 0..p.pages().min(3) { p.size(i); let _ = p.draw(i, 50); } }
    }
}
/// A font from Windows itself, read only.
fn windows_font(n: &str) -> Option<PathBuf> { let p = PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts").join(n); p.exists().then_some(p) }
/// The same font in the packed form of the web, with every part left as it is.
fn woff(b: &[u8]) -> Vec<u8> {
    let u = |a: usize| u32::from_be_bytes(b[a..a + 4].try_into().unwrap());
    let n = u16::from_be_bytes([b[4], b[5]]) as usize;
    let (mut dir, mut body) = (vec![], vec![]);
    for i in 0..n {
        let e = 12 + i * 16;
        let (off, len) = (u(e + 8) as usize, u(e + 12) as usize);
        for x in [u(e), (44 + n * 20 + body.len()) as u32, len as u32, len as u32, u(e + 4)] { dir.extend(x.to_be_bytes()) }
        body.extend(&b[off..off + len]);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    let mut v = b"wOFF".to_vec();
    for x in [u(0), (44 + dir.len() + body.len()) as u32, (n as u32) << 16, b.len().next_multiple_of(4) as u32, 1 << 16, 0, 0, 0, 0, 0] { v.extend(x.to_be_bytes()) }
    [v, dir, body].concat()
}
/// The newer packed form. Its packing allows pieces that are not packed at all, which is enough to try the way through.
fn woff2(b: &[u8]) -> Vec<u8> {
    let u = |a: usize| u32::from_be_bytes(b[a..a + 4].try_into().unwrap());
    let mut parts: Vec<(&[u8], usize, usize)> = (0..u16::from_be_bytes([b[4], b[5]]) as usize).map(|i| 12 + i * 16).map(|e| (&b[e..e + 4], u(e + 8) as usize, u(e + 12) as usize)).collect();
    // These two have to follow each other.
    parts.sort_by_key(|p| if p.0 == b"glyf" { 1 } else if p.0 == b"loca" { 2 } else { 0 });
    let (mut dir, mut body) = (vec![], vec![]);
    for &(tag, off, len) in &parts {
        dir.push(if tag == b"glyf" || tag == b"loca" { 0xff } else { 0x3f });
        dir.extend(tag);
        let g: Vec<u8> = (0..5).rev().map(|i| (len >> (7 * i)) as u8 & 0x7f).skip_while(|&x| x == 0).collect();
        dir.extend(g.iter().enumerate().map(|(i, x)| if i + 1 < g.len() { x | 0x80 } else { *x }));
        body.extend(&b[off..off + len]);
    }
    let mut pack = vec![];
    for (i, c) in body.chunks(65_536).enumerate() {
        // Not the last, four pieces of length, the length, as it is.
        let bits = ((c.len() as u32 - 1) << 3 | 1 << 19) << if i == 0 { 1 } else { 0 };
        pack.extend(&bits.to_le_bytes()[..3]);
        pack.extend(c);
    }
    pack.push(3);
    let mut v = b"wOF2".to_vec();
    for x in [u(0), (48 + dir.len() + pack.len()) as u32, (parts.len() as u32) << 16, b.len() as u32, pack.len() as u32, 1 << 16, 0, 0, 0, 0, 0] { v.extend(x.to_be_bytes()) }
    v = [v, dir, pack].concat();
    v.resize(v.len().next_multiple_of(4), 0);
    v
}
#[test]
fn what_is_in_a_font() {
    let d = Dir::new("font");
    let Some(from) = windows_font("arial.ttf") else { eprintln!("NOT CHECKED: no Arial here"); return };
    let raw = std::fs::read(from).unwrap();
    let f = d.file("some font.bin", &raw);
    let t = Instant::now();
    let v = faces::sample(&f).unwrap();
    println!("read in {:?}", t.elapsed());
    std::fs::remove_file(&f).unwrap();
    assert_eq!((v.len(), v[0].family.as_str(), v[0].style.as_str(), v[0].weight), (1, "Arial", "Regular", 400));
    let a = &v[0];
    assert!(a.has('a') && a.has('Ж') && !a.has('永') && a.letters > 2000 && !a.symbols && !a.mono && !a.slanted);
    assert!(a.line().starts_with("The quick"));
    // Drawn after the file is gone.
    let c = any();
    let l = a.layout("███", 40.0, 500.0).unwrap();
    unsafe {
        let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 144.0, dpiY: 144.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
        let to = c.dc.CreateBitmap(D2D_SIZE_U { width: 150, height: 90 }, None, 0, &p).unwrap();
        c.dc.SetTarget(&to);
        c.dc.BeginDraw();
        c.dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }));
        let ink = c.dc.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None).unwrap();
        c.dc.DrawTextLayout(windows_numerics::Vector2 { X: 0.0, Y: 0.0 }, &l, &ink, D2D1_DRAW_TEXT_OPTIONS_NONE);
        c.dc.EndDraw(None, None).unwrap();
        c.dc.SetTarget(None);
        assert_eq!(at(&read(&c, &to), 0.4, 0.5), [255; 3]);
    }
    // The packed form gives the same.
    let w = faces::sample(&d.file("a.woff", &woff(&raw))).unwrap();
    assert_eq!((w[0].family.as_str(), w[0].letters), ("Arial", a.letters));
    let w = faces::sample(&d.file("a.woff2", &woff2(&raw))).unwrap();
    assert_eq!((w[0].family.as_str(), w[0].letters), ("Arial", a.letters));
    // Several in one file, one with many weights, and one of pictures.
    if let Some(p) = windows_font("cambria.ttc") { let v = faces::sample(&p).unwrap(); assert!(v.len() >= 2 && v[0].family != v[1].family); }
    if let Some(p) = windows_font("SegUIVar.ttf") { let v = faces::sample(&p).unwrap(); assert!(v.len() > 3 && v[0].weight < v[2].weight && v[0].family == v[2].family); for f in &v { f.layout("x", 20.0, 90.0).unwrap(); } }
    if let Some(p) = windows_font("wingding.ttf") { let v = faces::sample(&p).unwrap(); assert!(v[0].symbols && !v[0].line().is_empty() && !v[0].line().starts_with("The")); }
}
#[test]
fn fonts_from_strangers() {
    let d = Dir::new("nofont");
    let say = |b: &[u8]| faces::sample(&d.file("x.ttf", b)).err().unwrap_or_default();
    assert!(say(b"Just words.").contains("not a font"));
    assert!(say(b"").contains("empty"));
    assert!(say(b"\0\x01\0\0").contains("damaged"));
    assert!(say(b"ttcf\0\x01\0\0\xff\xff\xff\xff").contains("damaged"));
    // Small, but says it becomes 4 GB: in its first lines, and in one of its parts.
    let mut w = b"wOF2\0\x01\0\0\0\0\0\x60\0\x01\0\0\xff\xff\xff\xff".to_vec();
    w.resize(96, 0);
    assert!(say(&w).contains("too large"));
    w[16..20].copy_from_slice(&[0, 0, 1, 0]);
    w[48..54].copy_from_slice(&[1, 0x8f, 0xff, 0xff, 0xff, 0x7f]);
    assert!(say(&w).contains("too large"));
    let Some(from) = windows_font("arial.ttf") else { return };
    let raw = std::fs::read(from).unwrap();
    for whole in [raw.clone(), woff(&raw), woff2(&raw)] {
        let mut r = 5u32;
        for i in 0..40 {
            let mut b = whole.clone();
            if i % 5 == 0 { b.truncate(b.len() / (i + 2)); }
            for j in 0..10 { r = r.wrapping_mul(1664525).wrapping_add(1013904223); let k = (r >> 6) as usize % if j < 5 { 500 } else { b.len() }; b[k] = (r >> 3) as u8; }
            if let Ok(v) = faces::sample(&d.file("bad.ttf", &b)) { for f in v { f.line(); let _ = f.layout("abc", 20.0, 100.0).map(|l| unsafe { let mut m = Default::default(); let _ = l.GetMetrics(&mut m); }); } }
        }
    }
}
/// Made on a worker, used by the window.
#[test]
fn can_be_handed_over() { fn ok<T: Send>() {} ok::<faces::Face>(); ok::<pdf::Pdf>(); fn all<T: Sync>() {} all::<pdf::Pdf>(); }
#[test]
fn fonts_of_this_pc() {
    let t = Instant::now();
    let v = faces::families();
    println!("{} families in {:?}", v.len(), t.elapsed());
    assert!(!v.is_empty() && v.iter().any(|f| f == "Segoe UI" || f == "Arial"));
    for bad in ["Wingdings", "Webdings", "Marlett", "Symbol", "Segoe MDL2 Assets", "Segoe Fluent Icons", "Segoe UI Emoji"] { assert!(!v.iter().any(|f| f == bad), "{bad}"); }
}
