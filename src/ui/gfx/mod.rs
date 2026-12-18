//! Drawing surface. Default: DirectWrite renders glyphs into a GDI DIB through
//! `IDWriteBitmapRenderTarget`, rectangles are filled with GDI, and the frame is blitted to the
//! window (no Direct3D device: fast startup, low memory). Opt-in: a Direct2D HWND render target.
//! All coordinates are DIPs.

mod dw;
mod layout;
mod renderer;
mod surface;

pub use dw::{Dw, IPaletteEffect, PALETTE_SLOTS};
pub use layout::{hit_point, hit_position, layout_metrics, range_rects, set_effect};
pub use surface::{D2dSurface, GdiSurface, Surface, SurfaceKind};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;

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
