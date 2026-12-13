//! Drawing surface. Default: DirectWrite renders glyphs into a GDI DIB through
//! `IDWriteBitmapRenderTarget`, rectangles are filled with GDI, and the frame is blitted to the
//! window (no Direct3D device: fast startup, low memory). Opt-in: a Direct2D HWND render target.
//! All coordinates are DIPs.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::*;
use windows::core::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

pub const fn rgb(v: u32) -> Color {
    Color { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8 }
}

impl Color {
    pub fn colorref(self) -> COLORREF {
        COLORREF(self.r as u32 | ((self.g as u32) << 8) | ((self.b as u32) << 16))
    }
    pub fn from_colorref(c: u32) -> Color {
        Color { r: c as u8, g: (c >> 8) as u8, b: (c >> 16) as u8 }
    }
    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.r as f32 / 255.0, g: self.g as f32 / 255.0, b: self.b as f32 / 255.0, a: 1.0 }
    }
    /// Linear blend: `t` = 0 gives self, 1 gives `o`.
    pub fn mix(self, o: Color, t: f32) -> Color {
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Color { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b) }
    }
}

/// Relative luminance (WCAG 2.2), from 0 (black) to 1 (white).
pub fn luminance(c: Color) -> f64 {
    let lin = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// Contrast ratio (WCAG 2.2) between two colours, from 1 to 21.
pub fn contrast_ratio(a: Color, b: Color) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct RectF {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl RectF {
    pub const fn new(l: f32, t: f32, r: f32, b: f32) -> RectF {
        RectF { l, t, r, b }
    }
    pub fn xywh(x: f32, y: f32, w: f32, h: f32) -> RectF {
        RectF { l: x, t: y, r: x + w, b: y + h }
    }
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.b - self.t
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
    pub fn is_empty(&self) -> bool {
        self.r <= self.l || self.b <= self.t
    }
}

// ------------------------------------------------------------------ drawing effects

/// A drawing effect carrying a palette index (resolved to a colour at draw time, so a theme
/// change needs no relayout).
#[interface("383aa5df-f36c-4fef-89ac-8fd292ceb576")]
pub unsafe trait IPaletteEffect: IUnknown {
    fn index(&self) -> u32;
}

#[implement(IPaletteEffect)]
struct PaletteEffect(u32);

impl IPaletteEffect_Impl for PaletteEffect_Impl {
    unsafe fn index(&self) -> u32 {
        self.0
    }
}

/// Number of palette slots available for effects (syntax tokens plus UI colours).
pub const PALETTE_SLOTS: usize = 32;

/// DirectWrite factory and shared resources.
pub struct Dw {
    pub factory: IDWriteFactory,
    factory2: Option<IDWriteFactory2>,
    gdi: Option<IDWriteGdiInterop>,
    effects: Vec<IUnknown>,
}

impl Dw {
    pub fn new() -> Result<Dw> {
        let factory: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let factory2 = factory.cast::<IDWriteFactory2>().ok();
        let effects = (0..PALETTE_SLOTS as u32).map(|i| IPaletteEffect::from(PaletteEffect(i)).cast::<IUnknown>().unwrap()).collect();
        Ok(Dw { factory, factory2, gdi: None, effects })
    }

    pub fn effect(&self, slot: usize) -> &IUnknown {
        &self.effects[slot.min(PALETTE_SLOTS - 1)]
    }

    fn gdi(&mut self) -> Result<IDWriteGdiInterop> {
        if self.gdi.is_none() {
            self.gdi = Some(unsafe { self.factory.GetGdiInterop()? });
        }
        Ok(self.gdi.clone().unwrap())
    }

    /// Creates a text format; falls back to `fallback` when `family` is not installed.
    pub fn text_format(&self, family: &str, fallback: &str, size: f32, bold: bool, italic: bool) -> Result<IDWriteTextFormat> {
        let fam = if self.font_exists(family) { family } else { fallback };
        let f = HSTRING::from(fam);
        let fmt = unsafe {
            self.factory.CreateTextFormat(
                &f,
                None,
                if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
                if italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL },
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?
        };
        unsafe {
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        }
        Ok(fmt)
    }

    pub fn font_exists(&self, family: &str) -> bool {
        unsafe {
            let mut coll = None;
            if self.factory.GetSystemFontCollection(&mut coll, false).is_err() {
                return false;
            }
            let Some(coll) = coll else { return false };
            let mut idx = 0u32;
            let mut exists = BOOL(0);
            let name = HSTRING::from(family);
            coll.FindFamilyName(&name, &mut idx, &mut exists).is_ok() && exists.as_bool()
        }
    }

    pub fn layout(&self, text: &[u16], fmt: &IDWriteTextFormat, max_w: f32, max_h: f32) -> Result<IDWriteTextLayout> {
        unsafe { self.factory.CreateTextLayout(text, fmt, max_w.max(0.0), max_h.max(0.0)) }
    }

    pub fn layout_str(&self, text: &str, fmt: &IDWriteTextFormat, max_w: f32, max_h: f32) -> Result<IDWriteTextLayout> {
        let w: Vec<u16> = text.encode_utf16().collect();
        self.layout(&w, fmt, max_w, max_h)
    }

    /// Advance width and line height of a format (measured on "M").
    pub fn measure(&self, fmt: &IDWriteTextFormat) -> (f32, f32, f32) {
        let Ok(l) = self.layout_str("MMMMMMMMMM", fmt, 10000.0, 1000.0) else { return (8.0, 16.0, 12.0) };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        let mut lm = [DWRITE_LINE_METRICS::default(); 1];
        let mut n = 0;
        unsafe {
            let _ = l.GetLineMetrics(Some(&mut lm), &mut n);
        }
        (m.widthIncludingTrailingWhitespace / 10.0, m.height.max(1.0), lm[0].baseline)
    }
}

// ------------------------------------------------------------------ text renderer

enum Target {
    Gdi { rt: IDWriteBitmapRenderTarget, params: IDWriteRenderingParams, hdc: HDC, scale: f32 },
    D2d { rt: ID2D1RenderTarget, brush: ID2D1SolidColorBrush },
}

struct DrawCtx<'a> {
    target: Target,
    default: Color,
    palette: &'a [Color],
    effects: &'a [IUnknown],
    factory2: Option<IDWriteFactory2>,
}

impl DrawCtx<'_> {
    fn color_for(&self, effect: Option<&IUnknown>) -> Color {
        if let Some(e) = effect {
            let raw = e.as_raw();
            if let Some(i) = self.effects.iter().position(|x| x.as_raw() == raw) {
                return self.palette.get(i).copied().unwrap_or(self.default);
            }
        }
        self.default
    }

    unsafe fn draw_run(&self, x: f32, y: f32, mode: DWRITE_MEASURING_MODE, run: *const DWRITE_GLYPH_RUN, color: Color) -> Result<()> {
        unsafe {
            match &self.target {
                Target::Gdi { rt, params, .. } => rt.DrawGlyphRun(x, y, mode, run, params, color.colorref(), None),
                Target::D2d { rt, brush } => {
                    brush.SetColor(&color.d2d());
                    rt.DrawGlyphRun(windows_numerics::Vector2 { X: x, Y: y }, run, brush, mode);
                    Ok(())
                }
            }
        }
    }

    fn fill(&self, r: RectF, c: Color) {
        unsafe {
            match &self.target {
                Target::Gdi { hdc, scale, .. } => gdi_fill(*hdc, r, c, *scale),
                Target::D2d { rt, brush } => {
                    brush.SetColor(&c.d2d());
                    rt.FillRectangle(&D2D_RECT_F { left: r.l, top: r.t, right: r.r, bottom: r.b }, brush);
                }
            }
        }
    }
}

