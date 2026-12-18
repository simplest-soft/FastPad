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
