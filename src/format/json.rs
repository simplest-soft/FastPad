//! JSON re-indenting and minifying, token by token (comments and key order kept).

/// Re-indents JSON token by token, keeping comments, number spellings and key order.
/// Trailing commas are removed. With an empty indent, produces compact JSON (comments dropped).
pub fn json_format(text: &str, indent: &str) -> Result<String, String> {
    crate::convert::json::parse(text)?;
    let toks = json_tokens(text);
    let minify = indent.is_empty();
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    let mut pending = false;
    let mut prev_open = false;
    let nl = |out: &mut String, depth: usize| {
        if !minify {
            out.push('\n');
            for _ in 0..depth {
                out.push_str(indent);
            }
        }
    };
    for (k, t) in toks.iter().enumerate() {
        match *t {
            JT::Open(c) => {
                if pending {
                    nl(&mut out, depth);
                }
                out.push(c as char);
                depth += 1;
                pending = true;
                prev_open = true;
                continue;
            }
            JT::Close(c) => {
                depth = depth.saturating_sub(1);
                if !prev_open {
                    nl(&mut out, depth);
                }
                out.push(c as char);
                pending = false;
            }
            JT::Comma => {
                let next = toks[k + 1..].iter().find(|t| !matches!(t, JT::Comment(..)));
                if !matches!(next, Some(JT::Close(_)) | None) {
                    out.push(',');
                }
                pending = true;
            }
            JT::Colon => out.push_str(if minify { ":" } else { ": " }),
            JT::Scalar(s) => {
                if pending {
                    nl(&mut out, depth);
                }
                out.push_str(s);
                pending = false;
            }
            JT::Comment(s, same_line, line) => {
                if minify {
                    continue;
                }
                if same_line && !out.is_empty() {
                    out.push(' ');
                } else if !out.is_empty() {
                    nl(&mut out, depth);
                }
                out.push_str(s.trim_end());
                if line || !same_line {
                    pending = true;
                }
            }
        }
        prev_open = false;
    }
    if !minify {
        out.push('\n');
    }
    Ok(out)
}

enum JT<'a> {
    Open(u8),
    Close(u8),
    Comma,
    Colon,
    Scalar(&'a str),
    /// Text, on the same line as the previous token, is a line comment.
    Comment(&'a str, bool, bool),
}

fn json_tokens(text: &str) -> Vec<JT<'_>> {
    let b = text.as_bytes();
    let mut v = Vec::new();
    let mut i = 0;
    let mut newline_since = true;
    while i < b.len() {
        let c = b[i];
        match c {
            b'\n' => {
                newline_since = true;
                i += 1;
                continue;
            }
            b' ' | b'\t' | b'\r' => {
                i += 1;
                continue;
            }
            b'/' if matches!(b.get(i + 1), Some(b'/') | Some(b'*')) => {
                let line = b[i + 1] == b'/';
                let end = if line { text[i..].find('\n').map(|e| i + e).unwrap_or(b.len()) } else { text[i + 2..].find("*/").map(|e| i + e + 4).unwrap_or(b.len()) };
                v.push(JT::Comment(&text[i..end], !newline_since, line));
                i = end;
                newline_since = false;
                continue;
            }
            b'{' | b'[' => v.push(JT::Open(c)),
            b'}' | b']' => v.push(JT::Close(c)),
            b',' => v.push(JT::Comma),
            b':' => v.push(JT::Colon),
            b'"' => {
                let st = i;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i = (i + 1).min(b.len());
                v.push(JT::Scalar(&text[st..i]));
                newline_since = false;
                continue;
            }
            _ => {
                let st = i;
                while i < b.len() && !matches!(b[i], b',' | b']' | b'}' | b':' | b' ' | b'\t' | b'\r' | b'\n' | b'/') {
                    i += 1;
                }
                v.push(JT::Scalar(&text[st..i]));
                newline_since = false;
                continue;
            }
        }
        newline_since = false;
        i += 1;
    }
    v
}
