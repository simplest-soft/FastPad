//! YAML reader: documents and block collections (the parser state `P`).

use super::flow::parse_flow;
use super::lines::{flow_balanced, fold_blank_lines, indent_of, is_blank, key_split, quote_closed, strip_comment};
use super::scalar::{plain_scalar, scalar_text};
use crate::convert::Value;
use std::collections::HashMap;

struct P {
    lines: Vec<String>,
    pos: usize,
    anchors: HashMap<String, Value>,
    depth: usize,
}

pub(super) const MAX_DEPTH: usize = 256;

pub fn parse(text: &str) -> Result<Value, String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut docs: Vec<Vec<String>> = vec![Vec::new()];
    let mut explicit = false;
    // The newline that ends the last line does not start another (empty) line.
    for l in text.strip_suffix('\n').unwrap_or(&text).split('\n') {
        if l == "---" || l.starts_with("--- ") || l.starts_with("---\t") {
            if !docs.last().unwrap().iter().all(|x| is_blank(x)) || explicit {
                docs.push(Vec::new());
            }
            explicit = true;
            let rest = l[3..].trim();
            if !rest.is_empty() {
                docs.last_mut().unwrap().push(rest.to_string());
            }
            continue;
        }
        if l == "..." {
            docs.push(Vec::new());
            explicit = false;
            continue;
        }
        if l.starts_with('%') && docs.last().unwrap().iter().all(|x| is_blank(x)) {
            continue; // directive
        }
        docs.last_mut().unwrap().push(l.to_string());
    }
    // Drop empty trailing/leading documents created by markers.
    let docs: Vec<Vec<String>> = docs.into_iter().filter(|d| !d.iter().all(|x| is_blank(x))).collect();
    let mut values = Vec::new();
    for lines in docs {
        let mut p = P { lines, pos: 0, anchors: HashMap::new(), depth: 0 };
        let v = p.node(0)?;
        if let Some((n, _, _)) = p.peek() {
            return Err(format!("unexpected indentation (line {})", n + 1));
        }
        values.push(v);
    }
    Ok(match values.len() {
        0 => Value::Null,
        1 => values.pop().unwrap(),
        _ => Value::Arr(values),
    })
}

impl P {
    fn err(&self, line: usize, msg: &str) -> String {
        format!("{msg} (line {})", line + 1)
    }

    /// Next non-blank line: (index, indent, content without comment).
    fn peek(&mut self) -> Option<(usize, usize, String)> {
        while self.pos < self.lines.len() {
            let l = &self.lines[self.pos];
            if is_blank(l) {
                self.pos += 1;
                continue;
            }
            let ind = indent_of(l);
            return Some((self.pos, ind, strip_comment(&l[ind..]).to_string()));
        }
        None
    }

