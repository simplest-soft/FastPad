//! Loading settings: parsing, merging layers, validating and clamping values.

use super::{Loaded, RawSettings, Renderer, RestoreMode, Settings, Theme};

use super::text::strip_json_comments;
use crate::encoding::{Encoding, LineEnding};
use std::path::Path;

impl Settings {
    /// Parses settings text. Invalid values fall back to defaults and are listed in `errors`.
    pub fn parse(text: &str) -> Loaded {
        let mut errors = Vec::new();
        let mut raw = parse_raw(text, &mut errors);
        let mut s = Settings::default();
        // In the order of the fields, so errors are listed in that order.
        s.apply_font(&mut raw, &mut errors);
        s.apply_editing(&mut raw, &mut errors);
        s.apply_session(&mut raw, &mut errors);
        s.apply_display(&mut raw, &mut errors);
        Loaded { settings: s, errors }
    }

    fn apply_font(&mut self, raw: &mut RawSettings, errors: &mut Vec<String>) {
        if let Some(t) = raw.theme.take() {
            match t.to_ascii_lowercase().as_str() {
                "light" => self.theme = Theme::Light,
                "dark" => self.theme = Theme::Dark,
                "system" => self.theme = Theme::System,
                _ => invalid(errors, "theme", &t, "\"light\", \"dark\" or \"system\""),
            }
        }
        if let Some(f) = raw.font_family.take() {
            let f = f.trim().to_string();
            if !f.is_empty() && f.len() < 64 {
                self.font_family = f;
            } else {
                invalid(errors, "font_family", &f, "a font name");
            }
        }
        if let Some(v) = raw.font_size {
            self.font_size = (v as f32).clamp(6.0, 72.0);
        }
    }

    fn apply_editing(&mut self, raw: &mut RawSettings, errors: &mut Vec<String>) {
        if let Some(v) = raw.tab_width {
            self.tab_width = v.clamp(1, 16) as usize;
        }
        set(&mut self.insert_spaces, raw.insert_spaces);
        set(&mut self.word_wrap, raw.word_wrap);
        set(&mut self.line_numbers, raw.line_numbers);
        set(&mut self.highlight_current_line, raw.highlight_current_line);
        set(&mut self.auto_indent, raw.auto_indent);
        set(&mut self.show_status_bar, raw.show_status_bar);
        if let Some(v) = raw.default_encoding.take() {
            match Encoding::parse(&v) {
                Some(e) => self.default_encoding = e,
                None => invalid(errors, "default_encoding", &v, "\"UTF-8\", \"UTF-8 BOM\", \"UTF-16 LE BOM\", \"UTF-16 BE BOM\" or \"Windows-1252\""),
            }
        }
        if let Some(v) = raw.default_line_ending.take() {
            match LineEnding::parse(&v) {
                Some(e) => self.default_line_ending = e,
                None => invalid(errors, "default_line_ending", &v, "\"CRLF\", \"LF\" or \"CR\""),
            }
        }
    }

    fn apply_session(&mut self, raw: &mut RawSettings, errors: &mut Vec<String>) {
        if let Some(v) = raw.autosave_interval_ms {
            self.autosave_interval_ms = v.clamp(200, 60_000) as u32;
        }
        if let Some(v) = raw.restore_session.take() {
            match v.to_ascii_lowercase().as_str() {
                "always" => self.restore_session = RestoreMode::Always,
                "ask" => self.restore_session = RestoreMode::Ask,
                "never" => self.restore_session = RestoreMode::Never,
                _ => invalid(errors, "restore_session", &v, "\"always\", \"ask\" or \"never\""),
            }
        }
        set(&mut self.remember_closed_tabs, raw.remember_closed_tabs);
        if let Some(v) = raw.closed_tab_history {
            self.closed_tab_history = v.clamp(0, 1000) as usize;
        }
        set(&mut self.startup_new_tab, raw.startup_new_tab);
        if let Some(v) = raw.large_file_warning_mb {
            self.large_file_warning_mb = v.clamp(1, 1 << 20) as u64;
        }
    }

