//! The look of the window, independent of the window itself: palette, fonts, zoom and the
//! Windows accessibility settings that change them (contrast theme, text size, caret width).

use super::Fonts;
use super::default_font_size_dip;
use crate::config::{Settings, Theme};
use crate::platform::A11ySettings;
use crate::ui::editor_view::Metrics;
use crate::ui::gfx::{Color, Dw};
use crate::ui::menu::MenuColors;
use crate::ui::theme::Palette;

pub struct Appearance {
    pub pal: Palette,
    /// The palette's colours by slot, for coloured glyph runs.
    pub slots: Vec<Color>,
    pub dark: bool,
    pub fonts: Fonts,
    /// Bumped on every font change, so cached layouts know they are stale.
    pub font_gen: u64,
    /// Points added to the editor font size (Ctrl+wheel, Ctrl+plus / minus).
    pub zoom: f32,
    /// Windows accessibility settings followed.
    pub a11y: A11ySettings,
}

/// Whether a theme setting means dark, given what Windows prefers.
pub fn theme_is_dark(theme: Theme, system_prefers_dark: impl FnOnce() -> bool) -> bool {
    match theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::System => system_prefers_dark(),
    }
}

impl Appearance {
    pub fn new(dw: &Dw, settings: &Settings, dark: bool) -> Appearance {
        let pal = if dark { Palette::dark() } else { Palette::light() };
        Appearance { slots: pal.slots(), dark: pal.dark, pal, fonts: make_fonts(dw, settings, 0.0, 1.0), font_gen: 1, zoom: 0.0, a11y: A11ySettings::default() }
    }

    /// Picks the palette: a Windows contrast theme (system colours) overrides the app theme.
    /// Returns whether it is dark.
    pub fn set_palette(&mut self, dark: bool, sys_color: &dyn Fn(i32) -> Color) -> bool {
        self.pal = if self.a11y.high_contrast {
            Palette::high_contrast(sys_color)
        } else if dark {
            Palette::dark()
        } else {
            Palette::light()
        };
        self.dark = self.pal.dark;
        self.slots = self.pal.slots();
        self.dark
    }

    /// Colours of the custom-drawn menu bar in the dark theme.
    pub fn menu_colors(&self) -> MenuColors {
        MenuColors { bg: self.pal.chrome_bg, hover: self.pal.button_hover, fg: self.pal.fg, disabled: self.pal.muted }
    }

    pub fn rebuild_fonts(&mut self, dw: &Dw, settings: &Settings) {
        self.fonts = make_fonts(dw, settings, self.zoom, self.ui_scale());
        self.font_gen += 1;
    }

    /// The UI text scale (Windows "Text size"), applied to the tab bar, find bar, status bar
    /// and shortcuts editor. The editor and preview have their own font size and zoom.
    pub fn ui_scale(&self) -> f32 {
        self.a11y.text_scale
    }

    /// Caret width in DIPs (Windows "Text cursor thickness").
    pub fn caret_width(&self) -> f32 {
        self.a11y.caret_width as f32
    }

    /// How much the Windows text size enlarges document text (editor and preview).
    pub fn content_scale(&self, follow_text_size: bool) -> f32 {
        if follow_text_size { self.ui_scale() } else { 1.0 }
    }

    /// Takes new accessibility settings. None when nothing changed, else whether the text
    /// size changed (fonts and layout must be rebuilt).
    pub fn set_a11y(&mut self, s: A11ySettings) -> Option<bool> {
        if s == self.a11y {
            return None;
        }
        let rescale = s.text_scale != self.a11y.text_scale;
        self.a11y = s;
        Some(rescale)
    }
}

pub fn make_fonts(dw: &Dw, s: &Settings, zoom: f32, ui_scale: f32) -> Fonts {
    let size = default_font_size_dip((s.font_size + zoom).max(4.0)) * if s.follow_text_size { ui_scale } else { 1.0 };
    let editor = dw.text_format(&s.font_family, crate::config::FALLBACK_FONT, size, false, false).expect("text format");
    let ui = dw.text_format("Segoe UI", "Tahoma", 12.0 * ui_scale, false, false).expect("ui format");
    let ui_bold = dw.text_format("Segoe UI", "Tahoma", 12.0 * ui_scale, true, false).expect("ui format");
    let (cw, lh, base) = dw.measure(&editor);
    let line_h = (lh * 1.15).round().max(lh.ceil());
    let pad = ((line_h - lh) / 2.0).floor();
    let (ucw, ulh, ubase) = dw.measure(&ui);
    Fonts { editor, ui, ui_bold, m: Metrics { line_h, char_w: cw, baseline: base + pad }, ui_m: Metrics { line_h: ulh, char_w: ucw, baseline: ubase } }
}
