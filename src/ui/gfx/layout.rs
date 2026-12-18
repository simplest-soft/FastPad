//! Text layout queries: metrics, hit testing, range rectangles and effects.

use super::RectF;
use super::dw::Dw;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::*;

pub(super) const CLR_INVALID: u32 = 0xFFFF_FFFF;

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

pub fn set_effect(dw: &Dw, l: &IDWriteTextLayout, slot: usize, start: u32, len: u32) {
    unsafe {
        let _ = l.SetDrawingEffect(dw.effect(slot), DWRITE_TEXT_RANGE { startPosition: start, length: len });
    }
}
