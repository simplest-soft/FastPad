//! The tab bar, with anti-aliased shapes and the preview button icon.

use crate::app::App;
use crate::app::logic;
use crate::ui::gfx::{Color, RectF};

/// A tab's title and whether its document has unsaved changes.
struct TabTitle {
    text: String,
    unsaved: bool,
}

impl App {
    pub(super) fn paint_tabs(&mut self) {
        let bar = self.geom.tab_bar;
        self.surface.fill(bar, self.look.pal.chrome_bg);
        let ui = self.look.fonts.ui.clone();
        let titles: Vec<TabTitle> = self.ws.docs.iter().map(|d| TabTitle { text: d.title(), unsaved: d.is_dirty() }).collect();
        let widths: Vec<f32> = titles.iter().map(|t| self.text_width(&t.text, &ui)).collect();
        // Right edge of the area for tabs and the new-tab button.
        let tabs_r = if self.geom.preview_button.is_some() { bar.r - logic::PREVIEW_BUTTON_W } else { bar.r };
        let (slots, scroll) = logic::layout_tabs(&widths, tabs_r - bar.l, self.ws.docs.active(), self.tab_scroll);
        self.tab_scroll = scroll;
        let mut closes = Vec::new();
        for (i, s) in slots.iter().enumerate() {
            let r = RectF::new(s.x, bar.t, s.x + s.w, bar.b);
            let off_screen = r.r < 0.0 || r.l > tabs_r - logic::NEW_TAB_W;
            closes.push(if off_screen { RectF::default() } else { self.paint_tab(i, r, &titles[i]) });
        }
        let end = slots.last().map(|s| s.x + s.w).unwrap_or(0.0).min(tabs_r - logic::NEW_TAB_W);
        let new_tab = self.paint_new_tab_button(RectF::xywh(end + 2.0, bar.t + 6.0, logic::NEW_TAB_W - 4.0, bar.h() - 8.0));
        if let Some(pb) = self.geom.preview_button {
            self.paint_preview_button(pb);
        }
        self.surface.fill(RectF::new(bar.l, bar.b - 1.0, bar.r, bar.b), self.look.pal.border);
        self.geom.tabs = slots;
        self.geom.tab_close = closes;
        self.geom.new_tab = new_tab;
    }

    /// One tab: background, the accent bar (active) or a separator, the title and the close
    /// button. Returns the close button's target.
    fn paint_tab(&mut self, i: usize, r: RectF, title: &TabTitle) -> RectF {
        let pal = &self.look.pal;
        let active = i == self.ws.docs.active();
        let hover = self.mouse.hover_tab == Some(i);
        let bg = if active {
            pal.tab_active_bg
        } else if hover {
            pal.tab_hover_bg
        } else {
            pal.chrome_bg
        };
        let fg = if active { pal.tab_fg } else { pal.tab_fg_inactive };
        let (accent, border) = (pal.accent, pal.border);
        self.surface.fill(RectF::new(r.l, r.t + 4.0, r.r - 1.0, r.b), bg);
        if active {
            self.surface.fill(RectF::new(r.l, r.t + 4.0, r.r - 1.0, r.t + 6.0), accent);
        } else {
            self.surface.fill(RectF::new(r.r - 1.0, r.t + 10.0, r.r, r.b - 6.0), border);
        }
        let ui = self.look.fonts.ui.clone();
        let ty = r.t + 4.0 + (r.h() - 4.0 - self.look.fonts.ui_m.line_h) / 2.0;
        self.text_at(&title.text, &ui, r.l + logic::TAB_PAD, ty, r.w() - logic::TAB_PAD * 2.0 - logic::TAB_CLOSE_W, fg);
        let close = RectF::xywh(r.r - logic::TAB_CLOSE_W - 6.0, r.t + 4.0 + (r.h() - 4.0 - 18.0) / 2.0, 18.0, 18.0);
        let show_close = hover || active || !title.unsaved;
        self.paint_tab_close(i, close, title.unsaved && !hover, show_close, (fg, bg));
        // The target is 24 x 24 DIPs (WCAG 2.5.8), larger than the drawn button.
        RectF::new(close.l - 3.0, close.t - 3.0, close.r + 3.0, close.b + 3.0)
    }

    /// The close "x", or the unsaved dot (replaced by the "x" while the mouse is on it), with
    /// a round highlight while the mouse is on the button.
    fn paint_tab_close(&mut self, i: usize, r: RectF, unsaved_dot: bool, show_close: bool, (fg, bg): (Color, Color)) {
        let hover_close = self.mouse.hover_close == Some(i);
        if hover_close {
            self.fill_disc_aa(r, 8.5, self.look.pal.button_hover, bg);
        }
        if unsaved_dot && !hover_close {
            // A filled circle in the text colour (black on the light theme).
            self.fill_disc_aa(r, 4.0, fg, bg);
        } else if show_close {
            self.draw_x(r, fg, if hover_close { self.look.pal.button_hover } else { bg });
        }
    }

    /// The "+" button after the last tab. Returns its rectangle.
    fn paint_new_tab_button(&mut self, r: RectF) -> RectF {
        if self.mouse.hover_new_tab {
            self.surface.fill(r, self.look.pal.button_hover);
        }
        let (cx, cy) = (r.l + r.w() / 2.0, r.t + r.h() / 2.0);
        self.surface.fill(RectF::new(cx - 5.0, cy - 0.5, cx + 5.0, cy + 0.5), self.look.pal.tab_fg);
        self.surface.fill(RectF::new(cx - 0.5, cy - 5.0, cx + 0.5, cy + 5.0), self.look.pal.tab_fg);
        r
    }

    /// The Markdown preview toggle, shown pressed while the preview is open.
    fn paint_preview_button(&mut self, r: RectF) {
        let on = self.doc().preview;
        if on || self.mouse.hover_preview_button {
            self.surface.fill(r, self.look.pal.button_hover);
        }
        let color = if on { self.look.pal.accent } else { self.look.pal.tab_fg };
        self.draw_preview_icon(r, color);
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
    pub(in crate::app) fn draw_x(&mut self, r: RectF, c: Color, bg: Color) {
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
}
