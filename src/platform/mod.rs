//! Thin Win32 wrappers: clipboard, message boxes, file and font dialogs, registry, DWM dark
//! title bar, process memory, shell. With the `testkit` feature, every interactive prompt goes
//! through a thread-local answer queue instead (see `testkit`).

mod clipboard;
mod dialogs;
mod process;
mod system;

pub use clipboard::{CLIPBOARD_BUSY, CLIPBOARD_TRIES, ClipboardBusy, clipboard_get, clipboard_read, clipboard_set};
pub use dialogs::{Answer, Buttons, FILE_FILTERS, Icon, choose_font, error_box, message_box, open_files_dialog, save_file_dialog, track_popup};
pub use process::{fake_program_queued, find_in_path, reveal_in_explorer, run_filter, run_process, shell_open};
pub use system::{A11ySettings, CONTEXT_MENU_KEY, a11y_settings, context_menu_installed, is_packaged, set_context_menu, sys_color, system_prefers_dark};

use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::Win32::Foundation::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn wide_os(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

pub fn from_wide(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n])
}

/// Dark or light title bar (Windows 10 2004+ / 11).
pub fn set_dark_title_bar(hwnd: HWND, dark: bool) {
    use windows::Win32::Graphics::Dwm::*;
    let v: i32 = dark as i32;
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &v as *const i32 as *const _, 4);
    }
}

/// Private bytes of this process.
pub fn private_memory() -> usize {
    use windows::Win32::System::ProcessStatus::*;
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
    unsafe {
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb);
    }
    c.PrivateUsage
}

/// Milliseconds since this process was created (OS creation time).
pub fn ms_since_process_start() -> f64 {
    use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
        let now = GetSystemTimePreciseAsFileTime();
        let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        (ft(now).saturating_sub(ft(c))) as f64 / 10_000.0
    }
}

/// CPU time (user + kernel) of this process in milliseconds.
pub fn cpu_time_ms() -> f64 {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
    }
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    (ft(k) + ft(u)) as f64 / 10_000.0
}

/// CPU cycles used by all threads of this process (exact, unlike the 15.6 ms ticks of
/// `GetProcessTimes`).
pub fn cpu_cycles() -> u64 {
    use windows::Win32::System::{Threading::GetCurrentProcess, WindowsProgramming::QueryProcessCycleTime};
    let mut c = 0u64;
    unsafe {
        let _ = QueryProcessCycleTime(GetCurrentProcess(), &mut c);
    }
    c
}

/// CPU cycles used by the calling thread.
pub fn thread_cycles() -> u64 {
    use windows::Win32::System::{Threading::GetCurrentThread, WindowsProgramming::QueryThreadCycleTime};
    let mut c = 0u64;
    unsafe {
        let _ = QueryThreadCycleTime(GetCurrentThread(), &mut c);
    }
    c
}

/// Cycles per millisecond of the current thread, measured over `ms` of busy waiting.
pub fn cycles_per_ms(ms: u64) -> f64 {
    use windows::Win32::System::{Threading::GetCurrentThread, WindowsProgramming::QueryThreadCycleTime};
    let read = || {
        let mut c = 0u64;
        unsafe {
            let _ = QueryThreadCycleTime(GetCurrentThread(), &mut c);
        }
        c
    };
    let t = std::time::Instant::now();
    let c0 = read();
    while t.elapsed() < std::time::Duration::from_millis(ms) {
        std::hint::spin_loop();
    }
    let c1 = read();
    (c1 - c0) as f64 / t.elapsed().as_secs_f64() / 1000.0
}

pub fn exe_path() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("lightpad.exe"))
}

/// Local time as (year, month, day, hour, minute, second).
pub fn local_time() -> (u16, u16, u16, u16, u16, u16) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
