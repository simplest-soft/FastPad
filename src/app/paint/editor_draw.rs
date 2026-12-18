//! Drawing helpers for the editor: long lines on the monospace grid, squiggles, uncovered spans.

use super::editor_rows::Frame;
use crate::app::look::Appearance;
use crate::ui::editor_view::{Metrics, Placed};
use crate::ui::gfx::{Color, Dw, RectF, Surface};
use std::ops::Range;

/// A piece of a long line drawn as one layout: its chars and where it goes (from the left of
/// the scrolled text and the top of the row).
struct Piece {
    chars: Range<usize>,
    x: f32,
    dy: f32,
}

/// Draws the visible part of a long line on the monospace grid.
pub(super) fn draw_long_line(s: &mut Surface, dw: &Dw, look: &Appearance, f: &Frame, p: &Placed, scroll_x: f32) {
    let chars: Vec<char> = p.entry.text.chars().collect();
    for piece in long_line_pieces(p, chars.len(), f, scroll_x) {
        let text: String = chars[piece.chars].iter().map(|&c| if c == '\t' { ' ' } else { c }).collect();
        draw_grid_text(s, dw, look, &f.m, &text, f.tx + piece.x, f.ty + p.y + piece.dy);
    }
}

/// Every row of `cols` chars when wrapping; otherwise the columns in view.
fn long_line_pieces(p: &Placed, len: usize, f: &Frame, scroll_x: f32) -> Vec<Piece> {
    let m = &f.m;
    match f.wrap_cols {
        Some(cols) => (0..p.entry.rows as usize)
            .map(|row| Piece { chars: row * cols..((row + 1) * cols).min(len), x: 0.0, dy: row as f32 * m.line_h })
            .take_while(|piece| !piece.chars.is_empty())
            .collect(),
        None => {
            let first = (scroll_x / m.char_w).floor().max(0.0) as usize;
            let n = (f.g.text.w() / m.char_w).ceil() as usize + 2;
            let chars = first.min(len)..(first + n).min(len);
            if chars.is_empty() { Vec::new() } else { vec![Piece { x: chars.start as f32 * m.char_w, chars, dy: 0.0 }] }
        }
    }
}

/// One layout of editor text at (x, y) with the editor's uniform line spacing.
fn draw_grid_text(s: &mut Surface, dw: &Dw, look: &Appearance, m: &Metrics, text: &str, x: f32, y: f32) {
    let Ok(l) = dw.layout_str(text, &look.fonts.editor, 1_000_000.0, 100.0) else { return };
    unsafe {
        let _ = l.SetLineSpacing(windows::Win32::Graphics::DirectWrite::DWRITE_LINE_SPACING_METHOD_UNIFORM, m.line_h, m.baseline);
    }
    s.draw_layout(dw, &l, x, y, look.pal.fg, &look.slots);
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
