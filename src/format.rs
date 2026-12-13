//! Formatting: JSON (comments kept), XML/HTML, YAML indentation, brace-based reindent, and
//! external formatters configured in settings.json (`"formatters": {"python": "black -q -"}`).

use crate::app::work::FormatKind;
use crate::syntax::{Lang, Span, Tok, lex_line};
use std::collections::BTreeMap;
use std::path::Path;

pub fn format_text(
    lang: Lang,
    text: &str,
    kind: FormatKind,
    indent: &str,
    formatters: &BTreeMap<String, String>,
    cwd: Option<&Path>,
    file_name: Option<&str>,
) -> Result<String, String> {
    if kind == FormatKind::Format
        && let Some(cmd) = formatters.get(lang.id())
    {
        return external(cmd, text, cwd, file_name);
    }
    match (lang, kind) {
        (Lang::Json, FormatKind::Minify) => json_format(text, ""),
        (Lang::Json, _) => json_format(text, indent),
        (Lang::Xml | Lang::Html, FormatKind::Minify) => xml_minify(text, lang == Lang::Html),
        (Lang::Xml | Lang::Html, _) => xml_format(text, indent, lang == Lang::Html),
        (Lang::Yaml, FormatKind::Minify) => Err("Minify is available for JSON, XML and HTML.".into()),
        // YAML cannot be indented with tabs: two spaces then.
        (Lang::Yaml, _) => Ok(indent_structure(text, if indent.starts_with(' ') { indent } else { "  " }, true)),
        (_, FormatKind::Minify) => Err("Minify is available for JSON, XML and HTML.".into()),
        (l, _) if l.is_brace_language() || l == Lang::Css => Ok(reindent_braces(l, text, indent)),
        (Lang::Python, FormatKind::Reindent) => Ok(indent_structure(text, indent, false)),
        (l, FormatKind::Reindent) => Err(format!("Reindent is not available for {}.", l.name())),
        (l, FormatKind::Format) => Err(format!(
            "There is no built-in formatter for {}.\n\nAdd an external one to settings.json, for example:\n\"formatters\": {{ \"{}\": \"program --args\" }}",
            l.name(),
            l.id()
        )),
    }
}

/// Runs an external formatter: the text goes to stdin, the result comes from stdout.
/// `{file}` in the command is replaced by the document's file name.
pub fn external(cmd: &str, text: &str, cwd: Option<&Path>, file_name: Option<&str>) -> Result<String, String> {
    let parts = crate::app::logic::split_command(cmd);
    let Some((prog, args)) = parts.split_first() else { return Err("The formatter command is empty.".into()) };
    let args: Vec<String> = args.iter().map(|a| a.replace("{file}", file_name.unwrap_or("untitled"))).collect();
    let path = if Path::new(prog).is_absolute() {
        std::path::PathBuf::from(prog)
    } else {
        match crate::platform::find_in_path(prog, std::env::var_os("PATH"), std::env::var_os("PATHEXT")) {
            Some(p) => p,
            // Tests answer process prompts for programs that are not installed.
            None if crate::platform::fake_program_queued() => std::path::PathBuf::from(prog),
            None => return Err(format!("The formatter \"{prog}\" was not found on PATH.")),
        }
    };
    crate::platform::run_filter(&path, &args, text, cwd, 30_000)
}

// ------------------------------------------------------------------ JSON

/// Re-indents JSON token by token, keeping comments, number spellings and key order.
/// Trailing commas are removed. With an empty indent, produces compact JSON (comments dropped).
pub fn json_format(text: &str, indent: &str) -> Result<String, String> {
    crate::convert::json::parse(text)?;
    let toks = json_tokens(text);
    let minify = indent.is_empty();
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    let mut pending = false;
    let mut prev_open = false;
    let nl = |out: &mut String, depth: usize| {
        if !minify {
            out.push('\n');
            for _ in 0..depth {
                out.push_str(indent);
            }
        }
    };
    for (k, t) in toks.iter().enumerate() {
        match *t {
            JT::Open(c) => {
                if pending {
                    nl(&mut out, depth);
                }
                out.push(c as char);
                depth += 1;
                pending = true;
                prev_open = true;
                continue;
            }
            JT::Close(c) => {
                depth = depth.saturating_sub(1);
                if !prev_open {
                    nl(&mut out, depth);
                }
                out.push(c as char);
                pending = false;
            }
            JT::Comma => {
                let next = toks[k + 1..].iter().find(|t| !matches!(t, JT::Comment(..)));
                if !matches!(next, Some(JT::Close(_)) | None) {
                    out.push(',');
                }
                pending = true;
            }
            JT::Colon => out.push_str(if minify { ":" } else { ": " }),
            JT::Scalar(s) => {
                if pending {
                    nl(&mut out, depth);
                }
                out.push_str(s);
                pending = false;
            }
            JT::Comment(s, same_line, line) => {
                if minify {
                    continue;
                }
                if same_line && !out.is_empty() {
                    out.push(' ');
                } else if !out.is_empty() {
                    nl(&mut out, depth);
                }
                out.push_str(s.trim_end());
                if line || !same_line {
                    pending = true;
                }
            }
        }
        prev_open = false;
    }
    if !minify {
        out.push('\n');
    }
    Ok(out)
}

