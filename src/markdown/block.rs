//! Block structure: paragraphs, headings, code, lists, quotes and tables.

use super::{Block, ListItem, Node, Run};

use super::inline::inline;
use super::lines::{fence, heading, indent, is_blank, is_rule, list_marker, split_row, starts_block, table_delim};

pub(super) fn blocks(lines: &[&str], base: usize, depth: usize) -> Vec<Node> {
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
