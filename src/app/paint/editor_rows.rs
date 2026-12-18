//! The steps of an editor frame, row by row: which rows changed since the last frame, their
//! background, the current line, find matches, selections and text. Every fill of a row stays
//! inside the row, so redrawing a row never leaves pixels in another.

use super::RowMemo;
use super::editor_draw::{draw_long_line, squiggle, uncovered};
use crate::app::Geom;
use crate::app::look::Appearance;
use crate::app::settings_file::Mark;
use crate::editor::Selection;
use crate::ui::editor_view::{self, Metrics, Placed};
use crate::ui::gfx::{Color, Dw, RectF, Surface};
use crate::ui::theme::Palette;
use std::collections::HashMap;
use std::ops::Range;

/// What one editor frame draws, shared by its steps.
pub(super) struct Frame<'a> {
    pub g: &'a Geom,
    pub m: Metrics,
    /// Left of the text (scrolled) and top of the text area.
    pub tx: f32,
    pub ty: f32,
    pub scale: f32,
    pub wrap_cols: Option<usize>,
    pub placed: &'a [Placed],
    /// Rows to draw (all of them, or those that changed).
    pub dirty: &'a [bool],
    /// First and last character on screen.
    pub visible: (usize, usize),
}

impl Frame<'_> {
    pub fn row_top(&self, p: &Placed) -> f32 {
        self.ty + p.y
    }

    /// Computed exactly like the next row's top.
    pub fn row_bottom(&self, p: &Placed) -> f32 {
        self.ty + (p.y + p.entry.height(&self.m))
    }

    pub fn clip_row(&self, r: RectF, p: &Placed) -> RectF {
        RectF::new(r.l, r.t.max(self.row_top(p)), r.r, r.b.min(self.row_bottom(p)))
    }

    pub fn dirty_rows(&self) -> impl Iterator<Item = &Placed> {
        self.placed.iter().zip(self.dirty).filter(|(_, d)| **d).map(|(p, _)| p)
    }

    /// Screen rectangles of characters `a..b` of a row.
    fn range_rects(&self, p: &Placed, a: usize, b: usize) -> impl Iterator<Item = RectF> {
        let (tx, y) = (self.tx, self.ty + p.y);
        editor_view::entry_range_rects(&p.entry, a, b, &self.m, self.wrap_cols).into_iter().map(move |r| RectF::new(tx + r.l, y + r.t, tx + r.r, y + r.b))
    }
}

/// What decides how one row looks, besides what is common to all rows.
pub(super) struct RowInputs<'a> {
    pub sels: &'a [Selection],
    pub primary: Selection,
    /// Find matches when they are shown.
    pub matches: Option<&'a [Range<usize>]>,
    pub marks: &'a [Mark],
    pub caret_lines: &'a [usize],
    pub active_lines: &'a [usize],
}

/// A signature per row: a row with the same signature as in the last frame looks the same.
pub(super) fn row_signatures(placed: &[Placed], r: &RowInputs) -> Vec<u64> {
    let sel_parts_of = |p: &Placed| -> Vec<(usize, usize, bool)> {
        let (ls, le) = (p.start_char, p.start_char + p.entry.chars);
        r.sels.iter().filter(|s| !s.is_empty() && s.end() >= ls && s.start() <= le).map(|s| (s.start().max(ls) - ls, s.end().min(le) - ls, s.end() > le)).collect()
    };
    let all_parts: Vec<Vec<(usize, usize, bool)>> = placed.iter().map(sel_parts_of).collect();
    let row_sig = |(k, p): (usize, &Placed)| -> u64 {
        let (ls, le) = (p.start_char, p.start_char + p.entry.chars);
        let sel_parts = &all_parts[k];
        // The selection outline of a row depends on the rows above and below.
        let near = (k.checked_sub(1).map(|i| &all_parts[i]), all_parts.get(k + 1));
        let match_parts: Vec<(usize, usize, bool)> = match r.matches {
            Some(ms) => {
                let first = ms.partition_point(|m| m.end < ls);
                ms[first..]
                    .iter()
                    .take_while(|m| m.start <= le)
                    .map(|m| (m.start.max(ls) - ls, m.end.min(le) - ls, m.start == r.primary.start() && m.end == r.primary.end()))
                    .collect()
            }
            None => Vec::new(),
        };
        let mark_parts: Vec<(usize, usize)> = r.marks.iter().filter(|mk| mk.0 <= le && mk.1 > ls).map(|mk| (mk.0.max(ls) - ls, mk.1.min(le) - ls)).collect();
        super::hash_of(&(p.line, p.entry.serial, r.caret_lines.contains(&p.line), r.active_lines.contains(&p.line), sel_parts, near, match_parts, mark_parts))
    };
    placed.iter().enumerate().map(row_sig).collect()
}

pub(super) fn fully_visible(p: &Placed, m: &Metrics, text_h: f32) -> bool {
    p.y >= -0.001 && p.y + p.entry.height(m) <= text_h + 0.001
}

