//! Plays a film or a sound inside the window.
//!
//! Windows' own player (`IMFMediaEngine`) does it, and hands over one picture after the other instead of owning a
//! window. It keeps picture and sound together, turns films from phones the right way up and follows when somebody
//! plugs in headphones. A source reader with a sound device of our own would leave all of that to us.
//!
//! What keeps it on this computer:
//! - It never gets an address, only a stream over a file that is open already.
//! - The first bytes must be a film or a sound (`kind`). Lists that name other places (m3u, asx, wpl, pls, sdp, nsc)
//!   are none, whatever they are called, and Windows is told what was seen instead of the name.
//! - Media Foundation is started without its network part (`MFSTARTUP_NOSOCKET`).
//! - Protected films are refused, because the licence for one is fetched online.
//!
//! What keeps the drawing safe: every player has a graphics device of its own on the same card. Decoding runs on many
//! threads and would otherwise use the one the window is drawn with, which would then need a lock around each step.
//! So `gfx.rs` can stay as it is. Pictures cross over in one shared texture.
use std::cell::RefCell;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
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
use windows::Win32::System::Power::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VT_CLSID;

/// A picture is handed over at most this wide or tall. Larger films are made smaller by the card.
const MOST: u32 = 4096;
/// After a jump, wait this long for the picture there.
const HUNGRY: Duration = Duration::from_secs(5);
/// A file that Windows can't make sense of by then is given up.
const PATIENCE: Duration = Duration::from_secs(30);
/// Tags at the start of a sound file can hold pictures, but nobody needs more than this.
const TAG: u64 = 64 << 20;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// One file, read for a part of Windows that would otherwise open it by itself and keep others from it.
/// Everyone else may rename, delete or change it meanwhile, and `shut` takes it away at once.
#[derive(Clone)]
pub struct Tap { src: Arc<Mutex<Option<Arc<Src>>>>, size: u64 }
enum Src { Disk(File), Mem(Vec<u8>) }
impl Tap {
    /// Up to `keep` bytes are read into memory, and the file is closed again right away. Touches the disk.
    pub fn open(p: &Path, keep: u64) -> std::result::Result<Tap, String> {
        use std::os::windows::fs::OpenOptionsExt;
        if !tide_core::dir::here(p) { return Err("The file is gone.".into()); }
        if tide_core::dir::leads_out(p) { return Err("This leads to another computer, so it is not opened here.".into()); }
        if tide_core::dir::online(p) { return Err("This file is still online. Open it to fetch it.".into()); }
        let f = std::fs::OpenOptions::new().read(true).share_mode(7).open(tide_core::dir::exact(p)).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "The file is gone.",
            std::io::ErrorKind::PermissionDenied => "You are not allowed to read this file.",
            _ if e.raw_os_error() == Some(32) => "Another program is using this file.",
            _ => "The file can't be read.",
        })?;
        let m = f.metadata().map_err(|_| "The file can't be read.")?;
        if !m.is_file() { return Err("This is not a file.".into()); }
        let mut size = m.len();
        if size == 0 { return Err("The file is empty.".into()); }
        let src = if size <= keep {
            use std::io::Read;
            let mut b = Vec::with_capacity(size as usize);
            (&f).take(size).read_to_end(&mut b).map_err(|_| "The file can't be read.")?;
            size = b.len() as u64;
            Src::Mem(b)
        } else { Src::Disk(f) };
        Ok(Tap { src: Arc::new(Mutex::new(Some(Arc::new(src)))), size })
    }
    /// How large it was when it was opened.
    pub fn size(&self) -> u64 { self.size }
    /// Reads what fits, from any place. Nothing at the end.
    pub fn read(&self, at: u64, to: &mut [u8]) -> std::io::Result<usize> {
        use std::os::windows::fs::FileExt;
        let s = lock(&self.src).clone().ok_or(std::io::ErrorKind::BrokenPipe)?;
        let n = (self.size.saturating_sub(at)).min(to.len() as u64) as usize;
        match &*s {
            _ if n == 0 => Ok(0),
            Src::Disk(f) => f.seek_read(&mut to[..n], at),
            Src::Mem(b) => { let at = at as usize; to[..n].copy_from_slice(&b[at..at + n]); Ok(n) }
        }
    }
    /// Closes the file for good, no matter who still holds the stream. A read that is under way gets a moment.
    pub fn shut(&self) {
        let Some(s) = lock(&self.src).take() else { return };
        for _ in 0..50 { if Arc::strong_count(&s) == 1 { break; } std::thread::sleep(Duration::from_millis(1)); }
    }
    pub fn stream(&self) -> IStream { Stream { tap: self.clone(), at: Mutex::new(0) }.into() }
}
#[implement(IStream)]
struct Stream { tap: Tap, at: Mutex<u64> }
impl ISequentialStream_Impl for Stream_Impl {
    fn Read(&self, pv: *mut core::ffi::c_void, cb: u32, got: *mut u32) -> HRESULT {
        if pv.is_null() { return STG_E_INVALIDPOINTER; }
        let mut at = lock(&self.at);
        // SAFETY: the caller promises `cb` bytes there.
        let r = self.tap.read(*at, unsafe { std::slice::from_raw_parts_mut(pv as *mut u8, cb as usize) });
        let n = *r.as_ref().unwrap_or(&0);
        *at += n as u64;
        if !got.is_null() { unsafe { *got = n as u32 } }
        match r { Err(_) => STG_E_READFAULT, Ok(n) if n < cb as usize => S_FALSE, Ok(_) => S_OK }
    }
    fn Write(&self, _: *const core::ffi::c_void, _: u32, _: *mut u32) -> HRESULT { STG_E_ACCESSDENIED }
}
impl IStream_Impl for Stream_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, now: *mut u64) -> Result<()> {
        let mut at = lock(&self.at);
        let base = match from { STREAM_SEEK_SET => 0, STREAM_SEEK_CUR => *at, STREAM_SEEK_END => self.tap.size, _ => return Err(STG_E_INVALIDFUNCTION.into()) };
        // A start is given as an unsigned number.
        let to = if from == STREAM_SEEK_SET { Some(by as u64) } else { base.checked_add_signed(by) };
        *at = to.ok_or(Error::from(STG_E_INVALIDFUNCTION))?;
        if !now.is_null() { unsafe { *now = *at } }
        Ok(())
    }
    fn SetSize(&self, _: u64) -> Result<()> { Err(STG_E_ACCESSDENIED.into()) }
    fn CopyTo(&self, to: Ref<IStream>, cb: u64, read: *mut u64, wrote: *mut u64) -> Result<()> {
        let to = to.ok()?;
        let (mut left, mut n) = (cb, 0u64);
        let mut b = vec![0u8; 64 << 10];
        while left > 0 {
            let mut got = 0;
            let k = left.min(b.len() as u64) as u32;
            self.Read(b.as_mut_ptr() as _, k, &mut got).ok()?;
            if got == 0 { break; }
            unsafe { to.Write(b.as_ptr() as _, got, None).ok()? }
            (left, n) = (left - got as u64, n + got as u64);
        }
        unsafe { if !read.is_null() { *read = n } if !wrote.is_null() { *wrote = n } }
        Ok(())
    }
    fn Commit(&self, _: &STGC) -> Result<()> { Ok(()) }
    fn Revert(&self) -> Result<()> { Ok(()) }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> { Err(STG_E_INVALIDFUNCTION.into()) }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> { Err(STG_E_INVALIDFUNCTION.into()) }
    fn Stat(&self, s: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if s.is_null() { return Err(STG_E_INVALIDPOINTER.into()); }
        unsafe { *s = STATSTG { r#type: STGTY_STREAM.0 as u32, cbSize: self.tap.size, ..Default::default() } }
        Ok(())
    }
    fn Clone(&self) -> Result<IStream> { Ok(Stream { tap: self.tap.clone(), at: Mutex::new(*lock(&self.at)) }.into()) }
}

/// What the beginning of a file says it is, in the words Windows sorts its readers by, and an ending that fits.
/// `None` for everything that is no film or sound, which is where lists of addresses end up.
pub fn kind(b: &[u8]) -> Option<(&'static str, &'static str)> {
    let at = |i: usize, s: &[u8]| b.get(i..i + s.len()) == Some(s);
    if at(4, b"ftyp") {
        return Some(match b.get(8..12)? {
            b"avif" | b"avis" | b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1" | b"crx " => return None,
            b"M4A " | b"M4B " | b"M4P " => ("audio/mp4", "m4a"),
            _ => ("video/mp4", "mp4"),
        });
    }
    // Old QuickTime films and pieces of streams begin with another box.
    if [&b"moov"[..], b"mdat", b"wide", b"free", b"skip", b"pnot", b"styp"].iter().any(|t| at(4, t)) { return Some(("video/mp4", "mp4")); }
    if at(0, &[0x1a, 0x45, 0xdf, 0xa3]) {
        let web = b[..b.len().min(64)].windows(4).any(|w| w == b"webm");
        return Some(if web { ("video/webm", "webm") } else { ("video/x-matroska", "mkv") });
    }
    if at(0, b"RIFF") && at(8, b"AVI ") { return Some(("video/avi", "avi")); }
    if (at(0, b"RIFF") || at(0, b"RF64")) && at(8, b"WAVE") { return Some(("audio/wav", "wav")); }
    if at(0, &[0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11, 0xa6, 0xd9, 0, 0xaa, 0, 0x62, 0xce, 0x6c]) { return Some(("video/x-ms-wmv", "wmv")); }
    if at(0, b"fLaC") { return Some(("audio/flac", "flac")); }
    // Only played where the free add-on for it is installed.
    if at(0, b"OggS") { return Some(("video/ogg", "ogg")); }
    if at(0, b"#!AMR") { return Some(("audio/amr", "amr")); }
    if at(0, &[0, 0, 1, 0xba]) || at(0, &[0, 0, 1, 0xb3]) { return Some(("video/mpeg", "mpg")); }
    // Packets of 188 bytes, on discs and cameras with four more in front of each.
    for (first, step) in [(0, 188), (4, 192)] {
        if (0..4).all(|i| b.get(first + i * step) == Some(&0x47)) { return Some(("video/vnd.dlna.mpeg-tts", "ts")); }
    }
    if at(0, &[0x0b, 0x77]) { return Some(("audio/vnd.dolby.dd-raw", "ac3")); }
    // Some programs put silence before the first piece of sound.
    let s = &b[b.iter().position(|&x| x != 0)?..];
    let (&a, &c, &d) = (s.first()?, s.get(1)?, s.get(2)?);
    if a != 0xff { return None; }
    if c & 0xf6 == 0xf0 { return Some(("audio/aac", "aac")); }
    // Text from Windows can begin with ff fe.
    (c != 0xfe && c & 0xe0 == 0xe0 && c & 0x06 != 0 && c & 0x18 != 0x08 && d & 0xf0 != 0xf0 && d & 0x0c != 0x0c).then_some(("audio/mpeg", "mp3"))
}
/// Looks past a tag with the song's name, which several kinds of sound file can begin with.
fn look(t: &Tap) -> std::result::Result<(&'static str, &'static str), String> {
    const NO: &str = "This is not a film or a sound that Windows knows.";
    let mut b = vec![0u8; 4096];
    let mut at = 0;
    for _ in 0..4 {
        let n = t.read(at, &mut b).map_err(|_| "The file can't be read.")?;
        let h = &b[..n];
        if h.len() < 10 || !h.starts_with(b"ID3") {
            let k = kind(h);
            // What follows a tag can be a little off, and then it is an MP3 nearly always.
            let k = if at == 0 { k } else { k.filter(|k| matches!(k.1, "mp3" | "aac" | "flac" | "wav")).or(Some(("audio/mpeg", "mp3"))) };
            if k.is_some_and(|k| k.1 == "wmv") && locked(&t.head()) { return Err("This film is protected and only plays in the program it was bought for.".into()); }
            return k.ok_or(NO.into());
        }
        let len = h[6..10].iter().fold(0u64, |a, &x| a << 7 | (x & 0x7f) as u64) + if h[5] & 0x10 != 0 { 20 } else { 10 };
        at += len;
        if at > TAG || at >= t.size() { return Err(NO.into()); }
    }
    Err(NO.into())
}
impl Tap {
    /// The first piece, enough for the headers of a protected film.
    fn head(&self) -> Vec<u8> {
        let mut b = vec![0u8; self.size.min(256 << 10) as usize];
        let n = self.read(0, &mut b).unwrap_or(0);
        b.truncate(n);
        b
    }
}
/// The three headers a protected Windows Media file can have.
fn locked(b: &[u8]) -> bool {
    [GUID::from_u128(0x2211b3fb_bd23_11d2_b4b7_00a0c955fc6e), GUID::from_u128(0x298ae614_2622_4c17_b935_dae07ee9289c), GUID::from_u128(0x2211b3fc_bd23_11d2_b4b7_00a0c955fc6e)].iter().any(|g| {
        let mut k = [0u8; 16];
        k[..4].copy_from_slice(&g.data1.to_le_bytes());
        k[4..6].copy_from_slice(&g.data2.to_le_bytes());
        k[6..8].copy_from_slice(&g.data3.to_le_bytes());
        k[8..].copy_from_slice(&g.data4);
        memchr::memmem::find(b, &k).is_some()
    })
}

/// The few functions needed from Media Foundation. Some editions of Windows come without it, and Tide has to start there, too.
struct Mf {
    attributes: unsafe extern "system" fn(*mut *mut core::ffi::c_void, u32) -> HRESULT,
    manager: unsafe extern "system" fn(*mut u32, *mut *mut core::ffi::c_void) -> HRESULT,
    bytes: unsafe extern "system" fn(*mut core::ffi::c_void, *mut *mut core::ffi::c_void) -> HRESULT,
}
fn mf() -> Option<&'static Mf> {
    static M: OnceLock<Option<Mf>> = OnceLock::new();
    M.get_or_init(|| unsafe {
        let d = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let start: unsafe extern "system" fn(u32, u32) -> HRESULT = std::mem::transmute(GetProcAddress(d, s!("MFStartup"))?);
        let m = Mf { attributes: std::mem::transmute(GetProcAddress(d, s!("MFCreateAttributes"))?), manager: std::mem::transmute(GetProcAddress(d, s!("MFCreateDXGIDeviceManager"))?), bytes: std::mem::transmute(GetProcAddress(d, s!("MFCreateMFByteStreamOnStream"))?) };
        // Never ended again: a player that is still tidying up must not lose the ground under it.
        start(MF_VERSION, MFSTARTUP_NOSOCKET).is_ok().then_some(m)
    }).as_ref()
}

