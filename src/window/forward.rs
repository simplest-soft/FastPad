//! Single instance: sending files to the running instance, and opening files it receives.

use super::{CLASS_NAME, COPYDATA_OPEN, INSTANCE_PROP, PENDING_OPEN, WM_APP_OPEN, with_app};
use crate::app::logic;
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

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

/// Opens files sent by another instance (queued when the app is busy).
pub(super) fn open_forwarded(hwnd: HWND, files: Vec<PathBuf>) {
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
