//! Inline markup: emphasis, strike-through, code spans and links.

use super::Run;
use std::ops::Range;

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
    let cx = Inline { s, st, link, depth };
    let mut i = 0;
    let mut text_start = 0;
    while i < s.len() {
        match cx.scan(out, text_start..i) {
            Scan::Consumed(end) => {
                i = end;
                text_start = end;
            }
            Scan::Skip(next) => i = next,
            Scan::Text => i += s[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1),
        }
    }
    cx.flush(out, text_start..i);
}

/// What a markup character at the scan position turned out to be.
enum Scan {
    /// Markup up to here was output (after the plain text before it).
    Consumed(usize),
    /// Not markup: plain text up to here.
    Skip(usize),
    /// A plain character.
    Text,
}

/// Text being parsed with its style and link (the label of a link has one).
struct Inline<'s> {
    s: &'s str,
    st: Style,
    link: Option<String>,
    depth: usize,
}

impl Inline<'_> {
    /// Looks at the character after the plain text `pending` (which ends at the position).
    fn scan(&self, out: &mut Vec<Run>, pending: Range<usize>) -> Scan {
        let (s, i) = (self.s, pending.end);
        let b = s.as_bytes();
        match b[i] {
            b'\\' if i + 1 < b.len() && (b[i + 1].is_ascii_punctuation() || b[i + 1] == b'\n') => self.escape(out, pending),
            b'`' => self.code_span(out, pending),
            b'*' | b'_' | b'~' => self.emphasis(out, pending),
            b'!' | b'[' => self.link_or_image(out, pending),
            b'<' => self.autolink(out, pending),
            b'h' if self.link.is_none() && (s[i..].starts_with("https://") || s[i..].starts_with("http://")) && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) => {
                self.bare_url(out, pending)
            }
            b' ' if s[i..].starts_with("  \n") => {
                self.flush(out, pending);
                self.push(out, "\n");
                Scan::Consumed(i + s[i..].find('\n').unwrap() + 1)
            }
            _ => Scan::Text,
        }
    }

    /// Outputs plain text (line breaks in it are spaces).
    fn flush(&self, out: &mut Vec<Run>, text: Range<usize>) {
        if text.end > text.start {
            self.push(out, &soft_breaks(&self.s[text]));
        }
    }

    fn push(&self, out: &mut Vec<Run>, text: &str) {
        push(out, text, self.st, &self.link, false);
    }

    /// A backslash before punctuation (the character itself) or a line break (a hard break).
    fn escape(&self, out: &mut Vec<Run>, pending: Range<usize>) -> Scan {
        let i = pending.end;
        self.flush(out, pending);
        let escaped = &self.s[i + 1..i + 2];
        self.push(out, if escaped == "\n" { "\n" } else { escaped });
        Scan::Consumed(i + 2)
    }

    /// A code span closed by as many backticks; one space is stripped from each end of
    /// padded text.
    fn code_span(&self, out: &mut Vec<Run>, pending: Range<usize>) -> Scan {
        let (s, i) = (self.s, pending.end);
        let n = s[i..].bytes().take_while(|&c| c == b'`').count();
        let Some(e) = s[i + n..].find(&s[i..i + n]) else { return Scan::Skip(i + n) };
        self.flush(out, pending);
        let mut code = s[i + n..i + n + e].replace('\n', " ");
        if code.starts_with(' ') && code.ends_with(' ') && code.trim() != "" {
            code = code[1..code.len() - 1].to_string();
        }
        push(out, &code, self.st, &self.link, true);
        Scan::Consumed(i + n + e + n)
    }

    /// `*`/`_` (italic), `**`/`__` (bold) and `~~` (strike-through), parsed recursively.
    /// An opener is followed by non-space; `_` does not open or close inside a word.
    fn emphasis(&self, out: &mut Vec<Run>, pending: Range<usize>) -> Scan {
        let (s, i) = (self.s, pending.end);
        let c = s.as_bytes()[i];
        let n = s[i..].bytes().take_while(|&x| x == c).count();
        let (d, len) = match (c, n) {
            (b'~', n) if n >= 2 => ("~~", 2),
            (b'~', _) => return Scan::Skip(i + 1),
            (_, n) if n >= 2 => (if c == b'*' { "**" } else { "__" }, 2),
            _ => (if c == b'*' { "*" } else { "_" }, 1),
        };
        let next = s[i + len..].chars().next();
        let prev = s[..i].chars().next_back();
        let can_open = next.is_some_and(|x| !x.is_whitespace()) && !(c == b'_' && prev.is_some_and(|p| p.is_alphanumeric()));
        if can_open && let Some(e) = find_close(s, i + len, d) {
            let after = s[e + len..].chars().next();
            if !(c == b'_' && after.is_some_and(|a| a.is_alphanumeric())) && e > i + len {
                self.flush(out, pending);
                let mut st = self.st;
                match d {
                    "~~" => st.strike = true,
                    "**" | "__" => st.bold = true,
                    _ => st.italic = true,
                }
                inline_into(&s[i + len..e], st, self.link.clone(), out, self.depth + 1);
                return Scan::Consumed(e + len);
            }
        }
        Scan::Skip(i + n)
    }

    /// `[label](url)` (the label parsed with the link) or `![alt](url)` (shown as `[alt]`).
    fn link_or_image(&self, out: &mut Vec<Run>, pending: Range<usize>) -> Scan {
        let (s, i) = (self.s, pending.end);
        let img = s.as_bytes()[i] == b'!';
        let o = if img { i + 1 } else { i };
        if img && s.as_bytes().get(o) != Some(&b'[') {
            return Scan::Skip(i + 1);
        }
        let Some((label_end, url, end)) = parse_link(s, o) else { return Scan::Skip(i + 1) };
        self.flush(out, pending);
        let label = &s[o + 1..label_end];
        if img {
            let alt = if label.is_empty() { "image" } else { label };
            push(out, &format!("[{alt}]"), self.st, &Some(url), false);
        } else {
            inline_into(label, self.st, Some(url), out, self.depth + 1);
        }
        Scan::Consumed(end)
    }

    /// `<http://...>`, `<https://...>` or `<mailto:...>`.
    fn autolink(&self, out: &mut Vec<Run>, pending: Range<usize>) -> Scan {
        let (s, i) = (self.s, pending.end);
        let Some(e) = s[i + 1..].find('>') else { return Scan::Skip(i + 1) };
        let inner = &s[i + 1..i + 1 + e];
        if !((inner.starts_with("http://") || inner.starts_with("https://") || inner.starts_with("mailto:")) && !inner.contains(' ')) {
            return Scan::Skip(i + 1);
        }
        self.flush(out, pending);
        push(out, inner, self.st, &Some(inner.to_string()), false);
        Scan::Consumed(i + e + 2)
    }

    /// A bare `http(s)://` URL, without trailing punctuation.
    fn bare_url(&self, out: &mut Vec<Run>, pending: Range<usize>) -> Scan {
        let (s, i) = (self.s, pending.end);
        let e = s[i..].find(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"').map(|e| i + e).unwrap_or(s.len());
        let url = s[i..e].trim_end_matches(['.', ',', ';', ':', ')', '!', '?']);
        self.flush(out, pending);
        push(out, url, self.st, &Some(url.to_string()), false);
        Scan::Consumed(i + url.len())
    }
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