/// How it stands. `at` and `long` are seconds; `long` is 0 while it is not known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// The length and size are known, and it can be played.
    pub ready: bool,
    pub playing: bool,
    pub at: f64,
    pub long: f64,
    /// As a person sees it: turned, and with the shape the film wants. At most 4096.
    pub w: u32,
    pub h: u32,
    pub has_picture: bool,
    pub ended: bool,
    /// Why it can't be played, for a person.
    pub wrong: Option<String>,
}
#[derive(Default)]
struct Want { play: Option<bool>, seek: Option<f64>, loud: Option<f32>, mute: Option<bool> }
/// The texture both devices know. `id` tells one from the next.
struct Pic { id: u64, tex: ID3D11Texture2D, w: u32, h: u32 }
struct Shared {
    state: Mutex<State>,
    want: Mutex<Want>,
    closed: AtomicBool,
    /// Somebody pressed play, and neither pause nor the end came since.
    going: AtomicBool,
    events: Mutex<Vec<(MF_MEDIA_ENGINE_EVENT, usize, u32)>>,
    tap: Mutex<Option<Tap>>,
    pic: Mutex<Option<Pic>>,
    /// Counts the pictures.
    n: AtomicU64,
    wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    bell: isize,
}
impl Drop for Shared { fn drop(&mut self) { unsafe { let _ = CloseHandle(HANDLE(self.bell as _)); } } }
impl Shared {
    fn ring(&self) { unsafe { let _ = SetEvent(HANDLE(self.bell as _)); } }
    fn wake(&self) { let w = lock(&self.wake).clone(); if let Some(w) = w { w() } }
    fn closing(&self) -> bool { self.closed.load(SeqCst) }
}
/// `None`: the sound of a film is not even read, which is how one is shown on a PC without speakers.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Sound { On, Muted, None }
const DEAF: &str = "There is no speaker or headphone to play this on.";
#[implement(IMFMediaEngineNotify)]
struct Ear(Arc<Shared>);
impl IMFMediaEngineNotify_Impl for Ear_Impl {
    fn EventNotify(&self, e: u32, a: usize, b: u32) -> Result<()> {
        // Windows calls from a thread of its own, where the player must not be asked anything.
        lock(&self.0.events).push((MF_MEDIA_ENGINE_EVENT(e as i32), a, b));
        self.0.ring();
        Ok(())
    }
}