fn gdi_fill(hdc: HDC, r: RectF, c: Color, scale: f32) {
    let rc = RECT { left: (r.l * scale).round() as i32, top: (r.t * scale).round() as i32, right: (r.r * scale).round() as i32, bottom: (r.b * scale).round() as i32 };
    if rc.right <= rc.left || rc.bottom <= rc.top {
        return;
    }
    unsafe {
        SetDCBrushColor(hdc, c.colorref());
        FillRect(hdc, &rc, HBRUSH(GetStockObject(DC_BRUSH).0));
    }
}

#[implement(IDWriteTextRenderer)]
struct Renderer;

const DWRITE_E_NOCOLOR: HRESULT = HRESULT(0x8898_500Cu32 as i32);

impl IDWritePixelSnapping_Impl for Renderer_Impl {
    fn IsPixelSnappingDisabled(&self, _ctx: *const core::ffi::c_void) -> Result<BOOL> {
        Ok(BOOL(0))
    }
    fn GetCurrentTransform(&self, ctx: *const core::ffi::c_void, transform: *mut DWRITE_MATRIX) -> Result<()> {
        let c = unsafe { &*(ctx as *const DrawCtx) };
        let s = match &c.target {
            Target::Gdi { scale, .. } => *scale,
            Target::D2d { rt, .. } => {
                let (mut x, mut y) = (96.0, 96.0);
                unsafe { rt.GetDpi(&mut x, &mut y) };
                x / 96.0
            }
        };
        unsafe { *transform = DWRITE_MATRIX { m11: s, m12: 0.0, m21: 0.0, m22: s, dx: 0.0, dy: 0.0 } };
        Ok(())
    }
    fn GetPixelsPerDip(&self, ctx: *const core::ffi::c_void) -> Result<f32> {
        let c = unsafe { &*(ctx as *const DrawCtx) };
        Ok(match &c.target {
            Target::Gdi { scale, .. } => *scale,
            Target::D2d { rt, .. } => {
                let (mut x, mut y) = (96.0, 96.0);
                unsafe { rt.GetDpi(&mut x, &mut y) };
                x / 96.0
            }
        })
    }
}

