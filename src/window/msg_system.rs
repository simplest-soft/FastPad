//! System messages: timers, settings and theme changes, UI Automation, files, app notifications.

use super::{COPYDATA_OPEN, PENDING_OPEN, UIA, WM_APP_OPEN, forward::open_forwarded, with_app};
use crate::app::logic;
use crate::app::{self, App, StartupTimes};
use crate::platform;
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Timers, system settings and themes, UI Automation, dropped and forwarded files, and the
/// app's own notifications. None = default processing.
pub(super) fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_TIMER => {
            with_app(|a| on_timer(a, hwnd, wp.0));
            Some(LRESULT(0))
        }
        WM_SETTINGCHANGE => {
            on_setting_change(lp);
            None
        }
        WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
            with_app(on_theme_change);
            None
        }
        WM_GETOBJECT => uia().and_then(|s| crate::a11y::uia::on_get_object(&s, hwnd, wp, lp)),
        crate::a11y::WM_APP_A11Y => {
            on_a11y_events();
            Some(LRESULT(0))
        }
        crate::a11y::WM_APP_A11Y_QUERY => {
            // Sent by UI Automation threads; the app may be busy (then they estimate).
            if let Some(s) = uia() {
                crate::a11y::answer_query(&s, wp.0, |q| with_app(|a| a.a11y_query(q)).flatten());
            }
            Some(LRESULT(1))
        }
        WM_DROPFILES => {
            let files = unsafe { dropped_files(HDROP(wp.0 as *mut _)) };
            with_app(|a| {
                a.open_paths(&files);
            });
            Some(LRESULT(0))
        }
        WM_COPYDATA => Some(on_copy_data(hwnd, lp)),
        WM_APP_OPEN => {
            on_app_open(hwnd);
            Some(LRESULT(0))
        }
        app::WM_APP_WORK => {
            with_app(|a| a.handle_work());
            Some(LRESULT(0))
        }
        app::WM_APP_PERSIST => {
            with_app(|a| a.handle_persist_events());
            Some(LRESULT(0))
        }
        app::WM_APP_SETTINGS_ERRORS => {
            on_settings_errors(hwnd);
            Some(LRESULT(0))
        }
        app::WM_APP_STARTUP => {
            with_app(on_startup);
            Some(LRESULT(0))
        }
        _ => None,
    }
}

/// The UI Automation provider, once a client has asked for it.
fn uia() -> Option<crate::a11y::SharedRef> {
    UIA.with(|u| u.borrow().clone())
}

fn on_timer(a: &mut App, hwnd: HWND, id: usize) {
    match id {
        app::TIMER_BLINK => a.on_blink(),
        app::TIMER_CHECKPOINT => a.checkpoint_all(),
        app::TIMER_AUTOSCROLL => a.on_autoscroll(),
        app::TIMER_HIGHLIGHT => {
            unsafe {
                let _ = KillTimer(Some(hwnd), app::TIMER_HIGHLIGHT);
            }
            a.invalidate();
        }
        app::bench::TIMER_BENCH => a.on_bench_timer(),
        app::TIMER_SETTINGS_RETRY => unsafe {
            let _ = KillTimer(Some(hwnd), app::TIMER_SETTINGS_RETRY);
            let _ = PostMessageW(Some(hwnd), app::WM_APP_SETTINGS_ERRORS, WPARAM(0), LPARAM(0));
        },
        _ => {}
    }
}

/// The system colours follow light/dark mode when the theme is "system"; contrast themes,
/// caret blink and width, and text size are read again.
fn on_setting_change(lp: LPARAM) {
    let is_color = lp.0 != 0 && unsafe { platform::from_wide(std::slice::from_raw_parts(lp.0 as *const u16, 32)) }.starts_with("ImmersiveColorSet");
    with_app(|a| {
        if is_color && a.settings.theme == crate::config::Theme::System {
            a.apply_theme();
        }
        a.refresh_system_settings();
    });
}

fn on_theme_change(a: &mut App) {
    if a.look.a11y.high_contrast {
        a.apply_theme();
        a.invalidate();
    }
    a.refresh_system_settings();
}

/// UI Automation events first, outside the app borrow (raising them can dispatch messages),
/// then the requests of assistive technology.
fn on_a11y_events() {
    if let Some(s) = uia() {
        crate::a11y::uia::flush(&s);
    }
    with_app(|a| a.run_a11y_actions());
}

/// The paths of files dropped on the window.
unsafe fn dropped_files(hdrop: HDROP) -> Vec<PathBuf> {
    let mut files = Vec::new();
    unsafe {
        let n = DragQueryFileW(hdrop, u32::MAX, None);
        for i in 0..n {
            let len = DragQueryFileW(hdrop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            DragQueryFileW(hdrop, i, Some(&mut buf));
            files.push(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
        }
        DragFinish(hdrop);
    }
    files
}

/// Paths forwarded by a second instance. The reply comes first: they are opened after the
/// sender is released (an empty list only brings the window forward).
fn on_copy_data(hwnd: HWND, lp: LPARAM) -> LRESULT {
    let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
    if cds.dwData != COPYDATA_OPEN {
        return LRESULT(0);
    }
    let data = unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) };
    let files = logic::decode_paths(data);
    PENDING_OPEN.with(|p| p.borrow_mut().extend(files.clone()));
    if files.is_empty() {
        PENDING_OPEN.with(|p| p.borrow_mut().push(PathBuf::new()));
    }
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_APP_OPEN, WPARAM(0), LPARAM(0));
    }
    LRESULT(1)
}

fn on_app_open(hwnd: HWND) {
    let files: Vec<PathBuf> = PENDING_OPEN.with(|p| std::mem::take(&mut *p.borrow_mut()));
    if !files.is_empty() {
        let real: Vec<PathBuf> = files.into_iter().filter(|f| !f.as_os_str().is_empty()).collect();
        open_forwarded(hwnd, real);
    }
}

/// Problems in settings.json, shown once the app is idle.
fn on_settings_errors(hwnd: HWND) {
    match with_app(|a| a.take_settings_report()) {
        Some(Some(msg)) => {
            platform::message_box(hwnd, &msg, "Lightpad Settings", platform::Buttons::Ok, platform::Icon::Warning);
        }
        Some(None) => {}
        // The app is busy (a message was dispatched from inside it): try again shortly.
        None => unsafe {
            SetTimer(Some(hwnd), app::TIMER_SETTINGS_RETRY, 200, None);
        },
    }
}

/// The first frame is interactive: records the startup times.
fn on_startup(a: &mut App) {
    let now = platform::ms_since_process_start();
    a.startup.first_interactive_ms = now;
    a.startup.session_restored_ms = now;
    a.startup.tabs = a.ws.docs.len();
    let t: StartupTimes = a.startup.clone();
    a.bench_after_startup(t);
}