/// A film or a sound that is open. Everything here takes well under a millisecond: the work happens on a thread of
/// its own. Belongs to the thread that draws.
pub struct Player { sh: Arc<Shared>, d3d: ID3D11Device, seen: RefCell<Option<Seen>> }
/// The newest picture on the side of the window.
struct Seen { n: u64, id: u64, theirs: ID3D11Texture2D, key: IDXGIKeyedMutex, ours: ID3D11Texture2D, bmp: ID2D1Bitmap1, dpi: f32, full: bool }
impl Player {
    /// Returns at once. What is wrong with the file shows up in `state().wrong`. It stays paused at the beginning,
    /// with the first picture to look at, until `play`.
    ///
    /// `device` is the one the window is drawn with. `wake` is called from another thread when there is a new picture
    /// or something in `state` has changed; it should do no more than post a message. It may come once more just after `close`.
    pub fn open(path: &Path, device: &ID3D11Device, wake: Box<dyn Fn() + Send + Sync>) -> std::result::Result<Player, String> { Player::start(path, device, wake, Sound::On) }
    /// The same, but nothing ever comes out of the speakers, whatever is asked later. For checks and small previews.
    pub fn silent(path: &Path, device: &ID3D11Device, wake: Box<dyn Fn() + Send + Sync>) -> std::result::Result<Player, String> { Player::start(path, device, wake, Sound::Muted) }
    pub(crate) fn start(path: &Path, device: &ID3D11Device, wake: Box<dyn Fn() + Send + Sync>, sound: Sound) -> std::result::Result<Player, String> {
        const NO: &str = "Windows is too busy to play this.";
        let bell = unsafe { CreateEventW(None, false, false, None) }.map_err(|_| NO)?.0 as isize;
        let sh = Arc::new(Shared { state: Default::default(), want: Default::default(), closed: AtomicBool::new(false), going: AtomicBool::new(false), events: Default::default(), tap: Default::default(), pic: Default::default(), n: AtomicU64::new(0), wake: Mutex::new(Some(Arc::from(wake))), bell });
        let (s, d, p) = (sh.clone(), device.clone(), path.to_path_buf());
        std::thread::Builder::new().name("play".into()).spawn(move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
            let r = run(&s, &d, p, sound);
            // Drawing may still hold the last picture; the file is free in any case.
            let tap = lock(&s.tap).take();
            if let Some(t) = tap { t.shut(); }
            if let Err(e) = r { if !s.closing() { let mut st = lock(&s.state); (st.playing, st.wrong) = (false, Some(e)); drop(st); s.wake(); } }
            unsafe { CoUninitialize() }
        }).map_err(|_| NO)?;
        Ok(Player { sh, d3d: device.clone(), seen: RefCell::new(None) })
    }
    pub fn state(&self) -> State { lock(&self.sh.state).clone() }
    fn ask(&self, f: impl FnOnce(&mut Want)) { f(&mut lock(&self.sh.want)); self.sh.ring(); }
    /// From the beginning if it was at the end. Before it is ready this is remembered.
    pub fn play(&self) { self.ask(|w| w.play = Some(true)) }
    pub fn pause(&self) { self.ask(|w| w.play = Some(false)) }
    /// Jumps to this second. Called often, while somebody drags, only the last one counts.
    pub fn seek(&self, to: f64) {
        if !to.is_finite() { return; }
        let to = { let mut s = lock(&self.sh.state); let to = if s.long > 0.0 { to.clamp(0.0, s.long) } else { to.max(0.0) }; if s.wrong.is_none() { (s.at, s.ended) = (to, false); } to };
        self.ask(|w| w.seek = Some(to))
    }
    /// 0 to 1.
    pub fn loud(&self, v: f32) { if v.is_finite() { self.ask(|w| w.loud = Some(v.clamp(0.0, 1.0))) } }
    #[allow(dead_code)] // Checks are never heard.
    pub fn mute(&self, on: bool) { self.ask(|w| w.mute = Some(on)) }
    /// Lets go of the file, and of the rest a moment later. Waits for a read that is under way, but never longer than 50 ms.
    /// Also happens when the player is dropped.
    pub fn close(&self) {
        *lock(&self.sh.wake) = None;
        self.sh.closed.store(true, SeqCst);
        self.sh.ring();
        let tap = lock(&self.sh.tap).clone();
        if let Some(t) = tap { t.shut(); }
        self.seen.replace(None);
        let mut s = lock(&self.sh.state);
        (s.playing, s.ready) = (false, false);
    }
    /// The newest picture, `w` by `h` dots as `state` says, or `None` as long as there is none. Call it on the thread that
    /// draws, between `BeginDraw` and `EndDraw` or outside. Its size in units of `dc` follows the DPI of `dc`.
    /// When there is nothing new it is the one from before, and costs nothing.
    pub fn frame(&self, dc: &ID2D1DeviceContext) -> Option<ID2D1Bitmap1> {
        let mut seen = self.seen.borrow_mut();
        let n = self.sh.n.load(SeqCst);
        if n == 0 || self.sh.closing() { return None; }
        let (mut dpi, mut y) = (96.0, 96.0);
        unsafe { dc.GetDpi(&mut dpi, &mut y) }
        if !seen.as_ref().is_some_and(|s| s.n == n && s.dpi == dpi) { let _ = self.fetch(dc, dpi, n, &mut seen); }
        seen.as_ref().filter(|s| s.full).map(|s| s.bmp.clone())
    }
    fn fetch(&self, dc: &ID2D1DeviceContext, dpi: f32, n: u64, seen: &mut Option<Seen>) -> Result<()> {
        unsafe {
            {
                // Held only to look: the thread that plays takes it when the size changes, never while it waits.
                let pic = lock(&self.sh.pic);
                let p = pic.as_ref().ok_or_else(Error::empty)?;
                if !seen.as_ref().is_some_and(|s| s.id == p.id && s.dpi == dpi) {
                    let mut theirs: Option<ID3D11Texture2D> = None;
                    self.d3d.OpenSharedResource(p.tex.cast::<IDXGIResource>()?.GetSharedHandle()?, &mut theirs)?;
                    let theirs = theirs.ok_or_else(Error::empty)?;
                    let mut ours = None;
                    self.d3d.CreateTexture2D(&texture(p.w, p.h, D3D11_BIND_SHADER_RESOURCE, D3D11_RESOURCE_MISC_FLAG(0)), None, Some(&mut ours))?;
                    let ours: ID3D11Texture2D = ours.ok_or_else(Error::empty)?;
                    // A film has nothing to see through, whatever its fourth byte says.
                    let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: dpi, dpiY: dpi, ..Default::default() };
                    let bmp = dc.CreateBitmapFromDxgiSurface(&ours.cast::<IDXGISurface>()?, Some(&props))?;
                    *seen = Some(Seen { n: 0, id: p.id, key: theirs.cast()?, theirs, ours, bmp, dpi, full: false });
                }
            }
            let s = seen.as_mut().ok_or_else(Error::empty)?;
            // The next picture is being written: the old one stays, and `wake` comes when it is done.
            if !take(&s.key, 0) { return Ok(()); }
            let c = self.d3d.GetImmediateContext();
            if let Ok(c) = &c { c.CopyResource(&s.ours, &s.theirs); }
            s.key.ReleaseSync(0)?;
            c?;
            (s.n, s.full) = (n, true);
            Ok(())
        }
    }
}
impl Drop for Player { fn drop(&mut self) { self.close() } }

