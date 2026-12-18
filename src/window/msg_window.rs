//! Window messages: painting, size, DPI, focus, the dark menu bar, closing.

use super::{FRAME, INSTANCE_PROP, UIA, WM_APP_CHECKFILES, dark_menu_colors, with_app};
use crate::app::App;
use crate::config::RestoreMode;
use crate::platform;
use crate::ui::menu;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Window messages: painting, size, DPI, focus, the dark menu bar, closing and the end of the
/// session. None for other messages; Some(None) for default processing.
pub(super) fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<Option<LRESULT>> {
    let done = Some(LRESULT(0));
    let r = match msg {
        WM_PAINT => {
            on_paint(hwnd);
            done
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_SIZE => {
            with_app(|a| on_size(a, lp));
            done
        }
        WM_DPICHANGED => {
            on_dpi_changed(hwnd, wp, lp);
            done
        }
        WM_GETMINMAXINFO => {
            unsafe {
                (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 360, y: 240 };
            }
            done
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            on_focus_change(hwnd, msg == WM_SETFOCUS);
            done
        }
        WM_APP_CHECKFILES => {
            with_app(|a| {
                if a.persist.restored {
                    a.check_external_changes();
                }
            });
            done
        }
        menu::WM_UAHDRAWMENU => {
            menu::draw_menu_bar(hwnd, lp, dark_menu_colors()?.bg);
            Some(LRESULT(1))
        }
        menu::WM_UAHDRAWMENUITEM => {
            menu::draw_menu_item(lp, &dark_menu_colors()?);
            Some(LRESULT(1))
        }
        WM_NCPAINT | WM_NCACTIVATE => Some(paint_non_client(hwnd, msg, wp, lp)),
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
            done
        }
        WM_CLOSE => {
            on_close(hwnd);
            done
        }
        WM_DESTROY => {
            on_destroy(hwnd);
            done
        }
        _ => return None,
    };
    Some(r)
}

fn on_paint(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        if with_app(|a| paint_frame(a, hdc, &ps.rcPaint)).is_none() {
            show_last_frame(hdc);
        }
        let _ = EndPaint(hwnd, &ps);
    }
}

/// Renders the frame if needed and shows it. Direct2D draws to the window directly; the GDI
/// bitmap is copied, with the carets drawn over it, and kept for re-entrant paints.
fn paint_frame(a: &mut App, hdc: HDC, dirty: &RECT) {
    if a.surface.is_d2d() {
        a.render();
        return;
    }
    let size = ((a.client.0 * a.scale).ceil() as u32, (a.client.1 * a.scale).ceil() as u32);
    if a.frame_dirty || a.surface.frame_size() != size {
        a.render();
    }
    a.surface.present(hdc, dirty);
    if a.caret.on {
        paint_gdi_carets(a, hdc);
    }
    if let Some(mdc) = a.surface.memory_dc() {
        let (w, h) = a.surface.frame_size();
        FRAME.with(|f| f.set((mdc.0 as isize, w as i32, h as i32)));
    }
    a.ime_position();
}

/// The carets as an overlay on the presented frame, at least one pixel wide.
fn paint_gdi_carets(a: &App, hdc: HDC) {
    let px = |v: f32| (v * a.scale).round() as i32;
    unsafe {
        let brush = CreateSolidBrush(a.look.pal.caret.colorref());
        for r in &a.caret_rects {
            let rc = RECT { left: px(r.l), top: px(r.t), right: px(r.r).max(px(r.l) + 1), bottom: px(r.b) };
            FillRect(hdc, &rc, brush);
        }
        let _ = DeleteObject(brush.into());
    }
}

/// Re-entrant paint (a dialog is open): shows the last frame.
fn show_last_frame(hdc: HDC) {
    let (mdc, w, h) = FRAME.with(|f| f.get());
    if mdc != 0 {
        unsafe {
            let _ = BitBlt(hdc, 0, 0, w, h, Some(HDC(mdc as *mut _)), 0, 0, SRCCOPY);
        }
    }
}

fn on_size(a: &mut App, lp: LPARAM) {
    let w = (lp.0 & 0xFFFF) as f32;
    let h = ((lp.0 >> 16) & 0xFFFF) as f32;
    if w > 0.0 && h > 0.0 {
        a.client = (w / a.scale, h / a.scale);
        a.preview.invalidate();
        a.invalidate();
    }
}

/// A new DPI: layouts are made again, and the window takes the size Windows suggests.
fn on_dpi_changed(hwnd: HWND, wp: WPARAM, lp: LPARAM) {
    with_app(|a| {
        a.scale = (wp.0 & 0xFFFF) as f32 / 96.0;
        a.view.clear();
        a.preview.invalidate();
        a.invalidate();
    });
    unsafe {
        let r = &*(lp.0 as *const RECT);
        let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// The caret blinks only while focused; regaining focus checks files changed outside.
fn on_focus_change(hwnd: HWND, focused: bool) {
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
}

/// Default frame painting, then the line under the dark menu bar.
fn paint_non_client(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let r = unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    if let Some(c) = dark_menu_colors() {
        menu::draw_menu_underline(hwnd, c.bg);
    }
    r
}

fn on_close(hwnd: HWND) {
    if with_app(|a| a.confirm_close()).unwrap_or(false) {
        with_app(|a| a.shutdown());
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

fn on_destroy(hwnd: HWND) {
    if let Some(s) = UIA.with(|u| u.borrow_mut().take()) {
        crate::a11y::uia::disconnect(&s, hwnd);
    }
    unsafe {
        let _ = RemovePropW(hwnd, INSTANCE_PROP);
        PostQuitMessage(0);
    }
}

impl App {
    /// Before closing: with session restore off, unsaved documents are offered for saving.
    pub fn confirm_close(&mut self) -> bool {
        if self.settings.restore_session != RestoreMode::Never {
            return true;
        }
        for i in 0..self.ws.docs.len() {
            if self.ws.docs.as_slice()[i].is_dirty() && !self.confirm_close_doc(i) {
                return false;
            }
        }
        true
    }

    /// Save, Don't Save or Cancel for one unsaved document. False when cancelled (or the save
    /// failed).
    fn confirm_close_doc(&mut self, i: usize) -> bool {
        self.activate(i);
        let title = self.ws.docs.as_slice()[i].title();
        match platform::message_box(self.hwnd, &format!("Save changes to {title}?"), "Lightpad", platform::Buttons::YesNoCancel, platform::Icon::Question) {
            platform::Answer::Yes => self.save_doc(i, false),
            platform::Answer::No => {
                let d = self.ws.docs.get_mut(i).unwrap();
                d.saved_state = d.editor.state_id();
                d.recovered = false;
                true
            }
            _ => false,
        }
    }
}
