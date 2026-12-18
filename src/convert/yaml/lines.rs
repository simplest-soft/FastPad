//! Line-level helpers of the YAML reader: indentation, comments, keys, balanced flow text.

pub(super) fn is_blank(l: &str) -> bool {
    let t = l.trim();
    t.is_empty() || t.starts_with('#')
}

pub(super) fn indent_of(l: &str) -> usize {
    l.len() - l.trim_start_matches(' ').len()
}

/// Removes a trailing comment (" #...") outside quotes.
pub(super) fn strip_comment(s: &str) -> &str {
    let b = s.as_bytes();
    let mut q: Option<u8> = None;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match q {
            Some(b'"') => {
                if c == b'\\' {
                    i += 1;
                } else if c == b'"' {
                    q = None;
                }
            }
            Some(_) => {
                if c == b'\'' {
                    q = None;
                }
            }
            None => {
                let at_token = i == 0 || matches!(b[i - 1], b' ' | b'\t' | b'[' | b'{' | b',');
                if (c == b'"' || c == b'\'') && at_token {
                    q = Some(c);
                } else if c == b'#' && (i == 0 || b[i - 1] == b' ' || b[i - 1] == b'\t') {
                    return s[..i].trim_end();
                }
            }
        }
        i += 1;
    }
    s.trim_end()
}

/// Finds the ':' separating a mapping key, outside quotes and brackets.
pub(super) fn key_split(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    if b.first() == Some(&b'"') || b.first() == Some(&b'\'') {
        let q = b[0];
        i = 1;
        while i < b.len() {
            if q == b'"' && b[i] == b'\\' {
                i += 2;
                continue;
            }
            if b[i] == q {
                if q == b'\'' && b.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                break;
            }
            i += 1;
        }
        i += 1;
        let rest = &s[i.min(s.len())..];
        let t = rest.trim_start();
        if t.starts_with(':') && (t.len() == 1 || t.as_bytes()[1] == b' ' || t.as_bytes()[1] == b'\t') {
            return Some(s.len() - t.len());
        }
        return None;
    }
    if matches!(b.first(), Some(b'[') | Some(b'{') | Some(b'&') | Some(b'*') | Some(b'!') | Some(b'|') | Some(b'>')) && !(b.first() == Some(&b'&') || b.first() == Some(&b'!')) {
        return None;
    }
    while i < b.len() {
        if b[i] == b':' && (i + 1 == b.len() || b[i + 1] == b' ' || b[i + 1] == b'\t') {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub(super) fn fold_blank_lines(s: &str) -> String {
    // In folded scalars, "a\n\nb" (from a blank line) means one line break between a and b.
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' && chars.peek() == Some(&'\n') {
            chars.next();
            out.push('\n');
            while chars.peek() == Some(&'\n') {
                chars.next();
                out.push('\n');
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub(super) fn flow_balanced(s: &str) -> bool {
    let mut depth = 0i32;
    let mut q: Option<char> = None;
    let mut esc = false;
    for c in s.chars() {
        if let Some(qc) = q {
            if esc {
                esc = false;
            } else if qc == '"' && c == '\\' {
                esc = true;
            } else if c == qc {
                q = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => q = Some(c),
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    depth <= 0 && q.is_none()
}

pub(super) fn quote_closed(s: &str) -> bool {
    let b = s.as_bytes();
    let q = b[0];
    let mut i = 1;
    while i < b.len() {
        if q == b'"' && b[i] == b'\\' {
            i += 2;
            continue;
        }
        if b[i] == q {
            if q == b'\'' && b.get(i + 1) == Some(&b'\'') {
                i += 2;
                continue;
            }
            return true;
        }
        i += 1;
    }
    false
}
