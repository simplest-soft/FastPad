//! Bookkeeping after edits and caret moves, and caret blinking.

use super::{App, BLINK_MS, TIMER_BLINK};
use crate::syntax::Lang;
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::*;

impl App {
    /// Bookkeeping after any change to the active document.
    pub fn after_edit(&mut self) {
        let idx = self.ws.docs.active();
        let id = self.doc().id;
        let line = self.doc_mut().editor.take_dirty_line();
        if let (Some(h), Some(l)) = (self.ws.hl.get_mut(&id), line) {
            h.invalidate_from(l);
        }
        // Language detection after pasting into an empty untitled tab.
        let d = self.doc();
        if d.path.is_none() && d.language.is_none() && self.ws.hl.get(&id).is_some_and(|h| h.lang == Lang::Plain) && d.editor.len_chars() > 0 {
            self.ensure_highlighter(idx);
        }
        self.find.matches_valid = false;
        self.preview.invalidate();
        self.ensure_caret_visible();
        self.reset_blink();
        self.update_title();
        self.schedule_checkpoint();
        self.invalidate();
    }

    /// After caret movement without content change.
    pub fn after_move(&mut self) {
        self.ensure_caret_visible();
        self.reset_blink();
        self.schedule_checkpoint();
        self.invalidate();
    }

    pub fn reset_blink(&mut self) {
        // Windows can turn caret blinking off (Settings > Accessibility > Text cursor).
        let blink_ms = self.look.a11y.caret_blink_ms;
        let can_blink = blink_ms.is_some() && self.settings.caret_blink && self.focused;
        if self.caret.input(Instant::now(), can_blink) {
            let ms = blink_ms.unwrap_or(BLINK_MS);
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_BLINK, ms.max(BLINK_MS / 4), None);
            }
        }
    }

    pub fn stop_blink(&mut self) {
        self.caret.stop();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_BLINK);
        }
    }

    pub fn on_blink(&mut self) {
        if !self.caret.tick(Instant::now(), self.focused) {
            self.stop_blink();
        }
        self.repaint_carets();
    }

    /// Repaints only the caret areas (GDI) or the frame (Direct2D).
    pub fn repaint_carets(&mut self) {
        if self.surface.is_d2d() {
            self.invalidate();
            return;
        }
        for r in &self.caret_rects {
            let rc = RECT {
                left: (r.l * self.scale).floor() as i32 - 1,
                top: (r.t * self.scale).floor() as i32,
                right: (r.r * self.scale).ceil() as i32 + 1,
                bottom: (r.b * self.scale).ceil() as i32,
            };
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), Some(&rc), false);
            }
        }
    }
}
