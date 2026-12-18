//! Prompts: message boxes, file and font dialogs, popup menus.

use super::{wide, wide_os};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buttons {
    Ok,
    OkCancel,
    YesNo,
    YesNoCancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Info,
    Warning,
    Error,
    Question,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Ok,
    Cancel,
    Yes,
    No,
}

/// Shows a message box (or takes the queued answer in tests).
pub fn message_box(hwnd: HWND, text: &str, caption: &str, buttons: Buttons, icon: Icon) -> Answer {
    #[cfg(feature = "testkit")]
    {
        let _ = (hwnd, caption, icon);
        crate::testkit::take_message(text, buttons)
    }
    #[cfg(not(feature = "testkit"))]
    {
        real_message_box(hwnd, text, caption, buttons, icon)
    }
}

// A modal system dialog that needs a person; testkit builds answer prompts from a queue instead.
#[cfg_attr(feature = "testkit", allow(dead_code))]
#[cfg_attr(coverage_nightly, coverage(off))]
fn real_message_box(hwnd: HWND, text: &str, caption: &str, buttons: Buttons, icon: Icon) -> Answer {
    let t = wide(text);
    let c = wide(caption);
    let mut flags = match buttons {
        Buttons::Ok => MB_OK,
        Buttons::OkCancel => MB_OKCANCEL,
        Buttons::YesNo => MB_YESNO,
        Buttons::YesNoCancel => MB_YESNOCANCEL,
    };
    flags |= match icon {
        Icon::Info => MB_ICONINFORMATION,
        Icon::Warning => MB_ICONWARNING,
        Icon::Error => MB_ICONERROR,
        Icon::Question => MB_ICONQUESTION,
    };
    let r = unsafe { MessageBoxW(Some(hwnd), PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), flags) };
    match r {
        IDYES => Answer::Yes,
        IDNO => Answer::No,
        IDCANCEL => Answer::Cancel,
        _ => Answer::Ok,
    }
}

pub fn error_box(hwnd: HWND, text: &str) {
    message_box(hwnd, text, "Lightpad", Buttons::Ok, Icon::Error);
}

/// File type filters: (description, pattern).
pub const FILE_FILTERS: &[(&str, &str)] = &[("All files (*.*)", "*.*"), ("Text files (*.txt)", "*.txt")];

/// Open dialog (multiple selection).
pub fn open_files_dialog(hwnd: HWND, initial_dir: Option<&Path>) -> Vec<PathBuf> {
    #[cfg(feature = "testkit")]
    {
        let _ = (hwnd, initial_dir);
        crate::testkit::take_open()
    }
    #[cfg(not(feature = "testkit"))]
    {
        file_dialog(hwnd, None, initial_dir, false).map(|v| v.into_iter().collect()).unwrap_or_default()
    }
}

/// Save dialog; `None` when cancelled.
pub fn save_file_dialog(hwnd: HWND, suggested: &str, initial_dir: Option<&Path>) -> Option<PathBuf> {
    #[cfg(feature = "testkit")]
    {
        let _ = (hwnd, initial_dir);
        crate::testkit::take_save(suggested)
    }
    #[cfg(not(feature = "testkit"))]
    {
        file_dialog(hwnd, Some(suggested), initial_dir, true).and_then(|v| v.into_iter().next())
    }
}

// A modal system dialog that needs a person; testkit builds answer prompts from a queue instead.
#[cfg_attr(feature = "testkit", allow(dead_code))]
#[cfg_attr(coverage_nightly, coverage(off))]
fn file_dialog(hwnd: HWND, suggested: Option<&str>, initial_dir: Option<&Path>, save: bool) -> Option<Vec<PathBuf>> {
    use windows::Win32::UI::Controls::Dialogs::*;
    let filter = filter_list();
    let mut buf = vec![0u16; 65536];
    if let Some(s) = suggested {
        for (i, c) in s.encode_utf16().take(buf.len() - 1).enumerate() {
            buf[i] = c;
        }
    }
    let dir = initial_dir.map(|d| wide_os(d.as_os_str()));
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrInitialDir: dir.as_ref().map(|d| PCWSTR(d.as_ptr())).unwrap_or(PCWSTR::null()),
        Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | if save { OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST } else { OFN_FILEMUSTEXIST | OFN_ALLOWMULTISELECT },
        ..Default::default()
    };
    let ok = unsafe { if save { GetSaveFileNameW(&mut ofn).as_bool() } else { GetOpenFileNameW(&mut ofn).as_bool() } };
    if !ok {
        return None;
    }
    Some(chosen_paths(&buf))
}

