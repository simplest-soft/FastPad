//! A CommonMark-style Markdown parser for the preview: headings, paragraphs, emphasis,
//! code, links, images (as text), lists (nested, task lists), block quotes, rules, tables.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub task: Option<bool>,
    pub blocks: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(u8, Vec<Run>),
    Para(Vec<Run>),
    Code { lang: String, text: String },
    Quote(Vec<Node>),
    List { ordered: bool, start: u64, items: Vec<ListItem> },
    Rule,
    Table { header: Vec<Vec<Run>>, align: Vec<Align>, rows: Vec<Vec<Vec<Run>>> },
}

/// A block and its first source line (0-based).
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub line: usize,
    pub block: Block,
}

pub fn parse(text: &str) -> Vec<Node> {
    let lines: Vec<String> = text.split('\n').map(|l| expand_tabs(l.trim_end_matches('\r'))).collect();
    let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
    blocks(&refs, 0, 0)
}

fn expand_tabs(l: &str) -> String {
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

fn indent(l: &str) -> usize {
    l.len() - l.trim_start_matches(' ').len()
}

fn is_blank(l: &str) -> bool {
    l.trim().is_empty()
}

fn fence(l: &str) -> Option<(char, usize, String)> {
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

fn heading(l: &str) -> Option<(u8, &str)> {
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

fn is_rule(l: &str) -> bool {
    if indent(l) > 3 {
        return false;
    }
    let t: String = l.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*') || t.chars().all(|c| c == '_'))
}

/// List marker: (ordered, number, content column, marker char).
fn list_marker(l: &str) -> Option<(bool, u64, usize, char)> {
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

fn table_delim(l: &str) -> Option<Vec<Align>> {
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

fn split_row(l: &str) -> Vec<String> {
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
fn starts_block(l: &str) -> bool {
    fence(l).is_some()
        || heading(l).is_some()
        || is_rule(l)
        || l.trim_start().starts_with('>')
        || list_marker(l).is_some_and(|(o, n, col, _)| (!o || n == 1) && l.get(col..).is_some_and(|r| !r.trim().is_empty()))
}

fn blocks(lines: &[&str], base: usize, depth: usize) -> Vec<Node> {
    let mut out = Vec::new();
    if depth > 64 {
        // Pathological nesting: plain text.
        let t = lines.join("\n");
        out.push(Node { line: base, block: Block::Para(vec![Run { text: t, ..Default::default() }]) });
        return out;
    }
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        if is_blank(l) {
            i += 1;
            continue;
        }
        let line = base + i;
        // Fenced code.
        if let Some((c, n, lang)) = fence(l) {
            let ind = indent(l);
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() {
                if let Some((c2, n2, info)) = fence(lines[i])
                    && c2 == c
                    && n2 >= n
                    && info.is_empty()
                {
                    i += 1;
                    break;
                }
                let s = lines[i];
                let strip = indent(s).min(ind);
                body.push(&s[strip..]);
                i += 1;
            }
            out.push(Node { line, block: Block::Code { lang, text: body.join("\n") } });
            continue;
        }
        // Indented code.
        if indent(l) >= 4 {
            let mut body = Vec::new();
            while i < lines.len() && (indent(lines[i]) >= 4 || is_blank(lines[i])) {
                body.push(if is_blank(lines[i]) { "" } else { &lines[i][4..] });
                i += 1;
            }
            while body.last() == Some(&"") {
                body.pop();
            }
            out.push(Node { line, block: Block::Code { lang: String::new(), text: body.join("\n") } });
            continue;
        }
        if let Some((n, t)) = heading(l) {
            out.push(Node { line, block: Block::Heading(n, inline(t)) });
            i += 1;
            continue;
        }
        if is_rule(l) {
            out.push(Node { line, block: Block::Rule });
            i += 1;
            continue;
        }
        if l.trim_start().starts_with('>') {
            let mut inner: Vec<&str> = Vec::new();
            while i < lines.len() && !is_blank(lines[i]) {
                let t = lines[i].trim_start();
                if let Some(r) = t.strip_prefix('>') {
                    inner.push(r.strip_prefix(' ').unwrap_or(r));
                } else if !starts_block(lines[i]) {
                    inner.push(lines[i]); // lazy continuation
                } else {
                    break;
                }
                i += 1;
            }
            out.push(Node { line, block: Block::Quote(blocks(&inner, line, depth + 1)) });
            continue;
        }
        if let Some((ordered, start, _, marker)) = list_marker(l) {
            let list_ind = indent(l);
            let mut items = Vec::new();
            while i < lines.len() {
                let Some((o2, _, col, m2)) = list_marker(lines[i]) else { break };
                if o2 != ordered || m2 != marker || indent(lines[i]) > list_ind + 3 || indent(lines[i]) < list_ind {
                    break;
                }
                let item_line = base + i;
                let first = &lines[i][col.min(lines[i].len())..];
                let mut content: Vec<String> = vec![first.to_string()];
                i += 1;
                let mut last_blank = false;
                while i < lines.len() {
                    let s = lines[i];
                    if is_blank(s) {
                        content.push(String::new());
                        last_blank = true;
                        i += 1;
                        continue;
                    }
                    if indent(s) >= col {
                        content.push(s[col..].to_string());
                    } else if !last_blank && !starts_block(s) && list_marker(s).is_none() {
                        content.push(s.trim_start().to_string()); // lazy continuation
                    } else {
                        break;
                    }
                    last_blank = false;
                    i += 1;
                }
                while content.last().is_some_and(|s| s.is_empty()) {
                    content.pop();
                }
                // Task list item.
                let mut task = None;
                if let Some(f) = content.first_mut() {
                    for (pre, v) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
                        if let Some(r) = f.strip_prefix(pre) {
                            task = Some(v);
                            *f = r.to_string();
                            break;
                        }
                    }
                }
                let refs: Vec<&str> = content.iter().map(|s| s.as_str()).collect();
                items.push(ListItem { task, blocks: blocks(&refs, item_line, depth + 1) });
                // A blank line followed by a non-item ends the list.
                if i < lines.len() && list_marker(lines[i]).is_none() {
                    break;
                }
            }
            out.push(Node { line, block: Block::List { ordered, start, items } });
            continue;
        }
        // Table.
        if l.contains('|')
            && let Some(align) = lines.get(i + 1).and_then(|n| table_delim(n))
        {
            let header: Vec<Vec<Run>> = split_row(l).iter().map(|c| inline(c.trim())).collect();
            if header.len() == align.len() {
                i += 2;
                let mut rows = Vec::new();
                while i < lines.len() && !is_blank(lines[i]) && !starts_block(lines[i]) {
                    let mut cells: Vec<Vec<Run>> = split_row(lines[i]).iter().map(|c| inline(c.trim())).collect();
                    cells.resize(align.len(), Vec::new());
                    rows.push(cells);
                    i += 1;
                }
                out.push(Node { line, block: Block::Table { header, align, rows } });
                continue;
            }
        }
        // Paragraph (with setext heading detection).
        let mut para: Vec<&str> = vec![l.trim()];
        i += 1;
        let mut setext = None;
        while i < lines.len() && !is_blank(lines[i]) {
            let s = lines[i];
            let t = s.trim();
            if indent(s) <= 3 && !t.is_empty() && t.chars().all(|c| c == '=') {
                setext = Some(1);
                i += 1;
                break;
            }
            if indent(s) <= 3 && !t.is_empty() && t.chars().all(|c| c == '-') {
                setext = Some(2);
                i += 1;
                break;
            }
            if starts_block(s) {
                break;
            }
            para.push(s.trim_start());
            i += 1;
        }
        let text = para.join("\n");
        out.push(Node {
            line,
            block: match setext {
                Some(n) => Block::Heading(n, inline(&text)),
                None => Block::Para(inline(&text)),
            },
        });
    }
    out
}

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

/// Plain text of runs.
pub fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}
