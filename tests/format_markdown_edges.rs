//! Edge cases of the formatters and the Markdown parser.

use lightpad::app::work::FormatKind;
use lightpad::format::*;
use lightpad::markdown::{self, Block};
use lightpad::syntax::Lang;
use std::collections::BTreeMap;

fn fmt(lang: Lang, text: &str, kind: FormatKind) -> Result<String, String> {
    format_text(lang, text, kind, "  ", &BTreeMap::new(), None, None)
}

#[test]
fn json_comments_and_escapes() {
    let out = fmt(Lang::Json, "{\"a\": \"x\\\"y\" /* note */, \"b\": 2}", FormatKind::Format).unwrap();
    assert_eq!(out, "{\n  \"a\": \"x\\\"y\" /* note */,\n  \"b\": 2\n}\n");
}

#[test]
fn xml_formatting_details() {
    let x = "<?xml version=\"1.0\"?><!DOCTYPE a><a><![CDATA[x<y]]><b></b><c>one\n  two</c></a>";
    let out = fmt(Lang::Xml, x, FormatKind::Format).unwrap();
    assert_eq!(out, "<?xml version=\"1.0\"?>\n<!DOCTYPE a>\n<a>\n  <![CDATA[x<y]]>\n  <b></b>\n  <c>\n    one\n    two\n  </c>\n</a>\n");
    // Raw HTML elements with only whitespace inside stay empty.
    let out = fmt(Lang::Html, "<script>\n\n</script>", FormatKind::Format).unwrap();
    assert_eq!(out, "<script>\n</script>\n");
    assert!(fmt(Lang::Html, "<p class=\"x", FormatKind::Format).unwrap_err().contains("unterminated tag"));
    // Minify collapses whitespace runs in text and checks XML first.
    assert_eq!(fmt(Lang::Xml, "<a>\n  x   y\n</a>", FormatKind::Minify).unwrap(), "<a> x y </a>");
    assert!(fmt(Lang::Xml, "<a>", FormatKind::Minify).unwrap_err().starts_with("XML error"));
}

#[test]
fn indent_structure_blocks_and_strings() {
    let y = "a: |\n      one\n        two\n\nb: 1";
    assert_eq!(fmt(Lang::Yaml, y, FormatKind::Format).unwrap(), "a: |\n  one\n    two\n\nb: 1");
    let py = "def f():\n  s = \"\"\"\n text\n  \"\"\"\n  return s\n";
    assert_eq!(fmt(Lang::Python, py, FormatKind::Reindent).unwrap(), "def f():\n  s = \"\"\"\n text\n  \"\"\"\n  return s\n");
    let py = "def f():\n    s = '''\n    text\n    '''\n    return s\n";
    assert_eq!(fmt(Lang::Python, py, FormatKind::Reindent).unwrap(), "def f():\n  s = '''\n    text\n    '''\n  return s\n");
}

#[test]
fn preprocessor_lines_keep_their_place() {
    let c = "int f() {\n#ifdef X\nreturn 1;\n#endif\n}\n";
    assert_eq!(fmt(Lang::C, c, FormatKind::Format).unwrap(), "int f() {\n#ifdef X\n  return 1;\n#endif\n}\n");
}

#[cfg(feature = "testkit")]
#[test]
fn external_formatters_by_path() {
    use lightpad::testkit::{self, Prompt};
    testkit::reset();
    let mut f = BTreeMap::new();
    f.insert("python".to_string(), r"C:\tools\fmt.exe --x {file}".to_string());
    testkit::expect(Prompt::Process(Ok("done".into())));
    assert_eq!(format_text(Lang::Python, "x", FormatKind::Format, "  ", &f, None, Some("a.py")).unwrap(), "done");
    // A program found on PATH.
    f.insert("python".to_string(), "cmd /c".to_string());
    testkit::expect(Prompt::Process(Ok("ok".into())));
    assert_eq!(format_text(Lang::Python, "x", FormatKind::Format, "  ", &f, None, None).unwrap(), "ok");
    let p = testkit::processes();
    assert_eq!(p[0].0, r"C:\tools\fmt.exe");
    assert_eq!(p[0].1, vec!["--x".to_string(), "a.py".to_string()]);
    assert!(p[1].0.to_ascii_lowercase().ends_with("cmd.exe"), "{:?}", p[1]);
    testkit::reset();
}

#[test]
fn markdown_block_edges() {
    let plain = |b: &Block| match b {
        Block::Para(r) | Block::Heading(_, r) => markdown::plain(r),
        other => format!("{other:?}"),
    };
    // Lines that only look like block starts stay in the paragraph.
    let src = "para\n    # not\n    ***\n``x\n``` a`b\n#x\n-x\n1x\n1.x\n                                        - deep";
    let n = markdown::parse(src);
    assert_eq!(n.len(), 1, "{n:?}");
    // Setext level 2, a lone list marker, lazy continuations, a marker change.
    let n = markdown::parse("Title\n---\n\n> q\nlazy\n# h\n\n- a\nlazy\n* b\n\n-\n");
    assert!(matches!(&n[0].block, Block::Heading(2, r) if markdown::plain(r) == "Title"));
    let Block::Quote(q) = &n[1].block else { panic!("{n:?}") };
    assert_eq!(plain(&q[0].block), "q lazy");
    assert!(matches!(&n[2].block, Block::Heading(1, _)));
    let Block::List { items, .. } = &n[3].block else { panic!("{n:?}") };
    assert_eq!(items.len(), 1);
    assert_eq!(plain(&items[0].blocks[0].block), "a lazy");
    assert!(matches!(&n[4].block, Block::List { .. }));
    // Tables: a bad delimiter row, a column count mismatch, escaped pipes and code cells.
    let n = markdown::parse("| a | b |\n|---|x|\n\n| a | b |\n|---|\n\n| a | b |\n|---|---|\n| x \\| y | `p|q` |\n");
    assert!(matches!(&n[0].block, Block::Para(_)));
    assert!(matches!(&n[1].block, Block::Para(_)));
    let Block::Table { rows, .. } = &n[2].block else { panic!("{n:?}") };
    assert_eq!(markdown::plain(&rows[0][0]), "x | y");
    assert_eq!(markdown::plain(&rows[0][1]), "p|q");
    // Pathological nesting falls back to plain text.
    let n = markdown::parse(&format!("{}x", "> ".repeat(80)));
    assert_eq!(n.len(), 1);
}

#[test]
fn markdown_inline_edges() {
    let r = markdown::inline("*a \\* b* *c `d*` e* *f **g** h*");
    assert_eq!(markdown::plain(&r), "a * b c d* e f g h");
    assert!(r.iter().all(|x| x.italic || x.text == " "), "{r:?}");
    assert!(r.iter().any(|x| x.text == "g" && x.bold && x.italic), "{r:?}");
    let r = markdown::inline("line\\\nnext ` a ` ~x~ snake_case_name _a_b Hi! <foo> hard  \nbreak");
    assert_eq!(markdown::plain(&r), "line\nnext a ~x~ snake_case_name _a_b Hi! <foo> hard\nbreak");
    let r = markdown::inline("[open [a\\]b](u) [a] b [p](u(1)) [x](u");
    assert_eq!(r.iter().find(|x| x.text == "a]b").unwrap().link.as_deref(), Some("u"));
    assert_eq!(r.iter().find(|x| x.text == "p").unwrap().link.as_deref(), Some("u(1)"));
    // Deeply nested links stop parsing markup.
    let deep = format!("{}x{}", "[".repeat(20), "](u)".repeat(20));
    assert!(markdown::plain(&markdown::inline(&deep)).contains('x'));
}
