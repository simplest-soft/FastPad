//! The real window procedure: every message the main window handles, sent with SendMessageW
//! (synchronously, on the test thread that owns the hidden window).

use lightpad::app::{self, TIMER_AUTOSCROLL, TIMER_BLINK, TIMER_CHECKPOINT, TIMER_HIGHLIGHT};
use lightpad::syntax::Lang;
use lightpad::testkit::{self, Prompt, TestApp};
use lightpad::ui::menu;
use lightpad::window::{COPYDATA_OPEN, WM_APP_CHECKFILES, WM_APP_OPEN};
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::DROPFILES;
use windows::Win32::UI::WindowsAndMessaging::*;

mod messages;
mod process;

fn send(t: &TestApp, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe { SendMessageW(t.hwnd, msg, Some(WPARAM(wp)), Some(LPARAM(lp))).0 }
}

/// Same layout as the undocumented structures Windows passes with WM_UAHDRAWMENU(ITEM).
#[repr(C)]
struct UahMenu {
    hmenu: HMENU,
    hdc: HDC,
    flags: u32,
}
