//! Inline markup: emphasis, strike-through, code spans and links.

use super::Run;

#[derive(Clone, Copy, Default)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
}

/// Parses inline markup.
pub fn inline(s: &str) -> Vec<Run> {
    let mut out = Vec::new();
    inline_into(s, Style::default(), None, &mut out, 0);
    // Merge adjacent runs with the same style.
    let mut merged: Vec<Run> = Vec::with_capacity(out.len());
    for r in out {
        if let Some(last) = merged.last_mut()
            && last.bold == r.bold
            && last.italic == r.italic
            && last.code == r.code
            && last.strike == r.strike
            && last.link == r.link
        {
            last.text.push_str(&r.text);
            continue;
        }
        merged.push(r);
    }
    merged
}

fn push(out: &mut Vec<Run>, text: &str, st: Style, link: &Option<String>, code: bool) {
    out.push(Run { text: text.to_string(), bold: st.bold, italic: st.italic, strike: st.strike, code, link: link.clone() });
}

/// Finds a closing delimiter `d` after `from`, skipping code spans and escapes.
fn find_close(s: &str, from: usize, d: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = from;
    while i < b.len() {
        if b[i] == b'\\' {
            i += 2;
            continue;
        }
        if b[i] == b'`' {
            let n = s[i..].bytes().take_while(|&c| c == b'`').count();
            let ticks = &s[i..i + n];
            match s[i + n..].find(ticks) {
                Some(e) => {
                    i += n + e + n;
                    continue;
                }
                None => {
                    i += n;
                    continue;
                }
            }
        }
        if s[i..].starts_with(d) {
            // Closing delimiter must follow non-whitespace.
            let prev = s[..i].chars().next_back();
            if prev.is_some_and(|c| !c.is_whitespace()) {
                // For single-char delimiters, don't match the first char of a double.
                if d.len() == 1 && s[i + 1..].starts_with(d) && !s[..i].ends_with(d) {
                    i += 2;
                    continue;
                }
                return Some(i);
            }
            // After whitespace a run of delimiters opens something: never close inside it.
            i += s[i..].bytes().take_while(|&c| c == b[i]).count();
            continue;
        }
        i += s[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    None
}

fn inline_into(s: &str, st: Style, link: Option<String>, out: &mut Vec<Run>, depth: usize) {
    if depth > 16 {
        push(out, s, st, &link, false);
        return;
    }
    let b = s.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    macro_rules! flush {
        () => {
            if i > text_start {
                push(out, &soft_breaks(&s[text_start..i]), st, &link, false);
            }
        };
    }
    while i < b.len() {
        let c = b[i];
        match c {
            b'\\' if i + 1 < b.len() && (b[i + 1].is_ascii_punctuation() || b[i + 1] == b'\n') => {
                flush!();
                if b[i + 1] == b'\n' {
                    push(out, "\n", st, &link, false);
                } else {
                    push(out, &s[i + 1..i + 2], st, &link, false);
                }
                i += 2;
                text_start = i;
                continue;
            }
            b'`' => {
                let n = s[i..].bytes().take_while(|&c| c == b'`').count();
                let ticks = &s[i..i + n];
                if let Some(e) = s[i + n..].find(ticks) {
                    flush!();
                    let mut code = s[i + n..i + n + e].replace('\n', " ");
                    if code.starts_with(' ') && code.ends_with(' ') && code.trim() != "" {
                        code = code[1..code.len() - 1].to_string();
                    }
                    push(out, &code, st, &link, true);
                    i += n + e + n;
                    text_start = i;
                    continue;
                }
                i += n;
                continue;
            }
            b'*' | b'_' | b'~' => {
                let n = s[i..].bytes().take_while(|&x| x == c).count();
                let (d, len) = match (c, n) {
                    (b'~', n) if n >= 2 => ("~~", 2),
                    (b'~', _) => {
                        i += 1;
                        continue;
                    }
                    (_, n) if n >= 2 => (if c == b'*' { "**" } else { "__" }, 2),
                    _ => (if c == b'*' { "*" } else { "_" }, 1),
                };
                let next = s[i + len..].chars().next();
                let prev = s[..i].chars().next_back();
                // Opening delimiter: followed by non-space; `_` not inside a word.
                let can_open = next.is_some_and(|x| !x.is_whitespace()) && !(c == b'_' && prev.is_some_and(|p| p.is_alphanumeric()));
                if can_open && let Some(e) = find_close(s, i + len, d) {
                    let after = s[e + len..].chars().next();
                    if !(c == b'_' && after.is_some_and(|a| a.is_alphanumeric())) && e > i + len {
                        flush!();
                        let mut st2 = st;
                        match d {
                            "~~" => st2.strike = true,
                            "**" | "__" => st2.bold = true,
                            _ => st2.italic = true,
                        }
                        inline_into(&s[i + len..e], st2, link.clone(), out, depth + 1);
                        i = e + len;
                        text_start = i;
                        continue;
                    }
                }
                i += n;
                continue;
            }
            b'!' | b'[' => {
                let img = c == b'!';
                let o = if img { i + 1 } else { i };
                if img && b.get(o) != Some(&b'[') {
                    i += 1;
                    continue;
                }
                if let Some((label_end, url, end)) = parse_link(s, o) {
                    flush!();
                    let label = &s[o + 1..label_end];
                    if img {
                        let alt = if label.is_empty() { "image" } else { label };
                        push(out, &format!("[{alt}]"), st, &Some(url), false);
                    } else {
                        inline_into(label, st, Some(url), out, depth + 1);
                    }
                    i = end;
                    text_start = i;
                    continue;
                }
                i += 1;
                continue;
            }
            b'<' => {
                if let Some(e) = s[i + 1..].find('>') {
                    let inner = &s[i + 1..i + 1 + e];
                    if (inner.starts_with("http://") || inner.starts_with("https://") || inner.starts_with("mailto:")) && !inner.contains(' ') {
                        flush!();
                        push(out, inner, st, &Some(inner.to_string()), false);
                        i += e + 2;
                        text_start = i;
                        continue;
                    }
                }
                i += 1;
                continue;
            }
            b'h' if link.is_none() && (s[i..].starts_with("https://") || s[i..].starts_with("http://")) && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) => {
                let e = s[i..].find(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"').map(|e| i + e).unwrap_or(s.len());
                let url = s[i..e].trim_end_matches(['.', ',', ';', ':', ')', '!', '?']);
                flush!();
                push(out, url, st, &Some(url.to_string()), false);
                i += url.len();
                text_start = i;
                continue;
            }
            b' ' if s[i..].starts_with("  \n") => {
                flush!();
                push(out, "\n", st, &link, false);
                i += s[i..].find('\n').unwrap() + 1;
                text_start = i;
                continue;
            }
            _ => {}
        }
        i += s[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    flush!();
}

fn soft_breaks(s: &str) -> String {
    s.replace('\n', " ")
}

/// `[label](url "title")` starting at `o` ('['): returns (label end, url, end).
fn parse_link(s: &str, o: usize) -> Option<(usize, String, usize)> {
    let b = s.as_bytes();
    let mut depth = 0;
    let mut k = o;
    let label_end = loop {
        if k >= b.len() {
            return None;
        }
        match b[k] {
            b'\\' => k += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    break k;
                }
            }
            _ => {}
        }
        k += 1;
    };
    if b.get(label_end + 1) != Some(&b'(') {
        return None;
    }
    let st = label_end + 2;
    let mut k = st;
    let mut par = 0;
    while k < b.len() {
        match b[k] {
            b'(' => par += 1,
            b')' if par == 0 => break,
            b')' => par -= 1,
            _ => {}
        }
        k += 1;
    }
    if k >= b.len() {
        return None;
    }
    let inner = s[st..k].trim();
    let url = if let Some(r) = inner.strip_prefix('<') { r.split('>').next().unwrap_or("") } else { inner.split_whitespace().next().unwrap_or("") };
    Some((label_end, url.to_string(), k + 1))
}
