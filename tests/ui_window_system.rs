//! The window procedure's system messages (theme and colour changes, UI Automation requests,
//! retry timers), painting with Direct2D, messages that arrive while the app is busy, and
//! closing when a save fails. (The common messages are in ui_window.rs.)

use lightpad::app::{TIMER_SETTINGS_RETRY, WM_APP_SETTINGS_ERRORS};
use lightpad::platform::Answer;
use lightpad::testkit::{self, Prompt, TestApp};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Accessibility::UiaRootObjectId;
use windows::Win32::UI::WindowsAndMessaging::*;

fn send(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe { SendMessageW(hwnd, msg, Some(WPARAM(wp)), Some(LPARAM(lp))).0 }
}

#[test]
fn colour_and_theme_changes_follow_high_contrast() {
    let t = TestApp::new();
    for (contrast, msg) in [(false, WM_SYSCOLORCHANGE), (true, WM_SYSCOLORCHANGE), (true, WM_THEMECHANGED)] {
        t.with(|a| {
            a.look.a11y.high_contrast = contrast;
            a.frame_dirty = false;
        });
        send(t.hwnd, msg, 0, 0);
        // The settings are read again from Windows; with high contrast the palette is rebuilt.
        t.with(|a| assert!(a.look.pal.bg != a.look.pal.fg));
    }
}

#[test]
fn ui_automation_asks_for_its_root_only_with_the_uia_object_id() {
    let t = TestApp::new();
    // OBJID_CLIENT is not the UI Automation root: the default handler answers it.
    assert_eq!(send(t.hwnd, WM_GETOBJECT, 0, OBJID_CLIENT.0 as isize), 0);
    let root = send(t.hwnd, WM_GETOBJECT, 0, UiaRootObjectId as isize);
    assert_ne!(root, 0, "the provider answers the UIA root request");
}

#[test]
fn the_settings_report_waits_while_the_app_is_busy() {
    let t = TestApp::new();
    t.with(|a| a.settings_errors = vec!["tab_width: not a number".into()]);
    // Busy: the report is retried by a timer instead of being lost.
    t.with(|a| send(a.hwnd, WM_APP_SETTINGS_ERRORS, 0, 0));
    assert!(testkit::messages().is_empty());
    // The retry timer posts the report again; now it is shown.
    testkit::expect(Prompt::Message(Answer::Ok));
    send(t.hwnd, WM_TIMER, TIMER_SETTINGS_RETRY, 0);
    t.pump();
    let shown = testkit::take_messages();
    assert!(shown.iter().any(|m| m.contains("tab_width: not a number")), "{shown:?}");
}

#[test]
fn the_cursor_is_left_to_windows_while_the_app_is_busy() {
    let t = TestApp::new();
    let r = t.with(|a| send(a.hwnd, WM_SETCURSOR, a.hwnd.0 as usize, HTCLIENT as isize));
    assert_eq!(r, 0);
}

#[test]
fn direct2d_paints_the_window_itself() {
    let t = TestApp::with_settings(Some(r#"{"renderer": "direct2d"}"#));
    t.set_text("hello");
    t.with(|a| {
        assert!(a.surface.is_d2d());
        a.frame_dirty = true;
    });
    send(t.hwnd, WM_PAINT, 0, 0);
    t.with(|a| assert!(!a.frame_dirty));
}

#[test]
fn closing_stops_when_saving_a_changed_document_fails() {
    // With session restore off, closing offers to save changed documents.
    let t = TestApp::with_settings(Some(r#"{"restore_session": "never"}"#));
    t.set_text("unsaved");
    // "Save changes?" Yes, then the Save dialog is cancelled: the window stays open.
    testkit::expect(Prompt::Message(Answer::Yes));
    testkit::expect(Prompt::Save(None));
    send(t.hwnd, WM_CLOSE, 0, 0);
    assert!(unsafe { IsWindow(Some(t.hwnd)) }.as_bool());
    assert_eq!(t.text(), "unsaved");
    assert_eq!(testkit::pending(), 0);
    // Closing the test app asks again: discard.
    testkit::expect(Prompt::Message(Answer::No));
}
