//! Process start-up pieces: benchmarks, forwarding, session dump and panics.

use super::*;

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
    // Files that arrive while the app is busy are opened once it is free.
    let g = t.dir.join("busy.txt");
    std::fs::write(&g, "sent while busy").unwrap();
    assert!(forward_to_running(std::slice::from_ref(&g), key));
    t.with(|a| unsafe {
        // Delivered while the app is busy: queued again.
        windows::Win32::UI::WindowsAndMessaging::SendMessageW(a.hwnd, lightpad::window::WM_APP_OPEN, None, None);
    });
    t.pump();
    assert!(t.titles().iter().any(|x| x.contains("busy.txt")), "{:?}", t.titles());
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
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "process::panic_hook_child", "--test-threads=1"])
        .env("LIGHTPAD_PANIC_CHILD", &dir)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let log = std::fs::read_to_string(dir.join("crash.log")).unwrap();
    assert!(log.contains("deliberate test panic") && log.contains(env!("CARGO_PKG_VERSION")), "{log}");
    // A data folder that cannot hold crash.log (a file is in the way): the panic still goes on.
    let blocked = dir.join("blocked");
    std::fs::write(&blocked, "").unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "process::panic_hook_child", "--test-threads=1"])
        .env("LIGHTPAD_PANIC_CHILD", &blocked)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let output = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(output.contains("deliberate test panic"), "{output}");
    assert!(!blocked.join("crash.log").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_panicking_message_handler_ends_the_message_loop_with_code_3() {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, WM_NULL, WM_QUIT};
    // On a thread of its own: the quit message goes to that thread's queue.
    std::thread::spawn(|| {
        let (h, w, l) = (HWND::default(), WPARAM(0), LPARAM(0));
        assert_eq!(lightpad::window::guarded(h, WM_NULL, w, l, || Some(LRESULT(7))), LRESULT(7));
        let r = lightpad::window::guarded(h, WM_NULL, w, l, || panic!("deliberate handler panic"));
        assert_eq!(r, LRESULT(0));
        let mut msg = MSG::default();
        assert!(unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool());
        assert_eq!((msg.message, msg.wParam.0), (WM_QUIT, 3));
    })
    .join()
    .unwrap();
}
