//! YAML scalars: quoted and plain scalar text, and keys.

use crate::convert::{Value, normalize_number};

/// Decodes a quoted or plain scalar to text.
pub(super) fn scalar_text(s: &str, n: usize) -> Result<String, String> {
    let s = s.trim();
    if let Some(body) = s.strip_prefix('\'') {
        let Some(body) = body.strip_suffix('\'') else { return Err(format!("unterminated quoted string (line {})", n + 1)) };
        return Ok(fold_quoted(&body.replace("''", "'")));
    }
    if let Some(body) = s.strip_prefix('"') {
        let Some(body) = body.strip_suffix('"') else { return Err(format!("unterminated quoted string (line {})", n + 1)) };
        let mut out = String::new();
        let mut it = body.chars().peekable();
        while let Some(c) = it.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('0') => out.push('\0'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some(' ') => out.push(' '),
                Some('e') => out.push('\u{1b}'),
                Some('N') => out.push('\u{85}'),
                Some('_') => out.push('\u{a0}'),
                Some(k @ ('x' | 'u' | 'U')) => {
                    let len = match k {
                        'x' => 2,
                        'u' => 4,
                        _ => 8,
                    };
                    let h: String = it.by_ref().take(len).collect();
                    let c = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32).ok_or_else(|| format!("invalid escape (line {})", n + 1))?;
                    out.push(c);
                }
                _ => return Err(format!("invalid escape (line {})", n + 1)),
            }
        }
        return Ok(out);
    }
    Ok(s.to_string())
}

fn fold_quoted(s: &str) -> String {
    s.to_string()
}

/// Resolves a plain scalar with the YAML 1.2 core schema.
pub fn plain_scalar(s: &str) -> Value {
    let s = s.trim();
    match s {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "true" | "True" | "TRUE" => return Value::Bool(true),
        "false" | "False" | "FALSE" => return Value::Bool(false),
        _ => {}
    }
    let lower = s.to_ascii_lowercase();
    let numeric_shape = s.bytes().next().is_some_and(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.')) && !lower.contains("inf") && !lower.contains("nan");
    if numeric_shape && let Some(n) = normalize_number(s) {
        return Value::Num(n);
    }
    Value::Str(s.to_string())
}

pub(super) fn key_string(v: Value) -> String {
    match v {
        Value::Str(s) | Value::Num(s) => s,
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        other => crate::convert::json::write(&other, ""),
    }
}
