//! Loading settings: parsing, merging layers, validating and clamping values.

use super::{Loaded, RawSettings, Renderer, RestoreMode, Settings, Theme};

use super::text::strip_json_comments;
use crate::encoding::{Encoding, LineEnding};
use std::path::Path;

impl Settings {
    /// Parses settings text. Invalid values fall back to defaults and are listed in `errors`.
    pub fn parse(text: &str) -> Loaded {
        let mut errors = Vec::new();
        let stripped = strip_json_comments(text);
        let raw: RawSettings = if stripped.trim().is_empty() {
            RawSettings::default()
        } else {
            match serde_json::from_str::<serde_json::Value>(&stripped) {
                Err(e) => {
                    errors.push(format!("settings.json: line {}, column {}: {}", e.line(), e.column(), clean_serde_msg(&e.to_string())));
                    RawSettings::default()
                }
                Ok(v) => {
                    if !v.is_object() {
                        errors.push("settings.json: the file must contain a JSON object".into());
                    }
                    // Parse field by field so one bad value does not discard the rest. Unknown
                    // keys are ignored (the editor underlines them, see `unknown_keys`).
                    let mut raw = RawSettings::default();
                    if let serde_json::Value::Object(map) = v {
                        for (k, val) in map.into_iter().filter(|(k, _)| KNOWN_KEYS.contains(&k.as_str())) {
                            let mut one = serde_json::Map::new();
                            one.insert(k.clone(), val);
                            match serde_json::from_value::<RawSettings>(serde_json::Value::Object(one)) {
                                Ok(r) => merge(&mut raw, r),
                                Err(e) => errors.push(format!("settings.json: \"{k}\": {}", clean_serde_msg(&e.to_string()))),
                            }
                        }
                    }
                    raw
                }
            }
        };
        let mut s = Settings::default();
        let mut bad = |key: &str, val: &str, allowed: &str| errors.push(format!("settings.json: \"{key}\": invalid value \"{val}\" (expected {allowed})"));
        if let Some(t) = raw.theme {
            match t.to_ascii_lowercase().as_str() {
                "light" => s.theme = Theme::Light,
                "dark" => s.theme = Theme::Dark,
                "system" => s.theme = Theme::System,
                _ => bad("theme", &t, "\"light\", \"dark\" or \"system\""),
            }
        }
        if let Some(f) = raw.font_family {
            let f = f.trim().to_string();
            if !f.is_empty() && f.len() < 64 {
                s.font_family = f;
            } else {
                bad("font_family", &f, "a font name");
            }
        }
        if let Some(v) = raw.font_size {
            s.font_size = (v as f32).clamp(6.0, 72.0);
        }
        if let Some(v) = raw.tab_width {
            s.tab_width = v.clamp(1, 16) as usize;
        }
        if let Some(v) = raw.insert_spaces {
            s.insert_spaces = v;
        }
        if let Some(v) = raw.word_wrap {
            s.word_wrap = v;
        }
        if let Some(v) = raw.line_numbers {
            s.line_numbers = v;
        }
        if let Some(v) = raw.highlight_current_line {
            s.highlight_current_line = v;
        }
        if let Some(v) = raw.auto_indent {
            s.auto_indent = v;
        }
        if let Some(v) = raw.show_status_bar {
            s.show_status_bar = v;
        }
        if let Some(v) = raw.default_encoding {
            match Encoding::parse(&v) {
                Some(e) => s.default_encoding = e,
                None => bad("default_encoding", &v, "\"UTF-8\", \"UTF-8 BOM\", \"UTF-16 LE BOM\", \"UTF-16 BE BOM\" or \"Windows-1252\""),
            }
        }
        if let Some(v) = raw.default_line_ending {
            match LineEnding::parse(&v) {
                Some(e) => s.default_line_ending = e,
                None => bad("default_line_ending", &v, "\"CRLF\", \"LF\" or \"CR\""),
            }
        }
        if let Some(v) = raw.autosave_interval_ms {
            s.autosave_interval_ms = v.clamp(200, 60_000) as u32;
        }
        if let Some(v) = raw.restore_session {
            match v.to_ascii_lowercase().as_str() {
                "always" => s.restore_session = RestoreMode::Always,
                "ask" => s.restore_session = RestoreMode::Ask,
                "never" => s.restore_session = RestoreMode::Never,
                _ => bad("restore_session", &v, "\"always\", \"ask\" or \"never\""),
            }
        }
        if let Some(v) = raw.remember_closed_tabs {
            s.remember_closed_tabs = v;
        }
        if let Some(v) = raw.closed_tab_history {
            s.closed_tab_history = v.clamp(0, 1000) as usize;
        }
        if let Some(v) = raw.startup_new_tab {
            s.startup_new_tab = v;
        }
        if let Some(v) = raw.large_file_warning_mb {
            s.large_file_warning_mb = v.clamp(1, 1 << 20) as u64;
        }
        if let Some(v) = raw.caret_blink {
            s.caret_blink = v;
        }
        if let Some(v) = raw.follow_text_size {
            s.follow_text_size = v;
        }
        if let Some(v) = raw.renderer {
            match v.to_ascii_lowercase().as_str() {
                "gdi" | "default" | "auto" => s.renderer = Renderer::Gdi,
                "direct2d" | "d2d" => s.renderer = Renderer::Direct2D,
                _ => bad("renderer", &v, "\"gdi\", \"direct2d\" or \"auto\""),
            }
        }
        if let Some(v) = raw.syntax_highlighting {
            s.syntax_highlighting = v;
        }
        if let Some(v) = raw.markdown_preview_width {
            s.markdown_preview_width = (v as f32).clamp(0.15, 0.85);
        }
        if let Some(v) = raw.formatters {
            s.formatters = v;
        }
        if let Some(v) = raw.shortcuts {
            s.shortcuts = v;
        }
        Loaded { settings: s, errors }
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
