//! YAML writer (block style).

use super::scalar::plain_scalar;
use crate::convert::Value;

/// Whether a string must be quoted to stay a string (also for YAML 1.1 readers).
pub fn needs_quotes(s: &str) -> bool {
    if s.is_empty() || s.trim() != s {
        return true;
    }
    if !matches!(plain_scalar(s), Value::Str(_)) {
        return true;
    }
    let l = s.to_ascii_lowercase();
    if matches!(l.as_str(), "yes" | "no" | "on" | "off" | "y" | "n" | ".inf" | "-.inf" | "+.inf" | ".nan") {
        return true;
    }
    let first = s.chars().next().unwrap();
    // Number-like text ("007", "1:30", "0x1F", "1_000") is a number in YAML 1.1 readers.
    if (first.is_ascii_digit() || "+-.".contains(first)) && s.chars().all(|c| c.is_ascii_hexdigit() || "+-._:xXoO".contains(c)) {
        return true;
    }
    if "-?:,[]{}#&*!|>'\"%@`".contains(first) {
        // "-x" is fine as plain only if not followed by a space; keep it simple: quote.
        return true;
    }
    if s.contains(": ") || s.contains(" #") || s.ends_with(':') || s.contains('\t') {
        return true;
    }
    s.chars().any(|c| c.is_control() || c == '\u{FEFF}')
}

fn quoted(s: &str) -> String {
    let mut out = String::new();
    crate::convert::json::escape(s, &mut out);
    out
}

/// One-line form of a value: scalars, and collections in flow (JSON) form. The writers only
/// pass scalars and empty collections here.
fn scalar_out(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => n.clone(),
        Value::Str(s) => {
            if needs_quotes(s) {
                quoted(s)
            } else {
                s.clone()
            }
        }
        Value::Arr(_) | Value::Obj(_) => crate::convert::json::write(v, "").trim_end().to_string(),
    }
}

/// A multi-line string that can be written as a literal block.
fn as_block(s: &str) -> Option<&'static str> {
    if !s.contains('\n') || s.contains('\r') || s.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return None;
    }
    if s.starts_with(' ') || s.starts_with('\n') || s.ends_with("\n\n") {
        return None;
    }
    Some(if s.ends_with('\n') { "|" } else { "|-" })
}

pub fn write(v: &Value, _notes: &mut Vec<String>) -> String {
    let mut out = String::new();
    match v {
        Value::Arr(a) if !a.is_empty() => write_seq(a, 0, &mut out),
        Value::Obj(o) if !o.is_empty() => write_map(o, 0, &mut out),
        Value::Str(s) if as_block(s).is_some() => {
            out.push_str(as_block(s).unwrap());
            out.push('\n');
            write_block_lines(s, 2, &mut out);
        }
        _ => {
            out.push_str(&scalar_out(v));
            out.push('\n');
        }
    }
    out
}

fn write_block_lines(s: &str, ind: usize, out: &mut String) {
    for l in s.strip_suffix('\n').unwrap_or(s).split('\n') {
        if !l.is_empty() {
            out.push_str(&" ".repeat(ind));
            out.push_str(l);
        }
        out.push('\n');
    }
}

fn key_out(k: &str) -> String {
    if needs_quotes(k) || k.contains('\n') { quoted(k) } else { k.to_string() }
}

fn write_map(o: &[(String, Value)], ind: usize, out: &mut String) {
    let pad = " ".repeat(ind);
    for (k, v) in o {
        out.push_str(&pad);
        out.push_str(&key_out(k));
        out.push(':');
        match v {
            Value::Str(s) if as_block(s).is_some() => {
                out.push(' ');
                out.push_str(as_block(s).unwrap());
                out.push('\n');
                write_block_lines(s, ind + 2, out);
            }
            Value::Obj(c) if !c.is_empty() => {
                out.push('\n');
                write_map(c, ind + 2, out);
            }
            Value::Arr(a) if !a.is_empty() => {
                out.push('\n');
                write_seq(a, ind + 2, out);
            }
            _ => {
                out.push(' ');
                out.push_str(&scalar_out(v));
                out.push('\n');
            }
        }
    }
}

fn write_seq(a: &[Value], ind: usize, out: &mut String) {
    let pad = " ".repeat(ind);
    for v in a {
        match v {
            Value::Obj(o) if !o.is_empty() => {
                let mut tmp = String::new();
                write_map(o, ind + 2, &mut tmp);
                out.push_str(&pad);
                out.push_str("- ");
                out.push_str(&tmp[ind + 2..]);
            }
            Value::Arr(c) if !c.is_empty() => {
                let mut tmp = String::new();
                write_seq(c, ind + 2, &mut tmp);
                out.push_str(&pad);
                out.push_str("- ");
                out.push_str(&tmp[ind + 2..]);
            }
            Value::Str(s) if as_block(s).is_some() => {
                out.push_str(&pad);
                out.push_str("- ");
                out.push_str(as_block(s).unwrap());
                out.push('\n');
                write_block_lines(s, ind + 2, out);
            }
            _ => {
                out.push_str(&pad);
                out.push_str("- ");
                out.push_str(&scalar_out(v));
                out.push('\n');
            }
        }
    }
}
