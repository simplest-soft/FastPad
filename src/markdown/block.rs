//! Block structure: paragraphs, headings, code, lists, quotes and tables.

use super::{Block, ListItem, Node, Run};

use super::inline::inline;
use super::lines::{fence, heading, indent, is_blank, is_rule, list_marker, split_row, starts_block, table_delim};

pub(super) fn blocks(lines: &[&str], base: usize, depth: usize) -> Vec<Node> {
    if depth > 64 {
        // Pathological nesting: plain text.
        let text = lines.join("\n");
        return vec![Node { line: base, block: Block::Para(vec![Run { text, ..Default::default() }]) }];
    }
    let parser = BlockParser { lines, base, depth };
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if is_blank(lines[i]) {
            i += 1;
            continue;
        }
        let (block, next) = parser.block_at(i);
        out.push(Node { line: base + i, block });
        i = next;
    }
    out
}

/// Lines being split into blocks; `base` is the source line of the first one, `depth` the
/// nesting of quotes and list items.
struct BlockParser<'a, 'b> {
    lines: &'b [&'a str],
    base: usize,
    depth: usize,
}

impl BlockParser<'_, '_> {
    /// The block starting at the (non-blank) line `i`, and the line after it.
    fn block_at(&self, i: usize) -> (Block, usize) {
        let l = self.lines[i];
        if let Some((c, n, lang)) = fence(l) {
            return self.fenced_code(i, (c, n), lang);
        }
        if indent(l) >= 4 {
            return self.indented_code(i);
        }
        if let Some((n, t)) = heading(l) {
            return (Block::Heading(n, inline(t)), i + 1);
        }
        if is_rule(l) {
            return (Block::Rule, i + 1);
        }
        if l.trim_start().starts_with('>') {
            return self.quote(i);
        }
        if let Some((ordered, start, _, marker)) = list_marker(l) {
            return self.list(i, (ordered, marker), start);
        }
        self.table(i).unwrap_or_else(|| self.paragraph(i))
    }

