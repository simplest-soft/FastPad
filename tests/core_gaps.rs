//! Rare paths of the core modules (kept together so coverage gaps are easy to find).

use lightpad::app::logic::layout_tabs;
use lightpad::config::set_key;
use lightpad::convert::{Value, json, toml, xml, yaml};
use lightpad::diff::{DiffOptions, char_diff};
use lightpad::document::Document;
use lightpad::editor::movement::Motion;
use lightpad::editor::{Editor, Selection};
use lightpad::encoding::{Encoding, LineEnding};

#[test]
fn tab_layout_with_an_active_index_past_the_end() {
    let (slots, scroll) = layout_tabs(&[100.0, 100.0], 1000.0, 99, 0.0);
    assert_eq!(slots.len(), 2);
    assert_eq!(scroll, 0.0);
}

#[test]
fn set_key_ignores_values_equal_to_the_key_name() {
    let t = r#"{"a": "theme", "theme": "dark"}"#;
    assert_eq!(set_key(t, "theme", &serde_json::json!("light")), r#"{"a": "theme", "theme": "light"}"#);
}

#[test]
fn rare_converter_paths() {
    let v = yaml::parse("a: !!str \"x\"\nb: 'x''y'").unwrap();
    assert_eq!(v, Value::Obj(vec![("a".into(), Value::Str("x".into())), ("b".into(), Value::Str("x'y".into()))]));
    assert!(toml::parse("a = {b = 1, b.c = 2}").unwrap_err().contains("not a table"));
    assert!(toml::parse("a = 1\n[[a.b]]").unwrap_err().contains("not a table"));
    assert!(xml::parse("<a x=\"&bogus;\"/>").is_err());
    assert_eq!(lightpad::convert::normalize_number("-0x00").as_deref(), Some("0"));
    assert_eq!(lightpad::convert::normalize_number("-0b101").as_deref(), Some("-5"));
    let deep = "{\"a\":".repeat(600);
    assert!(json::parse(&deep).unwrap_err().contains("too deep"));
    assert!(json::parse(r#""\u12""#).unwrap_err().contains("\\u escape"));
    assert!(json::parse(r#""\uZZZZ""#).unwrap_err().contains("\\u escape"));
}

#[test]
fn char_diff_ignoring_whitespace_on_both_sides() {
    let o = DiffOptions { ignore_whitespace: true, ignore_case: false };
    let (ra, rb) = char_diff("a b c", "a  x c", o);
    assert!(!ra.is_empty() && !rb.is_empty(), "{ra:?} {rb:?}");
    assert_eq!(rb, std::iter::once(2..4).collect::<Vec<_>>());
}

#[test]
fn title_of_a_path_without_a_file_name() {
    let mut d = Document::new_untitled(1, 1, Encoding::Utf8, LineEnding::CrLf);
    d.path = Some(std::path::PathBuf::from(r"C:\"));
    assert_eq!(d.title(), r"C:\");
}

#[test]
fn editor_multi_caret_motions_and_paste() {
    let mut e = Editor::from_text("one two\nthree four\nfive six");
    e.set_selections(vec![Selection::caret(7), Selection::caret(18)]);
    e.move_carets(Motion::WordLeft, false);
    assert_eq!(e.selections(), &[Selection::caret(4), Selection::caret(14)]);
    // Vertical moves of several carets: missing goal columns come from the carets.
    e.move_vertical(1, false, &[2]);
    assert_eq!(e.selections().len(), 2);
    assert_eq!(e.line_of(e.selections()[0].head), 1);
    // Whole-line paste with two carets on one line inserts the line once.
    let mut e = Editor::from_text("ab\ncd");
    e.set_selections(vec![Selection::caret(0), Selection::caret(1)]);
    e.paste("x\n", true);
    assert_eq!(e.text(), "x\nab\ncd");
}

#[test]
fn encoding_rare_paths() {
    use lightpad::encoding::{decode, detect_line_ending, first_unencodable};
    use ropey::Rope;
    assert_eq!((LineEnding::Cr.as_str(), LineEnding::Cr.name()), ("\r", "CR"));
    assert_eq!(LineEnding::parse("Mac"), Some(LineEnding::Cr));
    // Detection stops counting after 20,000 line breaks.
    let mut many = "a\n".repeat(30_000);
    many.push_str(&"b\r".repeat(40_000));
    assert_eq!(detect_line_ending(&Rope::from_str(&many)), Some(LineEnding::Lf));
    // UTF-16: a high surrogate followed by another, and one left at the end.
    let units: [u16; 4] = [0xD800, 0xD801, 0xDC00, 0xD800];
    let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
    assert_eq!(decode(&bytes, Encoding::Utf16Le).unwrap().to_string(), "\u{FFFD}\u{10400}\u{FFFD}");
    // Long ASCII runs are skipped a chunk at a time.
    let mut t = "a".repeat(5000);
    t.push('Ω');
    assert_eq!(first_unencodable(&Rope::from_str(&t), Encoding::Windows1252), Some((5000, 'Ω')));
}

#[test]
fn whitespace_only_xml_element_and_lone_cr_line_ending() {
    assert_eq!(xml::parse("<a> </a>").unwrap(), Value::Obj(vec![("a".into(), Value::Str(String::new()))]));
    assert_eq!(Editor::from_text("a\rb").first_line_ending(), Some("\r"));
}

#[test]
fn formatter_rare_paths() {
    use lightpad::format::{json_format, xml_format, xml_minify};
    // A comment on its own line after other output starts a new line.
    let j = json_format("{\"a\": 1,\n// note\n\"b\": 2}", "  ").unwrap();
    assert!(j.contains("\n  // note\n"), "{j}");
    // Text between elements keeps one line per non-empty source line.
    let x = xml_format("<a>\n  hello\n\n  world\n<b/></a>", "  ", false).unwrap();
    assert!(x.contains("  hello\n  world\n"), "{x}");
    assert!(xml_minify("<a>", false).unwrap_err().starts_with("XML error"));
    assert!(xml_minify("<p><b", true).unwrap_err().contains("unterminated tag"));
}

#[test]
fn non_text_columns_read_as_empty_strings() {
    use lightpad::storage::sqlite::Col;
    assert_eq!(Col::Int(1).as_str(), "");
    assert_eq!(Col::Text("x".into()).as_str(), "x");
}

#[test]
fn markdown_bare_url_inside_a_sentence() {
    use lightpad::syntax::{Lang, Tok, lex_line};
    let line = "see https://example.com now";
    let mut spans = Vec::new();
    lex_line(Lang::Markdown, line, 0, &mut spans);
    let link: Vec<&str> = spans.iter().filter(|s| s.tok == Tok::Link).map(|s| &line[s.start as usize..s.end as usize]).collect();
    assert_eq!(link, ["https://example.com"]);
}