impl IDWriteTextRenderer_Impl for Renderer_Impl {
    fn DrawGlyphRun(
        &self,
        ctx: *const core::ffi::c_void,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        desc: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        let c = unsafe { &*(ctx as *const DrawCtx) };
        let color = c.color_for(effect.as_ref());
        // Colour fonts (emoji): draw each colour layer.
        let is_color = unsafe { (*run).fontFace.as_ref() }.and_then(|f| f.cast::<IDWriteFontFace2>().ok()).is_some_and(|f| unsafe { f.IsColorFont().as_bool() });
        if is_color && let Some(f2) = &c.factory2 {
            match unsafe { f2.TranslateColorGlyphRun(x, y, run, Some(desc), mode, None, 0) } {
                Ok(en) => {
                    loop {
                        if !unsafe { en.MoveNext() }.is_ok_and(|b| b.as_bool()) {
                            break;
                        }
                        let Ok(cr) = (unsafe { en.GetCurrentRun() }) else { break };
                        let cr = unsafe { &*cr };
                        let col = if cr.paletteIndex == 0xFFFF {
                            color
                        } else {
                            Color { r: (cr.runColor.r * 255.0) as u8, g: (cr.runColor.g * 255.0) as u8, b: (cr.runColor.b * 255.0) as u8 }
                        };
                        unsafe { c.draw_run(cr.baselineOriginX, cr.baselineOriginY, mode, &cr.glyphRun, col)? };
                    }
                    return Ok(());
                }
                Err(e) if e.code() == DWRITE_E_NOCOLOR => {}
                Err(_) => {}
            }
        }
        unsafe { c.draw_run(x, y, mode, run, color) }
    }

    fn DrawUnderline(&self, ctx: *const core::ffi::c_void, x: f32, y: f32, u: *const DWRITE_UNDERLINE, effect: Ref<IUnknown>) -> Result<()> {
        let c = unsafe { &*(ctx as *const DrawCtx) };
        let u = unsafe { &*u };
        let t = u.thickness.max(1.0);
        c.fill(RectF::xywh(x, y + u.offset, u.width, t), c.color_for(effect.as_ref()));
        Ok(())
    }

