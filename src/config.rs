//! `settings.json`: user settings, sanitized and clamped, with errors reported to the user.

use crate::encoding::{Encoding, LineEnding};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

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

const KNOWN_KEYS: &[&str] = &[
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

/// Removes `//` and `/* */` comments and trailing commas outside strings (lenient JSON).
pub fn strip_json_comments(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut in_str = false;
    while i < b.len() {
        let c = b[i];
        if in_str {
            out.push(c);
            if c == '\\' && i + 1 < b.len() {
                out.push(b[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
            i += 1;
        } else if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) {
                out.push(if b[i] == '\n' { '\n' } else { ' ' });
                i += 1;
            }
            i += 2;
        } else if c == ',' {
            // Drop a trailing comma before } or ].
            let mut j = i + 1;
            while j < b.len() && b[j].is_whitespace() {
                j += 1;
            }
            if j < b.len() && (b[j] == '}' || b[j] == ']') {
                out.push(' ');
            } else {
                out.push(c);
            }
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// The text written to a new settings.json: every setting with its default value.
pub fn default_settings_text() -> String {
    r#"{
    // Lightpad settings. Save this file to apply changes immediately.
    "theme": "system",
    "font_family": "Cascadia Mono",
    "font_size": 11,
    "tab_width": 4,
    "insert_spaces": true,
    "word_wrap": false,
    "line_numbers": true,
    "highlight_current_line": true,
    "auto_indent": true,
    "show_status_bar": true,
    "default_encoding": "UTF-8",
    "default_line_ending": "CRLF",
    "autosave_interval_ms": 1000,
    "restore_session": "always",
    "remember_closed_tabs": true,
    "closed_tab_history": 50,
    "startup_new_tab": true,
    "large_file_warning_mb": 512,
    "caret_blink": true,
    // Make the editor text larger with the Windows "Text size" setting.
    "follow_text_size": true,
    "renderer": "gdi",
    "syntax_highlighting": true,
    "markdown_preview_width": 0.5,
    // External formatters by language, e.g. "python": "black -q -". An empty string disables one.
    "formatters": {},
    // Shortcut overrides by command id, e.g. "edit.duplicate_line": "Ctrl+Alt+D".
    "shortcuts": {}
}
"#
    .to_string()
}

/// Sets one top-level key of a settings file (JSON with comments), keeping everything else
/// (comments, order, formatting) unchanged. Adds the key when it is missing.
pub fn set_key(text: &str, key: &str, value: &serde_json::Value) -> String {
    let b = text.as_bytes();
    let val = value_text(value);
    let mut depth = 0i32;
    let mut i = 0;
    let mut last_close = None;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i = text[i + 2..].find("*/").map(|e| i + e + 4).unwrap_or(b.len());
            continue;
        }
        if c == b'"' {
            let st = i;
            i += 1;
            while i < b.len() && b[i] != b'"' {
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            if depth == 1 && text.get(st + 1..i.saturating_sub(1)) == Some(key) {
                // Is this a key? Look for ':'.
                let rest = &text[i.min(text.len())..];
                let ws = rest.len() - rest.trim_start().len();
                if rest[ws..].starts_with(':') {
                    let vstart = i + ws + 1;
                    let vs = vstart + (text[vstart..].len() - text[vstart..].trim_start().len());
                    let vend = value_end(text, vs);
                    return format!("{}{}{}", &text[..vs], val, &text[vend..]);
                }
            }
            continue;
        }
        match c {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth -= 1;
                if depth == 0 && c == b'}' {
                    last_close = Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    let Some(close) = last_close else { return format!("{{\n    \"{key}\": {val}\n}}\n") };
    // Insert before the final '}' (after the last non-space content).
    let before = text[..close].trim_end();
    let needs_comma = !before.ends_with('{') && !before.ends_with(',');
    format!("{}{}\n    \"{key}\": {val}\n{}", before, if needs_comma { "," } else { "" }, &text[close..])
}

/// Top-level keys of a settings file (JSON with comments) that Lightpad does not know, as byte
/// ranges of the quoted key (quotes included) with the key's name. They are ignored on load.
pub fn unknown_keys(text: &str) -> Vec<(usize, usize, String)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i = text[i + 2..].find("*/").map(|e| i + e + 4).unwrap_or(b.len());
            continue;
        }
        if c == b'"' {
            let st = i;
            i += 1;
            while i < b.len() && b[i] != b'"' {
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(b.len());
            if depth == 1 && text[i..].trim_start().starts_with(':') {
                let raw = &text[st..i];
                let name = serde_json::from_str::<String>(raw).unwrap_or_else(|_| raw.trim_matches('"').to_string());
                if !KNOWN_KEYS.contains(&name.as_str()) {
                    out.push((st, i, name));
                }
            }
            continue;
        }
        match c {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    out
}

/// A value as written into settings.json: a non-empty object one entry per line (indented for
/// a top-level key), anything else on one line.
fn value_text(value: &serde_json::Value) -> String {
    match value.as_object().filter(|o| !o.is_empty()) {
        Some(o) => {
            let entries: Vec<String> = o.iter().map(|(k, v)| format!("        {}: {}", serde_json::Value::from(k.as_str()), v)).collect();
            format!("{{\n{}\n    }}", entries.join(",\n"))
        }
        None => value.to_string(),
    }
}

/// End of a JSON value starting at `i` (scalar, string, object or list).
fn value_end(text: &str, mut i: usize) -> usize {
    let b = text.as_bytes();
    let mut depth = 0i32;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
                if depth == 0 {
                    return i.min(b.len());
                }
                continue;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                if depth == 0 {
                    return i;
                }
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            // Stop before the whitespace that separates the value from what follows.
            b',' | b'\n' | b'\r' if depth == 0 => return text[..i].trim_end().len(),
            b'/' if depth == 0 && matches!(b.get(i + 1), Some(b'/') | Some(b'*')) => return text[..i].trim_end().len(),
            _ => {}
        }
        i += 1;
    }
    let t = text[..i].trim_end();
    t.len()
}
