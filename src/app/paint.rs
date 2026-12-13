//! Frame painting: tab bar, find bar, editor (gutter, selections, matches, text, carets),
//! scrollbars, Markdown preview, compare view and status bar. All coordinates are DIPs.

use super::compare::CompareButton;
use super::find::FindButton;
use super::logic::{self, StatusInfo, StatusKind};
use super::textinput::TextInput;
use super::{App, Focus, Geom, SCROLL_W, STATUS_H, TAB_H};
use crate::diff::HunkKind;
use crate::syntax::{Lang, Span};
use crate::ui::editor_view::{self, LayoutParams, LineEntry, long_cols};
use crate::ui::gfx::{self, Color, RectF};
use std::collections::HashMap;
use std::rc::Rc;
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, IDWriteTextLayout};

/// Cache of small UI layouts, cleared when fonts change.
#[derive(Default)]
pub struct LayoutCache {
    pub map: HashMap<(usize, u32, String), IDWriteTextLayout>,
    pub gen_: u64,
}

/// What the editor rows of the last GDI frame showed. A row whose signature is unchanged is
/// still correct in the (persistent) frame bitmap and is not drawn again.
pub struct RowMemo {
    /// Everything that affects every row: geometry, scroll, palette, fonts, settings.
    global: u64,
    /// (row top, signature, fully visible) in frame order.
    rows: Vec<(u32, u64, bool)>,
    /// Bottom of the last row (rows below it show only the background).
    tail: u32,
}

fn hash_of<T: std::hash::Hash>(v: &T) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

pub const TEXT_PAD: f32 = 6.0;
pub const DIVIDER_W: f32 = 5.0;
const HIGHLIGHT_BUDGET: usize = 2 * 1024 * 1024;

impl App {
    // ------------------------------------------------------------------ geometry

    pub fn gutter_width(&self) -> f32 {
        if !self.settings.line_numbers || self.docs.is_empty() {
            return 8.0;
        }
        let n = self.doc().editor.line_count().max(99);
        let digits = (n as f64).log10().floor() as usize + 1;
        digits as f32 * self.fonts.m.char_w + 22.0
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
        if self.docs.is_empty() { 0.0 } else { self.doc().view.scroll_x }
    }

    /// Wrap width for the active document (None = no wrap).
    pub fn wrap_width(&self) -> Option<f32> {
        self.wrap_on().then(|| (self.geom.text.w() - TEXT_PAD * 2.0).max(self.fonts.m.char_w * 8.0))
    }

    pub fn visible_lines(&self) -> usize {
        (self.geom.text.h() / self.fonts.m.line_h).max(1.0) as usize
    }

    /// Entry for one line without colours (for measuring).
    pub fn measure_line(&mut self, line: usize) -> Rc<LineEntry> {
        let text = editor_view::line_text(&self.doc().editor.rope, line);
        let p = LayoutParams { dw: &self.dw, fmt: &self.fonts.editor, metrics: self.fonts.m, wrap_width: self.wrap_width(), tab_width: self.doc().editor.tab_width };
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
        let max = (self.view.max_width + TEXT_PAD * 2.0 + self.fonts.m.char_w * 4.0 - self.geom.text.w()).max(0.0);
        let x = x.clamp(0.0, max.max(self.doc().view.scroll_x.min(x.max(0.0))));
        self.doc_mut().view.scroll_x = x.max(0.0);
        self.invalidate();
    }

