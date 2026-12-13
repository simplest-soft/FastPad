//! Thin Win32 wrappers: clipboard, message boxes, file and font dialogs, registry, DWM dark
//! title bar, process memory, shell. With the `testkit` feature, every interactive prompt goes
//! through a thread-local answer queue instead (see `testkit`).

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR};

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

// ------------------------------------------------------------------ prompts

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
    let mut filter: Vec<u16> = Vec::new();
    for (d, p) in FILE_FILTERS {
        filter.extend(d.encode_utf16());
        filter.push(0);
        filter.extend(p.encode_utf16());
        filter.push(0);
    }
    filter.push(0);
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
    // Multi-select: "dir\0file1\0file2\0\0"; single: "path\0".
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
        return Some(parts.into_iter().map(PathBuf::from).collect());
    }
    let dir = PathBuf::from(&parts[0]);
    Some(parts[1..].iter().map(|f| dir.join(f)).collect())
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

// ------------------------------------------------------------------ clipboard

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

// ------------------------------------------------------------------ shell

/// Opens a URL (http, https, mailto only) or a file with the default handler.
pub fn shell_open(target: &str) -> bool {
    #[cfg(feature = "testkit")]
    {
        crate::testkit::record_open(target);
        true
    }
    #[cfg(not(feature = "testkit"))]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        let t = wide(target);
        let op = wide("open");
        let r = unsafe { ShellExecuteW(None, PCWSTR(op.as_ptr()), PCWSTR(t.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        r.0 as isize > 32
    }
}

/// Opens Explorer with the file selected.
pub fn reveal_in_explorer(path: &Path) -> bool {
    #[cfg(feature = "testkit")]
    {
        crate::testkit::record_open(&format!("explorer:{}", path.display()));
        true
    }
    #[cfg(not(feature = "testkit"))]
    {
        std::process::Command::new("explorer.exe").arg(format!("/select,{}", path.display())).spawn().is_ok()
    }
}

// ------------------------------------------------------------------ external processes

/// Runs a command line with `input` on stdin in `cwd`; returns stdout or an error message.
/// Tests: a queued fake process answer stands in for a program that is not on PATH.
pub fn fake_program_queued() -> bool {
    #[cfg(feature = "testkit")]
    {
        crate::testkit::next_is_process()
    }
    #[cfg(not(feature = "testkit"))]
    {
        false
    }
}

pub fn run_filter(program: &Path, args: &[String], input: &str, cwd: Option<&Path>, timeout_ms: u64) -> Result<String, String> {
    #[cfg(feature = "testkit")]
    {
        let _ = (cwd, timeout_ms);
        crate::testkit::take_process(program, args, input)
    }
    #[cfg(not(feature = "testkit"))]
    {
        run_process(program, args, input, cwd, timeout_ms)
    }
}

/// Real process execution (also used by tests that exercise it directly).
pub fn run_process(program: &Path, args: &[String], input: &str, cwd: Option<&Path>, timeout_ms: u64) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let name = program.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = program.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mut cmd = if ext == "cmd" || ext == "bat" {
        // npm shims: run through cmd.exe.
        let mut c = Command::new("cmd.exe");
        let mut line = format!("\"{}\"", program.display());
        for a in args {
            line.push(' ');
            line.push_str(&quote_arg(a));
        }
        c.arg("/d").arg("/s").arg("/c").raw_arg(format!("\"{line}\""));
        c
    } else {
        let mut c = Command::new(program);
        c.args(args);
        c
    };
    if let Some(d) = cwd
        && d.is_dir()
    {
        cmd.current_dir(d);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|e| format!("Cannot start {name}: {e}"))?;
    let mut stdin = child.stdin.take().unwrap();
    let data = input.as_bytes().to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let rd_out = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = out.read_to_end(&mut v);
        v
    });
    let rd_err = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = err.read_to_end(&mut v);
        v
    });
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if start.elapsed().as_millis() as u64 > timeout_ms {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{name} did not finish within {} seconds.", timeout_ms / 1000));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let _ = writer.join();
    let stdout = rd_out.join().unwrap_or_default();
    let stderr = rd_err.join().unwrap_or_default();
    if !status.success() {
        let msg = String::from_utf8_lossy(&stderr);
        let first: Vec<&str> = msg.lines().filter(|l| !l.trim().is_empty()).take(6).collect();
        let code = status.code().unwrap_or(-1);
        return Err(if first.is_empty() { format!("{name} failed (exit code {code}).") } else { format!("{name} failed (exit code {code}):\n{}", first.join("\n")) });
    }
    if stdout.is_empty() && !input.is_empty() {
        return Err(format!("{name} produced no output."));
    }
    String::from_utf8(stdout).map_err(|_| format!("{name} produced output that is not valid UTF-8."))
}

fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"', '&', '|', '<', '>', '^']) {
        return a.to_string();
    }
    format!("\"{}\"", a.replace('"', "\\\""))
}

/// Finds an executable through PATH and PATHEXT.
pub fn find_in_path(name: &str, path_var: Option<OsString>, pathext: Option<OsString>) -> Option<PathBuf> {
    let p = Path::new(name);
    let exts: Vec<String> = pathext
        .map(|e| e.to_string_lossy().split(';').filter(|s| !s.is_empty()).map(|s| s.to_ascii_lowercase()).collect())
        .unwrap_or_else(|| vec![".com".into(), ".exe".into(), ".bat".into(), ".cmd".into()]);
    let candidates = |dir: &Path| -> Option<PathBuf> {
        let base = dir.join(name);
        if p.extension().is_some() && base.is_file() {
            return Some(base);
        }
        for e in &exts {
            let c = dir.join(format!("{name}{e}"));
            if c.is_file() {
                return Some(c);
            }
        }
        None
    };
    if p.is_absolute() || name.contains(['\\', '/']) {
        return candidates(p.parent().unwrap_or(Path::new("."))).or_else(|| p.is_file().then(|| p.to_path_buf()));
    }
    let path_var = path_var?;
    std::env::split_paths(&path_var).find_map(|d| candidates(&d))
}

// ------------------------------------------------------------------ registry (HKCU)

#[cfg(feature = "testkit")]
pub const CONTEXT_MENU_KEY: &str = "Software\\LightpadTest\\Classes\\*\\shell\\Lightpad";
#[cfg(not(feature = "testkit"))]
pub const CONTEXT_MENU_KEY: &str = "Software\\Classes\\*\\shell\\Lightpad";

fn reg_key_path() -> String {
    #[cfg(feature = "testkit")]
    {
        crate::testkit::registry_root().unwrap_or_else(|| CONTEXT_MENU_KEY.to_string())
    }
    #[cfg(not(feature = "testkit"))]
    {
        CONTEXT_MENU_KEY.to_string()
    }
}

/// True when running from the MSIX package. The package registers its own Explorer command
/// (shell extension), so the classic HKCU verb must not be added as well.
pub fn is_packaged() -> bool {
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
    let mut len = 0u32;
    // APPMODEL_ERROR_NO_PACKAGE (15700) when not packaged; ERROR_INSUFFICIENT_BUFFER when packaged.
    let r = unsafe { GetCurrentPackageFullName(&mut len, None) };
    r != windows::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE
}

/// Whether "Edit with Lightpad" is registered for the current user.
pub fn context_menu_installed() -> bool {
    use windows::Win32::System::Registry::*;
    let key = wide(&format!("{}\\command", reg_key_path()));
    let mut h = HKEY::default();
    let r = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), Some(0), KEY_READ, &mut h) };
    if r.is_ok() {
        unsafe {
            let _ = RegCloseKey(h);
        }
        true
    } else {
        false
    }
}

fn set_reg_string(h: windows::Win32::System::Registry::HKEY, name: Option<&str>, value: &str) -> bool {
    use windows::Win32::System::Registry::*;
    let v: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let bytes = unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2) };
    let n = name.map(wide);
    unsafe { RegSetValueExW(h, n.as_ref().map(|n| PCWSTR(n.as_ptr())).unwrap_or(PCWSTR::null()), Some(0), REG_SZ, Some(bytes)) }.is_ok()
}

