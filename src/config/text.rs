//! Settings text: comments, the default file, and editing one key in place.

use super::load::KNOWN_KEYS;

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