/// Rows to draw, and the vertical shift (DIPs) to apply to the last frame's pixels first.
/// Without a memo (Direct2D, or something every row depends on changed) every row is drawn.
pub(super) fn changed_rows(memo: Option<&RowMemo>, placed: &[Placed], sigs: &[u64], m: &Metrics, scale: f32, text_h: f32) -> (Vec<bool>, f32) {
    let Some(mm) = memo else { return (vec![true; placed.len()], 0.0) };
    // Old rows by signature: (top, was fully visible).
    let old: HashMap<u64, (f32, bool)> = mm.rows.iter().map(|&(y, sig, full)| (sig, (f32::from_bits(y), full))).collect();
    // The most common move of unchanged rows.
    let mut moves: HashMap<u32, usize> = HashMap::new();
    for (p, sig) in placed.iter().zip(sigs) {
        if let Some(&(oy, true)) = old.get(sig) {
            *moves.entry((p.y - oy).to_bits()).or_default() += 1;
        }
    }
    let best = moves.into_iter().max_by_key(|&(_, n)| n).map(|(d, _)| f32::from_bits(d)).unwrap_or(0.0);
    let px = best * scale;
    let shift = if best != 0.0 && (px - px.round()).abs() < 0.001 && best.abs() < text_h { best } else { 0.0 };
    let dirty = placed
        .iter()
        .zip(sigs)
        .map(|(p, sig)| match old.get(sig) {
            Some(&(oy, full)) => !(full && fully_visible(p, m, text_h) && p.y - oy == shift) && !(shift == 0.0 && p.y == oy),
            None => true,
        })
        .collect();
    (dirty, shift)
}

/// Clears the editor (no memo), or moves the kept pixels by `shift` and clears the changed
/// rows and the area below the last row if that moved.
pub(super) fn clear_rows(s: &mut Surface, f: &Frame, memo: Option<&RowMemo>, shift: f32, tail: f32, pal: &Palette) {
    let g = f.g;
    let Some(mm) = memo else {
        s.fill(g.editor, pal.bg);
        s.fill(g.gutter, pal.gutter_bg);
        return;
    };
    let mut old_tail = f32::from_bits(mm.tail);
    if shift != 0.0 && scroll_kept_rows(s, f, shift) {
        // The band that scrolls in is cleared.
        if shift > 0.0 {
            clear_band(s, g, pal, g.text.t, g.text.t + shift);
        } else {
            clear_band(s, g, pal, g.text.b + shift, g.text.b);
        }
        old_tail += shift;
    }
    for p in f.dirty_rows() {
        clear_band(s, g, pal, f.row_top(p), f.row_bottom(p));
    }
    if old_tail != tail {
        clear_band(s, g, pal, f.ty + old_tail.min(tail), g.editor.b);
    }
}

/// Moves the gutter and text pixels down by `shift` DIPs (up when negative) in the GDI
/// bitmap. False when there is no bitmap to scroll (Direct2D).
fn scroll_kept_rows(s: &mut Surface, f: &Frame, shift: f32) -> bool {
    let Some(hdc) = s.memory_dc() else { return false };
    let (g, sc) = (f.g, f.scale);
    let rc = windows::Win32::Foundation::RECT {
        left: (g.editor.l * sc).round() as i32,
        top: (g.text.t * sc).round() as i32,
        right: (g.vscroll.l * sc).round() as i32,
        bottom: (g.text.b * sc).round() as i32,
    };
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::ScrollDC(hdc, 0, (shift * sc).round() as i32, Some(&rc), Some(&rc), None, None);
    }
    true
}

/// Clears the band from `top` to `bottom` of the editor and the gutter.
fn clear_band(s: &mut Surface, g: &Geom, pal: &Palette, top: f32, bottom: f32) {
    let (t, b) = (top.max(g.editor.t), bottom.min(g.editor.b));
    if b > t {
        s.fill(RectF::new(g.editor.l, t, g.editor.r, b), pal.bg);
        s.fill(RectF::new(g.gutter.l, t, g.gutter.r, b), pal.gutter_bg);
    }
}

pub(super) fn paint_current_line(s: &mut Surface, f: &Frame, caret_lines: &[usize], c: Color) {
    for p in f.dirty_rows().filter(|p| caret_lines.contains(&p.line)) {
        s.fill(RectF::new(f.g.text.l, f.row_top(p), f.g.text.r, f.row_bottom(p)), c);
    }
}