/// Adds or removes the "Edit with Lightpad" entry (HKCU only, no admin rights needed).
pub fn set_context_menu(install: bool, exe: &Path) -> Result<(), String> {
    use windows::Win32::System::Registry::*;
    let root = reg_key_path();
    if install {
        let mut h = HKEY::default();
        let k = wide(&root);
        let r = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), Some(0), PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None) };
        if r.is_err() {
            return Err(format!("Cannot write the registry: {}", r.0));
        }
        set_reg_string(h, None, "Edit with Lightpad");
        set_reg_string(h, Some("Icon"), &format!("\"{}\",0", exe.display()));
        unsafe {
            let _ = RegCloseKey(h);
        }
        let k = wide(&format!("{root}\\command"));
        let r = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), Some(0), PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None) };
        if r.is_err() {
            return Err(format!("Cannot write the registry: {}", r.0));
        }
        let ok = set_reg_string(h, None, &format!("\"{}\" \"%1\"", exe.display()));
        unsafe {
            let _ = RegCloseKey(h);
        }
        if ok { Ok(()) } else { Err("Cannot write the registry value.".into()) }
    } else {
        let k = wide(&root);
        let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr())) };
        if r.is_ok() || r == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(format!("Cannot remove the registry key: {}", r.0)) }
    }
}

/// Reads AppsUseLightTheme (true = dark mode).
pub fn system_prefers_dark() -> bool {
    user_dword("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", "AppsUseLightTheme") == Some(0)
}

/// A DWORD value under HKEY_CURRENT_USER.
fn user_dword(key: &str, name: &str) -> Option<u32> {
    use windows::Win32::System::Registry::*;
    let (key, name) = (wide(key), wide(name));
    let mut data: u32 = 0;
    let mut size: u32 = 4;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut data as *mut u32 as *mut _), Some(&mut size)) };
    r.is_ok().then_some(data)
}

// ------------------------------------------------------------------ accessibility settings

/// Windows accessibility settings Lightpad follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct A11ySettings {
    /// A contrast theme (high contrast) is on.
    pub high_contrast: bool,
    /// Caret blink interval in ms; `None` when blinking is turned off.
    pub caret_blink_ms: Option<u32>,
    /// "Text cursor thickness", in pixels at 100 % scaling (1 to 20).
    pub caret_width: u32,
    /// "Text size" (Settings > Accessibility), 1.0 to 2.25.
    pub text_scale: f32,
}

impl Default for A11ySettings {
    fn default() -> Self {
        A11ySettings { high_contrast: false, caret_blink_ms: Some(530), caret_width: 1, text_scale: 1.0 }
    }
}

/// Reads the current Windows accessibility settings.
pub fn a11y_settings() -> A11ySettings {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    let mut hc = HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let mut width: u32 = 1;
    let blink;
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let _ = SystemParametersInfoW(SPI_GETCARETWIDTH, 0, Some(&mut width as *mut u32 as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        blink = GetCaretBlinkTime();
    }
    let scale = user_dword("Software\\Microsoft\\Accessibility", "TextScaleFactor").unwrap_or(100);
    A11ySettings {
        high_contrast: hc.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0,
        caret_blink_ms: (blink != 0 && blink != u32::MAX).then_some(blink),
        caret_width: width.clamp(1, 20),
        text_scale: (scale.clamp(100, 225) as f32) / 100.0,
    }
}

/// A Windows system colour (`GetSysColor` index).
pub fn sys_color(index: i32) -> crate::ui::gfx::Color {
    use windows::Win32::Graphics::Gdi::{GetSysColor, SYS_COLOR_INDEX};
    crate::ui::gfx::Color::from_colorref(unsafe { GetSysColor(SYS_COLOR_INDEX(index)) })
}

// ------------------------------------------------------------------ window helpers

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
