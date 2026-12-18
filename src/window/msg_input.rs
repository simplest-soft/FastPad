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
    let r = match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wp.0 as u16;
            let handled = with_app(|a| a.on_key_down(vk, ctrl, shift, alt || msg == WM_SYSKEYDOWN && vk != VK_F10.0)).unwrap_or(false);
            if handled { Some(LRESULT(0)) } else { None }
        }
        WM_SYSCHAR => {
            // Alt+key with a binding was handled on keydown; avoid the beep.
            let c = wp.0 as u16;
            let bound = with_app(|a| {
                let vk = (c as u8 as char).to_ascii_uppercase() as u16;
                // The shortcuts editor takes Alt+key itself (it may be recording one).
                a.keys.is_some() || a.keymap.lookup(crate::shortcuts::KeyChord::new(ctrl, shift, true, vk)).is_some()
            })
            .unwrap_or(false);
            if bound { Some(LRESULT(0)) } else { None }
        }
        WM_CHAR => {
            let unit = wp.0 as u16;
            with_app(|a| a.on_char(unit));
            Some(LRESULT(0))
        }
        WM_IME_STARTCOMPOSITION => {
            with_app(|a| a.ime_position());
            None
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MBUTTONDOWN | WM_RBUTTONDOWN => {
            let b = match msg {
                WM_MBUTTONDOWN => Button::Middle,
                WM_RBUTTONDOWN => Button::Right,
                _ => Button::Left,
            };
            unsafe {
                let _ = SetFocus(Some(hwnd));
            }
            with_app(|a| {
                let (x, y) = dips(a, lp);
                a.on_mouse_down(b, x, y, ctrl, shift, alt);
            });
            Some(LRESULT(0))
        }
        WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP => {
            let b = match msg {
                WM_MBUTTONUP => Button::Middle,
                WM_RBUTTONUP => Button::Right,
                _ => Button::Left,
            };
            with_app(|a| {
                let (x, y) = dips(a, lp);
                a.on_mouse_up(b, x, y);
            });
            Some(LRESULT(0))
        }
        WM_MOUSEMOVE => {
            with_app(|a| {
                let (x, y) = dips(a, lp);
                a.on_mouse_move(x, y);
            });
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.on_mouse_leave());
            Some(LRESULT(0))
        }
        WM_CAPTURECHANGED => {
            with_app(|a| {
                if unsafe { GetCapture() } != a.hwnd {
                    let (x, y) = a.mouse.pos;
                    a.on_mouse_up(Button::Left, x, y);
                }
            });
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
            with_app(|a| {
                let mut pt = POINT { x: get_x(lp), y: get_y(lp) };
                unsafe {
                    let _ = ScreenToClient(hwnd, &mut pt);
                }
                let (x, y) = (pt.x as f32 / a.scale, pt.y as f32 / a.scale);
                a.on_wheel(delta, msg == WM_MOUSEHWHEEL, ctrl, shift, x, y);
            });
            Some(LRESULT(0))
        }
        WM_SETCURSOR => {
            if (lp.0 & 0xFFFF) as u32 != HTCLIENT {
                return Some(None);
            }
            let cur = with_app(|a| {
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                    let _ = ScreenToClient(hwnd, &mut pt);
                }
                a.cursor_for(pt.x as f32 / a.scale, pt.y as f32 / a.scale)
            });
            match cur {
                Some(c) => {
                    unsafe {
                        if let Ok(h) = LoadCursorW(None, c) {
                            SetCursor(Some(h));
                        }
                    }
                    Some(LRESULT(1))
                }
                None => None,
            }
        }
        WM_COMMAND => {
            let id = (wp.0 & 0xFFFF) as u16;
            with_app(|a| a.on_menu_command(id));
            Some(LRESULT(0))
        }
        WM_INITMENUPOPUP => {
            let m = HMENU(wp.0 as *mut _);
            with_app(|a| menu::update_states(m, &|id| a.menu_checked(id), &|id| a.menu_enabled(id)));
            Some(LRESULT(0))
        }
        _ => return None,
    };
    Some(r)
}