/// The file type filter: "description\0pattern\0" pairs, ending with an empty string.
#[cfg_attr(feature = "testkit", allow(dead_code))]
#[cfg_attr(coverage_nightly, coverage(off))]
fn filter_list() -> Vec<u16> {
    let mut filter: Vec<u16> = Vec::new();
    for (d, p) in FILE_FILTERS {
        filter.extend(d.encode_utf16());
        filter.push(0);
        filter.extend(p.encode_utf16());
        filter.push(0);
    }
    filter.push(0);
    filter
}

/// The paths in the dialog's buffer. Multi-select: "dir\0file1\0file2\0\0"; single: "path\0".
#[cfg_attr(feature = "testkit", allow(dead_code))]
#[cfg_attr(coverage_nightly, coverage(off))]
fn chosen_paths(buf: &[u16]) -> Vec<PathBuf> {
    let mut parts = Vec::new();
    let mut start = 0;
    for i in 0..buf.len() {
        if buf[i] == 0 {
            if i == start {
                break;
            }
            parts.push(OsString::from_wide(&buf[start..i]));
            start = i + 1;
        }
    }
    if parts.len() <= 1 {
        return parts.into_iter().map(PathBuf::from).collect();
    }
    let dir = PathBuf::from(&parts[0]);
    parts[1..].iter().map(|f| dir.join(f)).collect()
}

/// Font chooser; returns (family, size in points).
pub fn choose_font(hwnd: HWND, family: &str, size: f32) -> Option<(String, f32)> {
    #[cfg(feature = "testkit")]
    {
        let _ = (hwnd, family, size);
        crate::testkit::take_font()
    }
    #[cfg(not(feature = "testkit"))]
    {
        use super::from_wide;
        use windows::Win32::Graphics::Gdi::*;
        use windows::Win32::UI::Controls::Dialogs::*;
        let mut lf = LOGFONTW::default();
        for (i, c) in family.encode_utf16().take(31).enumerate() {
            lf.lfFaceName[i] = c;
        }
        let hdc = unsafe { GetDC(Some(hwnd)) };
        let dpi = unsafe { GetDeviceCaps(Some(hdc), LOGPIXELSY) };
        unsafe { ReleaseDC(Some(hwnd), hdc) };
        lf.lfHeight = -((size * dpi as f32 / 72.0).round() as i32);
        let mut cf = CHOOSEFONTW {
            lStructSize: std::mem::size_of::<CHOOSEFONTW>() as u32,
            hwndOwner: hwnd,
            lpLogFont: &mut lf,
            Flags: CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_NOVERTFONTS,
            ..Default::default()
        };
        if !unsafe { ChooseFontW(&mut cf) }.as_bool() {
            return None;
        }
        let name = from_wide(&lf.lfFaceName);
        Some((name, cf.iPointSize as f32 / 10.0))
    }
}

/// Shows a popup menu at screen coordinates and returns the chosen command id (0 = none).
pub fn track_popup(hwnd: HWND, menu: HMENU, x: i32, y: i32) -> u32 {
    #[cfg(feature = "testkit")]
    {
        let _ = (hwnd, x, y);
        crate::testkit::take_popup(menu)
    }
    #[cfg(not(feature = "testkit"))]
    {
        unsafe { TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, x, y, None, hwnd, None) }.0 as u32
    }
}
