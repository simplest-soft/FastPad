//! Geometry and scrolling: the frame layout, visible lines, keeping the caret in view.

use super::{DIVIDER_W, TEXT_PAD};
use crate::app::logic;
use crate::app::{App, Geom, SCROLL_W, STATUS_H, TAB_H};
use crate::syntax::Lang;
use crate::ui::editor_view::{self, LayoutParams, LineEntry, long_cols};
use crate::ui::gfx::RectF;
use std::rc::Rc;

impl App {
    pub fn gutter_width(&self) -> f32 {
        if !self.settings.line_numbers || self.ws.docs.is_empty() {
            return 8.0;
        }
        let n = self.doc().editor.line_count().max(99);
        let digits = (n as f64).log10().floor() as usize + 1;
        digits as f32 * self.look.fonts.m.char_w + 22.0
    }

    /// Recomputes the window areas.
    pub fn layout_geom(&mut self) {
        let (w, h) = self.client;
        let u = self.ui_scale();
        let mut g = Geom { tab_bar: RectF::new(0.0, 0.0, w, TAB_H * u), ..Default::default() };
        let mut top = TAB_H * u;
        let bar_h = self.find.bar_height() * u;
        if bar_h > 0.0 {
            g.find_bar = Some(RectF::new(0.0, top, w, top + bar_h));
            top += bar_h;
        }
        let mut bottom = h;
        if self.settings.show_status_bar {
            g.status = Some(RectF::new(0.0, h - STATUS_H * u, w, h));
            bottom -= STATUS_H * u;
        }
        bottom = bottom.max(top);
        g.content = RectF::new(0.0, top, w, bottom);
        let mut ed = g.content;
        if self.preview_visible() {
            let frac = self.settings.markdown_preview_width.clamp(0.15, 0.85);
            let min_w = 120.0;
            let pw = if w < 2.0 * min_w + DIVIDER_W { w / 2.0 } else { (w * frac).clamp(min_w, w - min_w) };
            let split = (w - pw).round();
            ed = RectF::new(0.0, top, split - DIVIDER_W, bottom);
            g.divider = Some(RectF::new(split - DIVIDER_W, top, split, bottom));
            g.preview = Some(RectF::new(split, top, w, bottom));
        }
        g.editor = ed;
        let gw = self.gutter_width();
        let wrap = self.wrap_on();
        let mut text_b = ed.b;
        if !wrap && self.compare.is_none() {
            let text_w = ed.w() - gw - SCROLL_W;
            if self.view.max_width + TEXT_PAD * 2.0 > text_w || self.doc_scroll_x() > 0.0 {
                g.hscroll = Some(RectF::new(ed.l + gw, ed.b - SCROLL_W, ed.r - SCROLL_W, ed.b));
                text_b -= SCROLL_W;
            }
        }
        g.gutter = RectF::new(ed.l, ed.t, ed.l + gw, text_b);
        g.text = RectF::new(ed.l + gw, ed.t, ed.r - SCROLL_W, text_b);
        g.vscroll = RectF::new(ed.r - SCROLL_W, ed.t, ed.r, text_b);
        // The preview toggle sits at the right end of the tab bar for Markdown documents.
        if self.compare.is_none() && self.current_lang() == Lang::Markdown {
            let bar = g.tab_bar;
            g.preview_button = Some(RectF::xywh(bar.r - logic::PREVIEW_BUTTON_W + 2.0, bar.t + 6.0, logic::PREVIEW_BUTTON_W - 6.0, bar.h() - 8.0));
        }
        // Keep hit lists from the last paint.
        g.tabs = std::mem::take(&mut self.geom.tabs);
        g.tab_close = std::mem::take(&mut self.geom.tab_close);
        g.new_tab = self.geom.new_tab;
        g.status_hits = std::mem::take(&mut self.geom.status_hits);
        self.geom = g;
    }

    fn doc_scroll_x(&self) -> f32 {
        if self.ws.docs.is_empty() { 0.0 } else { self.doc().view.scroll_x }
    }

