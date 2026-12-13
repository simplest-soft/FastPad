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

fn send(t: &TestApp, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe { SendMessageW(t.hwnd, msg, Some(WPARAM(wp)), Some(LPARAM(lp))).0 }
}

fn xy(x: i32, y: i32) -> isize {
    ((y as u16 as isize) << 16) | (x as u16 as isize)
}

/// Same layout as the undocumented structures Windows passes with WM_UAHDRAWMENU(ITEM).
#[repr(C)]
struct UahMenu {
    hmenu: HMENU,
    hdc: HDC,
    flags: u32,
}

#[repr(C)]
struct UahDrawMenuItem {
    dis: DRAWITEMSTRUCT,
    um: UahMenu,
    position: i32,
}

#[test]
fn size_paint_dpi_and_focus_messages() {
    let t = TestApp::new();
    t.set_text("fn main() {}\n");
    assert_eq!(send(&t, WM_SIZE, 0, xy(800, 500)), 0);
    t.with(|a| assert_eq!(a.client, (800.0 / a.scale, 500.0 / a.scale)));
    // A minimized window reports a zero size: the layout keeps the last real one.
    send(&t, WM_SIZE, 0, 0);
    t.with(|a| assert_eq!(a.client, (800.0 / a.scale, 500.0 / a.scale)));
    assert_eq!(send(&t, WM_ERASEBKGND, 0, 0), 1);

    // Paint with the caret drawn over the frame, then a re-entrant paint shows the last frame.
    t.with(|a| {
        a.frame_dirty = true;
        a.caret_on = true;
    });
    send(&t, WM_PAINT, 0, 0);
    t.with(|a| {
        assert!(!a.caret_rects.is_empty());
        assert!(!a.frame_dirty);
        unsafe { SendMessageW(a.hwnd, WM_PAINT, None, None) };
    });

    let mut mmi = MINMAXINFO::default();
    send(&t, WM_GETMINMAXINFO, 0, &mut mmi as *mut _ as isize);
    assert_eq!((mmi.ptMinTrackSize.x, mmi.ptMinTrackSize.y), (360, 240));

    let rc = RECT { left: 0, top: 0, right: 900, bottom: 600 };
    send(&t, WM_DPICHANGED, 144 | (144 << 16), &rc as *const _ as isize);
    t.with(|a| assert_eq!(a.scale, 1.5));
    send(&t, WM_DPICHANGED, 96 | (96 << 16), &rc as *const _ as isize);
    t.with(|a| assert_eq!(a.scale, 1.0));

    send(&t, WM_KILLFOCUS, 0, 0);
    t.with(|a| assert!(!a.focused));
    send(&t, WM_SETFOCUS, 0, 0);
    t.pump(); // WM_APP_CHECKFILES
    t.with(|a| assert!(a.focused));
    send(&t, WM_APP_CHECKFILES, 0, 0);
    t.with(|a| a.restored = false);
    send(&t, WM_APP_CHECKFILES, 0, 0);
}

#[test]
fn keyboard_and_ime_messages() {
    let t = TestApp::new();
    send(&t, WM_CHAR, 'a' as usize, 0);
    send(&t, WM_CHAR, 'b' as usize, 0);
    assert_eq!(t.text(), "ab");
    assert_eq!(send(&t, WM_KEYDOWN, VK_LEFT.0 as usize, 0), 0);
    assert_eq!(t.caret(), 1);
    // A key the editor does not use goes to the default handler.
    send(&t, WM_KEYDOWN, VK_F24.0 as usize, 0);
    // Alt+key without a binding: default processing (the menu bar handles it).
    send(&t, WM_SYSKEYDOWN, 'Q' as usize, 0);
    send(&t, WM_SYSCHAR, 'q' as usize, 0);
    // F10 alone is not treated as Alt.
    send(&t, WM_SYSKEYDOWN, VK_F10.0 as usize, 0);
    send(&t, WM_IME_STARTCOMPOSITION, 0, 0);
    assert_eq!(t.text(), "ab");
}