/// Find matches, filled and outlined (so they are not shown by colour alone).
pub(super) fn paint_matches(s: &mut Surface, f: &Frame, matches: &[Range<usize>], primary: Selection, pal: &Palette) {
    let (vis_start, vis_end) = f.visible;
    let first = matches.partition_point(|r| r.end < vis_start);
    for r in matches[first..].iter().take_while(|r| r.start <= vis_end) {
        let cur = r.start == primary.start() && r.end == primary.end();
        let c = if cur { pal.find_current } else { pal.find_match };
        for p in f.dirty_rows() {
            let (ls, le) = (p.start_char, p.start_char + p.entry.chars);
            if r.end < ls || r.start > le {
                continue;
            }
            let a = r.start.max(ls) - ls;
            let b = r.end.min(le) - ls;
            let b = if b == a { a + 1 } else { b };
            for rr in editor_view::entry_range_rects(&p.entry, a, b, &f.m, f.wrap_cols) {
                // At least 2 DIPs wide, so an empty match shows.
                let box_ = RectF::new(f.tx + rr.l, f.ty + p.y + rr.t, f.tx + rr.r.max(rr.l + 2.0), f.ty + p.y + rr.b);
                s.fill(f.clip_row(box_, p), c);
                for edge in [
                    RectF::new(box_.l, box_.t, box_.r, box_.t + 1.0),
                    RectF::new(box_.l, box_.b - 1.0, box_.r, box_.b),
                    RectF::new(box_.l, box_.t, box_.l + 1.0, box_.b),
                    RectF::new(box_.r - 1.0, box_.t, box_.r, box_.b),
                ] {
                    s.fill(f.clip_row(edge, p), pal.find_border);
                }
            }
        }
    }
}

/// Rectangles of a selection on every row on screen, in order, with their row index; the
/// selected line break included.
fn selection_rects(f: &Frame, sel: &Selection) -> Vec<(usize, RectF)> {
    let m = &f.m;
    let mut rects = Vec::new();
    for (k, p) in f.placed.iter().enumerate() {
        let (ls, le) = (p.start_char, p.start_char + p.entry.chars);
        if sel.end() < ls || sel.start() > le {
            continue;
        }
        let mut rs: Vec<RectF> = f.range_rects(p, sel.start().max(ls) - ls, sel.end().min(le) - ls).collect();
        if sel.end() > le {
            let (ex, ey, _) = editor_view::entry_caret(&p.entry, p.entry.chars, m, f.wrap_cols, 0.0);
            let eol = RectF::xywh(f.tx + ex, f.ty + p.y + ey, m.char_w * 0.6, m.line_h);
            match rs.last_mut() {
                Some(last) if (last.t - eol.t).abs() < 0.5 && (last.r - eol.l).abs() < 1.0 => last.r = eol.r,
                _ => rs.push(eol),
            }
        }
        rects.extend(rs.into_iter().filter(|r| r.r > r.l).map(|r| (k, r)));
    }
    rects
}

/// Selections: filled, and outlined on whole device pixels (left and right edges, and the
/// top and bottom edges where the row above or below is not selected).
pub(super) fn paint_selections(s: &mut Surface, f: &Frame, sels: &[Selection], fill: Color, border: Color) {
    let (vis_start, vis_end) = f.visible;
    let px = |v: f32| (v * f.scale).round() / f.scale;
    let snap = |o: RectF| RectF::new(px(o.l), px(o.t), px(o.r), px(o.b));
    let w = 1.0 / f.scale;
    for sel in sels.iter().filter(|s| !s.is_empty() && s.end() >= vis_start && s.start() <= vis_end) {
        let rects = selection_rects(f, sel);
        for (j, &(k, r)) in rects.iter().enumerate() {
            if !f.dirty[k] {
                continue;
            }
            let p = &f.placed[k];
            s.fill(f.clip_row(r, p), fill);
            let r = snap(r);
            s.fill(f.clip_row(RectF::new(r.l, r.t, r.l + w, r.b), p), border);
            s.fill(f.clip_row(RectF::new(r.r - w, r.t, r.r, r.b), p), border);
            let above = j.checked_sub(1).map(|i| snap(rects[i].1)).filter(|o| (o.b - r.t).abs() < 0.5);
            for (l, rr) in uncovered(r.l, r.r, above) {
                s.fill(f.clip_row(RectF::new(l, r.t, rr, r.t + w), p), border);
            }
            let below = rects.get(j + 1).map(|x| snap(x.1)).filter(|o| (o.t - r.b).abs() < 0.5);
            for (l, rr) in uncovered(r.l, r.r, below) {
                s.fill(f.clip_row(RectF::new(l, r.b - w, rr, r.b), p), border);
            }
        }
    }
}

/// Text of the changed rows, clipped to each row, with wavy underlines under `marks`.
pub(super) fn paint_text(s: &mut Surface, f: &Frame, dw: &Dw, look: &Appearance, marks: &[Mark], scroll_x: f32) {
    let g = f.g;
    for p in f.dirty_rows() {
        let y = f.ty + p.y;
        let row = RectF::new(g.text.l, f.row_top(p).max(g.text.t), g.text.r, f.row_bottom(p).min(g.text.b));
        if row.b <= row.t {
            continue;
        }
        s.push_clip(row);
        if let Some(l) = &p.entry.layout {
            s.draw_layout(dw, l, f.tx, y, look.pal.fg, &look.slots);
        } else if p.entry.long {
            draw_long_line(s, dw, look, f, p, scroll_x);
        }
        let (ls, le) = (p.start_char, p.start_char + p.entry.chars);
        for mk in marks.iter().filter(|mk| mk.0 < le && mk.1 > ls) {
            for rr in f.range_rects(p, mk.0.max(ls) - ls, mk.1.min(le) - ls) {
                squiggle(s, rr.l, rr.r, rr.b - 3.0, f.scale, look.pal.error);
            }
        }
    }
}
