//! Line classifiers: tabs, indentation, fences, headings, rules, list markers, table rows.

use super::Align;

pub(super) fn expand_tabs(l: &str) -> String {
    if !l.contains('\t') {
        return l.to_string();
    }
    let mut out = String::new();
    let mut col = 0;
    for c in l.chars() {
        if c == '\t' {
            let n = 4 - col % 4;
            out.push_str(&" ".repeat(n));
            col += n;
        } else {
            out.push(c);
            col += 1;
        }
    }
    out
}

pub(super) fn indent(l: &str) -> usize {
    l.len() - l.trim_start_matches(' ').len()
}

pub(super) fn is_blank(l: &str) -> bool {
    l.trim().is_empty()
}

pub(super) fn fence(l: &str) -> Option<(char, usize, String)> {
    let t = l.trim_start();
    if indent(l) > 3 {
        return None;
    }
    let c = t.chars().next()?;
    if c != '`' && c != '~' {
        return None;
    }
    let n = t.chars().take_while(|&x| x == c).count();
    if n < 3 {
        return None;
    }
    let info = t[n..].trim().to_string();
    if c == '`' && info.contains('`') {
        return None;
    }
    Some((c, n, info.split_whitespace().next().unwrap_or("").to_string()))
}

pub(super) fn heading(l: &str) -> Option<(u8, &str)> {
    if indent(l) > 3 {
        return None;
    }
    let t = l.trim_start();
    let n = t.chars().take_while(|&c| c == '#').count();
    if n == 0 || n > 6 {
        return None;
    }
    let rest = &t[n..];
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    let mut r = rest.trim();
    // Closing hashes.
    let stripped = r.trim_end_matches('#');
    if stripped.is_empty() || stripped.ends_with(' ') {
        r = stripped.trim_end();
    }
    Some((n as u8, r))
}

pub(super) fn is_rule(l: &str) -> bool {
    if indent(l) > 3 {
        return false;
    }
    let t: String = l.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*') || t.chars().all(|c| c == '_'))
}

/// List marker: (ordered, number, content column, marker char).
pub(super) fn list_marker(l: &str) -> Option<(bool, u64, usize, char)> {
    let ind = indent(l);
    if ind > 3 + 32 {
        return None;
    }
    let t = &l[ind..];
    let c = t.chars().next()?;
    if matches!(c, '-' | '*' | '+') {
        let rest = &t[1..];
        if rest.is_empty() {
            return Some((false, 0, ind + 2, c));
        }
        if rest.starts_with(' ') {
            let sp = (rest.len() - rest.trim_start().len()).min(4);
            let sp = if sp == 0 || rest.trim().is_empty() { 1 } else { sp };
            return Some((false, 0, ind + 1 + sp, c));
        }
        return None;
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let d = t[digits..].chars().next()?;
    if d != '.' && d != ')' {
        return None;
    }
    let rest = &t[digits + 1..];
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    let sp = (rest.len() - rest.trim_start().len()).clamp(1, 4);
    Some((true, t[..digits].parse().unwrap_or(1), ind + digits + 1 + sp, d))
}

pub(super) fn table_delim(l: &str) -> Option<Vec<Align>> {
    let t = l.trim();
    if !t.contains('-') || !(t.contains('|') || t.starts_with(':')) {
        return None;
    }
    let cells = split_row(t);
    let mut v = Vec::new();
    for c in cells {
        let c = c.trim();
        if c.is_empty() || !c.trim_matches(':').chars().all(|x| x == '-') || c.trim_matches(':').is_empty() {
            return None;
        }
        v.push(match (c.starts_with(':'), c.ends_with(':')) {
            (true, true) => Align::Center,
            (true, false) => Align::Left,
            (false, true) => Align::Right,
            _ => Align::None,
        });
    }
    Some(v)
}

pub(super) fn split_row(l: &str) -> Vec<String> {
    let t = l.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = if t.ends_with('|') && !t.ends_with("\\|") { &t[..t.len() - 1] } else { t };
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut code = false;
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cur.push('|');
                chars.next();
            }
            '`' => {
                code = !code;
                cur.push(c);
            }
            '|' if !code => cells.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    cells.push(cur);
    cells
}

/// Starts a block other than a paragraph (interrupts paragraphs).
pub(super) fn starts_block(l: &str) -> bool {
    fence(l).is_some()
        || heading(l).is_some()
        || is_rule(l)
        || l.trim_start().starts_with('>')
        || list_marker(l).is_some_and(|(o, n, col, _)| (!o || n == 1) && l.get(col..).is_some_and(|r| !r.trim().is_empty()))
}
