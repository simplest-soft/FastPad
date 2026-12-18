//! The compare view.

use crate::app::compare::{CompareButton, CompareState, Row};
use crate::app::{App, SCROLL_W};
use crate::diff::HunkKind;
use crate::ui::gfx::{self, Color, RectF};

const HEADER_H: f32 = 30.0;

/// One of the two panes as it is painted.
struct PaneView {
    /// 0 = left, 1 = right.
    side: usize,
    pane: RectF,
    gutter_w: f32,
    /// First row of the current difference.
    current_row: Option<usize>,
}

impl App {
    pub(super) fn paint_compare(&mut self) {
        let area = self.geom.content;
        let mut c = self.compare.take().expect("compare view is open");
        self.surface.fill(area, self.look.pal.bg);
        let header = RectF::new(area.l, area.t, area.r, area.t + HEADER_H);
        self.surface.fill(header, self.look.pal.chrome_bg);
        self.surface.fill(RectF::new(header.l, header.b - 1.0, header.r, header.b), self.look.pal.border);
        let half = ((area.w() - SCROLL_W) / 2.0).floor();
        let (hits, buttons_l) = self.paint_compare_buttons(&c, header);
        self.paint_compare_titles(&c, header, half, buttons_l);
        let body = RectF::new(area.l, header.b, area.r - SCROLL_W, area.b);
        self.paint_compare_panes(&mut c, body, half);
        self.paint_compare_scrollbar(&c, RectF::new(area.r - SCROLL_W, body.t, area.r, body.b));
        c.hits = hits;
        self.compare = Some(c);
    }

    /// The header buttons, right to left. Returns their hits and their left edge.
    fn paint_compare_buttons(&mut self, c: &CompareState, header: RectF) -> (Vec<(RectF, CompareButton)>, f32) {
        let ui = self.look.fonts.ui.clone();
        let buttons = [
            ("\u{00D7}", CompareButton::Close, false),
            ("Refresh", CompareButton::Refresh, false),
            ("\u{2193}", CompareButton::Next, false),
            ("\u{2191}", CompareButton::Prev, false),
            ("Ignore case", CompareButton::IgnoreCase, c.opts.ignore_case),
            ("Ignore whitespace", CompareButton::IgnoreWs, c.opts.ignore_whitespace),
        ];
        let mut hits = Vec::new();
        let mut x = header.r - 8.0;
        for (label, b, on) in buttons {
            let w = self.text_width(label, &ui) + 16.0;
            x -= w;
            let r = RectF::xywh(x, header.t + 3.0, w, HEADER_H - 7.0);
            self.paint_button(r, label, on, self.mouse.hover_compare == Some(b));
            hits.push((r, b));
            x -= 4.0;
        }
        (hits, x)
    }

    /// Both titles, and the number of differences left of the buttons.
    fn paint_compare_titles(&mut self, c: &CompareState, header: RectF, half: f32, buttons_l: f32) {
        let ui = self.look.fonts.ui.clone();
        let ty = header.t + (HEADER_H - self.look.fonts.ui_m.line_h) / 2.0;
        let right_l = header.l + half + 10.0;
        let right_w = (buttons_l - right_l - 150.0).max(40.0);
        self.text_at(&c.left.title, &ui, header.l + 10.0, ty, half - 20.0, self.look.pal.fg);
        self.text_at(&c.right.title, &ui, right_l, ty, right_w, self.look.pal.fg);
        self.text_at(&compare_status_text(c), &ui, right_l + right_w + 10.0, ty, 140.0, self.look.pal.muted);
    }

    /// The rows on screen in both panes; remembers what was painted for hit testing and
    /// screen readers.
    fn paint_compare_panes(&mut self, c: &mut CompareState, body: RectF, half: f32) {
        let m = self.look.fonts.m;
        let digits = ((c.left_lines.len().max(c.right_lines.len()).max(99)) as f64).log10().floor() as usize + 1;
        let gutter_w = digits as f32 * m.char_w + 14.0;
        let first = c.scroll.floor() as usize;
        let current_row = c.current.and_then(|i| c.diffs.get(i)).copied();
        c.shown.clear();
        c.gutter_w = gutter_w;
        for side in 0..2 {
            let pane = RectF::new(body.l + side as f32 * half, body.t, body.l + (side as f32 + 1.0) * half, body.b);
            c.panes[side] = pane;
            let pv = PaneView { side, pane, gutter_w, current_row };
            self.surface.push_clip(pane);
            for k in 0..self.compare_rows_on_screen(body) {
                let ri = first + k;
                if ri >= c.rows.len() {
                    break;
                }
                let y = body.t + (k as f32) * m.line_h - ((c.scroll - first as f64) as f32 * m.line_h);
                if side == 0 {
                    c.shown.push((ri, y));
                }
                self.paint_compare_row(c, &pv, ri, y);
            }
            self.surface.pop_clip();
            if side == 0 {
                self.surface.fill(RectF::new(pane.r - 1.0, body.t, pane.r, body.b), self.look.pal.border);
            }
        }
    }

    fn compare_rows_on_screen(&self, body: RectF) -> usize {
        (body.h() / self.look.fonts.m.line_h).ceil() as usize + 1
    }