    /// Scrolls so the primary caret is visible.
    pub fn ensure_caret_visible(&mut self) {
        if self.docs.is_empty() || self.geom.text.h() <= 0.0 {
            return;
        }
        let m = self.fonts.m;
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

    // ------------------------------------------------------------------ frame

    /// Renders the whole frame into the surface.
    pub fn render(&mut self) {
        if self.docs.is_empty() {
            return;
        }
        let a = self.docs.active();
        self.ensure_loaded(a);
        self.layout_geom();
        self.fix_focus();
        self.refresh_matches();
        let (w, h) = self.client;
        let pw = (w * self.scale).ceil() as u32;
        let ph = (h * self.scale).ceil() as u32;
        if self.surface.begin(&mut self.dw, self.hwnd, pw, ph, self.scale).is_err() {
            return;
        }
        self.caret_rects.clear();
        self.a11y_fields.clear();
        self.field_caret = None;
        self.paint_tabs();
        if self.find.bar_height() > 0.0 {
            self.paint_find_bar();
        }
        if self.keys.is_some() {
            self.row_memo = None;
            self.paint_keys();
        } else if self.compare.is_some() {
            self.row_memo = None;
            self.paint_compare();
        } else {
            self.paint_editor();
            if let Some(d) = self.geom.divider {
                let c = if self.mouse.dragging_divider { self.pal.accent } else { self.pal.border };
                self.surface.fill(d, self.pal.chrome_bg);
                self.surface.fill(RectF::new(d.l + 2.0, d.t, d.l + 3.0, d.b), c);
            }
            if let Some(p) = self.geom.preview {
                self.paint_preview(p);
            }
        }
        if let Some(s) = self.geom.status {
            self.paint_status(s);
        }
        // Focus ring of a tab, status item, compare button or compare side.
        let chrome = matches!(self.focus, Focus::TabStrip(_) | Focus::Status(_) | Focus::CompareRight | Focus::CompareButton(_))
            || (self.focus == Focus::Editor && self.compare.is_some() && self.keys.is_none());
        if chrome
            && self.focused
            && let Some(r) = self.chrome_focus_rect()
        {
            outline(&mut self.surface, r, 2.0, self.pal.accent);
        }
        if self.hover_tip.is_some() {
            self.paint_hover_tip();
        }
        // Direct2D frames include the carets (GDI draws them as an overlay when presenting).
        if self.surface.is_d2d() && self.caret_on {
            let rects = self.caret_rects.clone();
            for r in rects {
                self.surface.fill(r, self.pal.caret);
            }
        }
        let _ = self.surface.end();
        self.frame_dirty = false;
        self.update_a11y();
    }

    /// A cached layout for UI text (tab titles, status items, line numbers).
    pub fn cached_layout(&mut self, text: &str, fmt: &IDWriteTextFormat, max_w: f32) -> Option<IDWriteTextLayout> {
        use windows::core::Interface;
        if self.lcache.gen_ != self.font_gen || self.lcache.map.len() > 300 {
            self.lcache.map.clear();
            self.lcache.gen_ = self.font_gen;
        }
        let key = (fmt.as_raw() as usize, max_w.to_bits(), text.to_string());
        if let Some(l) = self.lcache.map.get(&key) {
            return Some(l.clone());
        }
        let l = self.dw.layout_str(text, fmt, max_w.max(1.0), 100.0).ok()?;
        unsafe {
            use windows::Win32::Graphics::DirectWrite::*;
            if max_w < 100_000.0 {
                let _ = l.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, None);
            }
            if fmt.as_raw() == self.fonts.editor.as_raw() {
                let m = self.fonts.m;
                let _ = l.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, m.line_h, m.baseline);
            }
        }
        self.lcache.map.insert(key, l.clone());
        Some(l)
    }

    pub(super) fn text_at(&mut self, text: &str, fmt: &IDWriteTextFormat, x: f32, y: f32, max_w: f32, color: Color) -> f32 {
        let Some(l) = self.cached_layout(text, fmt, max_w) else { return 0.0 };
        let w = gfx::layout_metrics(&l).widthIncludingTrailingWhitespace;
        self.surface.draw_layout(&self.dw, &l, x, y, color, &self.slots);
        w
    }

    pub(super) fn text_width(&mut self, text: &str, fmt: &IDWriteTextFormat) -> f32 {
        self.cached_layout(text, fmt, 100_000.0).map(|l| gfx::layout_metrics(&l).widthIncludingTrailingWhitespace).unwrap_or(0.0)
    }

    // ------------------------------------------------------------------ tabs

    fn paint_tabs(&mut self) {
        let bar = self.geom.tab_bar;
        self.surface.fill(bar, self.pal.chrome_bg);
        let ui = self.fonts.ui.clone();
        let titles: Vec<(String, bool)> = self.docs.iter().map(|d| (d.title(), d.is_dirty())).collect();
        let widths: Vec<f32> = titles.iter().map(|(t, _)| self.text_width(t, &ui)).collect();
        let active = self.docs.active();
        let preview_button = self.geom.preview_button;
        // Right edge of the area for tabs and the new-tab button.
        let tabs_r = if preview_button.is_some() { bar.r - logic::PREVIEW_BUTTON_W } else { bar.r };
        let (slots, scroll) = logic::layout_tabs(&widths, tabs_r - bar.l, active, self.tab_scroll);
        self.tab_scroll = scroll;
        let mut closes = Vec::new();
        let uh = self.fonts.ui_m.line_h;
        for (i, s) in slots.iter().enumerate() {
            let r = RectF::new(s.x, bar.t, s.x + s.w, bar.b);
            if r.r < 0.0 || r.l > tabs_r - logic::NEW_TAB_W {
                closes.push(RectF::default());
                continue;
            }
            let hover = self.mouse.hover_tab == Some(i);
            let bg = if i == active {
                self.pal.tab_active_bg
            } else if hover {
                self.pal.tab_hover_bg
            } else {
                self.pal.chrome_bg
            };
            self.surface.fill(RectF::new(r.l, r.t + 4.0, r.r - 1.0, r.b), bg);
            if i == active {
                self.surface.fill(RectF::new(r.l, r.t + 4.0, r.r - 1.0, r.t + 6.0), self.pal.accent);
            } else {
                self.surface.fill(RectF::new(r.r - 1.0, r.t + 10.0, r.r, r.b - 6.0), self.pal.border);
            }
            let fg = if i == active { self.pal.tab_fg } else { self.pal.tab_fg_inactive };
            let tw = s.w - logic::TAB_PAD * 2.0 - logic::TAB_CLOSE_W;
            let ty = r.t + 4.0 + (r.h() - 4.0 - uh) / 2.0;
            self.text_at(&titles[i].0, &ui, r.l + logic::TAB_PAD, ty, tw, fg);
            // Close button (or the unsaved dot).
            let cr = RectF::xywh(r.r - logic::TAB_CLOSE_W - 6.0, r.t + 4.0 + (r.h() - 4.0 - 18.0) / 2.0, 18.0, 18.0);
            let show_close = hover || i == active || !titles[i].1;
            // A round highlight under the close button while the mouse is on it.
            let hc = self.mouse.hover_close == Some(i);
            if hc {
                self.fill_disc_aa(cr, 8.5, self.pal.button_hover, bg);
            }
            if titles[i].1 && !(hover || hc) {
                // A filled circle in the text colour (black on the light theme).
                self.fill_disc_aa(cr, 4.0, fg, bg);
            } else if show_close {
                self.draw_x(cr, fg, if hc { self.pal.button_hover } else { bg });
            }
            // The target is 24 x 24 DIPs (WCAG 2.5.8), larger than the drawn button.
            closes.push(RectF::new(cr.l - 3.0, cr.t - 3.0, cr.r + 3.0, cr.b + 3.0));
        }
        // New-tab button.
        let end = slots.last().map(|s| s.x + s.w).unwrap_or(0.0).min(tabs_r - logic::NEW_TAB_W);
        let nb = RectF::xywh(end + 2.0, bar.t + 6.0, logic::NEW_TAB_W - 4.0, bar.h() - 8.0);
        if self.mouse.hover_new_tab {
            self.surface.fill(nb, self.pal.button_hover);
        }
        let (cx, cy) = (nb.l + nb.w() / 2.0, nb.t + nb.h() / 2.0);
        self.surface.fill(RectF::new(cx - 5.0, cy - 0.5, cx + 5.0, cy + 0.5), self.pal.tab_fg);
        self.surface.fill(RectF::new(cx - 0.5, cy - 5.0, cx + 0.5, cy + 5.0), self.pal.tab_fg);
        if let Some(pb) = preview_button {
            // Shown pressed while the preview is open.
            let on = self.doc().preview;
            if on || self.mouse.hover_preview_button {
                self.surface.fill(pb, self.pal.button_hover);
            }
            let c = if on { self.pal.accent } else { self.pal.tab_fg };
            self.draw_preview_icon(pb, c);
        }
        self.surface.fill(RectF::new(bar.l, bar.b - 1.0, bar.r, bar.b), self.pal.border);
        self.geom.tabs = slots;
        self.geom.tab_close = closes;
        self.geom.new_tab = nb;
    }

    /// Covers device pixels of `r` with `c` blended over `bg` by `cover(x, y)` (device-pixel
    /// centres), which gives anti-aliased shapes with plain fills.
    fn fill_coverage(&mut self, r: RectF, c: Color, bg: Color, cover: impl Fn(f32, f32) -> f32) {
        let s = self.scale;
        let (x0, y0, x1, y1) = ((r.l * s).floor() as i32, (r.t * s).floor() as i32, (r.r * s).ceil() as i32, (r.b * s).ceil() as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                let a = cover(px as f32 + 0.5, py as f32 + 0.5).clamp(0.0, 1.0);
                if a > 0.0 {
                    self.surface.fill(RectF::xywh(px as f32 / s, py as f32 / s, 1.0 / s, 1.0 / s), bg.mix(c, a));
                }
            }
        }
    }

    /// The close "x" centred in `r`: anti-aliased strokes 1.25 DIPs wide with arms of 3.5 DIPs,
    /// blended over `bg` (the colour under it).
    pub(super) fn draw_x(&mut self, r: RectF, c: Color, bg: Color) {
        let s = self.scale;
        let (cx, cy) = ((r.l + r.w() / 2.0) * s, (r.t + r.h() / 2.0) * s);
        let (h, w) = (3.5 * s, 1.25 * s);
        let seg = |x: f32, y: f32, dx: f32| {
            // Distance to the segment from (cx-h, cy-h*dx) to (cx+h, cy+h*dx).
            let (vx, vy) = (x - cx, y - cy);
            let t = ((vx + vy * dx) / 2.0).clamp(-h, h);
            let (qx, qy) = (vx - t, vy - t * dx);
            (qx * qx + qy * qy).sqrt()
        };
        self.fill_coverage(r, c, bg, |x, y| {
            let d = seg(x, y, 1.0).min(seg(x, y, -1.0));
            w / 2.0 + 0.5 - d
        });
    }

    /// An anti-aliased disc of `radius` DIPs centred in `r`.
    fn fill_disc_aa(&mut self, r: RectF, radius: f32, c: Color, bg: Color) {
        let s = self.scale;
        let (cx, cy, rad) = ((r.l + r.w() / 2.0) * s, (r.t + r.h() / 2.0) * s, radius * s);
        self.fill_coverage(r, c, bg, |x, y| rad + 0.5 - ((x - cx).powi(2) + (y - cy).powi(2)).sqrt());
    }

    /// The Markdown preview toggle: a page split in two, source lines on the left and a
    /// rendered heading and lines on the right.
    fn draw_preview_icon(&mut self, r: RectF, c: Color) {
        let s = self.scale;
        let snap = |v: f32| (v * s).round() / s;
        let px = 1.0 / s;
        let (w, h) = (16.0, 12.0);
        let l = snap(r.l + (r.w() - w) / 2.0);
        let t = snap(r.t + (r.h() - h) / 2.0);
        let (rr, b) = (l + snap(w), t + snap(h));
        // Outline and the split.
        self.surface.fill(RectF::new(l, t, rr, t + px), c);
        self.surface.fill(RectF::new(l, b - px, rr, b), c);
        self.surface.fill(RectF::new(l, t, l + px, b), c);
        self.surface.fill(RectF::new(rr - px, t, rr, b), c);
        let mid = snap(l + w / 2.0);
        self.surface.fill(RectF::new(mid, t, mid + px, b), c);
        // Source lines.
        for (k, len) in [(3.0, 4.0), (6.0, 5.0), (9.0, 3.0)] {
            let y = snap(t + k);
            self.surface.fill(RectF::new(l + snap(2.0), y, l + snap(2.0 + len), y + px), c);
        }
        // Rendered: a heading bar and two lines.
        let y = snap(t + 3.0);
        self.surface.fill(RectF::new(mid + snap(2.0), y - px, mid + snap(6.0), y + px), c);
        for k in [6.0, 9.0] {
            let y = snap(t + k);
            self.surface.fill(RectF::new(mid + snap(2.0), y, mid + snap(6.0), y + px), c);
        }
    }

    // ------------------------------------------------------------------ editor

    pub fn paint_editor(&mut self) {
        let g = self.geom.clone();
        let m = self.fonts.m;
        let idx = self.docs.active();
        let id = self.docs.as_slice()[idx].id;
        let rope = self.docs.as_slice()[idx].editor.rope.clone();
        let scroll = self.docs.as_slice()[idx].view.scroll_line;
        let scroll_x = if self.wrap_on() { 0.0 } else { self.docs.as_slice()[idx].view.scroll_x };
        let wrap = self.wrap_width();
        let wrap_cols = long_cols(wrap, &m);
        let syntax_on = self.settings.syntax_highlighting;
        let mut need_more = false;
        // Unknown keys of settings.json, underlined.
        let marks = self.settings_marks();
        {
            let params = LayoutParams { dw: &self.dw, fmt: &self.fonts.editor, metrics: m, wrap_width: wrap, tab_width: self.doc().editor.tab_width };
            let mut hl = if syntax_on { self.hl.get_mut(&id) } else { None };
            let selected: Vec<(usize, usize)> = self.docs.as_slice()[idx].editor.selections().iter().filter(|s| !s.is_empty()).map(|s| (s.start(), s.end())).collect();
            let mut spans_for_lines = |first: usize, lines: &[String]| -> Vec<Vec<Span>> {
                let Some(h) = hl.as_deref_mut() else { return Vec::new() };
                if h.lang == crate::syntax::Lang::Plain {
                    return Vec::new();
                }
                if !h.catch_up(&rope, first, HIGHLIGHT_BUDGET) {
                    need_more = true;
                    return Vec::new();
                }
                match h.state_at(&rope, first) {
                    Some(st) => {
                        let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
                        h.highlight_lines(&refs, st)
                    }
                    None => Vec::new(),
                }
            };
            let mut spans_for = |first: usize, lines: &[String]| -> Vec<Vec<Span>> {
                let spans = spans_for_lines(first, lines);
                if selected.is_empty() {
                    return spans;
                }
                // Selected text is drawn in the selection foreground (see `Tok::Selected`).
                spans
                    .into_iter()
                    .enumerate()
                    .map(|(i, line_spans)| {
                        if line_spans.is_empty() {
                            return line_spans;
                        }
                        let text = &lines[i];
                        let ls = rope.line_to_char((first + i).min(rope.len_lines().saturating_sub(1)));
                        let le = ls + text.chars().count();
                        let byte_at = |c: usize| text.char_indices().nth(c).map(|(b, _)| b).unwrap_or(text.len()) as u32;
                        let ranges: Vec<(u32, u32)> =
                            selected.iter().filter(|&&(a, b)| a < le && b > ls).map(|&(a, b)| (byte_at(a.max(ls) - ls), byte_at(b.min(le) - ls))).collect();
                        if ranges.is_empty() { line_spans } else { logic::overlay_selected(&line_spans, &ranges) }
                    })
                    .collect()
            };
            self.view.layout(&params, &rope, scroll, g.text.h(), self.font_gen, &mut spans_for);
        }
        if need_more {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), super::TIMER_HIGHLIGHT, 1, None);
            }
        }
        let tx = g.text.l + TEXT_PAD - scroll_x;
        let ty = g.text.t;
        let ed = &self.docs.as_slice()[idx].editor;
        let sels: Vec<crate::editor::Selection> = ed.selections().to_vec();
        let primary_sel = ed.primary();
        let caret_lines: Vec<usize> = sels.iter().filter(|s| s.is_empty()).map(|s| rope.char_to_line(s.head)).collect();
        let active_lines: Vec<usize> = sels.iter().map(|s| rope.char_to_line(s.head)).collect();
        let focused_editor = self.focus == Focus::Editor && self.focused;
        let placed = self.view.placed.clone();
        let vis_start = placed.first().map(|p| p.start_char).unwrap_or(0);
        let vis_end = placed.last().map(|p| p.start_char + p.entry.chars + 1).unwrap_or(0);
        let show_matches = self.find.open && !self.find.matches.is_empty();

        // Which rows must be drawn: all of them, or only those that changed since the last
        // frame (GDI keeps the previous frame in its bitmap; Direct2D does not). After a
        // vertical scroll by whole device pixels, kept rows are moved with ScrollDC instead.
        let global = hash_of(&format!(
            "{:?}|{:?}|{:?}|{:?}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{}",
            g.editor,
            g.gutter,
            g.text,
            g.preview_button,
            scroll_x.to_bits(),
            self.font_gen,
            self.scale,
            self.settings.line_numbers,
            self.settings.highlight_current_line,
            focused_editor,
            self.pal,
            m,
            self.docs.as_slice()[idx].id,
        ));
        let sel_parts_of = |p: &editor_view::Placed| -> Vec<(usize, usize, bool)> {
            let (ls, le) = (p.start_char, p.start_char + p.entry.chars);
            sels.iter().filter(|s| !s.is_empty() && s.end() >= ls && s.start() <= le).map(|s| (s.start().max(ls) - ls, s.end().min(le) - ls, s.end() > le)).collect()
        };
        let all_parts: Vec<Vec<(usize, usize, bool)>> = placed.iter().map(sel_parts_of).collect();
        let row_sig = |(k, p): (usize, &editor_view::Placed)| -> u64 {
            let (ls, le) = (p.start_char, p.start_char + p.entry.chars);
            let sel_parts = &all_parts[k];
            // The selection outline of a row depends on the rows above and below.
            let near = (k.checked_sub(1).map(|i| &all_parts[i]), all_parts.get(k + 1));
            let match_parts: Vec<(usize, usize, bool)> = if show_matches {
                let ms = &self.find.matches;
                let first = ms.partition_point(|r| r.end < ls);
                ms[first..]
                    .iter()
                    .take_while(|r| r.start <= le)
                    .map(|r| (r.start.max(ls) - ls, r.end.min(le) - ls, r.start == primary_sel.start() && r.end == primary_sel.end()))
                    .collect()
            } else {
                Vec::new()
            };
            let mark_parts: Vec<(usize, usize)> = marks.iter().filter(|mk| mk.0 <= le && mk.1 > ls).map(|mk| (mk.0.max(ls) - ls, mk.1.min(le) - ls)).collect();
            hash_of(&(p.line, p.entry.serial, caret_lines.contains(&p.line), active_lines.contains(&p.line), sel_parts, near, match_parts, mark_parts))
        };
        let sigs: Vec<u64> = placed.iter().enumerate().map(row_sig).collect();
        let text_h = g.text.h();
        let fully_visible = |p: &editor_view::Placed| p.y >= -0.001 && p.y + p.entry.height(&m) <= text_h + 0.001;
        let tail = placed.last().map(|p| p.y + p.entry.height(&m)).unwrap_or(0.0);
        let memo = if self.surface.is_d2d() { None } else { self.row_memo.take().filter(|mm| mm.global == global) };
        // (dirty rows, vertical shift applied to the old frame in DIPs)
        let (dirty, shift): (Vec<bool>, f32) = match &memo {
            None => (vec![true; placed.len()], 0.0),
            Some(mm) => {
                // Old rows by signature: (top, was fully visible).
                let old: HashMap<u64, (f32, bool)> = mm.rows.iter().map(|&(y, sig, full)| (sig, (f32::from_bits(y), full))).collect();
                // The most common move of unchanged rows.
                let mut moves: HashMap<u32, usize> = HashMap::new();
                for (p, sig) in placed.iter().zip(&sigs) {
                    if let Some(&(oy, true)) = old.get(sig) {
                        *moves.entry((p.y - oy).to_bits()).or_default() += 1;
                    }
                }
                let best = moves.into_iter().max_by_key(|&(_, n)| n).map(|(d, _)| f32::from_bits(d)).unwrap_or(0.0);
                let px = best * self.scale;
                let shift = if best != 0.0 && (px - px.round()).abs() < 0.001 && best.abs() < text_h { best } else { 0.0 };
                let dirty = placed
                    .iter()
                    .zip(&sigs)
                    .map(|(p, sig)| match old.get(sig) {
                        Some(&(oy, full)) => !(full && fully_visible(p) && p.y - oy == shift) && !(shift == 0.0 && p.y == oy),
                        None => true,
                    })
                    .collect();
                (dirty, shift)
            }
        };
        // Row bounds: a row's bottom is computed exactly like the next row's top, and every
        // fill of a row stays inside them, so redrawing a row never leaves pixels in another.
        let row_top = |p: &editor_view::Placed| ty + p.y;
        let row_bottom = |p: &editor_view::Placed| ty + (p.y + p.entry.height(&m));
        let clip_row = |r: RectF, p: &editor_view::Placed| RectF::new(r.l, r.t.max(row_top(p)), r.r, r.b.min(row_bottom(p)));
        let s = &mut self.surface;
        match &memo {
            None => {
                s.fill(g.editor, self.pal.bg);
                s.fill(g.gutter, self.pal.gutter_bg);
            }
            Some(mm) => {
                let row_bg = |s: &mut gfx::Surface, t: f32, b: f32| {
                    let (t, b) = (t.max(g.editor.t), b.min(g.editor.b));
                    if b > t {
                        s.fill(RectF::new(g.editor.l, t, g.editor.r, b), self.pal.bg);
                        s.fill(RectF::new(g.gutter.l, t, g.gutter.r, b), self.pal.gutter_bg);
                    }
                };
                let mut old_tail = f32::from_bits(mm.tail);
                if shift != 0.0
                    && let Some(hdc) = s.memory_dc()
                {
                    // Move the gutter and text pixels; the band that scrolls in is cleared.
                    let sc = self.scale;
                    let rc = windows::Win32::Foundation::RECT {
                        left: (g.editor.l * sc).round() as i32,
                        top: (g.text.t * sc).round() as i32,
                        right: (g.vscroll.l * sc).round() as i32,
                        bottom: (g.text.b * sc).round() as i32,
                    };
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::ScrollDC(hdc, 0, (shift * sc).round() as i32, Some(&rc), Some(&rc), None, None);
                    }
                    if shift > 0.0 {
                        row_bg(s, g.text.t, g.text.t + shift);
                    } else {
                        row_bg(s, g.text.b + shift, g.text.b);
                    }
                    old_tail += shift;
                }
                // Clear each changed row, and the area below the last row if that moved.
                for (p, d) in placed.iter().zip(&dirty) {
                    if *d {
                        row_bg(s, row_top(p), row_bottom(p));
                    }
                }
                if old_tail != tail {
                    row_bg(s, ty + old_tail.min(tail), g.editor.b);
                }
            }
        }
        s.push_clip(g.text);
        // Current line.
        if self.settings.highlight_current_line {
            for (p, _) in placed.iter().zip(&dirty).filter(|(_, d)| **d) {
                if caret_lines.contains(&p.line) {
                    s.fill(RectF::new(g.text.l, row_top(p), g.text.r, row_bottom(p)), self.pal.current_line);
                }
            }
        }
        // Find matches.
        if self.find.open && !self.find.matches.is_empty() {
            let ms = &self.find.matches;
            let first = ms.partition_point(|r| r.end < vis_start);
            let primary = ed.primary();
            for r in ms[first..].iter().take_while(|r| r.start <= vis_end) {
                let cur = r.start == primary.start() && r.end == primary.end();
                let c = if cur { self.pal.find_current } else { self.pal.find_match };
                for (p, _) in placed.iter().zip(&dirty).filter(|(_, d)| **d) {
                    let (ls, le) = (p.start_char, p.start_char + p.entry.chars);
                    if r.end < ls || r.start > le {
                        continue;
                    }
                    let a = r.start.max(ls) - ls;
                    let b = r.end.min(le) - ls;
                    let b = if b == a { a + 1 } else { b };
                    for rr in editor_view::entry_range_rects(&p.entry, a, b, &m, wrap_cols) {
                        let box_ = RectF::new(tx + rr.l, ty + p.y + rr.t, tx + rr.r.max(rr.l + 2.0), ty + p.y + rr.b);
                        s.fill(clip_row(box_, p), c);
                        // An outline too, so matches are not shown by colour alone.
                        for edge in [
                            RectF::new(box_.l, box_.t, box_.r, box_.t + 1.0),
                            RectF::new(box_.l, box_.b - 1.0, box_.r, box_.b),
                            RectF::new(box_.l, box_.t, box_.l + 1.0, box_.b),
                            RectF::new(box_.r - 1.0, box_.t, box_.r, box_.b),
                        ] {
                            s.fill(clip_row(edge, p), self.pal.find_border);
                        }
                    }
                }
            }
        }
        // Selections, outlined while the editor has focus.
        let sel_c = if focused_editor { self.pal.selection } else { self.pal.selection_inactive };
        let border = Some(if focused_editor { self.pal.selection_border } else { self.pal.selection_border_inactive });
        for sel in sels.iter().filter(|s| !s.is_empty()) {
            if sel.end() < vis_start || sel.start() > vis_end {
                continue;
            }
            // Rectangles of the selection on every row on screen, in order (and their line).
            let mut rects: Vec<(usize, RectF)> = Vec::new();
            for (k, p) in placed.iter().enumerate() {
                let (ls, le) = (p.start_char, p.start_char + p.entry.chars);
                if sel.end() < ls || sel.start() > le {
                    continue;
                }
                let a = sel.start().max(ls) - ls;
                let b = sel.end().min(le) - ls;
                let mut rs: Vec<RectF> =
                    editor_view::entry_range_rects(&p.entry, a, b, &m, wrap_cols).iter().map(|rr| RectF::new(tx + rr.l, ty + p.y + rr.t, tx + rr.r, ty + p.y + rr.b)).collect();
                // The line break is selected too.
                if sel.end() > le {
                    let (ex, ey, _) = editor_view::entry_caret(&p.entry, p.entry.chars, &m, wrap_cols, 0.0);
                    let eol = RectF::xywh(tx + ex, ty + p.y + ey, m.char_w * 0.6, m.line_h);
                    match rs.last_mut() {
                        Some(last) if (last.t - eol.t).abs() < 0.5 && (last.r - eol.l).abs() < 1.0 => last.r = eol.r,
                        _ => rs.push(eol),
                    }
                }
                rects.extend(rs.into_iter().filter(|r| r.r > r.l).map(|r| (k, r)));
            }
            for (j, &(k, r)) in rects.iter().enumerate() {
                if !dirty[k] {
                    continue;
                }
                let p = &placed[k];
                s.fill(clip_row(r, p), sel_c);
                let Some(bc) = border else { continue };
                // On whole device pixels, so the line is never blended away.
                let px = |v: f32| (v * self.scale).round() / self.scale;
                let r = RectF::new(px(r.l), px(r.t), px(r.r), px(r.b));
                let w = 1.0 / self.scale;
                s.fill(clip_row(RectF::new(r.l, r.t, r.l + w, r.b), p), bc);
                s.fill(clip_row(RectF::new(r.r - w, r.t, r.r, r.b), p), bc);
                // Top and bottom edges where the row above or below is not selected.
                let snap = |o: RectF| RectF::new(px(o.l), px(o.t), px(o.r), px(o.b));
                let above = j.checked_sub(1).map(|i| snap(rects[i].1)).filter(|o| (o.b - r.t).abs() < 0.5);
                for (l, rr) in uncovered(r.l, r.r, above) {
                    s.fill(clip_row(RectF::new(l, r.t, rr, r.t + w), p), bc);
                }
                let below = rects.get(j + 1).map(|x| snap(x.1)).filter(|o| (o.t - r.b).abs() < 0.5);
                for (l, rr) in uncovered(r.l, r.r, below) {
                    s.fill(clip_row(RectF::new(l, r.b - w, rr, r.b), p), bc);
                }
            }
        }
        // Text, clipped to its row so a redrawn row never paints over a row that is kept.
        for (p, _) in placed.iter().zip(&dirty).filter(|(_, d)| **d) {
            let y = ty + p.y;
            let row = RectF::new(g.text.l, row_top(p).max(g.text.t), g.text.r, row_bottom(p).min(g.text.b));
            if row.b <= row.t {
                continue;
            }
            s.push_clip(row);
            if let Some(l) = &p.entry.layout {
                s.draw_layout(&self.dw, l, tx, y, self.pal.fg, &self.slots);
            } else if p.entry.long {
                draw_long_line(s, &self.dw, &self.fonts.editor, &p.entry, tx, y, scroll_x, g.text.w(), &m, wrap_cols, self.pal.fg, &self.slots);
            }
            // Wavy underline under unknown settings.
            let (ls, le) = (p.start_char, p.start_char + p.entry.chars);
            for mk in marks.iter().filter(|mk| mk.0 < le && mk.1 > ls) {
                for rr in editor_view::entry_range_rects(&p.entry, mk.0.max(ls) - ls, mk.1.min(le) - ls, &m, wrap_cols) {
                    squiggle(s, tx + rr.l, tx + rr.r, y + rr.b - 3.0, self.scale, self.pal.error);
                }
            }
        }
        s.pop_clip();
        // Carets.
        if focused_editor || self.mouse.selecting {
            for sel in &sels {
                if let Some((x, y, h)) = self.view.caret_xy(&rope, sel.head, &m, wrap_cols) {
                    let cw = self.caret_width().max(2.0);
                    let r = RectF::xywh(tx + x - cw / 2.0, ty + y, cw, h);
                    if r.r >= g.text.l && r.l <= g.text.r && r.b > g.text.t && r.t < g.text.b {
                        self.caret_rects.push(RectF::new(r.l.max(g.text.l), r.t.max(g.text.t), r.r.min(g.text.r), r.b.min(g.text.b)));
                    }
                }
            }
        }
        // Gutter: line numbers.
        if self.settings.line_numbers {
            let fmt = self.fonts.editor.clone();
            self.surface.push_clip(g.gutter);
            for (p, _) in placed.iter().zip(&dirty).filter(|(_, d)| **d) {
                let num = (p.line + 1).to_string();
                let c = if active_lines.contains(&p.line) { self.pal.gutter_fg_active } else { self.pal.gutter_fg };
                let w = self.text_width(&num, &fmt);
                self.text_at(&num, &fmt, g.gutter.r - 12.0 - w, ty + p.y, 100_000.0, c);
            }
            self.surface.pop_clip();
        }
        if !self.surface.is_d2d() {
            self.row_memo = Some(RowMemo { global, rows: placed.iter().zip(&sigs).map(|(p, sig)| (p.y.to_bits(), *sig, fully_visible(p))).collect(), tail: tail.to_bits() });
        }
        // Scrollbars.
        let total = rope.len_lines().saturating_sub(1) as f64;
        let visible = (g.text.h() / m.line_h) as f64;
        self.paint_vscroll(g.vscroll, scroll, total, visible);
        if let Some(hs) = g.hscroll {
            let content = self.view.max_width + TEXT_PAD * 2.0 + m.char_w * 4.0;
            self.paint_hscroll(hs, scroll_x, content, g.text.w());
        }
    }

    pub fn vthumb(track: RectF, scroll: f64, total: f64, visible: f64) -> RectF {
        let th = track.h();
        let span = total + visible;
        let h = ((visible / span.max(1.0)) as f32 * th).clamp(24.0_f32.min(th), th);
        let t = if total <= 0.0 { 0.0 } else { (scroll / total) as f32 * (th - h) };
        RectF::xywh(track.l + 3.0, track.t + t, track.w() - 6.0, h)
    }

    fn paint_vscroll(&mut self, track: RectF, scroll: f64, total: f64, visible: f64) {
        self.surface.fill(track, self.pal.bg);
        if total <= 0.0 {
            return;
        }
        let thumb = Self::vthumb(track, scroll, total, visible);
        let c = if self.mouse.hover_vscroll || self.mouse.dragging_vscroll.is_some() { self.pal.scroll_thumb_hover } else { self.pal.scroll_thumb };
        self.surface.fill(thumb, c);
        // Match markers.
        if self.find.open && !self.find.matches.is_empty() && !self.docs.is_empty() {
            let rope = self.doc().editor.rope.clone();
            let lines = rope.len_lines().max(1) as f32;
            let mut last_y = -10.0;
            for r in self.find.matches.iter().take(20_000) {
                let l = rope.char_to_line(r.start.min(rope.len_chars())) as f32;
                let y = track.t + l / lines * track.h();
                if y - last_y >= 2.0 {
                    self.surface.fill(RectF::xywh(track.r - 4.0, y, 3.0, 2.0), self.pal.find_current);
                    last_y = y;
                }
            }
        }
    }

    pub fn hthumb(track: RectF, scroll_x: f32, content: f32, view_w: f32) -> RectF {
        let tw = track.w();
        let w = (view_w / content.max(view_w) * tw).clamp(24.0_f32.min(tw), tw);
        let max = (content - view_w).max(1.0);
        RectF::xywh(track.l + (scroll_x / max).min(1.0) * (tw - w), track.t + 3.0, w, track.h() - 6.0)
    }

    fn paint_hscroll(&mut self, track: RectF, scroll_x: f32, content: f32, view_w: f32) {
        self.surface.fill(track, self.pal.bg);
        let thumb = Self::hthumb(track, scroll_x, content, view_w);
        let c = if self.mouse.hover_hscroll || self.mouse.dragging_hscroll.is_some() { self.pal.scroll_thumb_hover } else { self.pal.scroll_thumb };
        self.surface.fill(thumb, c);
    }

    // ------------------------------------------------------------------ find bar

    fn paint_find_bar(&mut self) {
        let Some(bar) = self.geom.find_bar else { return };
        self.surface.fill(bar, self.pal.chrome_bg);
        self.surface.fill(RectF::new(bar.l, bar.b - 1.0, bar.r, bar.b), self.pal.border);
        let ui = self.fonts.ui.clone();
        // Sizes follow the Windows "Text size" setting.
        let u = self.ui_scale();
        let mut hits: Vec<(RectF, FindButton)> = Vec::new();
        let row_h = 26.0 * u;
        let y0 = bar.t + 4.0 * u;
        let ty = y0 + (row_h - self.fonts.ui_m.line_h) / 2.0;
        if self.find.goto.is_some() {
            let w = self.text_at("Go to line:", &ui, 10.0 * u, ty, 200.0 * u, self.pal.fg);
            let fr = RectF::xywh(20.0 * u + w, y0, 160.0 * u, row_h);
            let t = self.find.goto.take().unwrap();
            self.paint_field(fr, &t, self.focus == Focus::Goto, 13);
            self.find.goto = Some(t);
            hits.push((fr, FindButton::GotoField));
            self.text_at("line or line:column, Enter to go, Esc to close", &ui, fr.r + 12.0 * u, ty, bar.w() - fr.r - 60.0 * u, self.pal.muted);
            let cb = RectF::xywh(bar.r - 34.0 * u, y0, 26.0 * u, row_h);
            let hover = self.find.hover == Some(FindButton::Close);
            self.paint_button(cb, "", false, hover);
            self.draw_x(cb, self.pal.fg, if hover { self.pal.button_hover } else { self.pal.button_bg });
            hits.push((cb, FindButton::Close));
            self.paint_bar_focus(&hits);
            self.find.hits = hits;
            return;
        }
        // Toggle replace.
        let tb = RectF::xywh(6.0 * u, y0, 22.0 * u, row_h);
        self.paint_button(tb, if self.find.replace { "\u{25BE}" } else { "\u{25B8}" }, false, self.find.hover == Some(FindButton::ToggleReplace));
        hits.push((tb, FindButton::ToggleReplace));
        let field_w = (bar.w() * 0.35).clamp(160.0 * u, 420.0 * u);
        let fr = RectF::xywh(34.0 * u, y0, field_w, row_h);
        let t = std::mem::take(&mut self.find.find);
        self.paint_field(fr, &t, self.focus == Focus::Find, 11);
        self.find.find = t;
        hits.push((fr, FindButton::FindField));
        let mut x = fr.r + 8.0 * u;
        let counter = self.match_counter();
        let cc = if self.find.error.is_some() { self.pal.error } else { self.pal.muted };
        let cw = self.text_at(&counter, &ui, x, ty, 180.0 * u, cc);
        x += cw.max(70.0 * u) + 8.0 * u;
        for (label, b, on) in [
            ("Aa", FindButton::Case, self.find.case),
            ("W", FindButton::Word, self.find.word),
            (".*", FindButton::Regex, self.find.regex),
            ("All tabs", FindButton::AllTabs, self.find.all_tabs),
        ] {
            let w = self.text_width(label, &ui) + 14.0 * u;
            let r = RectF::xywh(x, y0, w.max(28.0 * u), row_h);
            self.paint_button(r, label, on, self.find.hover == Some(b));
            hits.push((r, b));
            x = r.r + 4.0 * u;
        }
        x += 6.0 * u;
        for (label, b) in [("\u{2191}", FindButton::Prev), ("\u{2193}", FindButton::Next)] {
            let r = RectF::xywh(x, y0, 28.0 * u, row_h);
            self.paint_button(r, label, false, self.find.hover == Some(b));
            hits.push((r, b));
            x = r.r + 4.0 * u;
        }
        let cb = RectF::xywh(bar.r - 34.0 * u, y0, 26.0 * u, row_h);
        let hover = self.find.hover == Some(FindButton::Close);
        self.paint_button(cb, "", false, hover);
        self.draw_x(cb, self.pal.fg, if hover { self.pal.button_hover } else { self.pal.button_bg });
        hits.push((cb, FindButton::Close));
        if self.find.replace {
            let y1 = y0 + row_h + 6.0 * u;
            let rr = RectF::xywh(34.0 * u, y1, field_w, row_h);
            let t = std::mem::take(&mut self.find.repl);
            self.paint_field(rr, &t, self.focus == Focus::Replace, 12);
            self.find.repl = t;
            hits.push((rr, FindButton::ReplaceField));
            let mut x = rr.r + 8.0 * u;
            for (label, b) in [("Replace", FindButton::ReplaceOne), ("Replace All", FindButton::ReplaceAll)] {
                let w = self.text_width(label, &ui) + 16.0 * u;
                let r = RectF::xywh(x, y1, w, row_h);
                self.paint_button(r, label, false, self.find.hover == Some(b));
                hits.push((r, b));
                x = r.r + 4.0 * u;
            }
        }
        self.paint_bar_focus(&hits);
        self.find.hits = hits;
    }

    /// The focus ring of the bar button that has keyboard focus.
    fn paint_bar_focus(&mut self, hits: &[(RectF, FindButton)]) {
        let Focus::FindButton(b) = self.focus else { return };
        if !self.focused {
            return;
        }
        if let Some(&(r, _)) = hits.iter().find(|(_, h)| *h == b) {
            outline(&mut self.surface, r, 2.0, self.pal.accent);
        }
    }

    pub(super) fn paint_button(&mut self, r: RectF, label: &str, on: bool, hover: bool) {
        let bg = if on {
            self.pal.button_on
        } else if hover {
            self.pal.button_hover
        } else {
            self.pal.button_bg
        };
        self.surface.fill(r, bg);
        if on {
            // Pressed is also shown by a bar, not by colour alone.
            self.surface.fill(RectF::new(r.l + 3.0, r.b - 3.0, r.r - 3.0, r.b - 1.0), self.pal.fg);
        }
        if !label.is_empty() {
            let ui = self.fonts.ui.clone();
            let w = self.text_width(label, &ui);
            self.text_at(label, &ui, r.l + (r.w() - w) / 2.0, r.t + (r.h() - self.fonts.ui_m.line_h) / 2.0, r.w(), self.pal.fg);
        }
    }

    /// Paints a single-line input field (text, selection, caret).
    /// Draws a one-line field; `id` is its accessibility node (positions are recorded for it).
    pub(super) fn paint_field(&mut self, r: RectF, t: &TextInput, focused: bool, id: u32) {
        self.surface.fill(r, if focused { self.pal.accent } else { self.pal.input_border });
        // The focused field has a 2 DIP border in the accent colour.
        let bw = if focused { 2.0 } else { 1.0 };
        let inner = RectF::new(r.l + bw, r.t + bw, r.r - bw, r.b - bw);
        self.surface.fill(inner, self.pal.input_bg);
        let ui = self.fonts.ui.clone();
        let text = t.text();
        let Ok(l) = self.dw.layout_str(&text, &ui, 100_000.0, 100.0) else { return };
        let x0 = inner.l + 6.0 - t.scroll_x;
        let y0 = inner.t + (inner.h() - self.fonts.ui_m.line_h) / 2.0;
        self.surface.push_clip(inner);
        let to_u16 = |c: usize| -> u32 { text.chars().take(c).map(|ch| ch.len_utf16() as u32).sum() };
        for s in t.ed.selections() {
            if !s.is_empty() {
                let (a, b) = (to_u16(s.start()), to_u16(s.end()));
                for rr in gfx::range_rects(&l, a, b - a) {
                    self.surface.fill(RectF::new(x0 + rr.l, y0 + rr.t, x0 + rr.r, y0 + rr.b), if focused { self.pal.selection } else { self.pal.selection_inactive });
                }
                // Selected text in the selection foreground.
                gfx::set_effect(&self.dw, &l, crate::syntax::Tok::Selected as usize, a, b - a);
            }
        }
        self.surface.draw_layout(&self.dw, &l, x0, y0, self.pal.fg, &self.slots);
        // Exact character positions, for UI Automation.
        let mut xs = Vec::with_capacity(text.len() + 1);
        let mut u = 0u32;
        xs.push(x0 + gfx::hit_position(&l, 0, false).0);
        for ch in text.chars().take(2000) {
            u += ch.len_utf16() as u32;
            xs.push(x0 + gfx::hit_position(&l, u, false).0);
        }
        self.a11y_fields.push((id, RectF::new(inner.l, y0, inner.r, y0 + self.fonts.ui_m.line_h), xs));
        if focused {
            let (cx, _, _) = gfx::hit_position(&l, to_u16(t.ed.primary().head), false);
            let caret = RectF::xywh(x0 + cx, y0, self.caret_width().max(1.5), self.fonts.ui_m.line_h);
            self.surface.fill(caret, self.pal.caret);
            self.field_caret = Some(caret);
        }
        self.surface.pop_clip();
    }

    // ------------------------------------------------------------------ status bar

    fn paint_status(&mut self, r: RectF) {
        self.surface.fill(r, self.pal.status_bg);
        self.surface.fill(RectF::new(r.l, r.t, r.r, r.t + 1.0), self.pal.border);
        let d = self.doc();
        let e = &d.editor;
        let p = e.primary();
        let line = e.line_of(p.head);
        let col = crate::editor::movement::display_col(&e.rope, p.head, e.tab_width);
        let sel_chars: usize = e.selections().iter().map(|s| s.len()).sum();
        let sel_lines = if p.is_empty() { 0 } else { e.line_of(p.end()) - e.line_of(p.start()) + 1 };
        let lang = self.current_lang();
        let enc = d.encoding.name();
        let le = d.line_ending.name();
        let msg = if self.status_msg.is_empty() && !d.loaded { "Loading...".to_string() } else { self.status_msg.clone() };
        let info = StatusInfo {
            line,
            col,
            sel_chars,
            sel_lines,
            carets: e.selections().len(),
            total_chars: e.len_chars(),
            indent: (e.insert_spaces, e.tab_width),
            encoding: enc,
            line_ending: le,
            language: lang.name(),
            wrap: d.word_wrap,
            modified: d.is_dirty(),
            message: &msg,
        };
        let items = logic::status_items(&info);
        let ui = self.fonts.ui.clone();
        let ty = r.t + (r.h() - self.fonts.ui_m.line_h) / 2.0;
        let mut hits = Vec::new();
        // Right-aligned items.
        let mut x = r.r - 10.0;
        let mut right: Vec<(StatusKind, String, f32)> = Vec::new();
        for it in items.iter().skip(1).rev() {
            if it.text.is_empty() {
                continue;
            }
            let w = self.text_width(&it.text, &ui) + 16.0;
            x -= w;
            right.push((it.kind, it.text.clone(), x));
        }
        let msg_w = (x - 20.0).max(0.0);
        self.a11y_status = vec![(RectF::new(r.l, r.t, r.l + 10.0 + msg_w, r.b), StatusKind::Message, items[0].text.clone())];
        let mc = if msg.starts_with("Cannot") || msg.contains("failed") { self.pal.error } else { self.pal.status_fg };
        self.text_at(&items[0].text, &ui, r.l + 10.0, ty, msg_w, mc);
        for (kind, text, x) in right {
            let w = self.text_width(&text, &ui) + 16.0;
            let hr = RectF::new(x, r.t + 1.0, x + w, r.b);
            self.a11y_status.push((hr, kind, text.clone()));
            let clickable = matches!(kind, StatusKind::Indent | StatusKind::Encoding | StatusKind::LineEnding | StatusKind::Language | StatusKind::Wrap | StatusKind::Position);
            if clickable && self.mouse.hover_status == Some(kind) {
                self.surface.fill(hr, self.pal.status_hover);
            }
            self.text_at(&text, &ui, x + 8.0, ty, w, self.pal.status_fg);
            if clickable {
                hits.push((hr, kind));
            }
        }
        self.geom.status_hits = hits;
    }

    // ------------------------------------------------------------------ compare

    fn paint_compare(&mut self) {
        let g = self.geom.content;
        let m = self.fonts.m;
        let ui = self.fonts.ui.clone();
        let fmt = self.fonts.editor.clone();
        let header_h = 30.0;
        self.surface.fill(g, self.pal.bg);
        let hdr = RectF::new(g.l, g.t, g.r, g.t + header_h);
        self.surface.fill(hdr, self.pal.chrome_bg);
        self.surface.fill(RectF::new(hdr.l, hdr.b - 1.0, hdr.r, hdr.b), self.pal.border);
        let mut c = self.compare.take().unwrap();
        let half = ((g.w() - SCROLL_W) / 2.0).floor();
        // Buttons (right side of the header).
        let mut hits = Vec::new();
        let mut x = hdr.r - 8.0;
        let ty = hdr.t + (header_h - self.fonts.ui_m.line_h) / 2.0;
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
        self.text_at(&c.left.title, &ui, g.l + 10.0, ty, half - 20.0, self.pal.fg);
        let rt_w = (buttons_l - (g.l + half + 10.0) - 150.0).max(40.0);
        self.text_at(&c.right.title, &ui, g.l + half + 10.0, ty, rt_w, self.pal.fg);
        self.text_at(&status, &ui, g.l + half + 10.0 + rt_w + 10.0, ty, 140.0, self.pal.muted);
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
                    (_, None) => Some(self.pal.diff_filler),
                    (HunkKind::Deleted, _) => Some(self.pal.diff_deleted),
                    (HunkKind::Added, _) => Some(self.pal.diff_added),
                    (HunkKind::Modified, _) => Some(self.pal.diff_modified),
                };
                if let Some(bg) = bg {
                    self.surface.fill(RectF::new(pane.l, y, pane.r, y + m.line_h), bg);
                }
                // Current difference marker.
                if let Some(cr) = cur_row
                    && ri >= cr
                    && c.rows[cr..=ri].iter().all(|r| r.kind != HunkKind::Equal)
                {
                    self.surface.fill(RectF::new(pane.l, y, pane.l + 3.0, y + m.line_h), self.pal.accent);
                }
                let Some(li) = line else { continue };
                let num = (li + 1).to_string();
                let nw = self.text_width(&num, &fmt);
                self.text_at(&num, &fmt, pane.l + gw - 8.0 - nw, y, 100_000.0, self.pal.gutter_fg);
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
                                self.surface.fill(RectF::new(tx + rr.l, y, tx + rr.r, y + m.line_h), self.pal.diff_char);
                            }
                        }
                    }
                    self.surface.draw_layout(&self.dw, &l, tx, y, self.pal.fg, &self.slots);
                }
            }
            self.surface.pop_clip();
            if side == 0 {
                self.surface.fill(RectF::new(pane.r - 1.0, body.t, pane.r, body.b), self.pal.border);
            }
        }
        // Scrollbar with difference markers.
        let track = RectF::new(g.r - SCROLL_W, body.t, g.r, body.b);
        self.surface.fill(track, self.pal.bg);
        let total = c.rows.len().saturating_sub(1) as f64;
        if total > 0.0 {
            let n = c.rows.len() as f32;
            for &d in &c.diffs {
                let kind = c.rows[d].kind;
                let col = match kind {
                    HunkKind::Added => self.pal.diff_added,
                    HunkKind::Deleted => self.pal.diff_deleted,
                    _ => self.pal.diff_modified,
                };
                let len = c.rows[d..].iter().take_while(|r| r.kind != HunkKind::Equal).count() as f32;
                let y = track.t + d as f32 / n * track.h();
                let h = (len / n * track.h()).max(2.0);
                self.surface.fill(RectF::xywh(track.l + 2.0, y, track.w() - 4.0, h), col.mix(self.pal.fg, 0.25));
            }
            let thumb = Self::vthumb(track, c.scroll, total, rows_vis as f64);
            self.surface.fill(RectF::new(thumb.l + 3.0, thumb.t, thumb.r - 3.0, thumb.b), self.pal.scroll_thumb);
        }
        c.hits = hits;
        self.compare = Some(c);
    }
}

/// Draws the visible part of a long line on the monospace grid.
#[allow(clippy::too_many_arguments)]
fn draw_long_line(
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
fn squiggle(s: &mut crate::ui::gfx::Surface, l: f32, r: f32, y: f32, scale: f32, c: Color) {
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

fn uncovered(l: f32, r: f32, other: Option<RectF>) -> Vec<(f32, f32)> {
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

/// Draws a rectangle's border of width `w` (focus rings).
pub(super) fn outline(s: &mut crate::ui::gfx::Surface, r: RectF, w: f32, c: Color) {
    s.fill(RectF::new(r.l, r.t, r.r, r.t + w), c);
    s.fill(RectF::new(r.l, r.b - w, r.r, r.b), c);
    s.fill(RectF::new(r.l, r.t, r.l + w, r.b), c);
    s.fill(RectF::new(r.r - w, r.t, r.r, r.b), c);
}
