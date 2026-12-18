//! Publishing the UI after each paint, and the hidden system caret that follows the drawn one.

use super::clip;
use crate::a11y;
use crate::app::{App, Focus};
use crate::ui::gfx::RectF;

impl App {
    /// Publishes the UI to UI Automation and raises events for what changed.
    pub fn update_a11y(&mut self) {
        self.sync_system_caret();
        let snap = self.a11y_snapshot();
        let old = {
            let mut sh = a11y::lock(&self.uia.shared);
            sh.hwnd = self.hwnd.0 as isize;
            std::mem::replace(&mut sh.snap, snap.clone())
        };
        a11y::uia::queue(&self.uia.shared, a11y::Event::Changes(a11y::diff(&old, &snap)));
    }

    /// Keeps a hidden Windows caret on the drawn one, so tools that follow the system caret
    /// (Magnifier, older screen readers) know where typing happens.
    pub fn sync_system_caret(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::{CreateCaret, SetCaretPos};
        if !self.focused {
            return;
        }
        // The caret of whatever has focus: a field, the focused preview link, or the editor.
        let field = self.keys.is_some() || self.bar_focused();
        let r = if field {
            self.uia.field_caret
        } else if self.focus == Focus::Preview {
            self.preview_focus_rect()
        } else if let Some(r) = self.chrome_focus_rect() {
            // A tab, status item or compare control: a thin caret at its left edge.
            Some(RectF::new(r.l, r.t, r.l + 1.0, r.b))
        } else {
            self.caret_rects.first().copied()
        };
        let Some(r) = r else { return };
        let s = self.scale;
        let px = ((r.l * s).round() as i32, (r.t * s).round() as i32, ((r.w() * s).round() as i32).max(1), ((r.h() * s).round() as i32).max(1));
        if self.sys_caret == Some(px) {
            return;
        }
        unsafe {
            if self.sys_caret.is_none_or(|c| (c.2, c.3) != (px.2, px.3)) {
                let _ = CreateCaret(self.hwnd, None, px.2, px.3);
            }
            let _ = SetCaretPos(px.0, px.1);
        }
        self.sys_caret = Some(px);
    }

    /// The focused preview link on screen (a 1-DIP caret at its start), if any.
    fn preview_focus_rect(&self) -> Option<RectF> {
        let area = self.geom.preview?;
        let (r, _) = self.preview.links.get(self.preview.focus_link?)?;
        let t = area.t - self.preview.scroll + r.t;
        clip(RectF::new(area.l + r.l, t, area.l + r.l + 1.0, t + r.h()), area)
    }

    /// Removes the hidden caret when focus leaves the window.
    pub fn drop_system_caret(&mut self) {
        if self.sys_caret.take().is_some() {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyCaret();
            }
        }
    }
}
