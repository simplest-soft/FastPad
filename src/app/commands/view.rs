//! View commands: word wrap, line numbers, status bar, zoom, preview, theme, font.

use crate::app::App;
use crate::config::Theme;
use crate::platform::{self};
use crate::shortcuts::Command;

impl App {
    /// Runs a view command; commands of other areas are ignored.
    pub fn exec_view(&mut self, c: Command) {
        use Command::*;
        match c {
            WordWrap => self.toggle_word_wrap(),
            LineNumbers => {
                self.settings.line_numbers = !self.settings.line_numbers;
                self.invalidate();
            }
            HighlightLine => {
                self.settings.highlight_current_line = !self.settings.highlight_current_line;
                self.invalidate();
            }
            StatusBar => {
                self.settings.show_status_bar = !self.settings.show_status_bar;
                self.invalidate();
            }
            ZoomIn => self.set_zoom((self.look.zoom + 1.0).min(60.0)),
            ZoomOut => self.set_zoom((self.look.zoom - 1.0).max(-(self.settings.font_size - 4.0))),
            ZoomReset => self.set_zoom(0.0),
            MarkdownPreview => self.toggle_preview(),
            ThemeLight => self.set_theme(Theme::Light),
            ThemeDark => self.set_theme(Theme::Dark),
            ThemeSystem => self.set_theme(Theme::System),
            ChooseFont => self.choose_font(),
            _ => {}
        }
    }

    /// Word wrap of the active document; wrapping starts at the left edge.
    fn toggle_word_wrap(&mut self) {
        let d = self.doc_mut();
        d.word_wrap = !d.word_wrap;
        d.view.scroll_x = 0.0;
        self.view.clear();
        self.after_move();
    }

    /// `zoom` points added to the font size.
    fn set_zoom(&mut self, zoom: f32) {
        self.look.zoom = zoom;
        self.rebuild_fonts();
        self.set_status(format!("Zoom: {} pt", self.settings.font_size + self.look.zoom));
    }

    /// Applies a theme and remembers it in settings.json for the next start.
    fn set_theme(&mut self, theme: Theme) {
        self.settings.theme = theme;
        self.apply_theme();
        self.save_setting("theme", serde_json::Value::from(theme_setting_name(theme)));
    }

    /// The font dialog; the chosen size is kept between 6 and 72 points.
    fn choose_font(&mut self) {
        if let Some((family, size)) = platform::choose_font(self.hwnd, &self.settings.font_family, self.settings.font_size) {
            self.settings.font_family = family;
            self.settings.font_size = size.clamp(6.0, 72.0);
            self.rebuild_fonts();
        }
    }
}

fn theme_setting_name(theme: Theme) -> &'static str {
    match theme {
        Theme::Light => "light",
        Theme::Dark => "dark",
        Theme::System => "system",
    }
}