    fn DrawStrikethrough(&self, ctx: *const core::ffi::c_void, x: f32, y: f32, s: *const DWRITE_STRIKETHROUGH, effect: Ref<IUnknown>) -> Result<()> {
        let c = unsafe { &*(ctx as *const DrawCtx) };
        let s = unsafe { &*s };
        let t = s.thickness.max(1.0);
        c.fill(RectF::xywh(x, y + s.offset, s.width, t), c.color_for(effect.as_ref()));
        Ok(())
    }

    fn DrawInlineObject(&self, _ctx: *const core::ffi::c_void, _x: f32, _y: f32, _o: Ref<IDWriteInlineObject>, _s: BOOL, _r: BOOL, _e: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
}

// ------------------------------------------------------------------ surfaces

pub struct GdiSurface {
    rt: Option<IDWriteBitmapRenderTarget>,
    params: Option<IDWriteRenderingParams>,
    w: u32,
    h: u32,
}

pub struct D2dSurface {
    factory: ID2D1Factory,
    rt: Option<ID2D1HwndRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    size: (u32, u32),
}

pub enum SurfaceKind {
    Gdi(GdiSurface),
    D2d(D2dSurface),
}

pub struct Surface {
    pub kind: SurfaceKind,
    pub scale: f32,
    renderer: IDWriteTextRenderer,
    drawing: bool,
}

impl Surface {
    pub fn new_gdi() -> Surface {
        Surface { kind: SurfaceKind::Gdi(GdiSurface { rt: None, params: None, w: 0, h: 0 }), scale: 1.0, renderer: Renderer.into(), drawing: false }
    }

    pub fn new_d2d() -> Result<Surface> {
        let factory: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        Ok(Surface { kind: SurfaceKind::D2d(D2dSurface { factory, rt: None, brush: None, size: (0, 0) }), scale: 1.0, renderer: Renderer.into(), drawing: false })
    }

    pub fn is_d2d(&self) -> bool {
        matches!(self.kind, SurfaceKind::D2d(_))
    }

    /// Prepares a frame of `w` x `h` pixels.
    pub fn begin(&mut self, dw: &mut Dw, hwnd: HWND, w: u32, h: u32, scale: f32) -> Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        self.scale = scale;
        match &mut self.kind {
            SurfaceKind::Gdi(g) => {
                if let Some(rt) = &g.rt {
                    if g.w != w || g.h != h {
                        unsafe { rt.Resize(w, h)? };
                        g.w = w;
                        g.h = h;
                    }
                } else {
                    let gdi = dw.gdi()?;
                    let rt = unsafe { gdi.CreateBitmapRenderTarget(None, w, h)? };
                    let mon = unsafe { windows::Win32::Graphics::Gdi::MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
                    let params = unsafe { dw.factory.CreateMonitorRenderingParams(mon).or_else(|_| dw.factory.CreateRenderingParams())? };
                    g.rt = Some(rt);
                    g.params = Some(params);
                    g.w = w;
                    g.h = h;
                }
                unsafe { g.rt.as_ref().unwrap().SetPixelsPerDip(scale)? };
            }
            SurfaceKind::D2d(d) => {
                if let Some(rt) = &d.rt {
                    if d.size != (w, h) {
                        unsafe { rt.Resize(&D2D_SIZE_U { width: w, height: h })? };
                        d.size = (w, h);
                    }
                } else {
                    let props = D2D1_RENDER_TARGET_PROPERTIES { dpiX: 96.0 * scale, dpiY: 96.0 * scale, ..Default::default() };
                    let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd, pixelSize: D2D_SIZE_U { width: w, height: h }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
                    let rt = unsafe { d.factory.CreateHwndRenderTarget(&props, &hp)? };
                    let brush = unsafe { rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, None)? };
                    d.rt = Some(rt);
                    d.brush = Some(brush);
                    d.size = (w, h);
                }
                let rt = d.rt.as_ref().unwrap();
                unsafe {
                    rt.SetDpi(96.0 * scale, 96.0 * scale);
                    rt.BeginDraw();
                }
            }
        }
        self.drawing = true;
        Ok(())
    }