    fn node(&mut self, min_indent: usize) -> Result<Value, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("nesting is too deep".into());
        }
        let r = self.node_inner(min_indent);
        self.depth -= 1;
        r
    }

    fn node_inner(&mut self, min_indent: usize) -> Result<Value, String> {
        let Some((n, ind, c)) = self.peek() else { return Ok(Value::Null) };
        if ind < min_indent {
            return Ok(Value::Null);
        }
        if c == "-" || c.starts_with("- ") || c.starts_with("-\t") {
            return self.seq(ind);
        }
        // Anchor or tag alone on a line before a nested block.
        if (c.starts_with('&') || c.starts_with('!')) && !c.contains(' ') && key_split(&c).is_none() {
            self.pos += 1;
            let v = self.node(min_indent)?;
            if let Some(a) = c.strip_prefix('&') {
                self.anchors.insert(a.to_string(), v.clone());
            }
            return Ok(v);
        }
        if key_split(&c).is_some() {
            return self.map(ind);
        }
        if c.starts_with("? ") {
            return Err(self.err(n, "complex keys ('? ') are not supported"));
        }
        self.pos += 1;
        if c.starts_with('|') || c.starts_with('>') {
            // A block scalar on its own line (for example a whole document).
            return Ok(Value::Str(self.block_scalar(&c, ind.saturating_sub(1), n)?));
        }
        self.inline_value(&c, ind.saturating_sub(1), n)
    }

    fn seq(&mut self, ind: usize) -> Result<Value, String> {
        let mut items = Vec::new();
        while let Some((n, i, c)) = self.peek() {
            if i != ind || !(c == "-" || c.starts_with("- ") || c.starts_with("-\t")) {
                if i > ind {
                    return Err(self.err(n, "bad indentation of a list item"));
                }
                break;
            }
            let rest = c[1..].trim_start();
            if rest.is_empty() {
                self.pos += 1;
                items.push(self.node(ind + 1)?);
            } else if rest.starts_with('|') || rest.starts_with('>') {
                // `- |`: a block scalar item, indented relative to the dash.
                self.pos += 1;
                items.push(Value::Str(self.block_scalar(rest, ind, n)?));
            } else {
                // Re-indent the rest as its own line and parse it as a nested node.
                let off = 1 + (c[1..].len() - c[1..].trim_start().len());
                let raw = self.lines[n].clone();
                let raw_rest = &raw[ind + off..];
                self.lines[n] = format!("{}{}", " ".repeat(ind + off), raw_rest);
                items.push(self.node(ind + 1)?);
            }
        }
        Ok(Value::Arr(items))
    }

    fn map(&mut self, ind: usize) -> Result<Value, String> {
        let mut items = Vec::new();
        while let Some((n, i, c)) = self.peek() {
            if i < ind {
                break;
            }
            if i > ind {
                return Err(self.err(n, "bad indentation of a mapping entry"));
            }
            if c.starts_with("- ") || c == "-" {
                break;
            }
            let Some(k) = key_split(&c) else { return Err(self.err(n, "expected 'key: value'")) };
            let key = scalar_text(c[..k].trim(), n)?;
            let rest = c[k + 1..].trim().to_string();
            self.pos += 1;
            let v = self.value_after(&rest, ind, n)?;
            Value::obj_insert(&mut items, key, v);
        }
        Ok(Value::Obj(items))
    }

    /// The value following "key:" (or an anchor/tag).
    fn value_after(&mut self, rest: &str, ind: usize, n: usize) -> Result<Value, String> {
        let mut rest = rest.trim();
        let mut anchor = None;
        let mut force_str = false;
        loop {
            if let Some(a) = rest.strip_prefix('&') {
                let e = a.find([' ', '\t']).unwrap_or(a.len());
                anchor = Some(a[..e].to_string());
                rest = a[e..].trim_start();
            } else if let Some(t) = rest.strip_prefix('!') {
                let e = t.find([' ', '\t']).unwrap_or(t.len());
                force_str = &t[..e] == "!str";
                rest = t[e..].trim_start();
            } else {
                break;
            }
        }
        let v = if rest.is_empty() {
            match self.peek() {
                Some((_, i, _)) if i > ind => self.node(ind + 1)?,
                Some((_, i, c)) if i == ind && (c.starts_with("- ") || c == "-") => self.seq(ind)?,
                _ => Value::Null,
            }
        } else if rest.starts_with('|') || rest.starts_with('>') {
            Value::Str(self.block_scalar(rest, ind, n)?)
        } else {
            self.inline_value(rest, ind, n)?
        };
        // `!!str` keeps scalars as text.
        let v = if force_str {
            match v {
                Value::Num(s) => Value::Str(s),
                Value::Bool(b) => Value::Str(b.to_string()),
                Value::Null => Value::Str(String::new()),
                v => v,
            }
        } else {
            v
        };
        if let Some(a) = anchor {
            self.anchors.insert(a, v.clone());
        }
        Ok(v)
    }

    /// A value written on the current line, possibly continued on more-indented lines.
    fn inline_value(&mut self, first: &str, ind: usize, n: usize) -> Result<Value, String> {
        let mut text = first.to_string();
        if let Some(a) = text.strip_prefix('*') {
            let name = a.trim();
            return self.anchors.get(name).cloned().ok_or_else(|| self.err(n, &format!("unknown alias *{name}")));
        }
        if text.starts_with('&') || text.starts_with('!') {
            return self.value_after(&text, ind, n);
        }
        let flow = text.starts_with('[') || text.starts_with('{');
        let quoted = text.starts_with('"') || text.starts_with('\'');
        // Continuation lines.
        loop {
            let complete = if flow {
                flow_balanced(&text)
            } else if quoted {
                quote_closed(&text)
            } else {
                false
            };
            if complete {
                break;
            }
            match self.peek() {
                Some((_, i, _)) if i > ind => {
                    let raw = self.lines[self.pos].clone();
                    let t = if quoted { raw.trim().to_string() } else { strip_comment(raw.trim()).to_string() };
                    self.pos += 1;
                    text.push(' ');
                    text.push_str(&t);
                }
                _ => break,
            }
        }
        if flow {
            return parse_flow(&text, &self.anchors).map_err(|e| self.err(n, &e));
        }
        if quoted {
            return Ok(Value::Str(scalar_text(&text, n)?));
        }
        Ok(plain_scalar(&text))
    }

    fn block_scalar(&mut self, header: &str, ind: usize, n: usize) -> Result<String, String> {
        let (chomp, explicit) = self.block_header(header, n)?;
        let mut raw = self.block_lines(ind, explicit.map(|e| ind + e));
        // Trailing blank lines belong to chomping.
        let mut trailing = 0;
        while raw.last().is_some_and(|l| l.is_empty()) {
            raw.pop();
            trailing += 1;
        }
        let mut s = if header.starts_with('|') { raw.join("\n") } else { fold_lines(&raw) };
        let breaks = match chomp {
            's' if !raw.is_empty() => 0,
            'k' => usize::from(!raw.is_empty()) + trailing,
            _ => usize::from(!raw.is_empty()),
        };
        s.extend(std::iter::repeat_n('\n', breaks));
        Ok(s)
    }

    /// The chomping indicator ('c' clip, 's' strip `-`, 'k' keep `+`) and the explicit indent.
    fn block_header(&self, header: &str, n: usize) -> Result<(char, Option<usize>), String> {
        let mut chomp = 'c';
        let mut explicit: Option<usize> = None;
        for c in header[1..].chars() {
            match c {
                '-' => chomp = 's',
                '+' => chomp = 'k',
                '1'..='9' => explicit = Some(c as usize - '0' as usize),
                ' ' | '\t' => break,
                _ => return Err(self.err(n, "invalid block scalar header")),
            }
        }
        Ok((chomp, explicit))
    }

    /// The scalar's lines (blank ones included) without the content indent, which is the
    /// explicit one or that of the first non-blank line.
    fn block_lines(&mut self, ind: usize, mut content_ind: Option<usize>) -> Vec<String> {
        let mut raw: Vec<String> = Vec::new();
        while self.pos < self.lines.len() {
            let l = &self.lines[self.pos];
            if l.trim().is_empty() {
                raw.push(String::new());
                self.pos += 1;
                continue;
            }
            let li = indent_of(l);
            let ci = *content_ind.get_or_insert(li);
            if li < ci || li <= ind {
                break;
            }
            raw.push(l[ci..].to_string());
            self.pos += 1;
        }
        raw
    }
}

/// Folded scalar text: lines join with a space, except around blank and more-indented lines.
fn fold_lines(raw: &[String]) -> String {
    let mut s = String::new();
    let mut prev_more = false;
    for (i, l) in raw.iter().enumerate() {
        let more = l.starts_with(' ') || l.starts_with('\t');
        if i > 0 {
            if l.is_empty() || raw[i - 1].is_empty() || more || prev_more {
                s.push('\n');
            } else {
                s.push(' ');
            }
        }
        prev_more = more;
        s.push_str(l);
    }
    // An empty line produced one '\n' above per blank; normalize "\n\n" pairs.
    fold_blank_lines(&s)
}