#[test]
fn mouse_messages() {
    let t = TestApp::new();
    t.set_text("one two three\nfour five six\n");
    t.render();
    let (x, y) = t.with(|a| {
        let r = a.geom.text;
        ((r.l + 60.0) as i32, (r.t + 5.0) as i32)
    });
    send(&t, WM_LBUTTONDOWN, 0, xy(x, y));
    send(&t, WM_MOUSEMOVE, 0, xy(x + 30, y));
    send(&t, WM_LBUTTONUP, 0, xy(x + 30, y));
    t.with(|a| assert!(a.doc().editor.has_selection()));
    send(&t, WM_LBUTTONDBLCLK, 0, xy(x, y));
    send(&t, WM_LBUTTONUP, 0, xy(x, y));
    send(&t, WM_MBUTTONDOWN, 0, xy(x, y));
    send(&t, WM_MBUTTONUP, 0, xy(x, y));
    // Right click in the text opens the context menu (dismissed here).
    testkit::expect(Prompt::Popup(String::new()));
    send(&t, WM_RBUTTONDOWN, 0, xy(x, y));
    send(&t, WM_RBUTTONUP, 0, xy(x, y));
    assert_eq!(testkit::pending(), 0);
    // Losing the capture during a drag ends it.
    send(&t, WM_LBUTTONDOWN, 0, xy(x, y));
    unsafe {
        let _ = ReleaseCapture();
    }
    send(&t, WM_CAPTURECHANGED, 0, 0);
    t.with(|a| assert!(!a.mouse.selecting));
    send(&t, WM_MOUSELEAVE, 0, 0);

    // Wheel positions are in screen coordinates.
    let mut pt = POINT { x, y };
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(t.hwnd, &mut pt);
    }
    t.set_text(&"line\n".repeat(400));
    send(&t, WM_MOUSEWHEEL, (-240i16 as u16 as usize) << 16, xy(pt.x, pt.y));
    t.with(|a| assert!(a.doc().view.scroll_line > 0.0));
    send(&t, WM_MOUSEHWHEEL, (120u16 as usize) << 16, xy(pt.x, pt.y));

    // The cursor shape is set only over the client area.
    assert_eq!(send(&t, WM_SETCURSOR, t.hwnd.0 as usize, HTCAPTION as isize), 0);
    send(&t, WM_SETCURSOR, t.hwnd.0 as usize, HTCLIENT as isize);
}

