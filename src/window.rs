//! Main window: creation, message loop, single instance (named mutex + WM_COPYDATA), panic
//! hook, and the thread-local `App` with a re-entrancy guard.

use crate::app::input::Button;
use crate::app::logic::{self, Args};
use crate::app::{self, App, StartupTimes};
use crate::config::{RestoreMode, Settings};
use crate::platform::{self, wide};
use crate::session;
use crate::ui::menu;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

pub const CLASS_NAME: PCWSTR = w!("LightpadMainWindow");
#[cfg(not(feature = "testkit"))]
pub const MUTEX_NAME: &str = "Local\\Lightpad.SingleInstance";
#[cfg(feature = "testkit")]
pub const MUTEX_NAME: &str = "Local\\LightpadTest.SingleInstance";
/// WM_COPYDATA id for "open these files".
pub const COPYDATA_OPEN: usize = 0x4C54_0001;
/// Window property holding the instance key ([`logic::instance_key`]) of the data folder.
const INSTANCE_PROP: PCWSTR = w!("Lightpad.Instance");
pub const WM_APP_OPEN: u32 = WM_APP + 10;
pub const WM_APP_CHECKFILES: u32 = WM_APP + 11;

thread_local! {
    pub static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// Last rendered frame (memory DC, width, height) for re-entrant WM_PAINT.
    static FRAME: Cell<(isize, i32, i32)> = const { Cell::new((0, 0, 0)) };
    /// What UI Automation sees; answered even while the app is busy (modal UI).
    static UIA: RefCell<Option<crate::a11y::SharedRef>> = const { RefCell::new(None) };
    /// Files received while the app was busy (modal UI).
    static PENDING_OPEN: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` with the app if it is not already borrowed (re-entrancy guard).
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

fn get_x(l: LPARAM) -> i32 {
    (l.0 & 0xFFFF) as i16 as i32
}
fn get_y(l: LPARAM) -> i32 {
    ((l.0 >> 16) & 0xFFFF) as i16 as i32
}

fn key_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(vk.0 as i32) < 0 }
}

/// Writes `crash.log` and keeps the default panic output.
pub fn install_panic_hook(dir: PathBuf) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let t = platform::local_time();
        let bt = std::backtrace::Backtrace::force_capture();
        let msg =
            format!("[{}] Lightpad {} panicked: {info}\nthread: {}\n{bt}\n\n", logic::datetime_text(t), env!("CARGO_PKG_VERSION"), std::thread::current().name().unwrap_or("?"));
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) {
            use std::io::Write;
            let _ = f.write_all(msg.as_bytes());
        }
        prev(info);
    }));
}

/// Sends files to a running instance using the data folder with instance key `key`.
/// Returns true when one received them.
pub fn forward_to_running(files: &[PathBuf], key: u64) -> bool {
    unsafe {
        // The main window of the instance using the same data folder.
        let mut found = None;
        let mut prev: Option<HWND> = None;
        while let Ok(h) = FindWindowExW(None, prev, CLASS_NAME, PCWSTR::null()) {
            if h.is_invalid() {
                break;
            }
            if GetPropW(h, INSTANCE_PROP).0 as usize as u64 == key {
                found = Some(h);
                break;
            }
            prev = Some(h);
        }
        let Some(hwnd) = found else { return false };
        let data = logic::encode_paths(files);
        let cds = COPYDATASTRUCT { dwData: COPYDATA_OPEN, cbData: (data.len() * 2) as u32, lpData: data.as_ptr() as *mut _ };
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let mut result = 0usize;
        let r = SendMessageTimeoutW(hwnd, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize), SMTO_ABORTIFHUNG, 10_000, Some(&mut result));
        r.0 != 0 && result == 1
    }
}

/// `--dump-session`: writes the stored session (without changing it) as JSON. Returns the
/// process exit code.
pub fn dump_session(dir: &Path, out: &Path) -> i32 {
    let (db, rebuilt) = session::SessionDb::open(dir);
    let data = db.load();
    let v = serde_json::json!({
        "data_dir": dir.display().to_string(),
        "backend": if db.uses_sqlite() { "sqlite" } else { "json" },
        "rebuilt": rebuilt,
        "session": data,
    });
    match std::fs::write(out, serde_json::to_string_pretty(&v).unwrap_or_default()) {
        Ok(()) => 0,
        Err(_) => 2,
    }
}

/// Entry point: returns the process exit code.
// Process level (command line, single-instance mutex, message loop until the user quits):
// covered by scripts\e2e.ps1, not by in-process tests.
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn run() -> i32 {
    let process_init_ms = platform::ms_since_process_start();
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let cwd = std::env::current_dir().unwrap_or_default();
    let args = logic::parse_args(&raw, &cwd);
    let bench = args.bench_startup.is_some() || args.bench_interaction.is_some();
    let temp_data = bench && std::env::var_os(crate::storage::DATA_DIR_ENV).is_none();
    let data_dir = if temp_data { std::env::temp_dir().join(format!("lightpad-bench-{}", std::process::id())) } else { crate::storage::data_dir().0 };
    install_panic_hook(data_dir.clone());
    if let Some(out) = &args.dump_session {
        return dump_session(&data_dir, out);
    }
    if !args.errors.is_empty() {
        platform::error_box(HWND::default(), &args.errors.join("\n"));
    }
    // Single instance.
    let key = logic::instance_key(&data_dir);
    let mutex_name = wide(&format!("{MUTEX_NAME}.{key:016x}"));
    let _mutex = if args.new_instance {
        None
    } else {
        let m = unsafe { CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())) };
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if existed {
            if forward_to_running(&args.files, key) {
                return 0;
            }
            // The other instance is starting or hung: wait briefly for it, then run alone.
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if forward_to_running(&args.files, key) {
                    return 0;
                }
            }
        }
        m.ok()
    };
    let result = create_and_run(args, data_dir.clone(), process_init_ms);
    if temp_data {
        let _ = std::fs::remove_dir_all(&data_dir);
    }
    match result {
        Ok(code) => code,
        Err(e) => {
            platform::error_box(HWND::default(), &format!("Lightpad could not start:\n{e}"));
            1
        }
    }
}

pub fn register_class() -> windows::core::Result<()> {
    unsafe {
        let hinst = GetModuleHandleW(None)?;
        let icon = LoadIconW(Some(hinst.into()), PCWSTR(std::ptr::without_provenance(1))).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hIcon: icon,
            hIconSm: icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH::default(),
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            let e = windows::core::Error::from_thread();
            if e.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
                return Err(e);
            }
        }
    }
    Ok(())
}

/// Creates the main window and its app state (not shown yet).
pub fn create_window(data_dir: PathBuf, visible: bool) -> windows::core::Result<HWND> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    register_class()?;
    let loaded = Settings::load(&data_dir.join("settings.json"));
    let placement = app::load_window_file(&data_dir);
    let (x, y, w, h) = match &placement {
        Some(p) if p.w > 200 && p.h > 150 && on_screen(p.x, p.y, p.w, p.h) => (p.x, p.y, p.w, p.h),
        _ => (CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT),
    };
    let hwnd = unsafe {
        CreateWindowExW(WS_EX_ACCEPTFILES, CLASS_NAME, w!("Lightpad"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, x, y, w, h, None, None, Some(GetModuleHandleW(None)?.into()), None)?
    };
    unsafe {
        let _ = SetPropW(hwnd, INSTANCE_PROP, Some(HANDLE(logic::instance_key(&data_dir) as usize as *mut _)));
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let scale = dpi as f32 / 96.0;
    let mut a = App::new(hwnd, data_dir, loaded.settings, loaded.errors, scale);
    // Contrast theme, caret and text size from Windows.
    a.refresh_system_settings();
    crate::a11y::lock(&a.uia).hwnd = hwnd.0 as isize;
    UIA.with(|u| *u.borrow_mut() = Some(a.uia.clone()));
    a.rebuild_menu();
    let dark = a.dark;
    platform::set_dark_title_bar(hwnd, dark);
    menu::set_preferred_app_mode(dark);
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        a.client = ((rc.right - rc.left) as f32 / scale, (rc.bottom - rc.top) as f32 / scale);
        DragAcceptFiles(hwnd, true);
        // Rounded corners on Windows 11 (default anyway); keep the system backdrop off.
        let pref = DWMWCP_DEFAULT;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const _, 4);
    }
    APP.with(|cell| *cell.borrow_mut() = Some(a));
    if visible {
        let maximized = placement.as_ref().is_some_and(|p| p.maximized);
        unsafe {
            let _ = ShowWindow(hwnd, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
        }
    }
    Ok(hwnd)
}

fn on_screen(x: i32, y: i32, w: i32, h: i32) -> bool {
    let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
    unsafe { !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_invalid() }
}

/// Starts persistence and restores the session (and opens `files`).
pub fn start_session(hwnd: HWND, files: &[PathBuf]) {
    let _ = hwnd;
    with_app(|a| {
        let (db, loaded) = session::load_session(&a.data_dir);
        app::start_persister(a, db);
        a.restore_session(loaded, files);
        a.report_settings_errors();
    });
}

// Runs the message loop until the window closes: see `run`.
#[cfg_attr(coverage_nightly, coverage(off))]
fn create_and_run(args: Args, data_dir: PathBuf, process_init_ms: f64) -> windows::core::Result<i32> {
    let ask = Settings::load(&data_dir.join("settings.json")).settings.restore_session == RestoreMode::Ask;
    let hwnd = create_window(data_dir, false)?;
    with_app(|a| {
        a.bench.startup_out = args.bench_startup.clone();
        a.bench.interaction_out = args.bench_interaction.clone();
        a.startup.process_init_ms = process_init_ms;
    });
    // Restore before showing (no flash of an empty window), unless the user is asked first.
    if !ask {
        start_session(hwnd, &args.files);
    }
    let placement_max = with_app(|a| app::load_window_file(&a.data_dir).is_some_and(|p| p.maximized)).unwrap_or(false);
    unsafe {
        let _ = ShowWindow(hwnd, if placement_max { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
        let _ = UpdateWindow(hwnd);
    }
    with_app(|a| a.startup.first_visible_ms = platform::ms_since_process_start());
    if ask {
        start_session(hwnd, &args.files);
    }
    unsafe {
        let _ = PostMessageW(Some(hwnd), app::WM_APP_STARTUP, WPARAM(0), LPARAM(0));
    }
    let code = message_loop();
    APP.with(|cell| {
        if let Ok(mut c) = cell.try_borrow_mut() {
            c.take();
        }
    });
    Ok(code)
}

// Blocks until WM_QUIT: see `run`.
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn message_loop() -> i32 {
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    msg.wParam.0 as i32
}

/// Paints: renders the frame if needed, then blits it and draws the caret overlay.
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
            if a.caret_on {
                let brush = CreateSolidBrush(a.pal.caret.colorref());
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

fn dips(a: &App, l: LPARAM) -> (f32, f32) {
    (get_x(l) as f32 / a.scale, get_y(l) as f32 / a.scale)
}

/// Opens files sent by another instance (queued when the app is busy).
fn open_forwarded(hwnd: HWND, files: Vec<PathBuf>) {
    let r = with_app(|a| {
        if files.is_empty() {
            a.new_tab();
        } else {
            a.open_paths(&files);
        }
    });
    if r.is_none() {
        // An empty path stands for "no files: open a new tab" (see WM_COPYDATA).
        PENDING_OPEN.with(|p| {
            let mut p = p.borrow_mut();
            if files.is_empty() {
                p.push(PathBuf::new());
            } else {
                p.extend(files);
            }
        });
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_APP_OPEN, WPARAM(0), LPARAM(0));
        }
    }
    bring_to_front(hwnd);
}

fn bring_to_front(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

pub extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handle(hwnd, msg, wp, lp)));
    match r {
        Ok(Some(v)) => v,
        Ok(None) => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        Err(_) => {
            // The panic hook wrote crash.log. Save what we can, then exit: recovery data from
            // the last checkpoint restores unsaved work on the next start.
            unsafe {
                PostQuitMessage(3);
            }
            LRESULT(0)
        }
    }
}

/// Handles a message; None = default processing.
fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let ctrl = key_down(VK_CONTROL);
    let shift = key_down(VK_SHIFT);
    let alt = key_down(VK_MENU);
    match msg {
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
                if a.restored {
                    a.check_external_changes();
                }
            });
            Some(LRESULT(0))
        }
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
                return None;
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
        WM_TIMER => {
            let id = wp.0;
            with_app(|a| match id {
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
            });
            Some(LRESULT(0))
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
        menu::WM_UAHDRAWMENU => {
            let r = with_app(|a| {
                if a.dark {
                    menu::draw_menu_bar(hwnd, lp, a.pal.chrome_bg);
                    true
                } else {
                    false
                }
            });
            if r == Some(true) { Some(LRESULT(1)) } else { None }
        }
        menu::WM_UAHDRAWMENUITEM => {
            let r = with_app(|a| {
                if a.dark {
                    menu::draw_menu_item(lp, a.pal.chrome_bg, a.pal.button_hover, a.pal.fg, a.pal.muted);
                    true
                } else {
                    false
                }
            });
            if r == Some(true) { Some(LRESULT(1)) } else { None }
        }
        WM_NCPAINT | WM_NCACTIVATE => {
            let r = unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
            with_app(|a| {
                if a.dark {
                    menu::draw_menu_underline(hwnd, a.pal.chrome_bg);
                }
            });
            Some(r)
        }
        WM_SETTINGCHANGE => {
            let is_color = lp.0 != 0 && unsafe { platform::from_wide(std::slice::from_raw_parts(lp.0 as *const u16, 32)) }.starts_with("ImmersiveColorSet");
            with_app(|a| {
                if is_color && a.settings.theme == crate::config::Theme::System {
                    a.apply_theme();
                }
                // Contrast themes, caret blink and width, and text size.
                a.refresh_system_settings();
            });
            None
        }
        WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
            with_app(|a| {
                if a.a11y.high_contrast {
                    a.apply_theme();
                    a.invalidate();
                }
                a.refresh_system_settings();
            });
            None
        }
        WM_GETOBJECT => {
            let shared = UIA.with(|u| u.borrow().clone());
            shared.and_then(|s| crate::a11y::uia::on_get_object(&s, hwnd, wp, lp))
        }
        crate::a11y::WM_APP_A11Y => {
            // Events first, outside the app borrow (raising them can dispatch messages).
            if let Some(s) = UIA.with(|u| u.borrow().clone()) {
                crate::a11y::uia::flush(&s);
            }
            with_app(|a| a.run_a11y_actions());
            Some(LRESULT(0))
        }
        crate::a11y::WM_APP_A11Y_QUERY => {
            // Sent by UI Automation threads; the app may be busy (then they estimate).
            if let Some(s) = UIA.with(|u| u.borrow().clone()) {
                crate::a11y::answer_query(&s, wp.0, |q| with_app(|a| a.a11y_query(q)).flatten());
            }
            Some(LRESULT(1))
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wp.0 as *mut _);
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
            with_app(|a| {
                a.open_paths(&files);
            });
            Some(LRESULT(0))
        }
        WM_COPYDATA => {
            let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
            if cds.dwData != COPYDATA_OPEN {
                return Some(LRESULT(0));
            }
            let data = unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) };
            let files = logic::decode_paths(data);
            // Reply first; open after the sender is released.
            PENDING_OPEN.with(|p| p.borrow_mut().extend(files.clone()));
            if files.is_empty() {
                PENDING_OPEN.with(|p| p.borrow_mut().push(PathBuf::new()));
            }
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_APP_OPEN, WPARAM(0), LPARAM(0));
            }
            Some(LRESULT(1))
        }
        WM_APP_OPEN => {
            let files: Vec<PathBuf> = PENDING_OPEN.with(|p| std::mem::take(&mut *p.borrow_mut()));
            if !files.is_empty() {
                let real: Vec<PathBuf> = files.into_iter().filter(|f| !f.as_os_str().is_empty()).collect();
                open_forwarded(hwnd, real);
            }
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
            Some(LRESULT(0))
        }
        app::WM_APP_STARTUP => {
            with_app(|a| {
                let now = platform::ms_since_process_start();
                a.startup.first_interactive_ms = now;
                a.startup.session_restored_ms = now;
                a.startup.tabs = a.docs.len();
                let t: StartupTimes = a.startup.clone();
                a.bench_after_startup(t);
            });
            Some(LRESULT(0))
        }
        WM_QUERYENDSESSION => {
            with_app(|a| {
                a.checkpoint_all();
                if let Some(p) = &a.persister {
                    p.flush();
                }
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
        _ => None,
    }
}

impl App {
    /// Before closing: with session restore off, unsaved documents are offered for saving.
    pub fn confirm_close(&mut self) -> bool {
        if self.settings.restore_session != RestoreMode::Never {
            return true;
        }
        for i in 0..self.docs.len() {
            if !self.docs.as_slice()[i].is_dirty() {
                continue;
            }
            self.activate(i);
            let title = self.docs.as_slice()[i].title();
            match platform::message_box(self.hwnd, &format!("Save changes to {title}?"), "Lightpad", platform::Buttons::YesNoCancel, platform::Icon::Question) {
                platform::Answer::Yes => {
                    if !self.save_doc(i, false) {
                        return false;
                    }
                }
                platform::Answer::No => {
                    let d = self.docs.get_mut(i).unwrap();
                    d.saved_state = d.editor.state_id();
                    d.recovered = false;
                }
                _ => return false,
            }
        }
        true
    }
}
