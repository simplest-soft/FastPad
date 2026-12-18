//! Formatting JSON, XML and braces, selections and external formatters.

use super::*;

#[test]
fn format_and_minify_json_keeps_comments_and_order() {
    let t = TestApp::new();
    t.set_text("{\"b\":1,\"a\":[1,2.50,{\"x\":null}], // note\n\"c\":true}");
    set_lang(&t, Lang::Json);
    t.key("Shift+Alt+F");
    t.wait_work(10);
    assert_eq!(t.text(), "{\n    \"b\": 1,\n    \"a\": [\n        1,\n        2.50,\n        {\n            \"x\": null\n        }\n    ], // note\n    \"c\": true\n}");
    t.key("Ctrl+Z");
    assert!(t.text().starts_with("{\"b\":1"));
    t.exec(Command::Minify);
    t.wait_work(10);
    assert_eq!(t.text(), "{\"b\":1,\"a\":[1,2.50,{\"x\":null}],\"c\":true}");
}

#[test]
fn format_reports_json_errors_with_position() {
    let t = TestApp::new();
    t.set_text("{\"a\": }");
    set_lang(&t, Lang::Json);
    t.exec(Command::FormatDocument);
    t.wait_work(10);
    let msgs = testkit::take_messages().join("\n");
    assert!(msgs.contains("line 1"), "{msgs}");
    assert_eq!(t.text(), "{\"a\": }");
}

#[test]
fn format_xml_and_reindent_braces() {
    let t = TestApp::new();
    t.set_text("<a><b x=\"1\">text</b><c/></a>");
    set_lang(&t, Lang::Xml);
    t.exec(Command::FormatDocument);
    t.wait_work(10);
    // A single-line input has no line ending of its own: the document default (CRLF) is used.
    assert_eq!(t.text(), "<a>\r\n    <b x=\"1\">text</b>\r\n    <c/>\r\n</a>");
    t.exec(Command::NewTab);
    t.set_text("fn main() {\nlet x = \"{\";\n        if x {\n}\n}");
    set_lang(&t, Lang::Rust);
    t.exec(Command::Reindent);
    t.wait_work(10);
    assert_eq!(t.text(), "fn main() {\n    let x = \"{\";\n    if x {\n    }\n}");
}

#[test]
fn format_only_the_selected_lines() {
    let t = TestApp::new();
    t.set_text("keep   \n{\"a\":1}\nkeep");
    set_lang(&t, Lang::Json);
    t.with(|a| {
        use lightpad::editor::Selection;
        a.doc_mut().editor.set_selections(vec![Selection::new(8, 15)]);
    });
    t.exec(Command::FormatDocument);
    t.wait_work(10);
    assert_eq!(t.text(), "keep   \n{\n    \"a\": 1\n}\nkeep");
}

#[test]
fn external_formatter_runs_through_settings() {
    let t = TestApp::with_settings(Some(r#"{ "formatters": { "python": "black -q -" } }"#));
    t.set_text("x=1\n");
    set_lang(&t, Lang::Python);
    testkit::expect(Prompt::Process(Ok("x = 1\n".into())));
    t.exec(Command::FormatDocument);
    t.wait_work(10);
    assert_eq!(t.text(), "x = 1\n");
    let p = testkit::processes();
    assert_eq!(p[0].0, "black");
    assert_eq!(p[0].1, vec!["-q", "-"]);
    assert_eq!(p[0].2, "x=1\n");
}
