//! Main window: creation, message loop, single instance (named mutex + WM_COPYDATA), panic
//! hook, and the thread-local `App` with a re-entrancy guard.

mod forward;
mod msg_input;
mod msg_system;
mod msg_window;
mod panic;

pub use forward::forward_to_running;
pub use panic::install_panic_hook;

use crate::app::logic::{self, Args};
use crate::app::{self, App};
use crate::config::{RestoreMode, Settings};
use crate::platform::{self, wide};
use crate::session;
use crate::ui::menu;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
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

/// Colours for a dark menu bar, or None when Windows should draw it (light theme). Theme changes
/// repaint the menu bar synchronously while the app is borrowed: then the colours the theme
/// change remembered are used, instead of falling back to Windows' light bar.
fn dark_menu_colors() -> Option<menu::MenuColors> {
    with_app(|a| a.look.dark.then(|| a.look.menu_colors())).unwrap_or_else(menu::remembered_colors)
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
    let _mutex = match single_instance(&args, &data_dir) {
        Some(mutex) => mutex,
        None => return 0,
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

/// Takes the single-instance mutex (unless a new instance was asked for). None when the files
/// were handed to an instance that is already running.
#[cfg_attr(coverage_nightly, coverage(off))]
fn single_instance(args: &Args, data_dir: &Path) -> Option<Option<HANDLE>> {
    if args.new_instance {
        return Some(None);
    }
    let key = logic::instance_key(data_dir);
    let mutex_name = wide(&format!("{MUTEX_NAME}.{key:016x}"));
    let m = unsafe { CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())) };
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if existed {
        if forward_to_running(&args.files, key) {
            return None;
        }
        // The other instance is starting or hung: wait briefly for it, then run alone.
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if forward_to_running(&args.files, key) {
                return None;
            }
        }
    }
    Some(m.ok())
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
    let (x, y, w, h) = initial_rect(placement.as_ref());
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
    crate::a11y::lock(&a.uia.shared).hwnd = hwnd.0 as isize;
    UIA.with(|u| *u.borrow_mut() = Some(a.uia.shared.clone()));
    set_up_window(hwnd, &mut a, scale);
    APP.with(|cell| *cell.borrow_mut() = Some(a));
    if visible {
        let maximized = placement.as_ref().is_some_and(|p| p.maximized);
        unsafe {
            let _ = ShowWindow(hwnd, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
        }
    }
    Ok(hwnd)
}

/// The saved window rectangle when it is big enough and on a screen, otherwise the default.
fn initial_rect(placement: Option<&session::WindowPlacement>) -> (i32, i32, i32, i32) {
    match placement {
        Some(p) if p.w > 200 && p.h > 150 && on_screen(p.x, p.y, p.w, p.h) => (p.x, p.y, p.w, p.h),
        _ => (CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT),
    }
}

/// Menu, dark title bar, client size, dropped files and corner style of a new window.
fn set_up_window(hwnd: HWND, a: &mut App, scale: f32) {
    a.rebuild_menu();
    let dark = a.look.dark;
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

/// The window procedure: [`handle`] behind a panic guard.
pub extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    guarded(hwnd, msg, wp, lp, || handle(hwnd, msg, wp, lp))
}

/// Runs a message handler; None = default processing. A panic (already written to crash.log
/// by the panic hook) ends the message loop with exit code 3: recovery data from the last
/// checkpoint restores unsaved work on the next start.
pub fn guarded(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, handler: impl FnOnce() -> Option<LRESULT>) -> LRESULT {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(handler)) {
        Ok(Some(v)) => v,
        Ok(None) => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        Err(_) => {
            unsafe {
                PostQuitMessage(3);
            }
            LRESULT(0)
        }
    }
}

/// Handles a message; None = default processing. Each group handles its own messages.
fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    msg_window::handle(hwnd, msg, wp, lp).or_else(|| msg_input::handle(hwnd, msg, wp, lp)).unwrap_or_else(|| msg_system::handle(hwnd, msg, wp, lp))
}
