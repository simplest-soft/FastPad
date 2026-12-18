//! Appearance: theme, fonts, menus, settings changes and Windows accessibility settings.

use super::look::theme_is_dark;
use super::{App, WM_APP_SETTINGS_ERRORS};
use crate::config::Settings;
use crate::platform;
use crate::shortcuts::Keymap;
use crate::ui::gfx::Surface;
use crate::ui::menu;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

impl App {
    pub fn apply_theme(&mut self) {
        let dark = theme_is_dark(self.settings.theme, platform::system_prefers_dark);
        let dark = self.look.set_palette(dark, &platform::sys_color);
        menu::remember_colors(dark.then(|| self.look.menu_colors()));
        platform::set_dark_title_bar(self.hwnd, dark);
        menu::set_preferred_app_mode(dark);
        unsafe {
            let _ = DrawMenuBar(self.hwnd);
        }
        self.invalidate();
    }

    pub fn rebuild_fonts(&mut self) {
        self.look.rebuild_fonts(&self.dw, &self.settings);
        self.view.clear();
        self.preview.invalidate();
        self.invalidate();
    }

    pub fn rebuild_menu(&mut self) {
        let m = menu::build_menu_bar(&self.keymap);
        let old = self.menu;
        unsafe {
            let _ = SetMenu(self.hwnd, Some(m));
            if !old.is_invalid() {
                let _ = DestroyMenu(old);
            }
            let _ = DrawMenuBar(self.hwnd);
        }
        self.menu = m;
    }

    /// Applies (re)loaded settings.
    pub fn apply_settings(&mut self, s: Settings) {
        let fonts_changed = s.font_family != self.settings.font_family || s.font_size != self.settings.font_size || s.follow_text_size != self.settings.follow_text_size;
        let theme_changed = s.theme != self.settings.theme;
        let keys_changed = s.shortcuts != self.settings.shortcuts;
        let renderer_changed = s.renderer != self.settings.renderer;
        self.settings = s;
        self.ws.closed.limit = if self.settings.remember_closed_tabs { self.settings.closed_tab_history } else { 0 };
        let evicted = self.ws.closed.trim();
        self.drop_closed(evicted);
        for d in self.ws.docs.iter_mut() {
            let (spaces, size) = d.indent.unwrap_or((self.settings.insert_spaces, self.settings.tab_width));
            d.editor.tab_width = size;
            d.editor.insert_spaces = spaces;
            d.editor.auto_indent = self.settings.auto_indent;
        }
        if keys_changed {
            let (km, errors) = Keymap::build(&self.settings.shortcuts);
            self.keymap = km;
            self.settings_errors.extend(errors);
            self.rebuild_menu();
        }
        if theme_changed {
            self.apply_theme();
        }
        if fonts_changed {
            self.rebuild_fonts();
        }
        if renderer_changed && std::env::var_os("LIGHTPAD_RENDERER").is_none() {
            self.surface = if self.settings.renderer == crate::config::Renderer::Direct2D { Surface::new_d2d().unwrap_or_else(|_| Surface::new_gdi()) } else { Surface::new_gdi() };
        }
        if !self.settings.caret_blink {
            self.stop_blink();
        }
        self.view.clear();
        self.invalidate();
    }

    pub fn report_settings_errors(&mut self) {
        if self.settings_errors.is_empty() {
            return;
        }
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_APP_SETTINGS_ERRORS, WPARAM(0), LPARAM(0));
        }
    }

    /// The pending settings report (see [`WM_APP_SETTINGS_ERRORS`]), clearing it.
    pub fn take_settings_report(&mut self) -> Option<String> {
        if self.settings_errors.is_empty() {
            return None;
        }
        let msg = format!("Some settings could not be applied:\n\n{}", self.settings_errors.join("\n"));
        self.settings_errors.clear();
        Some(msg)
    }

    pub fn ui_scale(&self) -> f32 {
        self.look.ui_scale()
    }

    pub fn caret_width(&self) -> f32 {
        self.look.caret_width()
    }

    pub fn content_scale(&self) -> f32 {
        self.look.content_scale(self.settings.follow_text_size)
    }

    /// Applies Windows accessibility settings: contrast theme, caret and text size.
    pub fn set_a11y_settings(&mut self, s: platform::A11ySettings) {
        let Some(rescale) = self.look.set_a11y(s) else { return };
        self.apply_theme();
        if rescale {
            self.rebuild_fonts();
            self.layout_geom();
        }
        self.stop_blink();
        self.reset_blink();
        self.invalidate();
    }

    /// Reads the Windows accessibility settings again (on start and when they change).
    pub fn refresh_system_settings(&mut self) {
        // Tests set these explicitly, so results do not depend on the machine's settings.
        if cfg!(feature = "testkit") {
            return;
        }
        self.set_a11y_settings(platform::a11y_settings());
    }
}
