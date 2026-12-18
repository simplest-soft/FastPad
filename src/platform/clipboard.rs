//! The clipboard (Unicode text).

use super::from_wide;
use windows::Win32::Foundation::*;

const CF_UNICODETEXT: u32 = 13;

/// Attempts to open the clipboard, 5 ms apart: other programs (clipboard history, clipboard
/// managers, remote desktop) open it briefly after every change. About 250 ms in the app, so
/// the window never stalls for long; test builds wait up to 3 s, because a loaded machine can
/// delay the clipboard history service that much. Tests lower it to exercise the "in use"
/// messages.
pub static CLIPBOARD_TRIES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(if cfg!(feature = "testkit") { 600 } else { 50 });

/// Another program kept the clipboard open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipboardBusy;

/// Message shown when the clipboard cannot be used.
pub const CLIPBOARD_BUSY: &str = "The clipboard is in use by another program; try again.";

/// Reads Unicode text from the clipboard (`None` when it holds no text).
pub fn clipboard_get(hwnd: HWND) -> Option<String> {
    clipboard_read(hwnd).ok().flatten()
}

/// Reads Unicode text from the clipboard, telling a busy clipboard apart from one without text.
pub fn clipboard_read(hwnd: HWND) -> Result<Option<String>, ClipboardBusy> {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        for _ in 0..CLIPBOARD_TRIES.load(std::sync::atomic::Ordering::Relaxed) {
            if OpenClipboard(Some(hwnd)).is_ok() {
                let r = (|| {
                    let h = GetClipboardData(CF_UNICODETEXT).ok()?;
                    let g = HGLOBAL(h.0);
                    let p = GlobalLock(g) as *const u16;
                    if p.is_null() {
                        return None;
                    }
                    let size = GlobalSize(g) / 2;
                    let slice = std::slice::from_raw_parts(p, size);
                    let s = from_wide(slice);
                    let _ = GlobalUnlock(g);
                    Some(s)
                })();
                let _ = CloseClipboard();
                return Ok(r);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    Err(ClipboardBusy)
}

/// Puts Unicode text on the clipboard.
pub fn clipboard_set(hwnd: HWND, text: &str) -> bool {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    let w: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        for _ in 0..CLIPBOARD_TRIES.load(std::sync::atomic::Ordering::Relaxed) {
            if OpenClipboard(Some(hwnd)).is_ok() {
                let ok = (|| {
                    EmptyClipboard().ok()?;
                    let g = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2).ok()?;
                    let p = GlobalLock(g) as *mut u16;
                    if p.is_null() {
                        return None;
                    }
                    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                    let _ = GlobalUnlock(g);
                    SetClipboardData(CF_UNICODETEXT, Some(HANDLE(g.0))).ok()?;
                    Some(())
                })()
                .is_some();
                let _ = CloseClipboard();
                return ok;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    false
}
