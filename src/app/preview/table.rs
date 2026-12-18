//! Laying out tables: column widths as browsers compute them for automatic tables.

use super::{Builder, Fill, PItem};
use crate::markdown::{Align, Run};
use crate::ui::gfx::{self, Dw, RectF};
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::HSTRING;

impl Builder<'_> {
    pub(super) fn table(&mut self, header: &[Vec<Run>], align: &[Align], rows: &[Vec<Vec<Run>>], x: f32, y: f32, w: f32) -> f32 {
        let cols = align.len().max(1);
        let pad = 8.0;
        // Per column: the natural width (all on one line) and the minimum width (longest word).
        let mut nat = vec![30.0f32; cols];
        let mut min = vec![30.0f32; cols];
        let mono = self.mono_family.clone();
        let measure = |dw: &Dw, runs: &[Run], fmt: &IDWriteTextFormat| -> (f32, f32) {
            // Same text and fonts as `runs` draws, so code spans are measured in the mono font.
            let t: String = runs.iter().map(|r| r.text.as_str()).collect();
            let Ok(l) = dw.layout_str(&t, fmt, 100_000.0, 1000.0) else { return (0.0, 0.0) };
            style_fonts(&l, runs, &mono);
            let max = gfx::layout_metrics(&l).widthIncludingTrailingWhitespace;
            let min = unsafe { l.DetermineMinWidth() }.unwrap_or(max);
            (min.min(max), max)
        };
        let hfmt = self.f.heads[4].clone();
        let bfmt = self.f.body.clone();
        let cells = header.iter().map(|c| (c, &hfmt)).enumerate().take(cols).chain(rows.iter().flat_map(|r| r.iter().map(|c| (c, &bfmt)).enumerate().take(cols)));
        for (c, (cell, fmt)) in cells {
            let (lo, hi) = measure(self.dw, cell, fmt);
            min[c] = min[c].max(lo + 2.0 * pad);
            nat[c] = nat[c].max(hi + 2.0 * pad);
        }
        let widths = column_widths(&min, &nat, w);
        let table_w: f32 = widths.iter().sum();
        let mut yy = y;
        let all: Vec<(&[Vec<Run>], bool)> = std::iter::once((header, true)).chain(rows.iter().map(|r| (r.as_slice(), false))).collect();
        for (cells, is_head) in all {
            let start = self.items.len();
            let mut xx = x;
            let mut row_h: f32 = 0.0;
            for (c, &width) in widths.iter().enumerate().take(cols) {
                let runs: &[Run] = cells.get(c).map(|v| v.as_slice()).unwrap_or(&[]);
                let fmt = if is_head { hfmt.clone() } else { bfmt.clone() };
                let cw = width - 2.0 * pad;
                let idx = self.items.len();
                let h = self.runs(runs, &fmt, xx + pad, yy + pad * 0.6, cw.max(4.0), self.pal.fg);
                // Alignment: shift the layout.
                if let Some(PItem::Text { layout, .. }) = self.items.get(idx) {
                    unsafe {
                        let _ = layout.SetTextAlignment(match align.get(c) {
                            Some(Align::Center) => DWRITE_TEXT_ALIGNMENT_CENTER,
                            Some(Align::Right) => DWRITE_TEXT_ALIGNMENT_TRAILING,
                            _ => DWRITE_TEXT_ALIGNMENT_LEADING,
                        });
                    }
                }
                row_h = row_h.max(h + pad * 1.2);
                xx += width;
            }
            if is_head {
                self.items.insert(start, PItem::Fill { r: RectF::new(x, yy, x + table_w, yy + row_h), fill: Fill::HeaderBg });
            }
            // Grid lines.
            self.items.push(PItem::Fill { r: RectF::new(x, yy, x + table_w, yy + 1.0), fill: Fill::Border });
            let mut gx = x;
            for wcol in &widths {
                self.items.push(PItem::Fill { r: RectF::new(gx, yy, gx + 1.0, yy + row_h), fill: Fill::Border });
                gx += wcol;
            }
            self.items.push(PItem::Fill { r: RectF::new(gx - 1.0, yy, gx, yy + row_h), fill: Fill::Border });
            yy += row_h;
        }
        self.items.push(PItem::Fill { r: RectF::new(x, yy, x + table_w, yy + 1.0), fill: Fill::Border });
        yy + 1.0
    }
}

/// Sets the fonts of a layout of the runs' text: bold, italic, and the mono family for code.
pub(super) fn style_fonts(l: &IDWriteTextLayout, runs: &[Run], mono_family: &str) {
    let mono = HSTRING::from(mono_family);
    let mut pos = 0u32;
    for r in runs {
        let len = r.text.encode_utf16().count() as u32;
        let range = DWRITE_TEXT_RANGE { startPosition: pos, length: len };
        unsafe {
            if r.bold {
                let _ = l.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range);
            }
            if r.italic {
                let _ = l.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range);
            }
            if r.code {
                let _ = l.SetFontFamilyName(&mono, range);
            }
        }
        pos += len;
    }
}

/// Column widths for a table of width at most `w`, as browsers lay out an automatic table:
/// natural widths if they fit; otherwise each column keeps its minimum (longest word) and the
/// space left is shared in proportion to how much wider each column would like to be. If even
/// the minimums do not fit, they are scaled down.
pub fn column_widths(min: &[f32], nat: &[f32], w: f32) -> Vec<f32> {
    let total_nat: f32 = nat.iter().sum();
    if total_nat <= w {
        return nat.to_vec();
    }
    let total_min: f32 = min.iter().sum();
    if total_min >= w {
        return min.iter().map(|m| (m * w / total_min).max(24.0)).collect();
    }
    let extra = w - total_min;
    let want = total_nat - total_min;
    min.iter().zip(nat).map(|(m, n)| m + (n - m) * extra / want).collect()
}
