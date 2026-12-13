//! Formatters, the Markdown parser, pure application logic and settings editing.

use lightpad::app::logic::*;
use lightpad::app::work::FormatKind;
use lightpad::format::*;
use lightpad::markdown::{self, Align, Block, Run};
use lightpad::syntax::Lang;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn fmt(lang: Lang, text: &str, kind: FormatKind) -> Result<String, String> {
    format_text(lang, text, kind, "    ", &BTreeMap::new(), None, None)
}

// ------------------------------------------------------------------ format

#[test]
fn json_format_keeps_comments_strings_and_number_text() {
    let src = "/* head */{\"a\":\"x,{y}\" , // tail\n\"b\":[],\"c\":{},\"d\":[1.50,1e3,],}";
    let out = json_format(src, "  ").unwrap();
    assert_eq!(out, "/* head */\n{\n  \"a\": \"x,{y}\", // tail\n  \"b\": [],\n  \"c\": {},\n  \"d\": [\n    1.50,\n    1e3\n  ]\n}\n");
    assert_eq!(json_format(src, "").unwrap(), "{\"a\":\"x,{y}\",\"b\":[],\"c\":{},\"d\":[1.50,1e3]}");
    assert!(json_format("{\"a\": [1, }", "  ").is_err());
    assert!(json_format("{\"a\": \"unterminated}", "  ").is_err());
}

#[test]
fn xml_format_and_minify() {
    let out = xml_format("<?xml version=\"1.0\"?><a><!-- c --><b>t</b><c><d/></c></a>", "  ", false).unwrap();
    assert_eq!(out, "<?xml version=\"1.0\"?>\n<a>\n  <!-- c -->\n  <b>t</b>\n  <c>\n    <d/>\n  </c>\n</a>\n");
    // Minify drops comments and whitespace between elements.
    assert_eq!(xml_minify(&out, false).unwrap(), "<?xml version=\"1.0\"?><a><b>t</b><c><d/></c></a>");
    assert!(xml_format("<a><b></a>", "  ", false).is_err());
    // HTML: void elements need no closing tag; script content is kept as is.
    let out = xml_format("<div><br><img src=x><script>if (a<b) {}</script></div>", "  ", true).unwrap();
    assert_eq!(out, "<div>\n  <br>\n  <img src=x>\n  <script>\nif (a<b) {}\n  </script>\n</div>\n");
}

#[test]
fn reindent_brace_languages_ignores_strings_and_comments() {
    let src = "int f() {\n      // {\n  char *s = \"}\";\n if (x) {\ny();\n }\n}\n";
    assert_eq!(reindent_braces(Lang::C, src, "\t"), "int f() {\n\t// {\n\tchar *s = \"}\";\n\tif (x) {\n\t\ty();\n\t}\n}\n");
    let css = "a{\ncolor:red;\n}";
    assert_eq!(fmt(Lang::Css, css, FormatKind::Format).unwrap(), "a{\n    color:red;\n}");
}

#[test]
fn indent_structure_for_yaml_and_python() {
    // YAML follows the indentation given (the app gives two spaces unless the tab has its own).
    let y = "a:\n  b: 1\n  c:\n    - x\n";
    assert_eq!(fmt(Lang::Yaml, y, FormatKind::Format).unwrap(), "a:\n    b: 1\n    c:\n        - x\n");
    let py = "def f():\n  if x:\n    return 1\n  return 2\n";
    assert_eq!(fmt(Lang::Python, py, FormatKind::Reindent).unwrap(), "def f():\n    if x:\n        return 1\n    return 2\n");
}

#[test]
fn unsupported_combinations_explain_themselves() {
    assert!(fmt(Lang::Yaml, "a: 1", FormatKind::Minify).unwrap_err().contains("Minify"));
    assert!(fmt(Lang::Plain, "x", FormatKind::Minify).unwrap_err().contains("Minify"));
    assert!(fmt(Lang::Plain, "x", FormatKind::Reindent).unwrap_err().contains("Reindent"));
    let e = fmt(Lang::Python, "x", FormatKind::Format).unwrap_err();
    assert!(e.contains("\"formatters\"") && e.contains("python"), "{e}");
}

// With the testkit feature, external programs are answered by the test prompt queue.
#[test]
fn missing_external_formatter_is_reported() {
    let mut f = BTreeMap::new();
    f.insert("python".to_string(), "lightpad-no-such-formatter-xyz --flag".to_string());
    let e = format_text(Lang::Python, "x", FormatKind::Format, "    ", &f, None, None).unwrap_err();
    assert!(e.contains("lightpad-no-such-formatter-xyz"), "{e}");
}

// ------------------------------------------------------------------ markdown

fn runs_text(r: &[Run]) -> String {
    markdown::plain(r)
}

