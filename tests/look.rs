//! The window's look without a window: theme choice, contrast themes, text size, caret width
//! and font rebuilds.

use lightpad::app::look::{Appearance, theme_is_dark};
use lightpad::config::{Settings, Theme};
use lightpad::platform::A11ySettings;
use lightpad::ui::gfx::{Dw, rgb};
use lightpad::ui::theme::Palette;

fn look(dark: bool) -> (Dw, Settings, Appearance) {
    let dw = Dw::new().unwrap();
    let s = Settings::default();
    let a = Appearance::new(&dw, &s, dark);
    (dw, s, a)
}

#[test]
fn the_theme_setting_or_windows_decides_dark() {
    assert!(theme_is_dark(Theme::Dark, || false));
    assert!(!theme_is_dark(Theme::Light, || true));
    assert!(theme_is_dark(Theme::System, || true));
    assert!(!theme_is_dark(Theme::System, || false));
}

#[test]
fn a_contrast_theme_overrides_the_app_theme() {
    let (_, _, mut a) = look(false);
    assert!(!a.dark);
    assert!(a.set_palette(true, &|_| rgb(0x000000)));
    assert_eq!(a.pal.bg, Palette::dark().bg);
    assert_eq!(a.slots, a.pal.slots());
    a.a11y.high_contrast = true;
    // Black window background from the system: a dark contrast theme, whatever the app theme.
    let dark = a.set_palette(false, &|_| rgb(0x000000));
    assert_eq!(a.pal.bg, rgb(0x000000));
    assert_eq!(dark, a.pal.dark);
    assert_eq!(a.menu_colors().bg, a.pal.chrome_bg);
}

#[test]
fn accessibility_settings_report_whether_text_must_be_rescaled() {
    let (_, _, mut a) = look(false);
    assert_eq!(a.set_a11y(A11ySettings::default()), None);
    let thick = A11ySettings { caret_width: 3, ..A11ySettings::default() };
    assert_eq!(a.set_a11y(thick), Some(false));
    assert_eq!(a.caret_width(), 3.0);
    let big = A11ySettings { text_scale: 1.5, ..thick };
    assert_eq!(a.set_a11y(big), Some(true));
    assert_eq!(a.ui_scale(), 1.5);
    assert_eq!(a.content_scale(true), 1.5);
    assert_eq!(a.content_scale(false), 1.0);
}

#[test]
fn rebuilding_fonts_follows_zoom_and_marks_layouts_stale() {
    let (dw, s, mut a) = look(false);
    let (gen0, h0) = (a.font_gen, a.fonts.m.line_h);
    a.zoom = 6.0;
    a.rebuild_fonts(&dw, &s);
    assert_eq!(a.font_gen, gen0 + 1);
    assert!(a.fonts.m.line_h > h0);
}
