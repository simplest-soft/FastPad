//! The registry (Explorer context menu, theme), and Windows accessibility settings.

use super::wide;
use std::path::Path;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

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
