//! The compare view.

use crate::app::compare::CompareButton;
use crate::app::{App, SCROLL_W};
use crate::diff::HunkKind;
use crate::ui::gfx::{self, RectF};

impl App {
    pub(super) fn paint_compare(&mut self) {
        let g = self.geom.content;
        let m = self.look.fonts.m;
        let ui = self.look.fonts.ui.clone();
        let fmt = self.look.fonts.editor.clone();
        let header_h = 30.0;
        self.surface.fill(g, self.look.pal.bg);
        let hdr = RectF::new(g.l, g.t, g.r, g.t + header_h);
        self.surface.fill(hdr, self.look.pal.chrome_bg);
        self.surface.fill(RectF::new(hdr.l, hdr.b - 1.0, hdr.r, hdr.b), self.look.pal.border);
        let mut c = self.compare.take().unwrap();
        let half = ((g.w() - SCROLL_W) / 2.0).floor();
        // Buttons (right side of the header).
        let mut hits = Vec::new();
        let mut x = hdr.r - 8.0;
        let ty = hdr.t + (header_h - self.look.fonts.ui_m.line_h) / 2.0;
        let buttons = [
            ("\u{00D7}", CompareButton::Close, false),
            ("Refresh", CompareButton::Refresh, false),
            ("\u{2193}", CompareButton::Next, false),
            ("\u{2191}", CompareButton::Prev, false),
            ("Ignore case", CompareButton::IgnoreCase, c.opts.ignore_case),
            ("Ignore whitespace", CompareButton::IgnoreWs, c.opts.ignore_whitespace),
        ];
        for (label, b, on) in buttons {
            let w = self.text_width(label, &ui) + 16.0;
            x -= w;
            let r = RectF::xywh(x, hdr.t + 3.0, w, header_h - 7.0);
            let hover = self.mouse.hover_compare == Some(b);
            self.paint_button(r, label, on, hover);
            hits.push((r, b));
            x -= 4.0;
        }
        let buttons_l = x;
        let status = if c.computing {
            "Comparing...".to_string()
        } else if c.diffs.is_empty() {
            "Identical".to_string()
        } else {
            format!("{} difference(s)", c.diffs.len())
        };
        self.text_at(&c.left.title, &ui, g.l + 10.0, ty, half - 20.0, self.look.pal.fg);
        let rt_w = (buttons_l - (g.l + half + 10.0) - 150.0).max(40.0);
        self.text_at(&c.right.title, &ui, g.l + half + 10.0, ty, rt_w, self.look.pal.fg);
        self.text_at(&status, &ui, g.l + half + 10.0 + rt_w + 10.0, ty, 140.0, self.look.pal.muted);
        // Rows.
        let body = RectF::new(g.l, hdr.b, g.r - SCROLL_W, g.b);
        let digits = ((c.left_lines.len().max(c.right_lines.len()).max(99)) as f64).log10().floor() as usize + 1;
        let gw = digits as f32 * m.char_w + 14.0;
        let first = c.scroll.floor() as usize;
        let rows_vis = (body.h() / m.line_h).ceil() as usize + 1;
        let cur_row = c.current.and_then(|i| c.diffs.get(i)).copied();
        c.shown.clear();
        c.gutter_w = gw;
        for side in 0..2 {
            let pane = RectF::new(body.l + side as f32 * half, body.t, body.l + (side as f32 + 1.0) * half, body.b);
            c.panes[side] = pane;
            self.surface.push_clip(pane);
            for k in 0..rows_vis {
                let ri = first + k;
                let Some(&row) = c.rows.get(ri) else { break };
                let y = body.t + (k as f32) * m.line_h - ((c.scroll - first as f64) as f32 * m.line_h);
                if side == 0 {
                    c.shown.push((ri, y));
                }
                let line = if side == 0 { row.l } else { row.r };
                let bg = match (row.kind, line) {
                    (HunkKind::Equal, _) => None,
                    (_, None) => Some(self.look.pal.diff_filler),
                    (HunkKind::Deleted, _) => Some(self.look.pal.diff_deleted),
                    (HunkKind::Added, _) => Some(self.look.pal.diff_added),
                    (HunkKind::Modified, _) => Some(self.look.pal.diff_modified),
                };
                if let Some(bg) = bg {
                    self.surface.fill(RectF::new(pane.l, y, pane.r, y + m.line_h), bg);
                }
                // Current difference marker.
                if let Some(cr) = cur_row
                    && ri >= cr
                    && c.rows[cr..=ri].iter().all(|r| r.kind != HunkKind::Equal)
                {
                    self.surface.fill(RectF::new(pane.l, y, pane.l + 3.0, y + m.line_h), self.look.pal.accent);
                }
                let Some(li) = line else { continue };
                let num = (li + 1).to_string();
                let nw = self.text_width(&num, &fmt);
                self.text_at(&num, &fmt, pane.l + gw - 8.0 - nw, y, 100_000.0, self.look.pal.gutter_fg);
                let text = if side == 0 { &c.left_lines[li] } else { &c.right_lines[li] };
                let expanded = text.replace('\t', &" ".repeat(self.settings.tab_width));
                let tx = pane.l + gw - c.scroll_x;
                let tab_aware = expanded.len() == text.len();
                if let Ok(l) = self.dw.layout_str(&expanded, &fmt, 100_000.0, 100.0) {
                    unsafe {
                        let _ = l.SetLineSpacing(windows::Win32::Graphics::DirectWrite::DWRITE_LINE_SPACING_METHOD_UNIFORM, m.line_h, m.baseline);
                    }
                    if row.kind == HunkKind::Modified && tab_aware {
                        let (ra, rb) = c.char_ranges(ri);
                        let ranges = if side == 0 { ra } else { rb };
                        let u16_of = |ch: usize| -> u32 { expanded.chars().take(ch).map(|x| x.len_utf16() as u32).sum() };
                        for r in ranges {
                            let (a, b) = (u16_of(r.start), u16_of(r.end));
                            for rr in gfx::range_rects(&l, a, b - a) {
                                self.surface.fill(RectF::new(tx + rr.l, y, tx + rr.r, y + m.line_h), self.look.pal.diff_char);
                            }
                        }
                    }
                    self.surface.draw_layout(&self.dw, &l, tx, y, self.look.pal.fg, &self.look.slots);
                }
            }
            self.surface.pop_clip();
            if side == 0 {
                self.surface.fill(RectF::new(pane.r - 1.0, body.t, pane.r, body.b), self.look.pal.border);
            }
        }
        // Scrollbar with difference markers.
        let track = RectF::new(g.r - SCROLL_W, body.t, g.r, body.b);
        self.surface.fill(track, self.look.pal.bg);
        let total = c.rows.len().saturating_sub(1) as f64;
        if total > 0.0 {
            let n = c.rows.len() as f32;
            for &d in &c.diffs {
                let kind = c.rows[d].kind;
                let col = match kind {
                    HunkKind::Added => self.look.pal.diff_added,
                    HunkKind::Deleted => self.look.pal.diff_deleted,
                    _ => self.look.pal.diff_modified,
                };
                let len = c.rows[d..].iter().take_while(|r| r.kind != HunkKind::Equal).count() as f32;
                let y = track.t + d as f32 / n * track.h();
                let h = (len / n * track.h()).max(2.0);
                self.surface.fill(RectF::xywh(track.l + 2.0, y, track.w() - 4.0, h), col.mix(self.look.pal.fg, 0.25));
            }
            let thumb = Self::vthumb(track, c.scroll, total, rows_vis as f64);
            self.surface.fill(RectF::new(thumb.l + 3.0, thumb.t, thumb.r - 3.0, thumb.b), self.look.pal.scroll_thumb);
        }
        c.hits = hits;
        self.compare = Some(c);
    }
}