#[test]
fn timers_commands_and_menus() {
    let t = TestApp::with_settings(Some(r#"{"theme": "dark"}"#));
    t.set_text("text");
    for id in [TIMER_BLINK, TIMER_CHECKPOINT, TIMER_AUTOSCROLL, TIMER_HIGHLIGHT, app::bench::TIMER_BENCH, 999] {
        assert_eq!(send(&t, WM_TIMER, id, 0), 0, "timer {id}");
    }
    send(&t, WM_COMMAND, menu::lang_menu_id(Lang::Rust) as usize, 0);
    t.with(|a| assert_eq!(a.current_lang(), Lang::Rust));

    let km = t.with(|a| a.keymap.clone());
    let popup = menu::build_language_popup(&km);
    send(&t, WM_INITMENUPOPUP, popup.0 as usize, 0);
    unsafe {
        let _ = DestroyMenu(popup);
    }

    // Dark menu bar painting.
    let bar = unsafe { GetMenu(t.hwnd) };
    let hdc = unsafe { GetWindowDC(Some(t.hwnd)) };
    let um = UahMenu { hmenu: bar, hdc, flags: 0 };
    assert_eq!(send(&t, menu::WM_UAHDRAWMENU, 0, &um as *const _ as isize), 1);
    for state in [ODS_HOTLIGHT, ODS_GRAYED, ODS_NOACCEL] {
        let it = UahDrawMenuItem {
            dis: DRAWITEMSTRUCT { itemState: state, rcItem: RECT { left: 0, top: 0, right: 40, bottom: 20 }, ..Default::default() },
            um: UahMenu { hmenu: bar, hdc, flags: 0 },
            position: 0,
        };
        assert_eq!(send(&t, menu::WM_UAHDRAWMENUITEM, 0, &it as *const _ as isize), 1);
    }
    send(&t, WM_NCPAINT, 1, 0);
    send(&t, WM_NCACTIVATE, 1, 0);
    // Light theme: Windows draws the menu bar itself.
    t.with(|a| a.dark = false);
    assert_eq!(send(&t, menu::WM_UAHDRAWMENU, 0, &um as *const _ as isize), 0);
    send(&t, WM_NCACTIVATE, 0, 0);
    // A theme change repaints the menu bar while the app is busy: it must follow the new theme.
    t.with(|a| {
        a.settings.theme = lightpad::config::Theme::Dark;
        a.apply_theme();
        assert_eq!(send(&t, menu::WM_UAHDRAWMENU, 0, &um as *const _ as isize), 1);
        let it = UahDrawMenuItem {
            dis: DRAWITEMSTRUCT { rcItem: RECT { left: 0, top: 0, right: 40, bottom: 20 }, ..Default::default() },
            um: UahMenu { hmenu: bar, hdc, flags: 0 },
            position: 0,
        };
        assert_eq!(send(&t, menu::WM_UAHDRAWMENUITEM, 0, &it as *const _ as isize), 1);
        a.settings.theme = lightpad::config::Theme::Light;
        a.apply_theme();
        assert_eq!(send(&t, menu::WM_UAHDRAWMENU, 0, &um as *const _ as isize), 0);
    });
    assert_eq!(menu::remembered_colors(), None);
    unsafe {
        ReleaseDC(Some(t.hwnd), hdc);
    }

    // Colour-scheme changes apply only with the "system" theme.
    let name: Vec<u16> = "ImmersiveColorSet".encode_utf16().chain([0; 32]).collect();
    send(&t, WM_SETTINGCHANGE, 0, name.as_ptr() as isize);
    send(&t, WM_SETTINGCHANGE, 0, 0);
    t.with(|a| a.settings.theme = lightpad::config::Theme::System);
    send(&t, WM_SETTINGCHANGE, 0, name.as_ptr() as isize);
}

/// An HDROP like the one Explorer sends.
fn hdrop(files: &[PathBuf]) -> usize {
    let mut list: Vec<u16> = Vec::new();
    for f in files {
        list.extend(f.as_os_str().to_string_lossy().encode_utf16());
        list.push(0);
    }
    list.push(0);
    let head = std::mem::size_of::<DROPFILES>();
    unsafe {
        let mem = GlobalAlloc(GMEM_FIXED | GMEM_ZEROINIT, head + list.len() * 2).expect("GlobalAlloc");
        let p = mem.0 as *mut u8;
        let df = DROPFILES { pFiles: head as u32, fWide: true.into(), ..Default::default() };
        std::ptr::write_unaligned(p as *mut DROPFILES, df);
        std::ptr::copy_nonoverlapping(list.as_ptr() as *const u8, p.add(head), list.len() * 2);
        mem.0 as usize
    }
}

#[test]
fn dropped_and_forwarded_files_open() {
    let t = TestApp::new();
    let a = t.dir.join("dropped.txt");
    let b = t.dir.join("forwarded.txt");
    std::fs::write(&a, "dropped").unwrap();
    std::fs::write(&b, "forwarded").unwrap();
    send(&t, WM_DROPFILES, hdrop(std::slice::from_ref(&a)), 0);
    assert!(t.titles().iter().any(|x| x.contains("dropped.txt")), "{:?}", t.titles());

    // WM_COPYDATA from a second instance: other data ids are ignored.
    let data = lightpad::app::logic::encode_paths(std::slice::from_ref(&b));
    let mut cds = COPYDATASTRUCT { dwData: 7, cbData: (data.len() * 2) as u32, lpData: data.as_ptr() as *mut _ };
    assert_eq!(send(&t, WM_COPYDATA, 0, &cds as *const _ as isize), 0);
    cds.dwData = COPYDATA_OPEN;
    assert_eq!(send(&t, WM_COPYDATA, 0, &cds as *const _ as isize), 1);
    t.pump();
    assert!(t.titles().iter().any(|x| x.contains("forwarded.txt")), "{:?}", t.titles());

    // No files: a new tab. Received while the app is busy: opened once it is free.
    let n = t.tab_count();
    let empty: Vec<u16> = Vec::new();
    let cds = COPYDATASTRUCT { dwData: COPYDATA_OPEN, cbData: 0, lpData: empty.as_ptr() as *mut _ };
    t.with(|a| unsafe {
        SendMessageW(a.hwnd, WM_COPYDATA, None, Some(LPARAM(&cds as *const _ as isize)));
        SendMessageW(a.hwnd, WM_APP_OPEN, None, None);
    });
    t.pump();
    assert_eq!(t.tab_count(), n + 1);
    // Nothing pending: nothing happens.
    send(&t, WM_APP_OPEN, 0, 0);
    assert_eq!(t.tab_count(), n + 1);
}

#[test]
fn app_notifications_and_session_end() {
    let t = TestApp::with_settings(Some(r#"{"font_size": "huge"}"#));
    // The settings report is shown once.
    send(&t, app::WM_APP_SETTINGS_ERRORS, 0, 0);
    send(&t, app::WM_APP_SETTINGS_ERRORS, 0, 0);
    assert_eq!(testkit::take_messages().iter().filter(|m| m.contains("font_size")).count(), 1);
    send(&t, app::WM_APP_WORK, 0, 0);
    send(&t, app::WM_APP_PERSIST, 0, 0);
    send(&t, app::WM_APP_STARTUP, 0, 0);
    t.with(|a| assert!(a.startup.first_interactive_ms > 0.0));
    t.set_text("unsaved");
    assert_eq!(send(&t, WM_QUERYENDSESSION, 0, 0), 1);
    // The session did not end after all.
    send(&t, WM_ENDSESSION, 0, 0);
    t.with(|a| assert!(a.persister.is_some()));
    send(&t, WM_ENDSESSION, 1, 0);
    t.with(|a| assert!(a.persister.is_none()));
    // WM_CLOSE saves and destroys the window; the restart restores the unsaved text.
    send(&t, WM_CLOSE, 0, 0);
    assert!(!unsafe { IsWindow(Some(t.hwnd)) }.as_bool());
    // Swallow the WM_QUIT posted by WM_DESTROY.
    t.pump();
    // The window is gone: hand the data folder over without another shutdown.
    let dir = t.crash();
    let t2 = TestApp::open_in(dir, &[]);
    assert_eq!(t2.text(), "unsaved");
}

#[test]
fn closing_can_be_cancelled() {
    let t = TestApp::with_settings(Some(r#"{"restore_session": "never"}"#));
    t.set_text("unsaved");
    testkit::expect(Prompt::Message(lightpad::platform::Answer::Cancel));
    send(&t, WM_CLOSE, 0, 0);
    assert!(unsafe { IsWindow(Some(t.hwnd)) }.as_bool());
    t.set_text("");
}

/// Pumps until the window is destroyed (a benchmark closes it when done).
fn pump_until_closed(t: &TestApp, secs: u64) {
    let start = std::time::Instant::now();
    while unsafe { IsWindow(Some(t.hwnd)) }.as_bool() {
        assert!(start.elapsed().as_secs() < secs, "the window did not close");
        t.pump();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    t.pump();
}

#[test]
fn startup_benchmark_writes_its_report_and_closes() {
    let t = TestApp::new();
    let out = t.dir.join("startup.json");
    t.with(|a| a.bench.startup_out = Some(out.clone()));
    send(&t, app::WM_APP_STARTUP, 0, 0);
    pump_until_closed(&t, 10);
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert!(v["private_bytes"].as_u64().unwrap() > 0, "{v}");
    let dir = t.crash();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn interaction_benchmark_measures_typing_scrolling_and_idle() {
    let t = TestApp::new();
    let out = t.dir.join("interaction.json");
    t.with(|a| a.bench.interaction_out = Some(out.clone()));
    send(&t, app::WM_APP_STARTUP, 0, 0);
    // Typing and scrolling, a settle delay, then a 3-second idle window.
    pump_until_closed(&t, 20);
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert!(v["keystrokes"].as_u64().unwrap() > 0, "{v}");
    assert!(v["keystroke_p50_ms"].as_f64().unwrap() > 0.0, "{v}");
    assert_eq!(v["idle_window_ms"], 3000);
    let dir = t.crash();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_second_start_forwards_files_to_the_window_of_its_data_folder() {
    use lightpad::window::forward_to_running;
    let t = TestApp::new();
    let f = t.dir.join("second.txt");
    std::fs::write(&f, "from a second start").unwrap();
    let key = lightpad::app::logic::instance_key(&t.dir);
    // Another data folder has no window.
    assert!(!forward_to_running(std::slice::from_ref(&f), key ^ 1));
    assert!(forward_to_running(std::slice::from_ref(&f), key));
    t.pump();
    assert!(t.titles().iter().any(|x| x.contains("second.txt")), "{:?}", t.titles());
}

#[test]
fn dump_session_writes_the_stored_session() {
    let t = TestApp::new();
    let f = t.dir.join("kept.txt");
    std::fs::write(&f, "kept").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&f)));
    let dir = t.close();
    let out = dir.join("dump.json");
    assert_eq!(lightpad::window::dump_session(&dir, &out), 0);
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(v["rebuilt"], false);
    assert!(v["session"]["tabs"].to_string().contains("kept.txt"), "{v}");
    // An output path that cannot be written.
    assert_eq!(lightpad::window::dump_session(&dir, &dir.join("missing").join("x.json")), 2);
    let _ = std::fs::remove_dir_all(dir);
}

/// Child-process half of `panics_are_written_to_crash_log`.
#[test]
fn panic_hook_child() {
    let Some(dir) = std::env::var_os("LIGHTPAD_PANIC_CHILD") else { return };
    lightpad::window::install_panic_hook(PathBuf::from(dir));
    panic!("deliberate test panic");
}

#[test]
fn panics_are_written_to_crash_log() {
    let dir = testkit::temp_data_dir();
    let out =
        std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "panic_hook_child", "--test-threads=1"]).env("LIGHTPAD_PANIC_CHILD", &dir).output().unwrap();
    assert!(!out.status.success());
    let log = std::fs::read_to_string(dir.join("crash.log")).unwrap();
    assert!(log.contains("deliberate test panic") && log.contains(env!("CARGO_PKG_VERSION")), "{log}");
    let _ = std::fs::remove_dir_all(dir);
}
