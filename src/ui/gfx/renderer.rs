//! The text renderer: glyph runs, underlines and strike-throughs drawn with palette colours.

use super::{Color, RectF};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::*;
use windows::core::*;

pub(super) enum Target {
    Gdi { rt: IDWriteBitmapRenderTarget, params: IDWriteRenderingParams, hdc: HDC, scale: f32 },
    D2d { rt: ID2D1RenderTarget, brush: ID2D1SolidColorBrush },
}

pub(super) struct DrawCtx<'a> {
    pub(super) target: Target,
    pub(super) default: Color,
    pub(super) palette: &'a [Color],
    pub(super) effects: &'a [IUnknown],
    pub(super) factory2: Option<IDWriteFactory2>,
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

pub(super) fn gdi_fill(hdc: HDC, r: RectF, c: Color, scale: f32) {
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
pub(super) struct Renderer;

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

    // Required by IDWriteTextRenderer, but DirectWrite calls it only for inline objects, which
    // Lightpad's layouts never contain.
    #[cfg_attr(coverage_nightly, coverage(off))]
    fn DrawInlineObject(&self, _ctx: *const core::ffi::c_void, _x: f32, _y: f32, _o: Ref<IDWriteInlineObject>, _s: BOOL, _r: BOOL, _e: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
}
