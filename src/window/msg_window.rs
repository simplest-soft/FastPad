//! Window messages: painting, size, DPI, focus, the dark menu bar, closing.

use super::{FRAME, INSTANCE_PROP, UIA, WM_APP_CHECKFILES, dark_menu_colors, with_app};
use crate::app::App;
use crate::config::RestoreMode;
use crate::platform;
use crate::ui::menu;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn on_paint(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let done = with_app(|a| {
            if a.surface.is_d2d() {
                // Direct2D draws to the window directly.
                a.render();
                return;
            }
            if a.frame_dirty || a.surface.frame_size() != ((a.client.0 * a.scale).ceil() as u32, (a.client.1 * a.scale).ceil() as u32) {
                a.render();
            }
            a.surface.present(hdc, &ps.rcPaint);
            if a.caret.on {
                let brush = CreateSolidBrush(a.look.pal.caret.colorref());
                for r in &a.caret_rects {
                    let rc = RECT {
                        left: (r.l * a.scale).round() as i32,
                        top: (r.t * a.scale).round() as i32,
                        right: ((r.r * a.scale).round() as i32).max((r.l * a.scale).round() as i32 + 1),
                        bottom: (r.b * a.scale).round() as i32,
                    };
                    FillRect(hdc, &rc, brush);
                }
                let _ = DeleteObject(brush.into());
            }
            if let Some(mdc) = a.surface.memory_dc() {
                let (w, h) = a.surface.frame_size();
                FRAME.with(|f| f.set((mdc.0 as isize, w as i32, h as i32)));
            }
            a.ime_position();
        });
        if done.is_none() {
            // Re-entrant paint (a dialog is open): show the last frame.
            let (mdc, w, h) = FRAME.with(|f| f.get());
            if mdc != 0 {
                let _ = BitBlt(hdc, 0, 0, w, h, Some(HDC(mdc as *mut _)), 0, 0, SRCCOPY);
            }
        }
        let _ = EndPaint(hwnd, &ps);
    }
}

/// Window messages: painting, size, DPI, focus, the dark menu bar, closing and the end of the
/// session. None for other messages; Some(None) for default processing.
pub(super) fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<Option<LRESULT>> {
    let r = match msg {
        WM_PAINT => {
            on_paint(hwnd);
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_SIZE => {
            with_app(|a| {
                let w = (lp.0 & 0xFFFF) as f32;
                let h = ((lp.0 >> 16) & 0xFFFF) as f32;
                if w > 0.0 && h > 0.0 {
                    a.client = (w / a.scale, h / a.scale);
                    a.preview.invalidate();
                    a.invalidate();
                }
            });
            Some(LRESULT(0))
        }
        WM_DPICHANGED => {
            with_app(|a| {
                let dpi = (wp.0 & 0xFFFF) as f32;
                a.scale = dpi / 96.0;
                a.view.clear();
                a.preview.invalidate();
                a.invalidate();
            });
            unsafe {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            Some(LRESULT(0))
        }
        WM_GETMINMAXINFO => {
            unsafe {
                let mmi = &mut *(lp.0 as *mut MINMAXINFO);
                mmi.ptMinTrackSize = POINT { x: 360, y: 240 };
            }
            Some(LRESULT(0))
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            let focused = msg == WM_SETFOCUS;
            with_app(|a| {
                a.focused = focused;
                if focused {
                    a.reset_blink();
                } else {
                    a.stop_blink();
                    a.drop_system_caret();
                }
                a.invalidate();
            });
            if focused {
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_APP_CHECKFILES, WPARAM(0), LPARAM(0));
                }
            }
            Some(LRESULT(0))
        }
        WM_APP_CHECKFILES => {
            with_app(|a| {
                if a.persist.restored {
                    a.check_external_changes();
                }
            });
            Some(LRESULT(0))
        }
        menu::WM_UAHDRAWMENU => {
            let c = dark_menu_colors()?;
            menu::draw_menu_bar(hwnd, lp, c.bg);
            Some(LRESULT(1))
        }
        menu::WM_UAHDRAWMENUITEM => {
            let c = dark_menu_colors()?;
            menu::draw_menu_item(lp, &c);
            Some(LRESULT(1))
        }
        WM_NCPAINT | WM_NCACTIVATE => {
            let r = unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
            if let Some(c) = dark_menu_colors() {
                menu::draw_menu_underline(hwnd, c.bg);
            }
            Some(r)
        }
        WM_QUERYENDSESSION => {
            with_app(|a| {
                a.checkpoint_all();
                a.persist.flush();
            });
            Some(LRESULT(1))
        }
        WM_ENDSESSION => {
            if wp.0 != 0 {
                with_app(|a| a.shutdown());
            }
            Some(LRESULT(0))
        }
        WM_CLOSE => {
            let ok = with_app(|a| a.confirm_close()).unwrap_or(false);
            if ok {
                with_app(|a| a.shutdown());
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            }
            Some(LRESULT(0))
        }
        WM_DESTROY => {
            if let Some(s) = UIA.with(|u| u.borrow_mut().take()) {
                crate::a11y::uia::disconnect(&s, hwnd);
            }
            unsafe {
                let _ = RemovePropW(hwnd, INSTANCE_PROP);
                PostQuitMessage(0);
            }
            Some(LRESULT(0))
        }
        _ => return None,
    };
    Some(r)
}

impl App {
    /// Before closing: with session restore off, unsaved documents are offered for saving.
    pub fn confirm_close(&mut self) -> bool {
        if self.settings.restore_session != RestoreMode::Never {
            return true;
        }
        for i in 0..self.ws.docs.len() {
            if !self.ws.docs.as_slice()[i].is_dirty() {
                continue;
            }
            self.activate(i);
            let title = self.ws.docs.as_slice()[i].title();
            match platform::message_box(self.hwnd, &format!("Save changes to {title}?"), "Lightpad", platform::Buttons::YesNoCancel, platform::Icon::Question) {
                platform::Answer::Yes => {
                    if !self.save_doc(i, false) {
                        return false;
                    }
                }
                platform::Answer::No => {
                    let d = self.ws.docs.get_mut(i).unwrap();
                    d.saved_state = d.editor.state_id();
                    d.recovered = false;
                }
                _ => return false,
            }
        }
        true
    }
}