enum JT<'a> {
    Open(u8),
    Close(u8),
    Comma,
    Colon,
    Scalar(&'a str),
    /// Text, on the same line as the previous token, is a line comment.
    Comment(&'a str, bool, bool),
}

fn json_tokens(text: &str) -> Vec<JT<'_>> {
    let b = text.as_bytes();
    let mut v = Vec::new();
    let mut i = 0;
    let mut newline_since = true;
    while i < b.len() {
        let c = b[i];
        match c {
            b'\n' => {
                newline_since = true;
                i += 1;
                continue;
            }
            b' ' | b'\t' | b'\r' => {
                i += 1;
                continue;
            }
            b'/' if matches!(b.get(i + 1), Some(b'/') | Some(b'*')) => {
                let line = b[i + 1] == b'/';
                let end = if line { text[i..].find('\n').map(|e| i + e).unwrap_or(b.len()) } else { text[i + 2..].find("*/").map(|e| i + e + 4).unwrap_or(b.len()) };
                v.push(JT::Comment(&text[i..end], !newline_since, line));
                i = end;
                newline_since = false;
                continue;
            }
            b'{' | b'[' => v.push(JT::Open(c)),
            b'}' | b']' => v.push(JT::Close(c)),
            b',' => v.push(JT::Comma),
            b':' => v.push(JT::Colon),
            b'"' => {
                let st = i;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i = (i + 1).min(b.len());
                v.push(JT::Scalar(&text[st..i]));
                newline_since = false;
                continue;
            }
            _ => {
                let st = i;
                while i < b.len() && !matches!(b[i], b',' | b']' | b'}' | b':' | b' ' | b'\t' | b'\r' | b'\n' | b'/') {
                    i += 1;
                }
                v.push(JT::Scalar(&text[st..i]));
                newline_since = false;
                continue;
            }
        }
        newline_since = false;
        i += 1;
    }
    v
}

// ------------------------------------------------------------------ XML / HTML

#[derive(Debug, PartialEq)]
enum XTok<'a> {
    Open(&'a str, &'a str),  // name, full tag text
    Close(&'a str, &'a str), // name, full text
    SelfClose(&'a str),
    Text(&'a str),
    Other(&'a str), // comment, PI, doctype, CDATA
}

const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
const RAW: &[&str] = &["script", "style", "pre", "textarea"];

fn xml_tokens(text: &str, html: bool) -> Result<Vec<XTok<'_>>, String> {
    let mut v = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let r = &text[i..];
        if !r.starts_with('<') {
            let e = r.find('<').unwrap_or(r.len());
            v.push(XTok::Text(&r[..e]));
            i += e;
            continue;
        }
        let (end_pat, is_other) = if r.starts_with("<!--") {
            ("-->", true)
        } else if r.starts_with("<![CDATA[") {
            ("]]>", true)
        } else if r.starts_with("<?") {
            ("?>", true)
        } else if r.starts_with("<!") {
            (">", true)
        } else {
            (">", false)
        };
        let e = if is_other {
            r.find(end_pat).map(|e| e + end_pat.len())
        } else {
            // '>' outside attribute quotes.
            let mut q: Option<u8> = None;
            r.bytes().enumerate().find_map(|(k, c)| {
                match q {
                    Some(qc) if c == qc => q = None,
                    Some(_) => {}
                    None if c == b'"' || c == b'\'' => q = Some(c),
                    None if c == b'>' => return Some(k + 1),
                    None => {}
                }
                None
            })
        };
        let Some(e) = e else {
            let (l, c) = crate::convert::line_col(text, i);
            return Err(format!("unterminated tag (line {l}, column {c})"));
        };
        let tag = &r[..e];
        if is_other {
            v.push(XTok::Other(tag));
        } else if let Some(n) = tag.strip_prefix("</") {
            let name = n.trim_end_matches('>').trim();
            v.push(XTok::Close(name, tag));
        } else {
            let name_end = tag[1..].find(|c: char| c.is_whitespace() || c == '>' || c == '/').map(|k| k + 1).unwrap_or(tag.len());
            let name = &tag[1..name_end];
            if tag.ends_with("/>") || (html && VOID.contains(&name.to_ascii_lowercase().as_str())) {
                v.push(XTok::SelfClose(tag));
            } else {
                v.push(XTok::Open(name, tag));
                if html && RAW.contains(&name.to_ascii_lowercase().as_str()) {
                    // Raw content up to the matching close tag.
                    let after = i + e;
                    let close = format!("</{name}");
                    let lower = text[after..].to_ascii_lowercase();
                    let ce = lower.find(&close.to_ascii_lowercase()).unwrap_or(text.len() - after);
                    v.push(XTok::Other(&text[after..after + ce]));
                    i = after + ce;
                    continue;
                }
            }
        }
        i += e;
    }
    Ok(v)
}

