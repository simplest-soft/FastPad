//! Laying out tables: column widths as browsers compute them for automatic tables.

use super::{Builder, Fill, PItem};
use crate::markdown::{Align, Run};
use crate::ui::gfx::{self, Dw, RectF};
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::HSTRING;

/// Padding inside a cell.
const PAD: f32 = 8.0;

/// A table being laid out: its columns and where it is.
struct TableLayout<'a> {
    widths: Vec<f32>,
    align: &'a [Align],
    x: f32,
}

impl TableLayout<'_> {
    fn width(&self) -> f32 {
        self.widths.iter().sum()
    }
}

impl Builder<'_> {
    pub(super) fn table(&mut self, header: &[Vec<Run>], align: &[Align], rows: &[Vec<Vec<Run>>], x: f32, y: f32, w: f32) -> f32 {
        let (min, nat) = self.measure_columns(header, rows, align.len().max(1));
        let table = TableLayout { widths: column_widths(&min, &nat, w), align, x };
        let mut top = self.table_row(&table, header, true, y);
        for row in rows {
            top = self.table_row(&table, row, false, top);
        }
        self.items.push(PItem::Fill { r: RectF::new(x, top, x + table.width(), top + 1.0), fill: Fill::Border });
        top + 1.0
    }

    /// Per column: the minimum width (longest word) and the natural width (all on one line),
    /// both with the cell padding.
    fn measure_columns(&self, header: &[Vec<Run>], rows: &[Vec<Vec<Run>>], cols: usize) -> (Vec<f32>, Vec<f32>) {
        let mut min = vec![30.0f32; cols];
        let mut nat = vec![30.0f32; cols];
        let (head_fmt, body_fmt) = (&self.f.heads[4], &self.f.body);
        let cells = header.iter().map(|c| (c, head_fmt)).enumerate().take(cols).chain(rows.iter().flat_map(|r| r.iter().map(|c| (c, body_fmt)).enumerate().take(cols)));
        for (c, (cell, fmt)) in cells {
            let (lo, hi) = measure_runs(self.dw, cell, fmt, &self.mono_family);
            min[c] = min[c].max(lo + 2.0 * PAD);
            nat[c] = nat[c].max(hi + 2.0 * PAD);
        }
        (min, nat)
    }

    /// One row of cells at `top` (the header on a background); returns the next row's top.
    fn table_row(&mut self, table: &TableLayout, cells: &[Vec<Run>], is_head: bool, top: f32) -> f32 {
        let first_item = self.items.len();
        let fmt = if is_head { self.f.heads[4].clone() } else { self.f.body.clone() };
        let mut x = table.x;
        let mut row_h: f32 = 0.0;
        for (c, &width) in table.widths.iter().enumerate() {
            let runs: &[Run] = cells.get(c).map(|v| v.as_slice()).unwrap_or(&[]);
            let idx = self.items.len();
            let h = self.runs(runs, &fmt, x + PAD, top + PAD * 0.6, (width - 2.0 * PAD).max(4.0), self.pal.fg);
            self.align_text_item(idx, table.align.get(c));
            row_h = row_h.max(h + PAD * 1.2);
            x += width;
        }
        if is_head {
            self.items.insert(first_item, PItem::Fill { r: RectF::new(table.x, top, table.x + table.width(), top + row_h), fill: Fill::HeaderBg });
        }
        self.table_grid(table, top, row_h);
        top + row_h
    }

    /// Aligns the text item at `idx` in its cell.
    fn align_text_item(&self, idx: usize, align: Option<&Align>) {
        let Some(PItem::Text { layout, .. }) = self.items.get(idx) else { return };
        let alignment = match align {
            Some(Align::Center) => DWRITE_TEXT_ALIGNMENT_CENTER,
            Some(Align::Right) => DWRITE_TEXT_ALIGNMENT_TRAILING,
            _ => DWRITE_TEXT_ALIGNMENT_LEADING,
        };
        unsafe {
            let _ = layout.SetTextAlignment(alignment);
        }
    }

    /// The line above a row and the lines between and beside its cells.
    fn table_grid(&mut self, table: &TableLayout, top: f32, row_h: f32) {
        let x = table.x;
        self.items.push(PItem::Fill { r: RectF::new(x, top, x + table.width(), top + 1.0), fill: Fill::Border });
        let mut gx = x;
        for w in &table.widths {
            self.items.push(PItem::Fill { r: RectF::new(gx, top, gx + 1.0, top + row_h), fill: Fill::Border });
            gx += w;
        }
        self.items.push(PItem::Fill { r: RectF::new(gx - 1.0, top, gx, top + row_h), fill: Fill::Border });
    }
}

/// The minimum (longest word) and natural (one line) widths of runs. Same text and fonts as
/// `runs` draws, so code spans are measured in the mono font.
fn measure_runs(dw: &Dw, runs: &[Run], fmt: &IDWriteTextFormat, mono_family: &str) -> (f32, f32) {
    let t: String = runs.iter().map(|r| r.text.as_str()).collect();
    let Ok(l) = dw.layout_str(&t, fmt, 100_000.0, 1000.0) else { return (0.0, 0.0) };
    style_fonts(&l, runs, mono_family);
    let max = gfx::layout_metrics(&l).widthIncludingTrailingWhitespace;
    let min = unsafe { l.DetermineMinWidth() }.unwrap_or(max);
    (min.min(max), max)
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