    /// Finishes the frame. For Direct2D a lost device drops the target (recreated next frame).
    pub fn end(&mut self) -> Result<()> {
        self.drawing = false;
        if let SurfaceKind::D2d(d) = &mut self.kind
            && let Some(rt) = &d.rt
        {
            let r = unsafe { rt.EndDraw(None, None) };
            if let Err(e) = r {
                d.rt = None;
                d.brush = None;
                if e.code() != D2DERR_RECREATE_TARGET {
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    /// Memory DC holding the last GDI frame.
    pub fn memory_dc(&self) -> Option<HDC> {
        match &self.kind {
            SurfaceKind::Gdi(g) => g.rt.as_ref().map(|rt| unsafe { rt.GetMemoryDC() }),
            _ => None,
        }
    }

    /// Pixel size of the GDI frame.
    pub fn frame_size(&self) -> (u32, u32) {
        match &self.kind {
            SurfaceKind::Gdi(g) => (g.w, g.h),
            SurfaceKind::D2d(d) => d.size,
        }
    }

    pub fn fill(&mut self, r: RectF, c: Color) {
        match &self.kind {
            SurfaceKind::Gdi(g) => {
                if let Some(rt) = &g.rt {
                    gdi_fill(unsafe { rt.GetMemoryDC() }, r, c, self.scale);
                }
            }
            SurfaceKind::D2d(d) => {
                if let (Some(rt), Some(b)) = (&d.rt, &d.brush) {
                    unsafe {
                        b.SetColor(&c.d2d());
                        rt.FillRectangle(&D2D_RECT_F { left: r.l, top: r.t, right: r.r, bottom: r.b }, b);
                    }
                }
            }
        }
    }

    /// Restricts drawing to `r` until `pop_clip`.
    pub fn push_clip(&mut self, r: RectF) {
        match &self.kind {
            SurfaceKind::Gdi(g) => {
                if let Some(rt) = &g.rt {
                    let s = self.scale;
                    unsafe {
                        let hdc = rt.GetMemoryDC();
                        let rgn = CreateRectRgn((r.l * s).round() as i32, (r.t * s).round() as i32, (r.r * s).round() as i32, (r.b * s).round() as i32);
                        SelectClipRgn(hdc, Some(rgn));
                        let _ = DeleteObject(rgn.into());
                    }
                }
            }
            SurfaceKind::D2d(d) => {
                if let Some(rt) = &d.rt {
                    unsafe { rt.PushAxisAlignedClip(&D2D_RECT_F { left: r.l, top: r.t, right: r.r, bottom: r.b }, D2D1_ANTIALIAS_MODE_ALIASED) };
                }
            }
        }
    }

    pub fn pop_clip(&mut self) {
        match &self.kind {
            SurfaceKind::Gdi(g) => {
                if let Some(rt) = &g.rt {
                    unsafe { SelectClipRgn(rt.GetMemoryDC(), None) };
                }
            }
            SurfaceKind::D2d(d) => {
                if let Some(rt) = &d.rt {
                    unsafe { rt.PopAxisAlignedClip() };
                }
            }
        }
    }

    /// Draws a text layout at (x, y); effects index into `palette`.
    pub fn draw_layout(&mut self, dw: &Dw, layout: &IDWriteTextLayout, x: f32, y: f32, default: Color, palette: &[Color]) {
        let target = match &self.kind {
            SurfaceKind::Gdi(g) => match (&g.rt, &g.params) {
                (Some(rt), Some(p)) => Target::Gdi { rt: rt.clone(), params: p.clone(), hdc: unsafe { rt.GetMemoryDC() }, scale: self.scale },
                _ => return,
            },
            SurfaceKind::D2d(d) => match (&d.rt, &d.brush) {
                (Some(rt), Some(b)) => Target::D2d { rt: rt.cast().unwrap(), brush: b.clone() },
                _ => return,
            },
        };
        let ctx = DrawCtx { target, default, palette, effects: &dw.effects, factory2: dw.factory2.clone() };
        unsafe {
            let _ = layout.Draw(Some(&ctx as *const DrawCtx as *const core::ffi::c_void), &self.renderer, x, y);
        }
    }

    /// Copies the GDI frame (or part of it, in pixels) to a window DC.
    pub fn present(&self, hdc: HDC, rc: &RECT) {
        if let Some(mdc) = self.memory_dc() {
            unsafe {
                let _ = BitBlt(hdc, rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top, Some(mdc), rc.left, rc.top, SRCCOPY);
            }
        }
    }

    /// Reads a pixel of the GDI frame (tests).
    pub fn pixel(&self, x: i32, y: i32) -> Option<Color> {
        let mdc = self.memory_dc()?;
        let c = unsafe { GetPixel(mdc, x, y) };
        if c.0 == CLR_INVALID { None } else { Some(Color::from_colorref(c.0)) }
    }
}

const CLR_INVALID: u32 = 0xFFFF_FFFF;

/// Layout helpers.
pub fn layout_metrics(l: &IDWriteTextLayout) -> DWRITE_TEXT_METRICS {
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe {
        let _ = l.GetMetrics(&mut m);
    }
    m
}

/// Caret position (x, y, height) of UTF-16 position `pos` within a layout.
pub fn hit_position(l: &IDWriteTextLayout, pos: u32, trailing: bool) -> (f32, f32, f32) {
    let (mut x, mut y) = (0.0, 0.0);
    let mut m = DWRITE_HIT_TEST_METRICS::default();
    unsafe {
        let _ = l.HitTestTextPosition(pos, trailing, &mut x, &mut y, &mut m);
    }
    (x, m.top, m.height)
}

/// UTF-16 position at (x, y) within a layout (rounded to the nearest caret stop).
pub fn hit_point(l: &IDWriteTextLayout, x: f32, y: f32) -> (u32, bool) {
    let mut trailing = BOOL(0);
    let mut inside = BOOL(0);
    let mut m = DWRITE_HIT_TEST_METRICS::default();
    unsafe {
        let _ = l.HitTestPoint(x, y, &mut trailing, &mut inside, &mut m);
    }
    let pos = if trailing.as_bool() { m.textPosition + m.length } else { m.textPosition };
    (pos, inside.as_bool())
}

/// Rectangles covering UTF-16 range [start, start+len) of a layout.
pub fn range_rects(l: &IDWriteTextLayout, start: u32, len: u32) -> Vec<RectF> {
    let mut buf = vec![DWRITE_HIT_TEST_METRICS::default(); 8];
    let mut n = 0u32;
    let mut r = unsafe { l.HitTestTextRange(start, len, 0.0, 0.0, Some(&mut buf), &mut n) };
    if r.is_err() && n as usize > buf.len() {
        buf.resize(n as usize, DWRITE_HIT_TEST_METRICS::default());
        r = unsafe { l.HitTestTextRange(start, len, 0.0, 0.0, Some(&mut buf), &mut n) };
    }
    if r.is_err() {
        return Vec::new();
    }
    buf[..n as usize].iter().map(|m| RectF::xywh(m.left, m.top, m.width, m.height)).collect()
}

/// Line count of a layout (wrapped rows).
pub fn line_count(l: &IDWriteTextLayout) -> u32 {
    let mut n = 0u32;
    unsafe {
        let _ = l.GetLineMetrics(None, &mut n);
    }
    n.max(1)
}

pub fn set_effect(dw: &Dw, l: &IDWriteTextLayout, slot: usize, start: u32, len: u32) {
    unsafe {
        let _ = l.SetDrawingEffect(dw.effect(slot), DWRITE_TEXT_RANGE { startPosition: start, length: len });
    }
}