pub fn xml_format(text: &str, indent: &str, html: bool) -> Result<String, String> {
    if !html {
        crate::convert::xml::parse(text).map_err(|e| format!("XML error: {e}"))?;
    }
    let toks = xml_tokens(text, html)?;
    let mut out = String::new();
    let mut depth = 0usize;
    let pad = |d: usize| indent.repeat(d);
    let mut k = 0;
    while k < toks.len() {
        match &toks[k] {
            XTok::Open(name, tag) => {
                // <a>text</a> stays on one line.
                if let (Some(XTok::Text(t)), Some(XTok::Close(cn, ct))) = (toks.get(k + 1), toks.get(k + 2))
                    && cn == name
                    && !t.contains('\n')
                {
                    out.push_str(&format!("{}{tag}{}{ct}\n", pad(depth), t.trim()));
                    k += 3;
                    continue;
                }
                if let Some(XTok::Close(cn, ct)) = toks.get(k + 1)
                    && cn == name
                {
                    out.push_str(&format!("{}{tag}{ct}\n", pad(depth)));
                    k += 2;
                    continue;
                }
                out.push_str(&format!("{}{tag}\n", pad(depth)));
                depth += 1;
            }
            XTok::Close(_, tag) => {
                depth = depth.saturating_sub(1);
                out.push_str(&format!("{}{tag}\n", pad(depth)));
            }
            XTok::SelfClose(tag) => out.push_str(&format!("{}{tag}\n", pad(depth))),
            XTok::Other(t) => {
                if matches!(toks.get(k.wrapping_sub(1)), Some(XTok::Open(n, _)) if html && RAW.contains(&n.to_ascii_lowercase().as_str())) {
                    // Raw element content: keep verbatim.
                    let trimmed = t.trim_matches(['\r', '\n']);
                    if !trimmed.trim().is_empty() {
                        out.push_str(trimmed);
                        out.push('\n');
                    }
                } else {
                    out.push_str(&format!("{}{}\n", pad(depth), t.trim()));
                }
            }
            XTok::Text(t) => {
                for line in t.lines() {
                    let l = line.trim();
                    if !l.is_empty() {
                        out.push_str(&format!("{}{l}\n", pad(depth)));
                    }
                }
            }
        }
        k += 1;
    }
    Ok(out)
}

pub fn xml_minify(text: &str, html: bool) -> Result<String, String> {
    if !html {
        crate::convert::xml::parse(text).map_err(|e| format!("XML error: {e}"))?;
    }
    let toks = xml_tokens(text, html)?;
    let mut out = String::new();
    for t in &toks {
        match t {
            XTok::Open(_, s) | XTok::Close(_, s) | XTok::SelfClose(s) => out.push_str(s),
            XTok::Other(s) => {
                if !s.starts_with("<!--") {
                    out.push_str(s);
                }
            }
            XTok::Text(s) => {
                if !s.trim().is_empty() {
                    // Collapse whitespace runs.
                    let mut prev_ws = false;
                    for c in s.chars() {
                        if c.is_whitespace() {
                            if !prev_ws {
                                out.push(' ');
                            }
                            prev_ws = true;
                        } else {
                            out.push(c);
                            prev_ws = false;
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ indentation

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