    fn apply_display(&mut self, raw: &mut RawSettings, errors: &mut Vec<String>) {
        set(&mut self.caret_blink, raw.caret_blink);
        set(&mut self.follow_text_size, raw.follow_text_size);
        if let Some(v) = raw.renderer.take() {
            match v.to_ascii_lowercase().as_str() {
                "gdi" | "default" | "auto" => self.renderer = Renderer::Gdi,
                "direct2d" | "d2d" => self.renderer = Renderer::Direct2D,
                _ => invalid(errors, "renderer", &v, "\"gdi\", \"direct2d\" or \"auto\""),
            }
        }
        set(&mut self.syntax_highlighting, raw.syntax_highlighting);
        if let Some(v) = raw.markdown_preview_width {
            self.markdown_preview_width = (v as f32).clamp(0.15, 0.85);
        }
        set(&mut self.formatters, raw.formatters.take());
        set(&mut self.shortcuts, raw.shortcuts.take());
    }

    pub fn load(path: &Path) -> Loaded {
        match std::fs::read(path) {
            Ok(bytes) => {
                let text = crate::encoding::decode_auto(&bytes).rope.to_string();
                Settings::parse(&text)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Loaded { settings: Settings::default(), errors: vec![] },
            Err(e) => Loaded { settings: Settings::default(), errors: vec![format!("Cannot read {}: {e}", path.display())] },
        }
    }
}

/// The JSON object of settings text, read field by field so one bad value does not discard
/// the rest. Unknown keys are ignored (the editor underlines them, see `unknown_keys`).
fn parse_raw(text: &str, errors: &mut Vec<String>) -> RawSettings {
    let stripped = strip_json_comments(text);
    if stripped.trim().is_empty() {
        return RawSettings::default();
    }
    let value = match serde_json::from_str::<serde_json::Value>(&stripped) {
        Ok(v) => v,
        Err(e) => {
            errors.push(format!("settings.json: line {}, column {}: {}", e.line(), e.column(), clean_serde_msg(&e.to_string())));
            return RawSettings::default();
        }
    };
    let serde_json::Value::Object(map) = value else {
        errors.push("settings.json: the file must contain a JSON object".into());
        return RawSettings::default();
    };
    let mut raw = RawSettings::default();
    for (k, val) in map.into_iter().filter(|(k, _)| KNOWN_KEYS.contains(&k.as_str())) {
        let mut one = serde_json::Map::new();
        one.insert(k.clone(), val);
        match serde_json::from_value::<RawSettings>(serde_json::Value::Object(one)) {
            Ok(r) => merge(&mut raw, r),
            Err(e) => errors.push(format!("settings.json: \"{k}\": {}", clean_serde_msg(&e.to_string()))),
        }
    }
    raw
}

fn set<T>(slot: &mut T, value: Option<T>) {
    if let Some(v) = value {
        *slot = v;
    }
}

fn invalid(errors: &mut Vec<String>, key: &str, val: &str, allowed: &str) {
    errors.push(format!("settings.json: \"{key}\": invalid value \"{val}\" (expected {allowed})"));
}

pub(super) const KNOWN_KEYS: &[&str] = &[
    "theme",
    "font_family",
    "font_size",
    "tab_width",
    "insert_spaces",
    "word_wrap",
    "line_numbers",
    "highlight_current_line",
    "auto_indent",
    "show_status_bar",
    "default_encoding",
    "default_line_ending",
    "autosave_interval_ms",
    "restore_session",
    "remember_closed_tabs",
    "closed_tab_history",
    "startup_new_tab",
    "large_file_warning_mb",
    "caret_blink",
    "follow_text_size",
    "renderer",
    "syntax_highlighting",
    "markdown_preview_width",
    "formatters",
    "shortcuts",
];

fn merge(dst: &mut RawSettings, src: RawSettings) {
    macro_rules! m {
        ($($f:ident),*) => { $( if src.$f.is_some() { dst.$f = src.$f; } )* };
    }
    m!(
        theme,
        font_family,
        font_size,
        tab_width,
        insert_spaces,
        word_wrap,
        line_numbers,
        highlight_current_line,
        auto_indent,
        show_status_bar,
        default_encoding,
        default_line_ending,
        autosave_interval_ms,
        restore_session,
        remember_closed_tabs,
        closed_tab_history,
        startup_new_tab,
        large_file_warning_mb,
        caret_blink,
        follow_text_size,
        renderer,
        syntax_highlighting,
        markdown_preview_width,
        formatters,
        shortcuts
    );
}

fn clean_serde_msg(m: &str) -> String {
    match m.find(" at line ") {
        Some(i) => m[..i].to_string(),
        None => m.to_string(),
    }
}
