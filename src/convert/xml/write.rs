//! XML writer.

use super::entities::escape;
use crate::convert::Value;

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
    let mut w = Writer { out: String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"), indent, notes };
    match v {
        Value::Obj(o) if o.len() == 1 && !matches!(o[0].1, Value::Arr(_)) && !o[0].0.starts_with('@') && o[0].0 != "#text" => {
            w.elem(&o[0].0, &o[0].1, 0);
        }
        Value::Arr(a) => {
            w.out.push_str("<root>\n");
            for x in a {
                w.elem("item", x, 1);
            }
            w.out.push_str("</root>\n");
        }
        _ => w.elem("root", v, 0),
    }
    w.out
}

/// XML being written; `notes` collects what could not be written as is.
struct Writer<'a> {
    out: String,
    indent: &'a str,
    notes: &'a mut Vec<String>,
}

impl Writer<'_> {
    fn elem(&mut self, name: &str, v: &Value, depth: usize) {
        let pad = self.indent.repeat(depth);
        let tag = fix_name(name, self.notes);
        match v {
            Value::Arr(a) => self.list(name, &tag, a, depth),
            Value::Obj(o) => self.object(&tag, o, depth),
            Value::Null => self.out.push_str(&format!("{pad}<{tag}/>\n")),
            _ => {
                let t = scalar_text(v).unwrap();
                self.out.push_str(&format!("{pad}<{tag}>{}</{tag}>\n", escape(&t, false)));
            }
        }
    }

    /// A list is repeated elements; nested lists wrap each in an element of the same name.
    fn list(&mut self, name: &str, tag: &str, a: &[Value], depth: usize) {
        if a.is_empty() {
            self.notes.push(format!("the empty list \"{name}\" has no XML form and was left out"));
        }
        let pad = self.indent.repeat(depth);
        for x in a {
            if let Value::Arr(inner) = x {
                self.out.push_str(&format!("{pad}<{tag}>\n"));
                for y in inner {
                    self.elem("item", y, depth + 1);
                }
                self.out.push_str(&format!("{pad}</{tag}>\n"));
            } else {
                self.elem(name, x, depth);
            }
        }
    }

    /// An object: `@name` keys are attributes, `#text` is the text, the rest child elements.
    fn object(&mut self, tag: &str, o: &[(String, Value)], depth: usize) {
        let pad = self.indent.repeat(depth);
        self.out.push_str(&format!("{pad}<{tag}"));
        let mut kids: Vec<&(String, Value)> = Vec::new();
        let mut text: Option<String> = None;
        for kv in o {
            if let Some(an) = kv.0.strip_prefix('@')
                && let Some(t) = scalar_text(&kv.1)
            {
                let attr = format!(" {}=\"{}\"", fix_name(an, self.notes), escape(&t, true));
                self.out.push_str(&attr);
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
                Some(t) => self.out.push_str(&format!(">{}</{tag}>\n", escape(&t, false))),
                None => self.out.push_str("/>\n"),
            }
            return;
        }
        self.out.push_str(">\n");
        if let Some(t) = text {
            self.out.push_str(&format!("{pad}{}{}\n", self.indent, escape(&t, false)));
        }
        for (k, x) in kids {
            self.elem(k, x, depth + 1);
        }
        self.out.push_str(&format!("{pad}</{tag}>\n"));
    }
}