#[test]
fn markdown_blocks() {
    let src = "# One\n\nSetext\n======\n\npara line\ncontinued\n\n> quote\n> more\n\n---\n\n```rust\nfn x() {}\n```\n\n    indented\n\n1. a\n2. b\n   - nested\n   - [ ] todo\n   - [x] done\n\n| h1 | h2 | h3 |\n|:---|:--:|---:|\n| a | b | c |\n";
    let nodes = markdown::parse(src);
    let kinds: Vec<&Block> = nodes.iter().map(|n| &n.block).collect();
    assert!(matches!(kinds[0], Block::Heading(1, r) if runs_text(r) == "One"));
    assert!(matches!(kinds[1], Block::Heading(1, r) if runs_text(r) == "Setext"));
    assert!(matches!(kinds[2], Block::Para(r) if runs_text(r) == "para line continued"));
    assert!(matches!(kinds[3], Block::Quote(q) if q.len() == 1));
    assert!(matches!(kinds[4], Block::Rule));
    assert!(matches!(kinds[5], Block::Code { lang, text } if lang == "rust" && text == "fn x() {}"));
    assert!(matches!(kinds[6], Block::Code { text, .. } if text == "indented"));
    let Block::List { ordered: true, start: 1, items } = kinds[7] else { panic!("{:?}", kinds[7]) };
    assert_eq!(items.len(), 2);
    let Block::List { items: sub, .. } = &items[1].blocks[1].block else { panic!() };
    assert_eq!(sub[0].task, None);
    assert_eq!(sub[1].task, Some(false));
    assert_eq!(sub[2].task, Some(true));
    let Block::Table { header, align, rows } = kinds[8] else { panic!() };
    assert_eq!(header.len(), 3);
    assert_eq!(align, &vec![Align::Left, Align::Center, Align::Right]);
    assert_eq!(rows.len(), 1);
    // Source lines are recorded for scroll sync.
    assert_eq!(nodes[0].line, 0);
    assert_eq!(nodes[1].line, 2);
}

#[test]
fn markdown_inline() {
    let r = markdown::inline("a **b** *c* `d*e` ~~f~~ [g](http://x) ![img](y.png) <http://auto> https://bare.example \\*not\\*");
    let find = |t: &str| r.iter().find(|x| x.text == t).unwrap_or_else(|| panic!("{t} in {r:?}")).clone();
    assert!(find("b").bold);
    assert!(find("c").italic);
    assert!(find("d*e").code);
    assert!(find("f").strike);
    assert_eq!(find("g").link.as_deref(), Some("http://x"));
    assert_eq!(find("http://auto").link.as_deref(), Some("http://auto"));
    assert_eq!(find("https://bare.example").link.as_deref(), Some("https://bare.example"));
    let all = markdown::plain(&r);
    assert!(all.contains("img"));
    assert!(all.ends_with("*not*"), "{all}");
    // Unclosed markers are literal.
    assert_eq!(markdown::plain(&markdown::inline("**open and `tick")), "**open and `tick");
}

#[test]
fn markdown_never_panics_on_odd_input() {
    for s in ["", "#", "```", ">", "- ", "1.", "|", "| a |\n|", "***", "[x](", "<", "\t-\t[ ]", "\r\n\r\n", "😀 **😀**"] {
        let _ = markdown::parse(s);
    }
}

// ------------------------------------------------------------------ logic

#[test]
fn args_parsing() {
    let cwd = Path::new("C:\\work");
    let a = parse_args(&["a.txt".into(), "D:\\b.txt".into(), "--new-instance".into(), "--".into(), "--weird".into()], cwd);
    assert_eq!(a.files, vec![PathBuf::from("C:\\work\\a.txt"), PathBuf::from("D:\\b.txt"), PathBuf::from("C:\\work\\--weird")]);
    assert!(a.new_instance);
    let a = parse_args(&["--bench-startup".into(), "out.json".into()], cwd);
    assert_eq!(a.bench_startup, Some(PathBuf::from("C:\\work\\out.json")));
    assert!(a.new_instance);
    let a = parse_args(&["--bench-interaction".into()], cwd);
    assert_eq!(a.errors.len(), 1);
    let a = parse_args(&["--dump-session".into(), "s.json".into(), "--nope".into()], cwd);
    assert!(a.dump_session.is_some());
    assert_eq!(a.errors, vec!["Unknown option --nope"]);
}

#[test]
fn path_encoding_round_trips() {
    let p = vec![PathBuf::from("C:\\a b\\ü.txt"), PathBuf::from("D:\\x")];
    assert_eq!(decode_paths(&encode_paths(&p)), p);
    assert!(decode_paths(&[]).is_empty());
}

