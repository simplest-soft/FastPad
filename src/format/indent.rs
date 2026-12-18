//! Re-indenting by structure (YAML, Python) and by braces (C-like languages).

use crate::syntax::{Lang, Span, Tok, lex_line};

/// Re-indents by structure (indent levels from relative indentation), for YAML and Python.
/// Block scalars (YAML `|`/`>`) and continuation lines keep their relative indentation.
pub fn indent_structure(text: &str, unit: &str, yaml: bool) -> String {
    let unit = if yaml && unit.contains('\t') { "  " } else { unit };
    let mut out = String::new();
    let mut stack: Vec<usize> = vec![0];
    let mut block: Option<(usize, usize, usize)> = None; // (parent indent, new base, first content indent)
    let mut in_triple: Option<&str> = None;
    // A final line ending does not start another (empty) line.
    let body = text.strip_suffix('\n').unwrap_or(text);
    for line in body.split('\n') {
        let line = line.trim_end_matches('\r');
        let expanded = line.replacen('\t', "    ", line.len() - line.trim_start().len());
        let t = expanded.trim_start();
        let ind = expanded.len() - t.len();
        if let Some(q) = in_triple {
            out.push_str(line.trim_end());
            out.push('\n');
            if line.matches(q).count() % 2 == 1 {
                in_triple = None;
            }
            continue;
        }
        if t.is_empty() {
            out.push('\n');
            continue;
        }
        if let Some((parent, base, first)) = &mut block {
            if ind > *parent {
                if *first == usize::MAX {
                    *first = ind;
                }
                let extra = ind.saturating_sub(*first);
                out.push_str(&" ".repeat(*base + extra));
                out.push_str(t.trim_end());
                out.push('\n');
                continue;
            }
            block = None;
        }
        while stack.len() > 1 && *stack.last().unwrap() > ind {
            stack.pop();
        }
        if *stack.last().unwrap() < ind {
            stack.push(ind);
        }
        let level = stack.len() - 1;
        let new_ind = unit.repeat(level);
        out.push_str(&new_ind);
        out.push_str(t.trim_end());
        out.push('\n');
        if yaml {
            let code = t.split(" #").next().unwrap_or(t).trim_end();
            if code.ends_with('|') || code.ends_with('>') || code.ends_with("|-") || code.ends_with(">-") || code.ends_with("|+") || code.ends_with(">+") {
                block = Some((ind, new_ind.len() + unit.len(), usize::MAX));
            }
        } else {
            for q in ["\"\"\"", "'''"] {
                if t.matches(q).count() % 2 == 1 {
                    in_triple = Some(q);
                }
            }
        }
    }
    if out.ends_with('\n') && !text.ends_with('\n') {
        out.pop();
    }
    out
}

/// Reindents a brace language: depth from `{[(` outside strings and comments. Lines inside
/// multi-line comments or strings are left unchanged; preprocessor lines stay at column 0.
pub fn reindent_braces(lang: Lang, text: &str, unit: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut depth: i32 = 0;
    let mut state = 0u8;
    let mut spans: Vec<Span> = Vec::new();
    let lines: Vec<&str> = text.split('\n').collect();
    for (n, raw) in lines.iter().enumerate() {
        let line = raw.trim_end_matches('\r');
        let start_state = state;
        spans.clear();
        state = lex_line(lang, line, state, &mut spans);
        let t = line.trim();
        let code_at = |pos: usize| -> bool { !spans.iter().any(|s| (s.start as usize) <= pos && pos < s.end as usize && matches!(s.tok, Tok::String | Tok::Comment)) };
        // Count brackets in code.
        let mut opens = 0i32;
        let mut leading_closes = 0i32;
        let mut seen_code = false;
        for (i, c) in line.char_indices() {
            if !code_at(i) {
                if !c.is_whitespace() {
                    seen_code = true;
                }
                continue;
            }
            match c {
                '{' | '[' | '(' => opens += 1,
                '}' | ']' | ')' => {
                    if !seen_code {
                        leading_closes += 1;
                    }
                    opens -= 1;
                }
                c if !c.is_whitespace() => seen_code = true,
                _ => {}
            }
        }
        // The CSS lexer keeps its brace depth in the state; only bit 0 means "in a comment".
        let inside = if lang == Lang::Css { start_state & 1 != 0 } else { start_state != 0 };
        if inside || t.is_empty() {
            // Inside a multi-line comment/string, or blank: keep (trimmed of trailing spaces).
            out.push_str(if t.is_empty() { "" } else { line.trim_end() });
        } else if t.starts_with('#') && matches!(lang, Lang::C | Lang::Cpp | Lang::CSharp) {
            out.push_str(t);
        } else {
            let d = (depth - leading_closes).max(0) as usize;
            // Continuation of a block comment line (" * ...") keeps one space.
            out.push_str(&unit.repeat(d));
            out.push_str(t);
        }
        depth = (depth + opens).max(0);
        if n + 1 < lines.len() {
            out.push('\n');
        }
    }
    out
}