/// "Too late" comes back as a kind of success, so the plain number is needed.
fn take(k: &IDXGIKeyedMutex, ms: u32) -> bool { unsafe { (Interface::vtable(k).AcquireSync)(k.as_raw(), 0, ms) == S_OK } }
fn texture(w: u32, h: u32, bind: D3D11_BIND_FLAG, misc: D3D11_RESOURCE_MISC_FLAG) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: bind.0 as u32, CPUAccessFlags: 0, MiscFlags: misc.0 as u32 }
}
/// The shape a film is shown in, no larger than `MOST`. Its dots need not be square.
fn shape(w: u32, h: u32, aw: u32, ah: u32) -> (u32, u32) {
    let (w, h) = (w.clamp(1, 1 << 16) as f64, h.clamp(1, 1 << 16) as f64);
    // Wider dots make it wider, taller ones taller, so that nothing is lost.
    let want = if aw > 0 && ah > 0 { (aw as f64 / ah as f64).clamp(w / h / 16.0, w / h * 16.0) } else { w / h };
    let (w, h) = if want > w / h * 1.001 { (h * want, h) } else if want < w / h * 0.999 { (w, w / want) } else { (w, h) };
    let k = (MOST as f64 / w.max(h)).min(1.0);
    ((w * k).round().max(1.0) as u32, (h * k).round().max(1.0) as u32)
}
/// A device of our own on the card the window uses.
fn device(ui: &ID3D11Device) -> Result<ID3D11Device> {
    unsafe {
        let a = ui.cast::<IDXGIDevice>()?.GetAdapter()?;
        let mut r = Err(Error::empty());
        // Without support for video on the card, Windows decodes by itself.
        for f in [D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_CREATE_DEVICE_BGRA_SUPPORT] {
            let mut d = None;
            r = D3D11CreateDevice(&a, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), f, None, D3D11_SDK_VERSION, Some(&mut d), None, None);
            if let (Ok(()), Some(d)) = (&r, d) {
                // Media Foundation uses it from several threads.
                let _ = d.GetImmediateContext()?.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
                return Ok(d);
            }
        }
        Err(r.err().unwrap_or_else(Error::empty))
    }
}
fn words(code: u32, hr: u32) -> String {
    match (code, hr) {
        (_, 0xC00D36FA) => DEAF,
        (_, 0xC00D7174 | 0xC00D715B..=0xC00D715F) => "This film is protected and only plays in the program it was bought for.",
        (_, 0xC00D5212 | 0xC00D36B4 | 0xC00D36C4 | 0xC00D36C3) => "Windows can't play this kind of film or sound.",
        (_, 0x887A0005..=0x887A0007 | 0x887A0020) => "The graphics card was interrupted. Open it again.",
        (3, _) => "The file is damaged.",
        _ => "Windows can't play this kind of film or sound, or the file is damaged.",
    }.into()
}
/// Keeps the screen on while a film runs. Windows forgets it with the thread that asked.
struct Awake(bool);
impl Awake { fn set(&mut self, on: bool) { if self.0 != on { self.0 = on; unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }); } } } }
struct Engine(IMFMediaEngine);
impl Drop for Engine { fn drop(&mut self) { unsafe { let _ = self.0.Shutdown(); } } }

