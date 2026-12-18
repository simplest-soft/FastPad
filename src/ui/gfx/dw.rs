//! DirectWrite: the factory, text formats and layouts, and palette-slot drawing effects.

use windows::Win32::Graphics::DirectWrite::*;
use windows::core::*;

/// A drawing effect standing for a palette slot: one object per slot, recognised by identity
/// (`Dw::effect`) and resolved to a colour at draw time, so a theme change needs no relayout.
#[interface("383aa5df-f36c-4fef-89ac-8fd292ceb576")]
pub unsafe trait IPaletteEffect: IUnknown {}

#[implement(IPaletteEffect)]
struct PaletteEffect;

impl IPaletteEffect_Impl for PaletteEffect_Impl {}

/// Number of palette slots available for effects (syntax tokens plus UI colours).
pub const PALETTE_SLOTS: usize = 32;

/// DirectWrite factory and shared resources.
pub struct Dw {
    pub factory: IDWriteFactory,
    pub(super) factory2: Option<IDWriteFactory2>,
    pub(super) gdi: Option<IDWriteGdiInterop>,
    pub(super) effects: Vec<IUnknown>,
}

impl Dw {
    pub fn new() -> Result<Dw> {
        let factory: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let factory2 = factory.cast::<IDWriteFactory2>().ok();
        let effects = (0..PALETTE_SLOTS).map(|_| IPaletteEffect::from(PaletteEffect).cast::<IUnknown>().unwrap()).collect();
        Ok(Dw { factory, factory2, gdi: None, effects })
    }

    pub fn effect(&self, slot: usize) -> &IUnknown {
        &self.effects[slot.min(PALETTE_SLOTS - 1)]
    }

    pub(super) fn gdi(&mut self) -> Result<IDWriteGdiInterop> {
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
