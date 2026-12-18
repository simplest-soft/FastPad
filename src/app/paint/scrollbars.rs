//! Scroll bars: thumb geometry and painting.

use crate::app::App;
use crate::ui::gfx::RectF;

impl App {
    pub fn vthumb(track: RectF, scroll: f64, total: f64, visible: f64) -> RectF {
        let th = track.h();
        let span = total + visible;
        let h = ((visible / span.max(1.0)) as f32 * th).clamp(24.0_f32.min(th), th);
        let t = if total <= 0.0 { 0.0 } else { (scroll / total) as f32 * (th - h) };
        RectF::xywh(track.l + 3.0, track.t + t, track.w() - 6.0, h)
    }

    pub(super) fn paint_vscroll(&mut self, track: RectF, scroll: f64, total: f64, visible: f64) {
        self.surface.fill(track, self.look.pal.bg);
        if total <= 0.0 {
            return;
        }
        let thumb = Self::vthumb(track, scroll, total, visible);
        let c = if self.mouse.hover_vscroll || self.mouse.dragging_vscroll.is_some() { self.look.pal.scroll_thumb_hover } else { self.look.pal.scroll_thumb };
        self.surface.fill(thumb, c);
        // Match markers.
        if self.find.open && !self.find.matches.is_empty() && !self.ws.docs.is_empty() {
            let rope = self.doc().editor.rope.clone();
            let lines = rope.len_lines().max(1) as f32;
            let mut last_y = -10.0;
            for r in self.find.matches.iter().take(20_000) {
                let l = rope.char_to_line(r.start.min(rope.len_chars())) as f32;
                let y = track.t + l / lines * track.h();
                if y - last_y >= 2.0 {
                    self.surface.fill(RectF::xywh(track.r - 4.0, y, 3.0, 2.0), self.look.pal.find_current);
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

    pub(super) fn paint_hscroll(&mut self, track: RectF, scroll_x: f32, content: f32, view_w: f32) {
        self.surface.fill(track, self.look.pal.bg);
        let thumb = Self::hthumb(track, scroll_x, content, view_w);
        let c = if self.mouse.hover_hscroll || self.mouse.dragging_hscroll.is_some() { self.look.pal.scroll_thumb_hover } else { self.look.pal.scroll_thumb };
        self.surface.fill(thumb, c);
    }
}
