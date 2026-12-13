//! XML reader (elements, attributes as `@name`, mixed text as `#text`, repeated elements as
//! lists, CDATA and entities) and writer.

use super::{Value, line_col};

struct P<'a> {
    s: &'a str,
    i: usize,
    depth: usize,
}

pub fn parse(text: &str) -> Result<Value, String> {
    let mut p = P { s: text, i: 0, depth: 0 };
    p.misc()?;
    if !p.rest().starts_with('<') {
        return Err(p.err("expected an element"));
    }
    let (name, v) = p.element()?;
    p.misc()?;
    if p.i < p.s.len() {
        return Err(p.err("unexpected content after the root element"));
    }
    Ok(Value::Obj(vec![(name, v)]))
}

impl P<'_> {
    fn rest(&self) -> &str {
        &self.s[self.i..]
    }

    fn err(&self, msg: &str) -> String {
        let (l, c) = line_col(self.s, self.i);
        format!("{msg} (line {l}, column {c})")
    }

    fn skip_ws(&mut self) {
        let r = self.rest();
        self.i += r.len() - r.trim_start().len();
    }

    /// Skips whitespace, comments, processing instructions and the doctype.
    fn misc(&mut self) -> Result<(), String> {
        loop {
            self.skip_ws();
            let r = self.rest();
            if r.starts_with("<?") {
                self.skip_to("?>")?;
            } else if r.starts_with("<!--") {
                self.skip_to("-->")?;
            } else if r.starts_with("<!DOCTYPE") || r.starts_with("<!doctype") {
                // Skip, including an internal subset in [...].
                let mut depth = 0;
                let b = r.as_bytes();
                let mut k = 0;
                while k < b.len() {
                    match b[k] {
                        b'[' => depth += 1,
                        b']' => depth -= 1,
                        b'>' if depth <= 0 => break,
                        _ => {}
                    }
                    k += 1;
                }
                if k >= b.len() {
                    return Err(self.err("unterminated doctype"));
                }
                self.i += k + 1;
            } else {
                return Ok(());
            }
        }
    }

    fn skip_to(&mut self, end: &str) -> Result<(), String> {
        match self.rest().find(end) {
            Some(k) => {
                self.i += k + end.len();
                Ok(())
            }
            None => Err(self.err(&format!("missing '{end}'"))),
        }
    }

    fn name(&mut self) -> Result<String, String> {
        let r = self.rest();
        let n = r.find(|c: char| c.is_whitespace() || matches!(c, '>' | '/' | '=' | '<')).unwrap_or(r.len());
        if n == 0 {
            return Err(self.err("expected a name"));
        }
        let s = r[..n].to_string();
        self.i += n;
        Ok(s)
    }

    fn element(&mut self) -> Result<(String, Value), String> {
        self.depth += 1;
        if self.depth > 512 {
            return Err(self.err("nesting is too deep"));
        }
        self.i += 1; // '<'
        let name = self.name()?;
        let mut attrs: Vec<(String, Value)> = Vec::new();
        loop {
            self.skip_ws();
            let r = self.rest();
            if r.starts_with("/>") {
                self.i += 2;
                self.depth -= 1;
                return Ok((name, if attrs.is_empty() { Value::Null } else { Value::Obj(attrs) }));
            }
            if r.starts_with('>') {
                self.i += 1;
                break;
            }
            if r.is_empty() {
                return Err(self.err("unterminated start tag"));
            }
            let an = self.name()?;
            self.skip_ws();
            if !self.rest().starts_with('=') {
                return Err(self.err("expected '=' after the attribute name"));
            }
            self.i += 1;
            self.skip_ws();
            let q = self.rest().chars().next();
            let Some(q @ ('"' | '\'')) = q else { return Err(self.err("expected a quoted attribute value")) };
            self.i += 1;
            let Some(e) = self.rest().find(q) else { return Err(self.err("unterminated attribute value")) };
            let raw = &self.rest()[..e];
            let v = decode_entities(raw).map_err(|m| self.err(&m))?;
            self.i += e + 1;
            Value::obj_insert(&mut attrs, format!("@{an}"), Value::Str(v));
        }
        // Content.
        let mut children: Vec<(String, Value)> = Vec::new();
        let mut text = String::new();
        loop {
            let r = self.rest();
            if r.is_empty() {
                return Err(self.err(&format!("missing </{name}>")));
            }
            if r.starts_with("</") {
                self.i += 2;
                let end = self.name()?;
                if end != name {
                    return Err(self.err(&format!("</{end}> does not match <{name}>")));
                }
                self.skip_ws();
                if !self.rest().starts_with('>') {
                    return Err(self.err("expected '>'"));
                }
                self.i += 1;
                break;
            }
            if r.starts_with("<!--") {
                self.skip_to("-->")?;
            } else if r.starts_with("<![CDATA[") {
                let st = self.i + 9;
                self.skip_to("]]>")?;
                text.push_str(&self.s[st..self.i - 3]);
            } else if r.starts_with("<?") {
                self.skip_to("?>")?;
            } else if r.starts_with('<') {
                let (cn, cv) = self.element()?;
                // Repeated elements become a list.
                if let Some(e) = children.iter_mut().find(|(k, _)| *k == cn) {
                    match &mut e.1 {
                        // Element values are never lists: a list here comes from repetition.
                        Value::Arr(a) => a.push(cv),
                        other => {
                            let prev = std::mem::replace(other, Value::Null);
                            *other = Value::Arr(vec![prev, cv]);
                        }
                    }
                } else {
                    children.push((cn, cv));
                }
            } else {
                let n = r.find('<').unwrap_or(r.len());
                let t = decode_entities(&r[..n]).map_err(|m| self.err(&m))?;
                text.push_str(&t);
                self.i += n;
            }
        }
        self.depth -= 1;
        let has_text = !text.trim().is_empty();
        let v = if attrs.is_empty() && children.is_empty() {
            if has_text {
                Value::Str(text)
            } else if text.is_empty() {
                Value::Null
            } else {
                Value::Str(String::new())
            }
        } else {
            let mut items = attrs;
            items.extend(children);
            if has_text {
                items.push(("#text".into(), Value::Str(text.trim().to_string())));
            }
            Value::Obj(items)
        };
        Ok((name, v))
    }
}

