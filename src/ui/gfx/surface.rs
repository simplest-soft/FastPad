//! Surfaces: the GDI bitmap (default) and the Direct2D window target.

use super::{Color, RectF};
use super::{
    dw::Dw,
    layout::CLR_INVALID,
    renderer::{DrawCtx, Renderer, Target, gdi_fill},
};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::*;
use windows::core::*;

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

impl GdiSurface {
    /// Creates the bitmap (with rendering parameters for the window's monitor), or resizes it.
    fn begin(&mut self, dw: &mut Dw, hwnd: HWND, w: u32, h: u32, scale: f32) -> Result<()> {
        match &self.rt {
            Some(rt) if self.w != w || self.h != h => unsafe { rt.Resize(w, h)? },
            Some(_) => {}
            None => {
                let rt = unsafe { dw.gdi()?.CreateBitmapRenderTarget(None, w, h)? };
                let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
                let params = unsafe { dw.factory.CreateMonitorRenderingParams(mon).or_else(|_| dw.factory.CreateRenderingParams())? };
                self.rt = Some(rt);
                self.params = Some(params);
            }
        }
        (self.w, self.h) = (w, h);
        let rt = self.rt.as_ref().expect("the bitmap was just made");
        unsafe { rt.SetPixelsPerDip(scale) }
    }
}

impl D2dSurface {
    /// Creates the window target (with its brush), or resizes it, and starts drawing.
    fn begin(&mut self, hwnd: HWND, w: u32, h: u32, scale: f32) -> Result<()> {
        let size = D2D_SIZE_U { width: w, height: h };
        match &self.rt {
            Some(rt) if self.size != (w, h) => unsafe { rt.Resize(&size)? },
            Some(_) => {}
            None => {
                let props = D2D1_RENDER_TARGET_PROPERTIES { dpiX: 96.0 * scale, dpiY: 96.0 * scale, ..Default::default() };
                let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd, pixelSize: size, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
                let rt = unsafe { self.factory.CreateHwndRenderTarget(&props, &hp)? };
                self.brush = Some(unsafe { rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, None)? });
                self.rt = Some(rt);
            }
        }
        self.size = (w, h);
        let rt = self.rt.as_ref().expect("the target was just made");
        unsafe {
            rt.SetDpi(96.0 * scale, 96.0 * scale);
            rt.BeginDraw();
        }
        Ok(())
    }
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
            SurfaceKind::Gdi(g) => g.begin(dw, hwnd, w, h, scale)?,
            SurfaceKind::D2d(d) => d.begin(hwnd, w, h, scale)?,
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
