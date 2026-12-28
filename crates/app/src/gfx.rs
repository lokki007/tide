//! The graphics card, the window's surface, the glass behind it, and simple drawing.
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
/// A text as Windows wants it. A sign that turns the direction of writing would make a name read as another one, so something else is drawn for it.
fn units(s: &str) -> Vec<u16> { let mut u: Vec<u16> = s.encode_utf16().collect(); for c in &mut u { if matches!(*c, 0x202a..=0x202e | 0x2066..=0x2069) { *c = 0xfffd } } u }
/// What a text of this kind and width goes by, so that looking for it makes no copy of it.
fn key(s: &str, f: Font, w: f32, long: bool) -> u64 { use std::hash::{DefaultHasher, Hash, Hasher}; let mut h = DefaultHasher::new(); (s, f, w.to_bits(), long).hash(&mut h); h.finish() }
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect { Rect { x, y, w, h } }
impl Rect {
    pub fn has(&self, x: f32, y: f32) -> bool { x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h }
    pub fn pad(&self, dx: f32, dy: f32) -> Rect { rect(self.x + dx, self.y + dy, (self.w - dx * 2.0).max(0.0), (self.h - dy * 2.0).max(0.0)) }
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
    pub fn d2d(&self) -> D2D_RECT_F { D2D_RECT_F { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() } }
    pub fn clip(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        rect(x, y, (self.right().min(o.right()) - x).max(0.0), (self.bottom().min(o.bottom()) - y).max(0.0))
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Col(pub u32, pub f32);
impl Col {
    pub fn a(self, k: f32) -> Col { Col(self.0, self.1 * k) }
    fn d2d(self) -> D2D1_COLOR_F { D2D1_COLOR_F { r: (self.0 >> 16 & 255) as f32 / 255.0, g: (self.0 >> 8 & 255) as f32 / 255.0, b: (self.0 & 255) as f32 / 255.0, a: self.1 } }
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font { Text, Strong, Title, Small, Glyph, Mono }
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side { Left, Mid, Right }
/// Pixels fresh from a worker: premultiplied, blue first.
pub struct Pixels { pub w: u32, pub h: u32, pub data: Vec<u8> }

#[derive(Default)]
pub struct Heard { pub words: Vec<(Rect, String)>, /// Fields being written in.
    pub edits: Vec<(Rect, String)>, clips: Vec<Rect> }
impl Heard {
    fn cut(&self, r: Rect) -> Option<Rect> { let r = self.clips.iter().fold(r, |r, c| r.clip(c)); (r.w > 1.0 && r.h > 1.0).then_some(r) }
    pub fn field(&mut self, r: Rect, t: String) { if let Some(r) = self.cut(r) { self.edits.push((r, t)) } }
}
pub struct Gfx {
    d2d: ID2D1Device,
    d3d: ID3D11Device,
    pub dc: ID2D1DeviceContext,
    dw: IDWriteFactory,
    fonts: HashMap<Font, IDWriteTextFormat>,
    brush: ID2D1SolidColorBrush,
    dots: IDWriteInlineObject,
    layouts: RefCell<HashMap<u64, (IDWriteTextLayout, f32)>>,
    /// The words that were drawn, kept only while somebody has the screen read out.
    pub heard: RefCell<Option<Heard>>,
    /// The text fields of this frame: where, how far their text is pushed to the left, the font, and which one it is.
    pub wrote: RefCell<Vec<(Rect, f32, Font, usize)>>,
    /// One brush for each colour that stands inside a line of text.
    brushes: RefCell<HashMap<(u32, u32), ID2D1SolidColorBrush>>,
    /// The font a person chose; empty for the usual one.
    pub face: String,
    pub scale: f32,
    win: Option<Win>,
}
struct Win {
    compositor: Compositor,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    glass: ContainerVisual,
    content: SpriteVisual,
    swap: IDXGISwapChain1,
    pieces: Vec<(SpriteVisual, CompositionRoundedRectangleGeometry, Rect, f32)>,
    size: (u32, u32),
}
impl Gfx {
    pub fn new(scale: f32) -> Result<Gfx> {
        unsafe {
            let mut d3d = None;
            for k in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                if D3D11CreateDevice(None, k, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None).is_ok() { break; }
            }
            let d3d: ID3D11Device = d3d.ok_or_else(Error::from_thread)?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
            let dc = d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let fonts = faces(&dw, "")?;
            let dots = dw.CreateEllipsisTrimmingSign(&fonts[&Font::Text])?;
            let brush = dc.CreateSolidColorBrush(&Col(0xffffff, 1.0).d2d(), None)?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.SetDpi(96.0 * scale, 96.0 * scale);
            Ok(Gfx { d2d, d3d, dc, dw, fonts, brush, dots, layouts: Default::default(), heard: Default::default(), wrote: Default::default(), brushes: Default::default(), face: String::new(), scale, win: None })
        }
    }
    /// The same card and fonts for another window. Pictures made for one can be drawn by the other.
    pub fn sibling(&self, scale: f32) -> Result<Gfx> {
        unsafe {
            let dc = self.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let brush = dc.CreateSolidColorBrush(&Col(0xffffff, 1.0).d2d(), None)?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.SetDpi(96.0 * scale, 96.0 * scale);
            Ok(Gfx { d2d: self.d2d.clone(), d3d: self.d3d.clone(), dc, dw: self.dw.clone(), fonts: self.fonts.clone(), brush, dots: self.dots.clone(), layouts: Default::default(), heard: Default::default(), wrote: Default::default(), brushes: Default::default(), face: self.face.clone(), scale, win: None })
        }
    }
    /// Writes with another font from now on. One that is not there leaves the usual one.
    pub fn set_face(&mut self, name: &str) {
        self.face = name.into();
        if let Ok(f) = faces(&self.dw, name) { self.fonts = f; self.layouts.borrow_mut().clear(); }
    }
    pub fn device(&self) -> &ID3D11Device { &self.d3d }
    pub fn context(&self) -> &ID2D1DeviceContext { &self.dc }
    pub fn set_scale(&mut self, s: f32) {
        self.scale = s;
        unsafe { self.dc.SetDpi(96.0 * s, 96.0 * s) }
    }
    /// The thread needs a dispatcher queue first.
    pub fn attach(&mut self, hwnd: HWND, w: u32, h: u32) -> Result<()> {
        unsafe {
            let compositor = Compositor::new()?;
            let target = compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)?;
            let root = compositor.CreateContainerVisual()?;
            let glass = compositor.CreateContainerVisual()?;
            let content = compositor.CreateSpriteVisual()?;
            target.SetRoot(&root)?;
            root.Children()?.InsertAtBottom(&glass)?;
            root.Children()?.InsertAtTop(&content)?;
            let dxgi: IDXGIFactory2 = self.d3d.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 { Width: w.max(8), Height: h.max(8), Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED, ..Default::default() };
            let swap = dxgi.CreateSwapChainForComposition(&self.d3d, &desc, None)?;
            let surface = compositor.cast::<ICompositorInterop>()?.CreateCompositionSurfaceForSwapChain(&swap)?;
            let b = compositor.CreateSurfaceBrushWithSurface(&surface)?;
            b.SetStretch(CompositionStretch::None)?;
            b.SetHorizontalAlignmentRatio(0.0)?;
            b.SetVerticalAlignmentRatio(0.0)?;
            content.SetBrush(&b)?;
            content.SetSize(Vector2 { X: w as f32, Y: h as f32 })?;
            self.win = Some(Win { compositor, _target: target, root, glass, content, swap, pieces: vec![], size: (w, h) });
            Ok(())
        }
    }
    /// Draws one frame into the window.
    pub fn frame(&mut self, w: u32, h: u32, fade: f32, shift: f32, draw: impl FnOnce(&Gfx) -> Vec<(Rect, f32)>) -> Result<()> {
        if w < 8 || h < 8 { return Ok(()); }
        unsafe {
            let win = self.win.as_mut().ok_or_else(Error::empty)?;
            if win.size != (w, h) {
                self.dc.SetTarget(None);
                win.swap.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
                win.content.SetSize(Vector2 { X: w as f32, Y: h as f32 })?;
                win.size = (w, h);
            }
            let back: IDXGISurface = win.swap.GetBuffer(0)?;
            let p = self.props(D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW);
            let bmp = self.dc.CreateBitmapFromDxgiSurface(&back, Some(&p))?;
            self.dc.SetTarget(&bmp);
            self.dc.BeginDraw();
            self.dc.Clear(None);
            let islands = draw(self);
            let r = self.dc.EndDraw(None, None);
            self.dc.SetTarget(None);
            r?;
            self.glass(&islands, fade, shift)?;
            self.win.as_ref().unwrap().swap.Present(1, DXGI_PRESENT(0)).ok()
        }
    }
    fn glass(&mut self, islands: &[(Rect, f32)], fade: f32, shift: f32) -> Result<()> {
        let s = self.scale;
        let w = self.win.as_mut().unwrap();
        while w.pieces.len() < islands.len() {
            let v = w.compositor.CreateSpriteVisual()?;
            v.SetBrush(&w.compositor.CreateHostBackdropBrush()?)?;
            let g = w.compositor.CreateRoundedRectangleGeometry()?;
            v.SetClip(&w.compositor.CreateGeometricClipWithGeometry(&g)?)?;
            w.glass.Children()?.InsertAtTop(&v)?;
            w.pieces.push((v, g, Rect::default(), -1.0));
        }
        for (i, (v, g, was, wr)) in w.pieces.iter_mut().enumerate() {
            let (r, rad) = islands.get(i).copied().unwrap_or_default();
            if *was == r && *wr == rad { continue; }
            (*was, *wr) = (r, rad);
            v.SetIsVisible(r.w > 0.0)?;
            v.SetOffset(Vector3 { X: r.x * s, Y: r.y * s, Z: 0.0 })?;
            let size = Vector2 { X: r.w * s, Y: r.h * s };
            v.SetSize(size)?;
            g.SetSize(size)?;
            g.SetCornerRadius(Vector2 { X: rad * s, Y: rad * s })?;
        }
        w.root.SetOffset(Vector3 { X: 0.0, Y: shift.round(), Z: 0.0 })?;
        w.root.SetOpacity(fade.clamp(0.0, 1.0))
    }
    fn props(&self, o: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
        D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0 * self.scale, dpiY: 96.0 * self.scale, bitmapOptions: o, ..Default::default() }
    }
    /// Draws into memory instead, over a picture standing in for the desktop. Used for checks.
    pub fn still(&mut self, w: u32, h: u32, desk: &Pixels, draw: impl FnOnce(&Gfx) -> Vec<(Rect, f32)>) -> Result<Pixels> {
        unsafe {
            let size = D2D_SIZE_U { width: w, height: h };
            let back = self.dc.CreateBitmap(size, None, 0, &self.props(D2D1_BITMAP_OPTIONS_TARGET))?;
            let front = self.dc.CreateBitmap(size, None, 0, &self.props(D2D1_BITMAP_OPTIONS_TARGET))?;
            let wall = self.bitmap(desk)?;
            self.dc.SetTarget(&front);
            self.dc.BeginDraw();
            self.dc.Clear(None);
            let islands = draw(self);
            self.dc.EndDraw(None, None)?;
            let blur = self.dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
            blur.SetInput(0, &wall, true);
            blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &28f32.to_le_bytes())?;
            blur.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &1u32.to_le_bytes())?;
            let full = rect(0.0, 0.0, w as f32 / self.scale, h as f32 / self.scale);
            self.dc.SetTarget(&back);
            self.dc.BeginDraw();
            self.dc.DrawBitmap(&wall, Some(&full.d2d()), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            for (r, _) in islands {
                self.dc.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                self.dc.DrawImage(&blur.GetOutput()?, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                self.dc.PopAxisAlignedClip();
            }
            self.dc.DrawBitmap(&front, Some(&full.d2d()), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            self.dc.EndDraw(None, None)?;
            self.dc.SetTarget(None);
            let read = self.dc.CreateBitmap(size, None, 0, &self.props(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW))?;
            read.CopyFromBitmap(None, &back, None)?;
            let m = read.Map(D2D1_MAP_OPTIONS_READ)?;
            let mut data = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize { data.extend_from_slice(std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), w as usize * 4)); }
            read.Unmap()?;
            Ok(Pixels { w, h, data })
        }
    }
    pub fn bitmap(&self, p: &Pixels) -> Result<ID2D1Bitmap1> {
        unsafe { self.dc.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(p.data.as_ptr() as _), p.w * 4, &self.props(D2D1_BITMAP_OPTIONS_NONE)) }
    }
    pub fn trim(&self) {
        self.layouts.borrow_mut().clear();
        unsafe { self.d2d.ClearResources(0) }
    }

    fn ink(&self, c: Col) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&c.d2d()) }
        &self.brush
    }
    pub fn fill(&self, r: Rect, rad: f32, c: Col) {
        let b = self.ink(c);
        unsafe {
            if rad <= 0.0 { self.dc.FillRectangle(&r.d2d(), b) } else {
                let k = rad.min(r.w / 2.0).min(r.h / 2.0);
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: k, radiusY: k }, b)
            }
        }
    }
    pub fn line(&self, r: Rect, rad: f32, c: Col) {
        let half = 0.5 / self.scale;
        let k = (rad - half).min(r.w / 2.0).min(r.h / 2.0).max(0.0);
        unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.pad(half, half).d2d(), radiusX: k, radiusY: k }, self.ink(c), half * 2.0, None) }
    }
    pub fn clip<T>(&self, r: Rect, f: impl FnOnce() -> T) -> T {
        unsafe { self.dc.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
        if let Some(h) = &mut *self.heard.borrow_mut() { h.clips.push(r) }
        let v = f();
        if let Some(h) = &mut *self.heard.borrow_mut() { h.clips.pop(); }
        unsafe { self.dc.PopAxisAlignedClip() }
        v
    }
    fn layout(&self, s: &str, f: Font, w: f32) -> Option<(IDWriteTextLayout, f32)> {
        let k = key(s, f, w, false);
        if let Some(l) = self.layouts.borrow().get(&k) { return Some(l.clone()); }
        let made = unsafe {
            let u = units(s);
            let l = self.dw.CreateTextLayout(&u, &self.fonts[&f], w.max(0.0), 20.0).ok()?;
            l.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &self.dots).ok()?;
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m).ok()?;
            (l, m.widthIncludingTrailingWhitespace)
        };
        let mut c = self.layouts.borrow_mut();
        if c.len() > 3000 { c.clear(); }
        c.insert(k, made.clone());
        Some(made)
    }
    /// The name of a file. What is too long for its place keeps its ending in sight when opening it would start something.
    pub fn name(&self, s: &str, f: Font, r: Rect, side: Side, c: Col) -> f32 {
        if tide_core::kind::starts(s) { self.ends(s, f, r, side, c) } else { self.text(s, f, r, side, c) }
    }
    /// One line whose ending counts: when it is too long, what is left out is in the middle.
    pub fn ends(&self, s: &str, f: Font, r: Rect, side: Side, c: Col) -> f32 {
        if r.w <= 60.0 || self.width(s, f) <= r.w { return self.text(s, f, r, side, c); }
        let all: Vec<char> = s.chars().collect();
        let end: String = all[all.len().saturating_sub(12)..].iter().collect();
        let room = r.w - self.width(&end, f) - self.width("…", f);
        let (mut a, mut b) = (0, all.len().saturating_sub(12));
        while a < b { let m = (a + b).div_ceil(2); if self.width(&all[..m].iter().collect::<String>(), f) <= room { a = m } else { b = m - 1 } }
        self.hear(r, s);
        self.words(&(all[..a].iter().collect::<String>().trim_end().to_string() + "…" + end.trim_start()), f, r, side, c)
    }
    fn hear(&self, r: Rect, s: &str) { if let Some(h) = &mut *self.heard.borrow_mut() { if let Some(r) = h.cut(r) { h.words.push((r, s.into())) } } }
    pub fn width(&self, s: &str, f: Font) -> f32 { self.layout(s, f, 100_000.0).map_or(0.0, |l| l.1) }
    /// One line, centred top to bottom, cut with dots when it does not fit. Returns its width.
    pub fn text(&self, s: &str, f: Font, r: Rect, side: Side, c: Col) -> f32 {
        if f != Font::Glyph && !s.is_empty() && r.w >= 4.0 { self.hear(r, s) }
        self.words(s, f, r, side, c)
    }
    fn words(&self, s: &str, f: Font, r: Rect, side: Side, c: Col) -> f32 {
        if s.is_empty() || r.w < 4.0 { return 0.0; }
        let Some((l, w)) = self.layout(s, f, r.w) else { return 0.0 };
        let w = w.min(r.w);
        let x = match side { Side::Left => r.x, Side::Mid => r.x + (r.w - w) / 2.0, Side::Right => r.right() - w };
        // Whole pixels keep letters sharp.
        let snap = |v: f32| (v * self.scale).round() / self.scale;
        unsafe { self.dc.DrawTextLayout(Vector2 { X: snap(x), Y: snap(r.y + r.h / 2.0 - 10.0) }, &l, self.ink(c), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) }
        w
    }
    /// Several lines, broken between words. Returns how tall it came out.
    pub fn para(&self, s: &str, f: Font, x: f32, y: f32, w: f32, c: Col) -> f32 {
        let Some((l, h)) = self.lines(s, f, w) else { return 0.0 };
        self.hear(rect(x, y, w, h), s);
        let snap = |v: f32| (v * self.scale).round() / self.scale;
        unsafe { self.dc.DrawTextLayout(Vector2 { X: snap(x), Y: snap(y) }, &l, self.ink(c), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) }
        h
    }
    /// How tall that would be.
    pub fn tall(&self, s: &str, f: Font, w: f32) -> f32 { self.lines(s, f, w).map_or(0.0, |l| l.1) }
    fn lines(&self, s: &str, f: Font, w: f32) -> Option<(IDWriteTextLayout, f32)> {
        let k = key(s, f, w, true);
        let had = self.layouts.borrow().get(&k).cloned();
        had.or_else(|| unsafe {
            let u = units(s);
            let l = self.dw.CreateTextLayout(&u, &self.fonts[&f], w.max(1.0), 10_000.0).ok()?;
            l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP).ok()?;
            l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR).ok()?;
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m).ok()?;
            self.layouts.borrow_mut().insert(k, (l.clone(), m.height));
            Some((l, m.height))
        })
    }
    /// A line or a paragraph in several colours and weights, ready to be drawn, pointed into and marked. Keep it: making one costs.
    pub fn rich(&self, s: &str, f: Font, k: f32, w: Option<f32>, inks: &[Ink]) -> Option<Rich> {
        unsafe {
            let u = units(s);
            let l = self.dw.CreateTextLayout(&u, &self.fonts[&f], w.unwrap_or(100_000.0).max(1.0), 100_000.0).ok()?;
            l.SetWordWrapping(if w.is_some() { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP }).ok()?;
            l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR).ok()?;
            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: u.len() as u32 };
            if (k - 1.0).abs() > 0.01 { l.SetFontSize(self.fonts[&f].GetFontSize() * k, all).ok()?; }
            for i in inks {
                let r = DWRITE_TEXT_RANGE { startPosition: i.from, length: i.len };
                if let Some(c) = i.col {
                    let b = self.brushes.borrow().get(&(c.0, c.1.to_bits())).cloned();
                    let b = match b { Some(b) => b, None => { let b = self.dc.CreateSolidColorBrush(&c.d2d(), None).ok()?; self.brushes.borrow_mut().insert((c.0, c.1.to_bits()), b.clone()); b } };
                    let _ = l.SetDrawingEffect(&b, r);
                }
                if i.bold { let _ = l.SetFontWeight(DWRITE_FONT_WEIGHT_SEMI_BOLD, r); }
                if i.slant { let _ = l.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, r); }
                if i.under { let _ = l.SetUnderline(true, r); }
                if i.struck { let _ = l.SetStrikethrough(true, r); }
                if i.mono { let _ = l.SetFontFamilyName(w!("Cascadia Mono"), r); }
            }
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m).ok()?;
            Some(Rich { h: m.height, l })
        }
    }
    pub fn draw_rich(&self, r: &Rich, x: f32, y: f32, c: Col) { let snap = |v: f32| (v * self.scale).round() / self.scale; unsafe { self.dc.DrawTextLayout(Vector2 { X: snap(x), Y: snap(y) }, &r.l, self.ink(c), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) } }
    /// One line of text, `k` times its usual size.
    /// A sign turned by so many degrees around its middle.
    pub fn turned(&self, s: &str, r: Rect, deg: f32, c: Col) {
        if deg.abs() < 0.1 { self.text(s, Font::Glyph, r, Side::Mid, c); return; }
        let ((sin, cos), x, y) = (deg.to_radians().sin_cos(), r.x + r.w / 2.0, r.y + r.h / 2.0);
        unsafe { self.dc.SetTransform(&windows_numerics::Matrix3x2 { M11: cos, M12: sin, M21: -sin, M22: cos, M31: x - x * cos + y * sin, M32: y - x * sin - y * cos }) }
        self.text(s, Font::Glyph, r, Side::Mid, c);
        unsafe { self.dc.SetTransform(&windows_numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 }) }
    }
    /// Everything `f` draws, let through a little.
    pub fn faded(&self, r: Rect, k: f32, f: impl FnOnce()) {
        if k >= 0.995 { return f(); }
        let p = D2D1_LAYER_PARAMETERS1 { contentBounds: r.d2d(), maskTransform: windows_numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 }, opacity: k, ..Default::default() };
        unsafe { self.dc.PushLayer(&p, None) }
        f();
        unsafe { self.dc.PopLayer() }
    }
    pub fn scaled(&self, s: &str, f: Font, r: Rect, k: f32, c: Col) {
        if (k - 1.0).abs() < 0.01 { self.text(s, f, r, Side::Left, c); return; }
        let m = |a: f32| windows_numerics::Matrix3x2 { M11: a, M12: 0.0, M21: 0.0, M22: a, M31: r.x * (1.0 - a), M32: r.y * (1.0 - a) };
        unsafe { self.dc.SetTransform(&m(k)) }
        self.text(s, f, rect(r.x, r.y, r.w / k, r.h / k), Side::Left, c);
        unsafe { self.dc.SetTransform(&m(1.0)) }
    }
    /// Fitted inside `r`, corners rounded, never enlarged past its own size unless `grow`.
    pub fn picture(&self, b: &ID2D1Bitmap1, r: Rect, rad: f32, grow: bool, fill: bool, alpha: f32) -> Rect {
        unsafe {
            let px = b.GetPixelSize();
            let (w, h) = (px.width as f32 / self.scale, px.height as f32 / self.scale);
            if w < 1.0 / self.scale || h < 1.0 / self.scale { return r; }
            let k = if fill { (r.w / w).max(r.h / h) } else { (r.w / w).min(r.h / h) };
            let k = if grow || fill { k } else { k.min(1.0) };
            let full = rect(r.x + (r.w - w * k) / 2.0, r.y + (r.h - h * k) / 2.0, w * k, h * k);
            let seen = if fill { r } else { full };
            if rad > 0.0 {
                let m = windows_numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: full.x, M32: full.y };
                let bp = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
                let p = D2D1_BRUSH_PROPERTIES { opacity: alpha, transform: m };
                if let Ok(br) = self.dc.CreateBitmapBrush(b, Some(&bp), Some(&p)) {
                    self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: seen.d2d(), radiusX: rad, radiusY: rad }, &br);
                }
            } else {
                self.dc.DrawBitmap(b, Some(&full.d2d()), alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            }
            seen
        }
    }
}
/// One stretch of a `Rich` text, counted in UTF-16 units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ink { pub from: u32, pub len: u32, pub col: Option<Col>, pub bold: bool, pub slant: bool, pub under: bool, pub struck: bool, pub mono: bool }
pub struct Rich { l: IDWriteTextLayout, pub h: f32 }
impl Rich {
    /// The place in the text nearest to this point.
    pub fn at(&self, x: f32, y: f32) -> u32 { unsafe { let (mut trail, mut within) = (Default::default(), Default::default()); let mut m = DWRITE_HIT_TEST_METRICS::default(); if self.l.HitTestPoint(x, y, &mut trail, &mut within, &mut m).is_err() { return 0; } m.textPosition + if trail.as_bool() { m.length } else { 0 } } }
    /// What to paint behind this stretch of it.
    pub fn marks(&self, from: u32, len: u32) -> Vec<Rect> {
        unsafe {
            let mut v = vec![DWRITE_HIT_TEST_METRICS::default(); 64];
            let mut n = 0;
            if len == 0 || self.l.HitTestTextRange(from, len, 0.0, 0.0, Some(&mut v), &mut n).is_err() { return vec![]; }
            v.into_iter().take(n as usize).map(|m| rect(m.left, m.top, m.width, m.height)).collect()
        }
    }
}
fn faces(dw: &IDWriteFactory, own: &str) -> Result<HashMap<Font, IDWriteTextFormat>> {
    let mut fonts = HashMap::new();
    let own: Vec<u16> = own.encode_utf16().chain([0]).collect();
    for (f, face, size, weight) in [
        (Font::Text, w!("Segoe UI Variable Text"), 14.5, DWRITE_FONT_WEIGHT_NORMAL),
        (Font::Strong, w!("Segoe UI Variable Text"), 14.5, DWRITE_FONT_WEIGHT_SEMI_BOLD),
        (Font::Title, w!("Segoe UI Variable Display"), 21.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
        (Font::Small, w!("Segoe UI Variable Text"), 13.0, DWRITE_FONT_WEIGHT_NORMAL),
        (Font::Glyph, w!("Segoe Fluent Icons"), 15.0, DWRITE_FONT_WEIGHT_NORMAL),
        (Font::Mono, w!("Cascadia Mono"), 12.5, DWRITE_FONT_WEIGHT_NORMAL),
    ] {
        // Signs and the inside of files keep their own fonts.
        let face = if own.len() > 1 && !matches!(f, Font::Glyph | Font::Mono) { PCWSTR(own.as_ptr()) } else { face };
        unsafe {
            let t = dw.CreateTextFormat(face, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))?;
            t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fonts.insert(f, t);
        }
    }
    Ok(fonts)
}
/// A value that moves like something with weight.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spring { pub x: f32, pub v: f32, pub to: f32, from: f32, goal: f32, t: f32 }
impl Spring {
    pub fn at(x: f32) -> Spring { Spring { x, v: 0.0, to: x, from: x, goal: x, t: 0.0 }
    }
    pub fn between(x: f32, to: f32) -> Spring { Spring { x, v: 0.0, to, from: x, goal: x, t: 0.0 } }
    /// `time`: roughly how long it takes. `damp`: 1 settles without a bounce, less overshoots.
    pub fn step(&mut self, dt: f32, time: f32, damp: f32) -> bool {
        if time <= 0.0 { *self = Spring::at(self.to); return false; }
        if damp <= 0.0 {
            // Heavy: slow to start, firm to land, never past the end.
            if self.goal != self.to { (self.from, self.goal, self.t) = (self.x, self.to, 0.0); }
            if self.x == self.to { return false; }
            self.t = (self.t + dt / time).min(1.0);
            let k = if self.t < 0.5 { 4.0 * self.t.powi(3) } else { 1.0 - (2.0 - 2.0 * self.t).powi(3) / 2.0 };
            self.x = self.from + (self.to - self.from) * k;
            if self.t >= 1.0 { *self = Spring::at(self.to); return false; }
            return true;
        }
        let w = 6.283 / time;
        let n = (dt / 0.004).ceil().max(1.0);
        for _ in 0..n as i32 {
            let d = dt / n;
            self.v += (w * w * (self.to - self.x) - 2.0 * damp * w * self.v) * d;
            self.x += self.v * d;
        }
        if (self.x - self.to).abs() < 0.002 && self.v.abs() < 0.02 { *self = Spring::at(self.to); return false; }
        true
    }
}
