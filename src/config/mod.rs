//! `settings.json`: user settings, sanitized and clamped, with errors reported to the user.

mod load;
mod text;

pub use text::{default_settings_text, set_key, strip_json_comments, unknown_keys};

use crate::encoding::{Encoding, LineEnding};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreMode {
    Always,
    Ask,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renderer {
    Gdi,
    Direct2D,
}

/// Raw file representation; every field optional so partial files work.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RawSettings {
    theme: Option<String>,
    font_family: Option<String>,
    font_size: Option<f64>,
    tab_width: Option<i64>,
    insert_spaces: Option<bool>,
    word_wrap: Option<bool>,
    line_numbers: Option<bool>,
    highlight_current_line: Option<bool>,
    auto_indent: Option<bool>,
    show_status_bar: Option<bool>,
    default_encoding: Option<String>,
    default_line_ending: Option<String>,
    autosave_interval_ms: Option<i64>,
    restore_session: Option<String>,
    remember_closed_tabs: Option<bool>,
    closed_tab_history: Option<i64>,
    startup_new_tab: Option<bool>,
    large_file_warning_mb: Option<i64>,
    caret_blink: Option<bool>,
    follow_text_size: Option<bool>,
    renderer: Option<String>,
    syntax_highlighting: Option<bool>,
    markdown_preview_width: Option<f64>,
    formatters: Option<BTreeMap<String, String>>,
    shortcuts: Option<BTreeMap<String, String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Theme,
    pub font_family: String,
    pub font_size: f32,
    pub tab_width: usize,
    pub insert_spaces: bool,
    pub word_wrap: bool,
    pub line_numbers: bool,
    pub highlight_current_line: bool,
    pub auto_indent: bool,
    pub show_status_bar: bool,
    pub default_encoding: Encoding,
    pub default_line_ending: LineEnding,
    pub autosave_interval_ms: u32,
    pub restore_session: RestoreMode,
    pub remember_closed_tabs: bool,
    pub closed_tab_history: usize,
    pub startup_new_tab: bool,
    pub large_file_warning_mb: u64,
    pub caret_blink: bool,
    /// Scale the editor font by the Windows "Text size" setting.
    pub follow_text_size: bool,
    pub renderer: Renderer,
    pub syntax_highlighting: bool,
    pub markdown_preview_width: f32,
    pub formatters: BTreeMap<String, String>,
    pub shortcuts: BTreeMap<String, String>,
}

pub const DEFAULT_FONT: &str = "Cascadia Mono";
pub const FALLBACK_FONT: &str = "Consolas";

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Theme::System,
            font_family: DEFAULT_FONT.into(),
            font_size: 11.0,
            tab_width: 4,
            insert_spaces: true,
            word_wrap: false,
            line_numbers: true,
            highlight_current_line: true,
            auto_indent: true,
            show_status_bar: true,
            default_encoding: Encoding::Utf8,
            default_line_ending: LineEnding::CrLf,
            autosave_interval_ms: 1000,
            restore_session: RestoreMode::Always,
            remember_closed_tabs: true,
            closed_tab_history: 50,
            startup_new_tab: true,
            large_file_warning_mb: 512,
            caret_blink: true,
            follow_text_size: true,
            renderer: Renderer::Gdi,
            syntax_highlighting: true,
            markdown_preview_width: 0.5,
            formatters: BTreeMap::new(),
            shortcuts: BTreeMap::new(),
        }
    }
}

/// Settings plus problems found while reading them.
pub struct Loaded {
    pub settings: Settings,
    pub errors: Vec<String>,
}