#[test]
fn tab_layout_shrinks_scrolls_and_hits() {
    let (slots, scroll) = layout_tabs(&[50.0, 80.0, 300.0], 1000.0, 0, 0.0);
    assert_eq!(slots.len(), 3);
    assert_eq!(scroll, 0.0);
    assert!(slots.iter().all(|s| s.w >= TAB_MIN_W && s.w <= TAB_MAX_W));
    assert_eq!(slots[2].w, TAB_MAX_W);
    // Not enough room: tabs shrink to the minimum, then the strip scrolls to the active tab.
    let widths = vec![100.0; 30];
    let (slots, scroll) = layout_tabs(&widths, 640.0, 29, 0.0);
    assert!(slots.iter().all(|s| s.w == TAB_MIN_W));
    assert!(scroll > 0.0);
    let last = slots[29];
    assert!(last.x + last.w - scroll <= 640.0 + 0.01);
    let (slots, _) = layout_tabs(&[100.0, 100.0], 1000.0, 0, 0.0);
    assert_eq!(tab_at(&slots, slots[1].x + 1.0), Some(1));
    assert_eq!(tab_at(&slots, -5.0), None);
    assert_eq!(drop_index(&slots, 0, slots[1].x + slots[1].w - 1.0), 1);
    assert_eq!(drop_index(&slots, 1, 0.0), 0);
}

#[test]
fn status_items_and_title() {
    let info = StatusInfo {
        line: 9,
        col: 0,
        sel_chars: 12,
        sel_lines: 2,
        carets: 1,
        total_chars: 1234567,
        indent: (true, 4),
        encoding: "UTF-8",
        line_ending: "CRLF",
        language: "Rust",
        wrap: false,
        modified: true,
        message: "",
    };
    let items = status_items(&info);
    let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
    assert_eq!(texts, vec!["", "Ln 10, Col 1", "Sel 12 (2 lines)", "1,234,567 chars", "Spaces: 4", "UTF-8", "CRLF", "Rust", "No Wrap", "Modified"]);
    let items = status_items(&StatusInfo { carets: 3, ..info });
    assert_eq!(items[2].text, "3 carets");
    let items = status_items(&StatusInfo { indent: (false, 8), ..info });
    assert_eq!(items[4].text, "Tab Size: 8");
    assert_eq!(group_thousands(999), "999");
    assert_eq!(group_thousands(1000), "1,000");
    assert_eq!(window_title("a.txt", Some(Path::new("C:\\d\\a.txt")), true), "● a.txt - C:\\d - Lightpad");
    assert_eq!(window_title("Untitled 1", None, false), "Untitled 1 - Lightpad");
}

#[test]
fn goto_parsing() {
    assert_eq!(parse_goto("10"), Some((9, None)));
    assert_eq!(parse_goto(" 3:4 "), Some((2, Some(3))));
    assert_eq!(parse_goto("3,1"), Some((2, Some(0))));
    assert_eq!(parse_goto("0"), Some((0, None)));
    assert_eq!(parse_goto("3:"), Some((2, None)));
    assert_eq!(parse_goto("x"), None);
    assert_eq!(parse_goto("1:y"), None);
}

#[test]
fn format_ranges_and_line_changes() {
    // Lines: "ab\n" (0..3), "cd\n" (3..6), "ef" (6..8)
    let starts = [0usize, 3, 6];
    let ls = |l: usize| starts[l];
    let lo = |c: usize| {
        if c >= 6 {
            2
        } else if c >= 3 {
            1
        } else {
            0
        }
    };
    let fe = |l: usize| if l == 2 { 8 } else { starts[l + 1] };
    assert_eq!(format_range(None, &ls, &lo, 8, &fe), (0, 8));
    assert_eq!(format_range(Some((4, 4)), &ls, &lo, 8, &fe), (0, 8));
    assert_eq!(format_range(Some((4, 6)), &ls, &lo, 8, &fe), (3, 6));
    assert_eq!(format_range(Some((1, 7)), &ls, &lo, 8, &fe), (0, 8));
    let old = ["a", "b", "c", "d"];
    let new = ["a", "B", "B2", "d"];
    assert_eq!(changed_lines(&old, &new), Some((1, 3, &new[1..3])));
    assert_eq!(changed_lines(&old, &old), None);
    assert_eq!(remap_caret(0, 5, 1, 3, 2), (0, 5));
    assert_eq!(remap_caret(3, 1, 1, 3, 4), (5, 1));
    assert_eq!(remap_caret(2, 1, 1, 3, 1), (1, 1));
}