    /// Wrap width for the active document (None = no wrap).
    pub fn wrap_width(&self) -> Option<f32> {
        self.wrap_on().then(|| (self.geom.text.w() - TEXT_PAD * 2.0).max(self.look.fonts.m.char_w * 8.0))
    }

    pub fn visible_lines(&self) -> usize {
        (self.geom.text.h() / self.look.fonts.m.line_h).max(1.0) as usize
    }

    /// Entry for one line without colours (for measuring).
    pub fn measure_line(&mut self, line: usize) -> Rc<LineEntry> {
        let text = editor_view::line_text(&self.doc().editor.rope, line);
        let p = LayoutParams { dw: &self.dw, fmt: &self.look.fonts.editor, metrics: self.look.fonts.m, wrap_width: self.wrap_width(), tab_width: self.doc().editor.tab_width };
        Rc::new(editor_view::build_entry(&p, text, &[]))
    }

    pub fn max_scroll(&self) -> f64 {
        self.doc().editor.line_count().saturating_sub(1) as f64
    }

    pub fn set_scroll(&mut self, line: f64) {
        let max = self.max_scroll();
        self.doc_mut().view.scroll_line = line.clamp(0.0, max);
        self.sync_preview_scroll();
        self.invalidate();
    }

    pub fn scroll_by_lines(&mut self, delta: f64) {
        // In wrap mode, step through rows of the current line.
        let cur = self.doc().view.scroll_line;
        if self.wrap_on() && delta.abs() < 50.0 {
            let mut pos = cur;
            let mut remaining = delta;
            while remaining.abs() > 1e-6 {
                let line = pos.floor() as usize;
                let rows = self.measure_line(line.min(self.doc().editor.line_count() - 1)).rows.max(1) as f64;
                let step = 1.0 / rows;
                if remaining > 0.0 {
                    pos = ((pos * rows).floor() + 1.0) / rows;
                    if (pos - line as f64) >= 1.0 - 1e-9 {
                        pos = (line + 1) as f64;
                    }
                    remaining -= 1.0;
                } else {
                    let frac = pos - line as f64;
                    if frac > 1e-9 {
                        pos = line as f64 + ((frac * rows).ceil() - 1.0).max(0.0) * step;
                    } else if line > 0 {
                        let prows = self.measure_line(line - 1).rows.max(1) as f64;
                        pos = (line - 1) as f64 + (prows - 1.0) / prows;
                    }
                    remaining += 1.0;
                }
                if pos <= 0.0 || pos >= self.max_scroll() {
                    break;
                }
            }
            self.set_scroll(pos);
        } else {
            self.set_scroll(cur.floor() + delta);
        }
    }

    pub fn set_scroll_x(&mut self, x: f32) {
        let max = (self.view.max_width + TEXT_PAD * 2.0 + self.look.fonts.m.char_w * 4.0 - self.geom.text.w()).max(0.0);
        let x = x.clamp(0.0, max.max(self.doc().view.scroll_x.min(x.max(0.0))));
        self.doc_mut().view.scroll_x = x.max(0.0);
        self.invalidate();
    }

