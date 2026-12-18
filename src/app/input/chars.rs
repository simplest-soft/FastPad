//! Typed characters and the IME window position.

use crate::app::{App, Focus};
use crate::editor::EditKind;

impl App {
    /// WM_CHAR (UTF-16 unit).
    pub fn on_char(&mut self, unit: u16) {
        let c = if (0xD800..0xDC00).contains(&unit) {
            self.mouse.high_surrogate = Some(unit);
            return;
        } else if (0xDC00..0xE000).contains(&unit) {
            match self.mouse.high_surrogate.take() {
                Some(hi) => char::decode_utf16([hi, unit]).next().and_then(|r| r.ok()),
                None => None,
            }
        } else {
            char::from_u32(unit as u32)
        };
        let Some(c) = c else { return };
        if c < ' ' || c == '\u{7F}' {
            return;
        }
        if self.keys.is_some() {
            self.keys_char(c);
            return;
        }
        if matches!(self.focus, Focus::Preview | Focus::TabStrip(_) | Focus::Status(_) | Focus::CompareRight | Focus::CompareButton(_)) {
            return;
        }
        if self.bar_focused() {
            self.bar_char(c);
            return;
        }
        if self.compare.is_some() {
            return;
        }
        self.goal_cols = None;
        let s = c.to_string();
        let v = self.doc().editor.version;
        self.doc_mut().editor.replace_selections(EditKind::Typing, |_, _| s.clone());
        if c == ' ' {
            self.doc_mut().editor.seal_undo();
        }
        if self.doc().editor.version != v {
            self.after_edit();
        }
    }

    /// Positions the IME composition window at the caret.
    pub fn ime_position(&mut self) {
        use windows::Win32::UI::Input::Ime::*;
        let Some(r) = self.caret_rects.first() else { return };
        // Called on every paint (including caret blinks): tell the IME only when the caret
        // moved, as each call is a round trip to the text services.
        let pos = ((r.l * self.scale) as i32, (r.t * self.scale) as i32);
        if self.mouse.ime_pos == Some(pos) {
            return;
        }
        self.mouse.ime_pos = Some(pos);
        unsafe {
            let himc = ImmGetContext(self.hwnd);
            if himc.is_invalid() {
                return;
            }
            let cf = COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: windows::Win32::Foundation::POINT { x: (r.l * self.scale) as i32, y: (r.t * self.scale) as i32 },
                ..Default::default()
            };
            let _ = ImmSetCompositionWindow(himc, &cf);
            let _ = ImmReleaseContext(self.hwnd, himc);
        }
    }
}
