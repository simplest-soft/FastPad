//! Settings text: comments, the default file, and editing one key in place.

use super::load::KNOWN_KEYS;
use std::ops::ControlFlow;

/// Removes `//` and `/* */` comments and trailing commas outside strings (lenient JSON).
pub fn strip_json_comments(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        i = if c == '"' {
            copy_string(&b, i, &mut out)
        } else if c == '/' && b.get(i + 1) == Some(&'/') {
            b[i..].iter().position(|&c| c == '\n').map_or(b.len(), |p| i + p)
        } else if c == '/' && b.get(i + 1) == Some(&'*') {
            blank_block_comment(&b, i, &mut out)
        } else {
            out.push(if c == ',' && is_trailing_comma(&b, i) { ' ' } else { c });
            i + 1
        };
    }
    out
}

/// Copies the string starting at `i` (escapes included); returns the index after it.
fn copy_string(b: &[char], i: usize, out: &mut String) -> usize {
    out.push('"');
    let mut j = i + 1;
    while j < b.len() {
        let c = b[j];
        out.push(c);
        if c == '\\' && j + 1 < b.len() {
            out.push(b[j + 1]);
            j += 2;
            continue;
        }
        j += 1;
        if c == '"' {
            break;
        }
    }
    j
}

/// Replaces a block comment with spaces (keeping its line breaks, so positions in error
/// messages stay right); returns the index after it.
fn blank_block_comment(b: &[char], i: usize, out: &mut String) -> usize {
    let mut j = i + 2;
    while j < b.len() && !(b[j] == '*' && b.get(j + 1) == Some(&'/')) {
        out.push(if b[j] == '\n' { '\n' } else { ' ' });
        j += 1;
    }
    j + 2
}

/// A comma followed (after blanks) by `}` or `]`.
fn is_trailing_comma(b: &[char], i: usize) -> bool {
    b[i + 1..].iter().find(|c| !c.is_whitespace()).is_some_and(|&c| c == '}' || c == ']')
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
    let val = value_text(value);
    let found = walk_json(text, |st, end, depth| match key_value_start(text, (st, end), depth, key) {
        Some(vs) => ControlFlow::Break(vs),
        None => ControlFlow::Continue(()),
    });
    match found {
        ControlFlow::Break(vs) => format!("{}{}{}", &text[..vs], val, &text[value_end(text, vs)..]),
        ControlFlow::Continue(None) => format!("{{\n    \"{key}\": {val}\n}}\n"),
        ControlFlow::Continue(Some(close)) => {
            // Insert before the final '}' (after the last non-space content).
            let before = text[..close].trim_end();
            let needs_comma = !before.ends_with('{') && !before.ends_with(',');
            format!("{}{}\n    \"{key}\": {val}\n{}", before, if needs_comma { "," } else { "" }, &text[close..])
        }
    }
}

/// Where the value of `key` starts, when the string `st..end` (end after its closing quote)
/// at `depth` is that top-level key.
fn key_value_start(text: &str, (st, end): (usize, usize), depth: i32, key: &str) -> Option<usize> {
    if depth != 1 || text.get(st + 1..end.saturating_sub(1)) != Some(key) {
        return None;
    }
    let rest = &text[end.min(text.len())..];
    let ws = rest.len() - rest.trim_start().len();
    if !rest[ws..].starts_with(':') {
        return None;
    }
    let vstart = end + ws + 1;
    Some(vstart + (text[vstart..].len() - text[vstart..].trim_start().len()))
}

/// Top-level keys of a settings file (JSON with comments) that Lightpad does not know, as byte
/// ranges of the quoted key (quotes included) with the key's name. They are ignored on load.
pub fn unknown_keys(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let _ = walk_json::<()>(text, |st, end, depth| {
        let i = end.min(text.len());
        if depth == 1 && text[i..].trim_start().starts_with(':') {
            let raw = &text[st..i];
            let name = serde_json::from_str::<String>(raw).unwrap_or_else(|_| raw.trim_matches('"').to_string());
            if !KNOWN_KEYS.contains(&name.as_str()) {
                out.push((st, i, name));
            }
        }
        ControlFlow::Continue(())
    });
    out
}

/// Walks JSON with comments, calling `on_string(start, end, depth)` for every string (`end`
/// is after its closing quote, past the text when unterminated). Stops when it breaks;
/// otherwise returns the position of the last top-level `}`.
fn walk_json<B>(text: &str, mut on_string: impl FnMut(usize, usize, i32) -> ControlFlow<B>) -> ControlFlow<B, Option<usize>> {
    let b = text.as_bytes();
    let mut depth = 0i32;
    let mut i = 0;
    let mut last_close = None;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            i = b[i..].iter().position(|&c| c == b'\n').map_or(b.len(), |p| i + p);
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i = text[i + 2..].find("*/").map(|e| i + e + 4).unwrap_or(b.len());
            continue;
        }
        if c == b'"' {
            let end = string_end(b, i);
            if let ControlFlow::Break(found) = on_string(i, end, depth) {
                return ControlFlow::Break(found);
            }
            i = end;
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
    ControlFlow::Continue(last_close)
}

/// The index after the closing quote of the string starting at `i` (one past the text when
/// it is unterminated).
fn string_end(b: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while j < b.len() && b[j] != b'"' {
        if b[j] == b'\\' {
            j += 1;
        }
        j += 1;
    }
    j + 1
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