fn run(sh: &Arc<Shared>, ui: &ID3D11Device, path: PathBuf, sound: Sound) -> std::result::Result<(), String> {
    let tap = Tap::open(&path, 0)?;
    // `close` finds it from here on, or this finds out that it came first.
    *lock(&sh.tap) = Some(tap.clone());
    if sh.closing() { return Ok(()); }
    let (mime, end) = look(&tap)?;
    let m = mf().ok_or("This Windows comes without the part that plays films and sound.")?;
    if sh.closing() { return Ok(()); }
    let d3d = device(ui).map_err(|_| "The graphics card can't be used for films.")?;
    let r = show(sh, m, &tap, mime, end, &d3d, sound);
    let film = { let s = lock(&sh.state); s.has_picture || mime.starts_with("video") };
    if sound == Sound::None || !film || r.as_ref().err().map(String::as_str) != Some(DEAF) { return r; }
    // No speaker, or the last one was pulled out: the pictures go on without.
    lock(&sh.events).clear();
    let at = lock(&sh.state).at;
    { let mut w = lock(&sh.want); if sh.going.load(SeqCst) { w.play.get_or_insert(true); } if at > 0.0 { w.seek.get_or_insert(at); } }
    sh.ring();
    show(sh, m, &tap, mime, end, &d3d, Sound::None)
}
fn show(sh: &Arc<Shared>, m: &Mf, tap: &Tap, mime: &str, end: &str, d3d: &ID3D11Device, sound: Sound) -> std::result::Result<(), String> {
    const NO: &str = "Windows can't start its player.";
    unsafe {
        let made = || -> Result<Engine> {
            let (mut token, mut raw) = (0, std::ptr::null_mut());
            (m.manager)(&mut token, &mut raw).ok()?;
            let manager = IMFDXGIDeviceManager::from_raw(raw);
            manager.ResetDevice(d3d, token)?;
            let mut raw = std::ptr::null_mut();
            (m.attributes)(&mut raw, 8).ok()?;
            let a = IMFAttributes::from_raw(raw);
            a.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &IMFMediaEngineNotify::from(Ear(sh.clone())))?;
            a.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)?;
            a.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            a.SetUINT32(&MF_MEDIA_ENGINE_SYNCHRONOUS_CLOSE, 1)?;
            let f: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let e = Engine(f.CreateInstance(if sound == Sound::On { 0 } else { MF_MEDIA_ENGINE_FORCEMUTE.0 as u32 }, &a)?);
            e.0.SetAutoPlay(false)?;
            e.0.SetLoop(false)?;
            e.0.SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC)?;
            if sound != Sound::On { e.0.SetMuted(true)?; }
            Ok(e)
        };
        let e = made().map_err(|_| NO)?;
        let mut raw = std::ptr::null_mut();
        let stream = tap.stream();
        (m.bytes)(stream.as_raw(), &mut raw).ok().map_err(|_| NO)?;
        let bytes = IMFByteStream::from_raw(raw);
        // What was seen in the file decides who reads it, not what the file is called.
        bytes.cast::<IMFAttributes>().and_then(|a| a.SetString(&MF_BYTESTREAM_CONTENT_TYPE, &HSTRING::from(mime))).map_err(|_| NO)?;
        e.0.cast::<IMFMediaEngineEx>().and_then(|x| x.SetSourceFromByteStream(&bytes, &BSTR::from(format!("a.{end}")))).map_err(|_| NO)?;
        drop((bytes, stream));
        play(sh, &e.0, d3d, sound)
    }
}
/// Leaves the sound of a film out, so that nothing needs a speaker.
unsafe fn drop_sound(e: &IMFMediaEngine) -> Result<()> {
    let x = e.cast::<IMFMediaEngineEx>()?;
    for i in 0..x.GetNumberOfStreams()?.min(1000) {
        let v = x.GetStreamAttribute(i, &MF_MT_MAJOR_TYPE)?;
        let v = &v.Anonymous.Anonymous;
        if v.vt == VT_CLSID && !v.Anonymous.puuid.is_null() && *v.Anonymous.puuid == MFMediaType_Audio { x.SetStreamSelection(i, false)?; }
    }
    x.ApplyStreamSelections()
}
/// Runs until the player is closed or something breaks.
unsafe fn play(sh: &Shared, e: &IMFMediaEngine, d3d: &ID3D11Device, sound: Sound) -> std::result::Result<(), String> {
    let bell = HANDLE(sh.bell as _);
    // Without this one a wait lasts 16 ms at the least, and films would stutter.
    let timer = Owned::new(CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0).or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0)).map_err(|_| "Windows is too busy to play this.")?);
    let mut st = State::default();
    let mut awake = Awake(false);
    let mut seek: Option<f64> = None;
    // Until when a picture is worth waiting for although nothing plays.
    let mut hungry: Option<Instant> = None;
    // Since when the picture of the last jump is missing, and how often it was asked for.
    let mut missing: Option<(Instant, u32)> = None;
    let mut tex: Option<(ID3D11Texture2D, IDXGIKeyedMutex, u32, u32)> = None;
    // Goes on where the last one stopped, if this is the second try.
    let mut ids = lock(&sh.pic).as_ref().map_or(0, |p| p.id);
    let mut told = -1i64;
    let since = Instant::now();
    loop {
        let every = if st.has_picture && (st.playing || hungry.is_some()) { 4 } else if st.playing || seek.is_some() { 50 } else if !st.ready { 1000 } else { 0 };
        if every > 0 {
            let _ = SetWaitableTimer(*timer, &(-(every * 10_000) as i64), 0, None, None, false);
            WaitForMultipleObjects(&[bell, *timer], false, INFINITE);
        } else { WaitForSingleObject(bell, INFINITE); }
        let was = st.clone();
        if sh.closing() { awake.set(false); return Ok(()); }
        let w = std::mem::take(&mut *lock(&sh.want));
        if let Some(v) = w.loud { let _ = e.SetVolume(v as f64); }
        if let Some(m) = w.mute { if sound == Sound::On { let _ = e.SetMuted(m); } }
        let mut fresh = false;
        // Taken out first: Windows calls `EventNotify` while it holds what the calls below are waiting for.
        let events = std::mem::take(&mut *lock(&sh.events));
        for (k, a, b) in events {
            match k {
                MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA | MF_MEDIA_ENGINE_EVENT_FORMATCHANGE | MF_MEDIA_ENGINE_EVENT_DURATIONCHANGE => {
                    let long = e.GetDuration();
                    st.long = if long.is_finite() && long > 0.0 { long } else { 0.0 };
                    st.has_picture = e.HasVideo().as_bool();
                    if st.has_picture {
                        let (mut w, mut h, mut aw, mut ah) = (0, 0, 0, 0);
                        let _ = e.GetNativeVideoSize(Some(&mut w), Some(&mut h));
                        let _ = e.GetVideoAspectRatio(Some(&mut aw), Some(&mut ah));
                        if w == 0 || h == 0 { return Err("The file is damaged.".into()); }
                        (st.w, st.h) = shape(w, h, aw, ah);
                        hungry = Some(Instant::now() + HUNGRY);
                    } else if !e.HasAudio().as_bool() && k == MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA { return Err(words(4, 0xC00D36B4)); }
                    if k == MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA {
                        if sound == Sound::None && st.has_picture { let _ = drop_sound(e); }
                        st.ready = true;
                    }
                }
                // The first picture is there, or the one after a jump.
                MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY | MF_MEDIA_ENGINE_EVENT_SEEKED | MF_MEDIA_ENGINE_EVENT_LOADEDDATA => hungry = Some(Instant::now() + HUNGRY),
                // So that a jump back afterwards does not start it again by itself.
                MF_MEDIA_ENGINE_EVENT_ENDED => { let _ = e.Pause(); st.ended = true; sh.going.store(false, SeqCst); }
                MF_MEDIA_ENGINE_EVENT_ERROR | MF_MEDIA_ENGINE_EVENT_STREAMRENDERINGERROR if k == MF_MEDIA_ENGINE_EVENT_ERROR || !st.ready => return Err(words(a as u32, b)),
                MF_MEDIA_ENGINE_EVENT_RESOURCELOST => return Err(words(0, 0x887A0005)),
                _ => {}
            }
        }
        if let Some(t) = w.seek { seek = Some(t); st.ended = false; }
        if w.play == Some(true) {
            if st.ended { seek = Some(seek.unwrap_or(0.0)); st.ended = false; }
            let _ = e.Play();
        }
        if w.play == Some(false) { let _ = e.Pause(); }
        if let Some(p) = w.play { sh.going.store(p, SeqCst); }
        // One jump at a time: while it looks for one place, only the newest wish is kept.
        if let (Some(t), true, false) = (seek, st.ready, e.IsSeeking().as_bool()) {
            seek = None;
            let _ = e.SetCurrentTime(if st.long > 0.0 { t.min(st.long) } else { t });
            if st.has_picture { hungry = Some(Instant::now() + HUNGRY); missing = Some((Instant::now(), 0)); }
        }
        // Right after the end Windows sometimes says that it has jumped and never sends the picture. The same jump again doesn't
        // help, the step to the next picture does: it sends the one that was missing.
        if let (Some((from, n)), true, false) = (missing, e.IsPaused().as_bool(), e.IsSeeking().as_bool()) {
            if n < 4 && from.elapsed() > Duration::from_millis(300 << n) {
                let _ = e.cast::<IMFMediaEngineEx>().and_then(|x| x.FrameStep(true));
                hungry = Some(Instant::now() + HUNGRY);
                missing = Some((Instant::now(), n + 1));
            }
        }
        if !st.ready && since.elapsed() > PATIENCE { return Err("This takes too long to open.".into()); }
        st.playing = !e.IsPaused().as_bool() && !st.ended;
        let now = e.GetCurrentTime();
        st.at = seek.unwrap_or(if st.ended && st.long > 0.0 { st.long } else if now.is_finite() { now.max(0.0) } else { st.at });
        if st.has_picture && (st.playing || hungry.is_some()) {
            let mut when = 0i64;
            // Whether there is a new one is told by a kind of success, too.
            if (Interface::vtable(e).OnVideoStreamTick)(e.as_raw(), &mut when) == S_OK {
                if tex.as_ref().is_none_or(|t| (t.2, t.3) != (st.w, st.h)) {
                    let mut t = None;
                    let r = d3d.CreateTexture2D(&texture(st.w, st.h, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE, D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX), None, Some(&mut t));
                    let (Ok(()), Some(t)) = (r, t) else { return Err("There is not enough memory for this film.".into()) };
                    let k = t.cast::<IDXGIKeyedMutex>().map_err(|e| words(0, e.code().0 as u32))?;
                    tex = Some((t, k, st.w, st.h));
                    ids += 1;
                }
                let (t, k, w, h) = tex.as_ref().unwrap();
                if take(k, 100) {
                    let r = e.TransferVideoFrame(t, None, &RECT { left: 0, top: 0, right: *w as i32, bottom: *h as i32 }, None);
                    let _ = k.ReleaseSync(0);
                    match r {
                        Ok(()) => {
                            let mut p = lock(&sh.pic);
                            if p.as_ref().is_none_or(|p| p.id != ids) { *p = Some(Pic { id: ids, tex: t.clone(), w: *w, h: *h }); }
                            drop(p);
                            sh.n.fetch_add(1, SeqCst);
                            fresh = true;
                            if !e.IsSeeking().as_bool() && seek.is_none() { (hungry, missing) = (None, None); }
                        }
                        Err(x) if matches!(x.code().0 as u32, 0x887A0005..=0x887A0007 | 0x887A0020) => return Err(words(0, x.code().0 as u32)),
                        Err(_) => {}
                    }
                }
            }
            if hungry.is_some_and(|t| Instant::now() > t) { hungry = None; }
        }
        awake.set(st.playing && st.has_picture);
        {
            let mut s = lock(&sh.state);
            // A jump that was asked for meanwhile already shows where it goes.
            let later = lock(&sh.want).seek;
            if sh.closing() { continue; }
            *s = st.clone();
            if let Some(t) = later { (s.at, s.ended) = (t, false); }
        }
        // A sound has no pictures to wake for, but a hand that moves along.
        let step = (st.at * 10.0) as i64;
        let moved = !st.has_picture && step != told;
        told = step;
        if fresh || moved || (State { at: 0.0, ..was }) != (State { at: 0.0, ..st.clone() }) { sh.wake(); }
    }
}