    /// Background, current-difference marker, line number and text of one row in one pane.
    fn paint_compare_row(&mut self, c: &mut CompareState, pv: &PaneView, ri: usize, y: f32) {
        let line_h = self.look.fonts.m.line_h;
        let row = c.rows[ri];
        let line = if pv.side == 0 { row.l } else { row.r };
        if let Some(bg) = self.diff_background(row, line) {
            self.surface.fill(RectF::new(pv.pane.l, y, pv.pane.r, y + line_h), bg);
        }
        if pv.current_row.is_some_and(|cr| ri >= cr && c.rows[cr..=ri].iter().all(|r| r.kind != HunkKind::Equal)) {
            self.surface.fill(RectF::new(pv.pane.l, y, pv.pane.l + 3.0, y + line_h), self.look.pal.accent);
        }
        let Some(li) = line else { return };
        let fmt = self.look.fonts.editor.clone();
        let num = (li + 1).to_string();
        let num_w = self.text_width(&num, &fmt);
        self.text_at(&num, &fmt, pv.pane.l + pv.gutter_w - 8.0 - num_w, y, 100_000.0, self.look.pal.gutter_fg);
        self.paint_compare_line_text(c, pv, ri, li, y);
    }

    /// A row's background: none when equal, a filler opposite a missing line.
    fn diff_background(&self, row: Row, line: Option<usize>) -> Option<Color> {
        let pal = &self.look.pal;
        match (row.kind, line) {
            (HunkKind::Equal, _) => None,
            (_, None) => Some(pal.diff_filler),
            (HunkKind::Deleted, _) => Some(pal.diff_deleted),
            (HunkKind::Added, _) => Some(pal.diff_added),
            (HunkKind::Modified, _) => Some(pal.diff_modified),
        }
    }

    /// The line's text, with the changed characters of a modified row highlighted (only when
    /// expanding tabs kept char positions).
    fn paint_compare_line_text(&mut self, c: &mut CompareState, pv: &PaneView, ri: usize, li: usize, y: f32) {
        let (m, fmt) = (self.look.fonts.m, self.look.fonts.editor.clone());
        let text = if pv.side == 0 { &c.left_lines[li] } else { &c.right_lines[li] };
        let expanded = text.replace('\t', &" ".repeat(self.settings.tab_width));
        let tab_aware = expanded.len() == text.len();
        let tx = pv.pane.l + pv.gutter_w - c.scroll_x;
        let Ok(layout) = self.dw.layout_str(&expanded, &fmt, 100_000.0, 100.0) else { return };
        unsafe {
            let _ = layout.SetLineSpacing(windows::Win32::Graphics::DirectWrite::DWRITE_LINE_SPACING_METHOD_UNIFORM, m.line_h, m.baseline);
        }
        if c.rows[ri].kind == HunkKind::Modified && tab_aware {
            let (left, right) = c.char_ranges(ri);
            let u16_of = |ch: usize| -> u32 { expanded.chars().take(ch).map(|x| x.len_utf16() as u32).sum() };
            for r in if pv.side == 0 { left } else { right } {
                let (a, b) = (u16_of(r.start), u16_of(r.end));
                for rr in gfx::range_rects(&layout, a, b - a) {
                    self.surface.fill(RectF::new(tx + rr.l, y, tx + rr.r, y + m.line_h), self.look.pal.diff_char);
                }
            }
        }
        self.surface.draw_layout(&self.dw, &layout, tx, y, self.look.pal.fg, &self.look.slots);
    }

    /// The scroll bar, with a marker for every difference.
    fn paint_compare_scrollbar(&mut self, c: &CompareState, track: RectF) {
        self.surface.fill(track, self.look.pal.bg);
        let total = c.rows.len().saturating_sub(1) as f64;
        if total <= 0.0 {
            return;
        }
        let n = c.rows.len() as f32;
        for &d in &c.diffs {
            let color = match c.rows[d].kind {
                HunkKind::Added => self.look.pal.diff_added,
                HunkKind::Deleted => self.look.pal.diff_deleted,
                _ => self.look.pal.diff_modified,
            };
            let len = c.rows[d..].iter().take_while(|r| r.kind != HunkKind::Equal).count() as f32;
            let y = track.t + d as f32 / n * track.h();
            let h = (len / n * track.h()).max(2.0);
            self.surface.fill(RectF::xywh(track.l + 2.0, y, track.w() - 4.0, h), color.mix(self.look.pal.fg, 0.25));
        }
        let rows_on_screen = self.compare_rows_on_screen(track) as f64;
        let thumb = Self::vthumb(track, c.scroll, total, rows_on_screen);
        self.surface.fill(RectF::new(thumb.l + 3.0, thumb.t, thumb.r - 3.0, thumb.b), self.look.pal.scroll_thumb);
    }
}

fn compare_status_text(c: &CompareState) -> String {
    if c.computing {
        "Comparing...".to_string()
    } else if c.diffs.is_empty() {
        "Identical".to_string()
    } else {
        format!("{} difference(s)", c.diffs.len())
    }
}
