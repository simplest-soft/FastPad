//! Mouse button releases and the wheel.

use super::{Area, Button};
use crate::app::{App, TIMER_AUTOSCROLL};
use crate::shortcuts::Command;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

impl App {
    pub fn on_mouse_up(&mut self, b: Button, x: f32, y: f32) {
        let _ = (x, y);
        if b != Button::Left {
            return;
        }
        let had = self.mouse.selecting
            || self.mouse.dragging_divider
            || self.mouse.dragging_vscroll.is_some()
            || self.mouse.dragging_hscroll.is_some()
            || self.mouse.drag_tab.is_some()
            || self.mouse.dragging_compare_scroll;
        if self.mouse.dragging_divider {
            // Persist the split once, when the drag ends.
            self.save_setting("markdown_preview_width", serde_json::json!((self.settings.markdown_preview_width * 1000.0).round() / 1000.0));
        }
        self.mouse.selecting = false;
        self.mouse.dragging_divider = false;
        self.mouse.dragging_vscroll = None;
        self.mouse.dragging_hscroll = None;
        self.mouse.dragging_compare_scroll = false;
        self.mouse.drag_tab = None;
        if had {
            unsafe {
                let _ = ReleaseCapture();
                let _ = KillTimer(Some(self.hwnd), TIMER_AUTOSCROLL);
            }
            self.invalidate();
        }
    }

    pub fn on_wheel(&mut self, delta: i32, horizontal: bool, ctrl: bool, shift: bool, x: f32, y: f32) {
        self.clear_hover_tip();
        if ctrl {
            self.exec(if delta > 0 { Command::ZoomIn } else { Command::ZoomOut });
            return;
        }
        let lines_per_notch = self.wheel_scroll_lines() as f64;
        let steps = delta as f64 / 120.0;
        let sideways = horizontal || shift;
        let area = self.area_at(x, y);
        if let Area::Keys(_) = area {
            if !horizontal {
                self.keys_wheel(steps);
            }
        } else if self.compare.is_some() {
            self.wheel_compare(steps, lines_per_notch, sideways);
        } else if matches!(area, Area::Preview | Area::PreviewLink(_)) {
            self.preview.scroll = (self.preview.scroll - steps as f32 * lines_per_notch as f32 * 20.0).max(0.0);
            self.invalidate();
        } else if sideways {
            self.wheel_editor_sideways(steps, horizontal);
        } else {
            self.wheel_editor(steps * lines_per_notch);
        }
    }

    /// Lines per wheel notch from the system settings ("one screen" gives a page).
    fn wheel_scroll_lines(&self) -> u32 {
        let mut lines = 3u32;
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, Some(&mut lines as *mut u32 as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        }
        if lines == u32::MAX { self.visible_lines() as u32 } else { lines.max(1) }
    }

    fn wheel_compare(&mut self, steps: f64, lines_per_notch: f64, sideways: bool) {
        if !sideways {
            self.compare_scroll_by(-steps * lines_per_notch);
            return;
        }
        if let Some(c) = &mut self.compare {
            c.scroll_x = (c.scroll_x + steps as f32 * 40.0).max(0.0);
        }
        self.invalidate();
    }

    /// Horizontal wheel, or Shift+wheel (which scrolls the other way); nothing while wrapping.
    fn wheel_editor_sideways(&mut self, steps: f64, horizontal: bool) {
        if self.wrap_on() {
            return;
        }
        let scroll_x = self.doc().view.scroll_x;
        let sign = if horizontal { 1.0 } else { -1.0 };
        self.set_scroll_x(scroll_x + sign * steps as f32 * self.look.fonts.m.char_w * 8.0);
    }

    /// Scrolls the editor, extending a selection being dragged to the new pointer position.
    fn wheel_editor(&mut self, lines: f64) {
        self.scroll_by_lines(-lines);
        if self.mouse.selecting {
            let (mx, my) = self.mouse.pos;
            self.render();
            self.extend_drag(mx, my);
        }
    }

    pub(super) fn compare_scroll_to_y(&mut self, y: f32) {
        let t = self.geom.content.t + 30.0;
        let h = (self.geom.content.b - t).max(1.0);
        if let Some(c) = &mut self.compare {
            let f = ((y - t) / h).clamp(0.0, 1.0) as f64;
            c.scroll = (f * c.rows.len().saturating_sub(1) as f64).round();
        }
        self.invalidate();
    }
}
