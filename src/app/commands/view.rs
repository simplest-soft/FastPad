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
            WordWrap => {
                let d = self.doc_mut();
                d.word_wrap = !d.word_wrap;
                d.view.scroll_x = 0.0;
                self.view.clear();
                self.after_move();
            }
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
            ZoomIn | ZoomOut | ZoomReset => {
                self.look.zoom = match c {
                    ZoomIn => (self.look.zoom + 1.0).min(60.0),
                    ZoomOut => (self.look.zoom - 1.0).max(-(self.settings.font_size - 4.0)),
                    _ => 0.0,
                };
                self.rebuild_fonts();
                self.set_status(format!("Zoom: {} pt", self.settings.font_size + self.look.zoom));
            }
            MarkdownPreview => self.toggle_preview(),
            ThemeLight | ThemeDark | ThemeSystem => {
                self.settings.theme = match c {
                    ThemeLight => Theme::Light,
                    ThemeDark => Theme::Dark,
                    _ => Theme::System,
                };
                self.apply_theme();
                // Remembered for the next start.
                let name = match self.settings.theme {
                    Theme::Light => "light",
                    Theme::Dark => "dark",
                    Theme::System => "system",
                };
                self.save_setting("theme", serde_json::Value::from(name));
            }
            ChooseFont => {
                if let Some((fam, size)) = platform::choose_font(self.hwnd, &self.settings.font_family, self.settings.font_size) {
                    self.settings.font_family = fam;
                    self.settings.font_size = size.clamp(6.0, 72.0);
                    self.rebuild_fonts();
                }
            }
            _ => {}
        }
    }
}