#[test]
fn misc_helpers() {
    assert_eq!(datetime_text((2026, 1, 2, 3, 4, 5)), "2026-01-02 03:04:05");
    assert_eq!(next_untitled(&[1, 2, 4]), 3);
    assert_eq!(next_untitled(&[]), 1);
    assert_eq!(split_command(r#"black -q "my file.py"  -"#), vec!["black", "-q", "my file.py", "-"]);
    assert_eq!(split_command(r#"x """#), vec!["x", ""]);
    assert!(split_command("   ").is_empty());
}

// ------------------------------------------------------------------ settings editing

#[test]
fn set_key_keeps_comments_and_formatting() {
    use lightpad::config::set_key;
    use serde_json::json;
    let src = "{\n  // Theme\n  \"theme\": \"light\", // trailing\n  \"tab_width\": 4,\n  \"nested\": { \"a\": [1, 2] }\n}\n";
    let out = set_key(src, "theme", &json!("dark"));
    assert_eq!(out, src.replace("\"light\"", "\"dark\""));
    let out = set_key(src, "nested", &json!(5));
    assert_eq!(out, src.replace("{ \"a\": [1, 2] }", "5"));
    let out = set_key(src, "markdown_preview_width", &json!(0.6));
    assert!(out.contains("\"markdown_preview_width\": 0.6"), "{out}");
    assert!(out.contains("// Theme") && out.contains("// trailing"));
    let v: serde_json::Value = serde_json::from_str(&lightpad::config::strip_json_comments(&out)).unwrap();
    assert_eq!(v["markdown_preview_width"], json!(0.6));
    assert_eq!(v["tab_width"], json!(4));
    // An empty or broken file becomes a valid one.
    let out = set_key("", "theme", &json!("dark"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&out).unwrap()["theme"], json!("dark"));
    let out = set_key("{}", "theme", &json!("dark"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&out).unwrap()["theme"], json!("dark"));
    // Keys inside strings or nested objects are not top-level matches.
    let src = "{ \"x\": \"\\\"theme\\\": 1\", \"o\": { \"theme\": 1 } }";
    let out = set_key(src, "theme", &json!(2));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["theme"], json!(2));
    assert_eq!(v["o"]["theme"], json!(1));
    assert_eq!(v["x"], json!("\"theme\": 1"));
}

#[test]
fn instance_key_depends_only_on_the_data_folder() {
    use lightpad::app::logic::instance_key;
    use std::path::Path;
    let a = instance_key(Path::new(r"C:\Users\x\AppData\Roaming\Lightpad"));
    assert_eq!(a, instance_key(Path::new(r"c:\users\X\appdata\roaming\lightpad\")));
    assert_eq!(a, instance_key(Path::new("C:/Users/x/AppData/Roaming/Lightpad")));
    assert_ne!(a, instance_key(Path::new(r"D:\Portable\data")));
    assert_ne!(instance_key(Path::new("")), 0);
}

#[test]
fn args_skip_empty_and_tabs_scroll_back_to_the_active_one() {
    use lightpad::app::logic::{layout_tabs, parse_args};
    let a = parse_args(&["".to_string(), "x.txt".to_string()], std::path::Path::new(r"C:\w"));
    assert_eq!(a.files.len(), 1);
    // Active tab left of the scrolled view: the view scrolls back to it.
    let widths = vec![150.0f32; 20];
    let (_, scroll) = layout_tabs(&widths, 600.0, 1, 2000.0);
    assert!(scroll <= 150.0 + 0.01, "{scroll}");
}

#[test]
fn indentation_is_detected_from_the_text() {
    let d = |t: &str| detect_indent(t.lines(), 4);
    assert_eq!(d(""), None);
    assert_eq!(d("a\nb\n\n   \n"), None);
    assert_eq!(d("{\n  a: {\n    b\n  }\n}"), Some((true, 2)));
    assert_eq!(d("fn f() {\n    if x {\n        y\n    }\n}"), Some((true, 4)));
    assert_eq!(d("a\n   b\n      c\n"), Some((true, 3)));
    // Tabs win when most indented lines start with one; the size stays the given one.
    assert_eq!(d("a\n\tb\n\t\tc\n  d\n"), Some((false, 4)));
    // The most common step wins, ties go to the larger one; one-space steps only when nothing
    // else is found.
    assert_eq!(d("a\n  b\n    c\n        d\n"), Some((true, 2)));
    assert_eq!(d("a\n  b\n      c\n"), Some((true, 4)));
    assert_eq!(d("a\n b\n"), Some((true, 1)));
    // Steps over 8 (aligned continuation lines) are ignored.
    assert_eq!(d("a\n            b\n"), Some((true, 4)));
}

#[test]
fn yaml_follows_space_indentation_but_never_uses_tabs() {
    let f = |indent: &str| format_text(Lang::Yaml, "a:\n b:\n  c: 1\n", FormatKind::Format, indent, &BTreeMap::new(), None, None).unwrap();
    assert_eq!(f("    "), "a:\n    b:\n        c: 1\n");
    assert_eq!(f("  "), "a:\n  b:\n    c: 1\n");
    assert_eq!(f("\t"), "a:\n  b:\n    c: 1\n");
}