pub fn decode_entities(s: &str) -> Result<String, String> {
    if !s.contains('&') {
        return Ok(s.to_string());
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(k) = rest.find('&') {
        out.push_str(&rest[..k]);
        rest = &rest[k..];
        let Some(e) = rest.find(';') else { return Err("unterminated entity".into()) };
        let ent = &rest[1..e];
        let c = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match c {
            Some(c) => out.push(c),
            None => return Err(format!("unknown entity &{ent};")),
        }
        rest = &rest[e + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

pub fn escape(s: &str, attr: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' if attr => out.push_str("&quot;"),
            '\n' if attr => out.push_str("&#10;"),
            c => out.push(c),
        }
    }
    out
}

fn valid_name(n: &str) -> bool {
    let mut cs = n.chars();
    match cs.next() {
        Some(c) if c.is_alphabetic() || c == '_' => {}
        _ => return false,
    }
    !n.to_ascii_lowercase().starts_with("xml") && cs.all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
}

fn fix_name(n: &str, notes: &mut Vec<String>) -> String {
    if valid_name(n) {
        return n.to_string();
    }
    let mut s: String = n.chars().map(|c| if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') { c } else { '_' }).collect();
    if !s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') || s.to_ascii_lowercase().starts_with("xml") {
        s.insert(0, '_');
    }
    let note = format!("\"{n}\" is not a valid XML name; written as <{s}>");
    if !notes.contains(&note) {
        notes.push(note);
    }
    s
}

fn scalar_text(v: &Value) -> Option<String> {
    match v {
        Value::Null => Some(String::new()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Num(n) => Some(n.clone()),
        Value::Str(s) => Some(s.clone()),
        _ => None,
    }
}

pub fn write(v: &Value, indent: &str, notes: &mut Vec<String>) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    match v {
        Value::Obj(o) if o.len() == 1 && !matches!(o[0].1, Value::Arr(_)) && !o[0].0.starts_with('@') && o[0].0 != "#text" => {
            elem(&o[0].0, &o[0].1, indent, 0, &mut out, notes);
        }
        Value::Arr(a) => {
            out.push_str("<root>\n");
            for x in a {
                elem("item", x, indent, 1, &mut out, notes);
            }
            out.push_str("</root>\n");
        }
        _ => elem("root", v, indent, 0, &mut out, notes),
    }
    out
}

fn elem(name: &str, v: &Value, indent: &str, depth: usize, out: &mut String, notes: &mut Vec<String>) {
    let pad = indent.repeat(depth);
    let tag = fix_name(name, notes);
    match v {
        Value::Arr(a) => {
            if a.is_empty() {
                notes.push(format!("the empty list \"{name}\" has no XML form and was left out"));
            }
            for x in a {
                if let Value::Arr(inner) = x {
                    // Nested lists: wrap each in an element of the same name.
                    out.push_str(&format!("{pad}<{tag}>\n"));
                    for y in inner {
                        elem("item", y, indent, depth + 1, out, notes);
                    }
                    out.push_str(&format!("{pad}</{tag}>\n"));
                } else {
                    elem(name, x, indent, depth, out, notes);
                }
            }
        }
        Value::Obj(o) => {
            out.push_str(&format!("{pad}<{tag}"));
            let mut kids: Vec<&(String, Value)> = Vec::new();
            let mut text: Option<String> = None;
            for kv in o {
                if let Some(an) = kv.0.strip_prefix('@')
                    && let Some(t) = scalar_text(&kv.1)
                {
                    out.push_str(&format!(" {}=\"{}\"", fix_name(an, notes), escape(&t, true)));
                } else if kv.0 == "#text"
                    && let Some(t) = scalar_text(&kv.1)
                {
                    text = Some(t);
                } else {
                    kids.push(kv);
                }
            }
            if kids.is_empty() {
                match text {
                    Some(t) => out.push_str(&format!(">{}</{tag}>\n", escape(&t, false))),
                    None => out.push_str("/>\n"),
                }
                return;
            }
            out.push_str(">\n");
            if let Some(t) = text {
                out.push_str(&format!("{pad}{indent}{}\n", escape(&t, false)));
            }
            for (k, x) in kids {
                elem(k, x, indent, depth + 1, out, notes);
            }
            out.push_str(&format!("{pad}</{tag}>\n"));
        }
        Value::Null => out.push_str(&format!("{pad}<{tag}/>\n")),
        _ => {
            let t = scalar_text(v).unwrap();
            out.push_str(&format!("{pad}<{tag}>{}</{tag}>\n", escape(&t, false)));
        }
    }
}
