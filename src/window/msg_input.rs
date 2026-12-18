//! Keyboard, IME, mouse and menu command messages.

use super::{get_x, get_y, key_down, with_app};
use crate::app::App;
use crate::app::input::Button;
use crate::ui::menu;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn dips(a: &App, l: LPARAM) -> (f32, f32) {
    (get_x(l) as f32 / a.scale, get_y(l) as f32 / a.scale)
}

/// Keyboard, IME, mouse and menu messages. None for other messages; Some(None) for default
/// processing.
pub(super) fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<Option<LRESULT>> {
    let ctrl = key_down(VK_CONTROL);
    let shift = key_down(VK_SHIFT);
    let alt = key_down(VK_MENU);
    let handled = Some(LRESULT(0));
    let r = match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wp.0 as u16;
            let alt = alt || msg == WM_SYSKEYDOWN && vk != VK_F10.0;
            with_app(|a| a.on_key_down(vk, ctrl, shift, alt)).unwrap_or(false).then_some(LRESULT(0))
        }
        // Alt+key with a binding was handled on keydown; avoid the beep.
        WM_SYSCHAR => with_app(|a| is_bound_alt_key(a, wp.0 as u16, ctrl, shift)).unwrap_or(false).then_some(LRESULT(0)),
        WM_CHAR => {
            with_app(|a| a.on_char(wp.0 as u16));
            handled
        }
        WM_IME_STARTCOMPOSITION => {
            with_app(|a| a.ime_position());
            None
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MBUTTONDOWN | WM_RBUTTONDOWN => {
            unsafe {
                let _ = SetFocus(Some(hwnd));
            }
            with_app(|a| {
                let (x, y) = dips(a, lp);
                a.on_mouse_down(button_of(msg), x, y, ctrl, shift, alt);
            });
            handled
        }
        WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP => {
            with_app(|a| {
                let (x, y) = dips(a, lp);
                a.on_mouse_up(button_of(msg), x, y);
            });
            handled
        }
        WM_MOUSEMOVE => {
            with_app(|a| {
                let (x, y) = dips(a, lp);
                a.on_mouse_move(x, y);
            });
            handled
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.on_mouse_leave());
            handled
        }
        WM_CAPTURECHANGED => {
            with_app(on_capture_changed);
            handled
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            with_app(|a| on_wheel(a, hwnd, wp, lp, msg == WM_MOUSEHWHEEL, (ctrl, shift)));
            handled
        }
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 != HTCLIENT => None,
        WM_SETCURSOR => set_cursor(hwnd).then_some(LRESULT(1)),
        WM_COMMAND => {
            with_app(|a| a.on_menu_command((wp.0 & 0xFFFF) as u16));
            handled
        }
        WM_INITMENUPOPUP => {
            let m = HMENU(wp.0 as *mut _);
            with_app(|a| menu::update_states(m, &|id| a.menu_checked(id), &|id| a.menu_enabled(id)));
            handled
        }
        _ => return None,
    };
    Some(r)
}

fn button_of(msg: u32) -> Button {
    match msg {
        WM_MBUTTONDOWN | WM_MBUTTONUP => Button::Middle,
        WM_RBUTTONDOWN | WM_RBUTTONUP => Button::Right,
        _ => Button::Left,
    }
}

/// Whether Alt+`c` has a binding. The shortcuts editor takes Alt+key itself (it may be
/// recording one).
fn is_bound_alt_key(a: &App, c: u16, ctrl: bool, shift: bool) -> bool {
    let vk = (c as u8 as char).to_ascii_uppercase() as u16;
    a.keys.is_some() || a.keymap.lookup(crate::shortcuts::KeyChord::new(ctrl, shift, true, vk)).is_some()
}

/// Losing the mouse capture (to another window) ends a drag as if the button was released.
fn on_capture_changed(a: &mut App) {
    if unsafe { GetCapture() } != a.hwnd {
        let (x, y) = a.mouse.pos;
        a.on_mouse_up(Button::Left, x, y);
    }
}

/// Wheel messages carry screen coordinates.
fn on_wheel(a: &mut App, hwnd: HWND, wp: WPARAM, lp: LPARAM, horizontal: bool, (ctrl, shift): (bool, bool)) {
    let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
    let mut pt = POINT { x: get_x(lp), y: get_y(lp) };
    unsafe {
        let _ = ScreenToClient(hwnd, &mut pt);
    }
    a.on_wheel(delta, horizontal, ctrl, shift, pt.x as f32 / a.scale, pt.y as f32 / a.scale);
}

/// The cursor for what is under the pointer. False when the app is busy (default cursor).
fn set_cursor(hwnd: HWND) -> bool {
    let cursor = with_app(|a| {
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let _ = ScreenToClient(hwnd, &mut pt);
        }
        a.cursor_for(pt.x as f32 / a.scale, pt.y as f32 / a.scale)
    });
    let Some(c) = cursor else { return false };
    unsafe {
        if let Ok(h) = LoadCursorW(None, c) {
            SetCursor(Some(h));
        }
    }
    true
}
