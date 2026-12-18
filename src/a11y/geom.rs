//! Geometry of exposed text: the rectangles of a character range and the character at a point.

use super::TextGeom;
use crate::ui::gfx::RectF;
use ropey::Rope;

impl TextGeom {
    /// Rectangles (client DIPs) covering `[a, b)` on visible lines, clipped to the area.
    pub fn rects(&self, rope: &Rope, a: usize, b: usize) -> Vec<RectF> {
        let mut out = Vec::new();
        for &(start, chars, top, rows) in &self.lines {
            let Some((s, e)) = range_on_line(a, b, start, start + chars) else { continue };
            match &self.xs {
                Some(xs) => out.extend(self.field_rect(xs, s - start, e - start, top)),
                None => {
                    let cols = self.cols(rope, start, chars);
                    self.grid_rects(&mut out, (cols[s - start], cols[e - start]), top, rows);
                }
            }
        }
        out
    }

    /// The rectangle of characters `s..e` of a one-line field, from its exact edges (at least
    /// 1 DIP wide).
    fn field_rect(&self, xs: &[f32], s: usize, e: usize, top: f32) -> Option<RectF> {
        let x = |c: usize| xs[c.min(xs.len().saturating_sub(1))];
        let (l, r) = (x(s), x(e));
        let r = if r - l < 1.0 { l + 1.0 } else { r };
        self.clip(RectF::new(l, top, r, top + self.line_h))
    }

    /// Rectangles of display columns `c0..c1` of a line on the monospaced grid, one per
    /// wrapped row (at least 1 DIP wide).
    fn grid_rects(&self, out: &mut Vec<RectF>, (c0, c1): (usize, usize), top: f32, rows: u32) {
        let cut = self.wrap_cols.unwrap_or(usize::MAX).max(1);
        let last_row = rows.max(1) as usize - 1;
        let r0 = (c0 / cut).min(last_row);
        let r1 = (c1.saturating_sub(usize::from(c1 > c0)) / cut).min(last_row).max(r0);
        for row in r0..=r1 {
            let from = if row == r0 { c0.saturating_sub(row * cut) } else { 0 };
            let to = if row == r1 { c1.saturating_sub(row * cut) } else { cut };
            let l = self.x0 + from as f32 * self.char_w;
            let w = (to.saturating_sub(from) as f32 * self.char_w).max(1.0);
            let t = top + row as f32 * self.line_h;
            out.extend(self.clip(RectF::new(l, t, l + w, t + self.line_h)));
        }
    }

    /// A rectangle clipped to the area; None when nothing of it is left.
    fn clip(&self, r: RectF) -> Option<RectF> {
        let a = self.area;
        let c = RectF::new(r.l.max(a.l), r.t.max(a.t), r.r.min(a.r), r.b.min(a.b));
        (c.r > c.l && c.b > c.t).then_some(c)
    }

    /// Display column of each character boundary of a line (tabs expanded).
    fn cols(&self, rope: &Rope, start: usize, chars: usize) -> Vec<usize> {
        let mut v = Vec::with_capacity(chars + 1);
        let mut c = 0;
        v.push(0);
        for ch in rope.slice(start..(start + chars).min(rope.len_chars())).chars() {
            let tw = self.tab_width.max(1);
            c += match ch {
                '\t' if self.fixed_tabs => tw,
                '\t' => tw - c % tw,
                _ => 1,
            };
            v.push(c);
        }
        while v.len() < chars + 1 {
            v.push(c);
        }
        v
    }

    /// The character nearest to a client point, if it is on a visible line.
    pub fn pos_at(&self, rope: &Rope, x: f32, y: f32) -> Option<usize> {
        let &(start, chars, top, _) = self.lines.iter().find(|&&(_, _, top, rows)| y >= top && y < top + rows.max(1) as f32 * self.line_h)?;
        if let Some(xs) = &self.xs {
            let i = xs.iter().position(|&b| b >= x).unwrap_or(xs.len().saturating_sub(1));
            // The nearer boundary.
            let i = if i > 0 && x - xs[i - 1] < xs[i] - x { i - 1 } else { i };
            return Some(start + i.min(chars));
        }
        let row = ((y - top) / self.line_h) as usize;
        let target = row * self.wrap_cols.unwrap_or(0) + ((x - self.x0) / self.char_w).round().max(0.0) as usize;
        let cols = self.cols(rope, start, chars);
        Some(start + cols.iter().position(|&c| c >= target).unwrap_or(chars))
    }
}

/// The part of `a..b` on the line `start..end` (its line break included), or None. An empty
/// range is on a line when it is within it or at its end.
fn range_on_line(a: usize, b: usize, start: usize, end: usize) -> Option<(usize, usize)> {
    if a == b { (a >= start && a <= end).then_some((a, a)) } else { (b > start && a <= end).then(|| (a.max(start), b.min(end))) }
}