    /// Scrolls so the primary caret is visible.
    pub fn ensure_caret_visible(&mut self) {
        if self.ws.docs.is_empty() || self.geom.text.h() <= 0.0 {
            return;
        }
        let m = self.look.fonts.m;
        let head = self.doc().editor.primary().head;
        let line = self.doc().editor.line_of(head);
        let col = head - self.doc().editor.line_start(line);
        let scroll = self.doc().view.scroll_line;
        let text_h = self.geom.text.h();
        let entry = self.measure_line(line);
        let wrap_cols = long_cols(self.wrap_width(), &m);
        let (cx, cy, ch) = editor_view::entry_caret(&entry, col, &m, wrap_cols, 0.0);
        let rows = entry.rows.max(1) as f64;
        let caret_row = (cy / m.line_h).round() as f64;
        let caret_pos = line as f64 + caret_row / rows; // scroll value that puts the caret row on top
        if caret_pos < scroll {
            self.doc_mut().view.scroll_line = caret_pos;
        } else {
            // Height from the scroll position to the caret row's bottom.
            let mut h = 0.0f32;
            let first = scroll.floor() as usize;
            let mut fits = true;
            if first == line {
                h = cy + ch - ((scroll - first as f64) * rows) as f32 * m.line_h;
            } else {
                let frac = (scroll - first as f64) as f32;
                let e0 = self.measure_line(first);
                h += e0.height(&m) * (1.0 - frac);
                let mut l = first + 1;
                while l < line && h <= text_h {
                    h += self.measure_line(l).height(&m);
                    l += 1;
                }
                if h > text_h {
                    fits = false;
                } else {
                    h += cy + ch;
                }
            }
            if !fits || h > text_h {
                // Put the caret row at the bottom.
                let mut need = text_h - (cy + ch);
                let mut l = line;
                let mut pos = line as f64;
                if need < 0.0 {
                    pos = caret_pos;
                } else {
                    // Rows above within the caret line.
                    let above = cy;
                    if above > need {
                        let skip = ((above - need) / m.line_h).ceil();
                        pos = line as f64 + skip as f64 / rows;
                        need = -1.0;
                    } else {
                        need -= above;
                    }
                    while need > 0.0 && l > 0 {
                        l -= 1;
                        let e = self.measure_line(l);
                        let eh = e.height(&m);
                        if eh <= need {
                            need -= eh;
                            pos = l as f64;
                        } else {
                            let r = e.rows.max(1) as f32;
                            let visible_rows = (need / m.line_h).floor();
                            pos = l as f64 + ((r - visible_rows) / r) as f64;
                            need = 0.0;
                        }
                    }
                }
                self.doc_mut().view.scroll_line = pos.max(0.0);
            }
        }
        // Horizontal.
        if !self.wrap_on() {
            let tw = self.geom.text.w() - TEXT_PAD * 2.0;
            let sx = self.doc().view.scroll_x;
            let margin = m.char_w * 4.0;
            if cx < sx + margin.min(tw / 4.0) {
                self.doc_mut().view.scroll_x = (cx - tw / 3.0).max(0.0).min(cx);
                if cx < tw - margin {
                    self.doc_mut().view.scroll_x = 0.0;
                }
            } else if cx > sx + tw - margin {
                // Jump so the caret lands at two thirds of the width (not one character per
                // keystroke): far fewer full repaints while typing at the right edge.
                let target = if cx - sx > tw + margin * 4.0 { cx - tw + margin } else { cx - tw * 2.0 / 3.0 };
                self.doc_mut().view.scroll_x = target.max(0.0).round();
            }
        }
        self.sync_preview_scroll();
    }

    pub fn center_on_caret(&mut self) {
        let head = self.doc().editor.primary().head;
        let line = self.doc().editor.line_of(head) as f64;
        let half = (self.visible_lines() / 2) as f64;
        self.set_scroll(line - half);
        self.ensure_caret_visible();
    }

    pub fn center_on_caret_if_hidden(&mut self) {
        let head = self.doc().editor.primary().head;
        let line = self.doc().editor.line_of(head) as f64;
        let s = self.doc().view.scroll_line;
        if line < s || line > s + self.visible_lines() as f64 - 2.0 {
            self.center_on_caret();
        } else {
            self.ensure_caret_visible();
        }
    }

    /// Screen point (pixels) for a popup near the caret or the window centre.
    pub fn popup_point(&self) -> (i32, i32) {
        let (x, y) = self.caret_rects.first().map(|r| (r.l, r.b)).unwrap_or((self.geom.text.l + 40.0, self.geom.text.t + 40.0));
        let mut pt = windows::Win32::Foundation::POINT { x: (x * self.scale) as i32, y: (y * self.scale) as i32 };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
        }
        (pt.x, pt.y)
    }
}
