//! TOML writer.

use crate::convert::{Value, json};

fn bare_key(k: &str) -> bool {
    !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn key_out(k: &str) -> String {
    if bare_key(k) {
        k.to_string()
    } else {
        let mut s = String::new();
        json::escape(k, &mut s);
        s
    }
}

fn str_out(s: &str) -> String {
    if s.contains('\n') && !s.contains("\"\"\"") && !s.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        let body = s.replace('\\', "\\\\");
        return format!("\"\"\"\n{body}\"\"\"");
    }
    let mut out = String::new();
    json::escape(s, &mut out);
    out
}

/// Inline form of a value (arrays and inline tables).
fn inline(v: &Value, notes: &mut Vec<String>, path: &str) -> Option<String> {
    Some(match v {
        Value::Null => {
            note_null(notes, path);
            return None;
        }
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => n.clone(),
        Value::Str(s) => str_out(s),
        Value::Arr(a) => {
            let parts: Vec<String> = a.iter().enumerate().filter_map(|(i, x)| inline(x, notes, &format!("{path}[{i}]"))).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::Obj(o) => {
            let parts: Vec<String> = o.iter().filter_map(|(k, x)| inline(x, notes, &format!("{path}.{k}")).map(|s| format!("{} = {s}", key_out(k)))).collect();
            if parts.is_empty() { "{}".to_string() } else { format!("{{ {} }}", parts.join(", ")) }
        }
    })
}

fn note_null(notes: &mut Vec<String>, path: &str) {
    notes.push(format!("TOML has no null: \"{}\" was left out", path.trim_start_matches('.')));
}

fn as_obj(v: &Value) -> Option<&Vec<(String, Value)>> {
    match v {
        Value::Obj(o) => Some(o),
        _ => None,
    }
}

fn is_table_array(v: &Value) -> bool {
    matches!(v, Value::Arr(a) if !a.is_empty() && a.iter().all(|x| as_obj(x).is_some()))
}

pub fn write(v: &Value, notes: &mut Vec<String>) -> String {
    let root: Vec<(String, Value)> = match v {
        Value::Obj(o) => o.clone(),
        Value::Arr(_) => {
            notes.push("TOML needs a table at the top: the list was written under \"items\"".into());
            vec![("items".into(), v.clone())]
        }
        other => {
            notes.push("TOML needs a table at the top: the value was written as \"value\"".into());
            vec![("value".into(), other.clone())]
        }
    };
    let mut out = String::new();
    table(&root, &[], &mut out, notes);
    // Remove a leading blank line.
    out.trim_start_matches('\n').to_string()
}

fn table(o: &[(String, Value)], path: &[String], out: &mut String, notes: &mut Vec<String>) {
    let dotted = |k: &str| -> String { path.iter().map(|p| key_out(p)).chain(std::iter::once(key_out(k))).collect::<Vec<_>>().join(".") };
    let pstr = path.join(".");
    // Plain keys first.
    for (k, x) in o {
        let sub = matches!(x, Value::Obj(_)) || is_table_array(x);
        if sub {
            continue;
        }
        if let Some(s) = inline(x, notes, &format!("{pstr}.{k}")) {
            out.push_str(&format!("{} = {s}\n", key_out(k)));
        }
    }
    for (k, x) in o {
        let mut p = path.to_vec();
        p.push(k.clone());
        match x {
            Value::Obj(c) => {
                let has_plain = c.iter().any(|(_, y)| !(matches!(y, Value::Obj(_)) || is_table_array(y)));
                if has_plain || c.is_empty() {
                    out.push_str(&format!("\n[{}]\n", dotted(k)));
                }
                table(c, &p, out, notes);
            }
            Value::Arr(a) if is_table_array(x) => {
                for c in a.iter().filter_map(as_obj) {
                    out.push_str(&format!("\n[[{}]]\n", dotted(k)));
                    table(c, &p, out, notes);
                }
            }
            _ => {}
        }
    }
}