    /// Fenced code up to a closing fence of the same character, at least as long; lines lose
    /// up to the opening fence's indent.
    fn fenced_code(&self, i: usize, (c, n): (char, usize), lang: String) -> (Block, usize) {
        let lines = self.lines;
        let ind = indent(lines[i]);
        let mut body = Vec::new();
        let mut i = i + 1;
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
            body.push(&s[indent(s).min(ind)..]);
            i += 1;
        }
        (Block::Code { lang, text: body.join("\n") }, i)
    }

    /// Lines indented by 4 or more (blank lines inside kept, trailing ones dropped).
    fn indented_code(&self, mut i: usize) -> (Block, usize) {
        let lines = self.lines;
        let mut body = Vec::new();
        while i < lines.len() && (indent(lines[i]) >= 4 || is_blank(lines[i])) {
            body.push(if is_blank(lines[i]) { "" } else { &lines[i][4..] });
            i += 1;
        }
        while body.last() == Some(&"") {
            body.pop();
        }
        (Block::Code { lang: String::new(), text: body.join("\n") }, i)
    }

    /// `>` lines and their lazy continuations, parsed as blocks themselves.
    fn quote(&self, first: usize) -> (Block, usize) {
        let lines = self.lines;
        let mut inner: Vec<&str> = Vec::new();
        let mut i = first;
        while i < lines.len() && !is_blank(lines[i]) {
            if let Some(r) = lines[i].trim_start().strip_prefix('>') {
                inner.push(r.strip_prefix(' ').unwrap_or(r));
            } else if !starts_block(lines[i]) {
                inner.push(lines[i]);
            } else {
                break;
            }
            i += 1;
        }
        (Block::Quote(blocks(&inner, self.base + first, self.depth + 1)), i)
    }

    /// Items with the same kind of marker, about the same indent as the first.
    fn list(&self, first: usize, (ordered, marker): (bool, char), start: u64) -> (Block, usize) {
        let lines = self.lines;
        let list_ind = indent(lines[first]);
        let mut items = Vec::new();
        let mut i = first;
        while i < lines.len() {
            let Some((o2, _, col, m2)) = list_marker(lines[i]) else { break };
            if o2 != ordered || m2 != marker || indent(lines[i]) > list_ind + 3 || indent(lines[i]) < list_ind {
                break;
            }
            let (item, next) = self.list_item(i, col);
            items.push(item);
            i = next;
            // A blank line followed by a non-item ends the list.
            if i < lines.len() && list_marker(lines[i]).is_none() {
                break;
            }
        }
        (Block::List { ordered, start, items }, i)
    }

    /// One item whose content starts at column `col`, with an optional task box.
    fn list_item(&self, first: usize, col: usize) -> (ListItem, usize) {
        let (mut content, next) = self.item_content(first, col);
        let task = take_task_box(&mut content);
        let refs: Vec<&str> = content.iter().map(|s| s.as_str()).collect();
        (ListItem { task, blocks: blocks(&refs, self.base + first, self.depth + 1) }, next)
    }

    /// The item's lines without its indent: lines indented to `col`, blank lines, and lazy
    /// continuations right after text (trailing blank lines dropped).
    fn item_content(&self, first: usize, col: usize) -> (Vec<String>, usize) {
        let lines = self.lines;
        let mut content: Vec<String> = vec![lines[first][col.min(lines[first].len())..].to_string()];
        let mut i = first + 1;
        let mut last_blank = false;
        while i < lines.len() {
            let s = lines[i];
            if is_blank(s) {
                content.push(String::new());
            } else if indent(s) >= col {
                content.push(s[col..].to_string());
            } else if !last_blank && !starts_block(s) && list_marker(s).is_none() {
                content.push(s.trim_start().to_string());
            } else {
                break;
            }
            last_blank = is_blank(s);
            i += 1;
        }
        while content.last().is_some_and(|s| s.is_empty()) {
            content.pop();
        }
        (content, i)
    }

    /// A header row followed by a delimiter row with as many columns, then the body rows.
    fn table(&self, i: usize) -> Option<(Block, usize)> {
        let lines = self.lines;
        let l = lines[i];
        if !l.contains('|') {
            return None;
        }
        let align = lines.get(i + 1).and_then(|n| table_delim(n))?;
        let header = table_cells(l);
        if header.len() != align.len() {
            return None;
        }
        let mut i = i + 2;
        let mut rows = Vec::new();
        while i < lines.len() && !is_blank(lines[i]) && !starts_block(lines[i]) {
            let mut cells = table_cells(lines[i]);
            cells.resize(align.len(), Vec::new());
            rows.push(cells);
            i += 1;
        }
        Some((Block::Table { header, align, rows }, i))
    }

    /// A paragraph, or a setext heading when underlined with `=` (level 1) or `-` (level 2).
    fn paragraph(&self, first: usize) -> (Block, usize) {
        let lines = self.lines;
        let mut para: Vec<&str> = vec![lines[first].trim()];
        let mut i = first + 1;
        let mut setext = None;
        while i < lines.len() && !is_blank(lines[i]) {
            let s = lines[i];
            if let Some(level) = setext_level(s) {
                setext = Some(level);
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
        let block = match setext {
            Some(n) => Block::Heading(n, inline(&text)),
            None => Block::Para(inline(&text)),
        };
        (block, i)
    }
}

/// Removes a leading `[ ]`, `[x]` or `[X]` from the item's first line: whether it is checked.
fn take_task_box(content: &mut [String]) -> Option<bool> {
    let first = content.first_mut()?;
    for (pre, checked) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
        if let Some(r) = first.strip_prefix(pre) {
            *first = r.to_string();
            return Some(checked);
        }
    }
    None
}

fn table_cells(row: &str) -> Vec<Vec<Run>> {
    split_row(row).iter().map(|c| inline(c.trim())).collect()
}

/// 1 for a `===` underline, 2 for `---` (indented 3 at most).
fn setext_level(s: &str) -> Option<u8> {
    let t = s.trim();
    if indent(s) > 3 || t.is_empty() {
        None
    } else if t.chars().all(|c| c == '=') {
        Some(1)
    } else if t.chars().all(|c| c == '-') {
        Some(2)
    } else {
        None
    }
}
