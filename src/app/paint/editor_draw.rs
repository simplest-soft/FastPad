//! Drawing helpers for the editor: long lines on the monospace grid, squiggles, uncovered spans.

use crate::ui::editor_view::LineEntry;
use crate::ui::gfx::{Color, RectF};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

/// Draws the visible part of a long line on the monospace grid.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_long_line(
    s: &mut crate::ui::gfx::Surface,
    dw: &crate::ui::gfx::Dw,
    fmt: &IDWriteTextFormat,
    e: &LineEntry,
    tx: f32,
    y: f32,
    scroll_x: f32,
    view_w: f32,
    m: &crate::ui::editor_view::Metrics,
    wrap_cols: Option<usize>,
    fg: Color,
    slots: &[Color],
) {
    let chars: Vec<char> = e.text.chars().collect();
    let draw = |s: &mut crate::ui::gfx::Surface, from: usize, to: usize, x: f32, y: f32| {
        let t: String = chars[from..to].iter().map(|&c| if c == '\t' { ' ' } else { c }).collect();
        if let Ok(l) = dw.layout_str(&t, fmt, 1_000_000.0, 100.0) {
            unsafe {
                let _ = l.SetLineSpacing(windows::Win32::Graphics::DirectWrite::DWRITE_LINE_SPACING_METHOD_UNIFORM, m.line_h, m.baseline);
            }
            s.draw_layout(dw, &l, x, y, fg, slots);
        }
    };
    match wrap_cols {
        Some(cols) => {
            for row in 0..e.rows as usize {
                let a = row * cols;
                let b = ((row + 1) * cols).min(chars.len());
                if a >= b {
                    break;
                }
                draw(s, a, b, tx, y + row as f32 * m.line_h);
            }
        }
        None => {
            let first = (scroll_x / m.char_w).floor().max(0.0) as usize;
            let n = (view_w / m.char_w).ceil() as usize + 2;
            let a = first.min(chars.len());
            let b = (first + n).min(chars.len());
            if a < b {
                draw(s, a, b, tx + a as f32 * m.char_w, y);
            }
        }
    }
}

/// Parts of `l..r` not covered by `other`'s horizontal span.
/// A wavy line from x `l` to `r` around `y` (2 DIPs high), on whole device pixels.
pub(super) fn squiggle(s: &mut crate::ui::gfx::Surface, l: f32, r: f32, y: f32, scale: f32, c: Color) {
    let px = |v: f32| (v * scale).round() / scale;
    let w = px(1.0).max(1.0 / scale);
    let step = px(2.0).max(w);
    let mut x = px(l);
    let mut up = false;
    while x < r {
        let t = if up { px(y) } else { px(y + 1.0) };
        s.fill(RectF::new(x, t, (x + step).min(r), t + w), c);
        x += step;
        up = !up;
    }
}

pub(super) fn uncovered(l: f32, r: f32, other: Option<RectF>) -> Vec<(f32, f32)> {
    let Some(o) = other else { return vec![(l, r)] };
    let mut v = Vec::new();
    if o.l > l {
        v.push((l, o.l.min(r)));
    }
    if o.r < r {
        v.push((o.r.max(l), r));
    }
    v.into_iter().filter(|(a, b)| b > a).collect()
}
