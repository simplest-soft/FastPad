//! UI tests: compare, format, convert, Markdown preview, Explorer menu, menus, misc commands.

use lightpad::app::input::Button;
use lightpad::diff::HunkKind;
use lightpad::platform::Answer;
use lightpad::shortcuts::Command;
use lightpad::syntax::Lang;
use lightpad::testkit::{self, Prompt, TestApp};

fn set_lang(t: &TestApp, l: Lang) {
    t.with(|a| a.set_language(Some(l)));
}

#[test]
fn compare_two_tabs_side_by_side() {
    let t = TestApp::new();
    t.set_text("one\ntwo\nthree\nfour");
    t.exec(Command::NewTab);
    t.set_text("one\n2\nthree\nfour\nfive");
    t.with(|a| a.activate(0));
    testkit::expect(Prompt::Popup("Compare with Untitled 2".into()));
    t.key("Ctrl+D");
    t.wait_work(10);
    t.with(|a| {
        let c = a.compare.as_ref().expect("compare view");
        assert_eq!(c.diffs.len(), 2);
        let kinds: Vec<HunkKind> = c.rows.iter().map(|r| r.kind).collect();
        assert!(kinds.contains(&HunkKind::Modified));
        assert!(kinds.contains(&HunkKind::Added));
        a.render();
    });
    t.key("F8");
    t.with(|a| assert_eq!(a.compare.as_ref().unwrap().current, Some(1)));
    // Edit the source, refresh with F5.
    t.with(|a| {
        a.activate(1);
        a.doc_mut().editor.replace_all_undoable("one\ntwo\nthree\nfour");
        a.after_edit();
    });
    t.key("F5");
    t.wait_work(10);
    t.with(|a| assert!(a.compare.as_ref().unwrap().diffs.is_empty()));
    t.key("Escape");
    t.with(|a| assert!(a.compare.is_none()));
}

#[test]
fn compare_with_file_and_ignore_options() {
    let t = TestApp::new();
    let f = t.dir.join("other.txt");
    std::fs::write(&f, "Hello  World\nsame").unwrap();
    t.set_text("hello world\nsame");
    testkit::expect(Prompt::Popup("Compare with File...".into()));
    testkit::expect(Prompt::Open(vec![f]));
    t.exec(Command::Compare);
    t.wait_work(10);
    t.with(|a| assert_eq!(a.compare.as_ref().unwrap().diffs.len(), 1));
    t.exec(Command::CompareIgnoreCase);
    t.wait_work(10);
    t.exec(Command::CompareIgnoreWs);
    t.wait_work(10);
    t.with(|a| {
        let c = a.compare.as_ref().unwrap();
        assert!(c.opts.ignore_case && c.opts.ignore_whitespace);
        assert!(c.diffs.is_empty());
    });
}

#[test]
fn compare_two_selections() {
    let t = TestApp::new();
    t.set_text("alpha beta\nalpha gamma");
    t.with(|a| {
        use lightpad::editor::Selection;
        a.doc_mut().editor.set_selections(vec![Selection::new(0, 10), Selection::new(11, 22)]);
    });
    testkit::expect(Prompt::Popup("Compare the Two Selections".into()));
    t.exec(Command::Compare);
    t.wait_work(10);
    t.with(|a| {
        let c = a.compare.as_mut().unwrap();
        assert_eq!(c.rows.len(), 1);
        assert_eq!(c.rows[0].kind, HunkKind::Modified);
        let (l, r) = c.char_ranges(0);
        assert!(!l.is_empty() && !r.is_empty());
    });
}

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

#[test]
fn convert_json_to_yaml_and_csv_opens_new_tabs() {
    let t = TestApp::new();
    t.set_text(r#"[{"name": "Ann", "id": "007", "active": true}, {"name": "Bo", "id": 2, "active": false}]"#);
    set_lang(&t, Lang::Json);
    t.exec(Command::ConvertYaml);
    t.wait_work(10);
    assert_eq!(t.tab_count(), 2);
    assert_eq!(t.text(), "- name: Ann\n  id: \"007\"\n  active: true\n- name: Bo\n  id: 2\n  active: false\n");
    t.with(|a| assert_eq!(a.current_lang(), Lang::Yaml));
    t.exec(Command::ConvertCsv);
    t.wait_work(10);
    assert_eq!(t.text(), "name,id,active\nAnn,007,true\nBo,2,false\n");
    t.exec(Command::ConvertToml);
    t.wait_work(10);
    assert!(t.text().contains("[[items]]"), "{}", t.text());
}

#[test]
fn convert_reports_parse_errors() {
    let t = TestApp::new();
    t.set_text("{ broken");
    set_lang(&t, Lang::Json);
    t.exec(Command::ConvertYaml);
    t.wait_work(10);
    assert_eq!(t.tab_count(), 1);
    assert!(testkit::take_messages().join("").contains("JSON error"));
}

#[test]
fn markdown_preview_renders_and_opens_links() {
    let t = TestApp::new();
    t.set_text("# Title\n\nSome **bold** text and a [link](https://example.com).\n\n- item\n- [x] done\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n\n```\ncode\n```\n");
    set_lang(&t, Lang::Markdown);
    t.key("Ctrl+Shift+M");
    t.with(|a| {
        assert!(a.preview_visible());
        a.render();
        assert!(a.geom.preview.is_some());
        assert!(a.preview.items.len() > 5);
        assert_eq!(a.preview.links.len(), 1);
        // Click the link.
        let p = a.geom.preview.unwrap();
        let (r, url) = a.preview.links[0].clone();
        assert_eq!(url, "https://example.com");
        let (x, y) = (p.l + (r.l + r.r) / 2.0, p.t + (r.t + r.b) / 2.0 - a.preview.scroll);
        a.on_mouse_move(x, y);
        assert_eq!(a.preview.hover_link, Some(0));
        a.on_mouse_down(Button::Left, x, y, false, false, false);
    });
    assert_eq!(testkit::opened(), vec!["https://example.com"]);
    // Dragging the divider resizes the panes and saves the setting once.
    t.with(|a| {
        let d = a.geom.divider.unwrap();
        let y = d.t + 50.0;
        a.on_mouse_down(Button::Left, d.l + 2.0, y, false, false, false);
        a.on_mouse_move(a.client.0 * 0.3, y);
        a.on_mouse_up(Button::Left, a.client.0 * 0.3, y);
        assert!((a.settings.markdown_preview_width - 0.7).abs() < 0.02);
    });
    let saved = std::fs::read_to_string(t.dir.join("settings.json")).unwrap();
    assert!(saved.contains("markdown_preview_width"), "{saved}");
    t.key("Ctrl+Shift+M");
    t.with(|a| assert!(!a.preview_visible()));
}

#[test]
fn preview_is_only_for_markdown() {
    let t = TestApp::new();
    t.set_text("plain");
    t.exec(Command::MarkdownPreview);
    t.with(|a| {
        assert!(!a.preview_visible());
        assert!(a.status_msg.contains("Markdown"));
    });
}

#[test]
fn explorer_menu_toggle_uses_a_scratch_key() {
    let t = TestApp::new();
    let root = format!("Software\\LightpadTest\\{}\\Classes\\*\\shell\\Lightpad", std::process::id());
    testkit::set_registry_root(Some(root.clone()));
    assert!(!lightpad::platform::context_menu_installed());
    t.exec(Command::ExplorerMenu);
    assert!(lightpad::platform::context_menu_installed());
    t.with(|a| assert!(a.menu_checked(Command::ExplorerMenu.menu_id())));
    t.exec(Command::ExplorerMenu);
    assert!(!lightpad::platform::context_menu_installed());
    // Remove the scratch tree.
    let _ = lightpad::platform::set_context_menu(false, std::path::Path::new("x"));
    testkit::set_registry_root(None);
    let _ = windows_delete_tree(&format!("Software\\LightpadTest\\{}", std::process::id()));
}

fn windows_delete_tree(key: &str) -> bool {
    use windows::Win32::System::Registry::*;
    let k: Vec<u16> = key.encode_utf16().chain(Some(0)).collect();
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, windows::core::PCWSTR(k.as_ptr())) }.is_ok()
}

#[test]
fn line_ending_and_encoding_commands() {
    let t = TestApp::new();
    t.set_text("a\r\nb\r\n");
    t.exec(Command::EolLf);
    assert_eq!(t.text(), "a\nb\n");
    t.with(|a| {
        assert!(a.menu_checked(Command::EolLf.menu_id()));
        assert!(!a.menu_checked(Command::EolCrlf.menu_id()));
    });
    t.exec(Command::EncUtf16Le);
    t.with(|a| assert_eq!(a.doc().encoding, lightpad::encoding::Encoding::Utf16LeBom));
}

#[test]
fn insert_date_time_and_status_bar() {
    let t = TestApp::new();
    t.key("F5");
    let s = t.text();
    assert_eq!(s.len(), 19, "{s}");
    assert_eq!(&s[4..5], "-");
    t.with(|a| {
        a.render();
        assert!(!a.geom.status_hits.is_empty());
    });
}

#[test]
fn status_bar_language_popup_sets_language() {
    let t = TestApp::new();
    t.set_text("x = 1");
    testkit::expect(Prompt::Popup("Python".into()));
    t.with(|a| {
        a.render();
        let (r, _) = *a.geom.status_hits.iter().find(|(_, k)| *k == lightpad::app::logic::StatusKind::Language).unwrap();
        a.on_mouse_down(Button::Left, r.l + 3.0, r.t + 3.0, false, false, false);
        assert_eq!(a.current_lang(), Lang::Python);
        assert!(a.doc().language_locked);
    });
}

#[test]
fn menus_reflect_state() {
    let t = TestApp::new();
    t.with(|a| {
        assert!(!a.menu_enabled(Command::Undo.menu_id()));
        assert!(!a.menu_enabled(Command::ReopenClosed.menu_id()));
        assert!(!a.menu_enabled(Command::Reload.menu_id()));
    });
    t.type_text("x");
    t.with(|a| {
        assert!(a.menu_enabled(Command::Undo.menu_id()));
        let items = testkit::menu_items(a.menu);
        assert!(items.iter().any(|(l, _)| l == "Word Wrap"));
        assert!(items.iter().any(|(l, _)| l == "Markdown"));
    });
}

#[test]
fn shortcut_overrides_and_conflicts() {
    let t = TestApp::with_settings(Some(r#"{ "shortcuts": { "edit.duplicate_line": "Ctrl+Alt+D", "edit.delete_line": "" } }"#));
    t.set_text("a");
    t.key("Ctrl+Alt+D");
    assert_eq!(t.text(), "a\r\na");
    assert!(!t.key("Ctrl+Shift+K"));
    assert_eq!(t.text(), "a\r\na");
}

#[test]
fn about_and_font_dialogs_use_prompts() {
    let t = TestApp::new();
    t.exec(Command::About);
    let about = testkit::take_messages().remove(0);
    assert!(about.contains("Lightpad") && about.contains("Copyright © 2026 Simplest Soft."), "{about}");
    testkit::expect(Prompt::Font(Some(("Consolas".into(), 14.0))));
    t.exec(Command::ChooseFont);
    t.with(|a| {
        assert_eq!(a.settings.font_family, "Consolas");
        assert_eq!(a.settings.font_size, 14.0);
    });
}

#[test]
fn large_document_search_runs_in_the_background() {
    let t = TestApp::new();
    let line = "the quick brown fox jumps over the lazy dog\n";
    let big = line.repeat(120_000); // ~5 MB
    t.with(|a| {
        a.doc_mut().editor.insert(&big);
        a.doc_mut().editor.set_caret(0);
        a.after_edit();
    });
    t.exec(Command::Find);
    t.with(|a| {
        a.find.find.set_text("lazy");
        a.find.matches_valid = false;
        a.refresh_matches();
        assert!(a.find.searching);
    });
    t.wait_work(30);
    t.with(|a| {
        assert!(!a.find.searching);
        assert_eq!(a.find.matches.len(), 120_000);
    });
}

#[test]
fn reload_discards_changes_after_confirmation() {
    let t = TestApp::new();
    let f = t.dir.join("r.txt");
    std::fs::write(&f, "disk").unwrap();
    t.with(|a| {
        a.open_path(&f, None);
        a.doc_mut().editor.set_caret(4);
    });
    t.type_text("!");
    testkit::expect(Prompt::Message(Answer::Yes));
    t.exec(Command::Reload);
    assert_eq!(t.text(), "disk");
}

#[test]
fn indentation_per_document_for_formatting_and_typing() {
    let t = TestApp::new();
    t.set_text("{\"a\":{\"b\":1}}");
    set_lang(&t, Lang::Json);
    t.with(|a| {
        assert!(a.menu_checked(Command::IndentSpaces.menu_id()) && a.menu_checked(Command::IndentSize4.menu_id()));
        assert!(a.menu_checked(Command::IndentDefault.menu_id()));
    });
    // Tabs: Format Document indents with tabs; the status bar says so.
    t.exec(Command::IndentTabs);
    t.with(|a| {
        assert_eq!(a.status_msg, "Indentation: tabs, size 4");
        assert!(a.menu_checked(Command::IndentTabs.menu_id()) && !a.menu_checked(Command::IndentDefault.menu_id()));
    });
    t.exec(Command::FormatDocument);
    t.wait_work(10);
    assert_eq!(t.text(), "{\r\n\t\"a\": {\r\n\t\t\"b\": 1\r\n\t}\r\n}");
    t.render();
    let indent_item = t.with(|a| a.geom.status_hits.iter().find(|(_, k)| *k == lightpad::app::logic::StatusKind::Indent).map(|(r, _)| *r));
    assert!(indent_item.is_some());
    // Two spaces.
    t.exec(Command::IndentSpaces);
    t.exec(Command::IndentSize2);
    t.with(|a| assert_eq!(a.status_msg, "Indentation: spaces, 2"));
    t.exec(Command::FormatDocument);
    t.wait_work(10);
    assert_eq!(t.text(), "{\r\n  \"a\": {\r\n    \"b\": 1\r\n  }\r\n}");
    for (c, n) in [(Command::IndentSize3, 3), (Command::IndentSize8, 8), (Command::IndentSize4, 4)] {
        t.exec(c);
        t.with(|a| {
            assert_eq!(a.doc().editor.tab_width, n);
            assert!(a.menu_checked(c.menu_id()));
        });
    }
    // Typing uses it too: Tab inserts the unit.
    t.exec(Command::IndentSize2);
    t.set_text("");
    t.key("Tab");
    assert_eq!(t.text(), "  ");
    // Detect from content.
    t.set_text("a\n\tb\n\t\tc\n");
    t.exec(Command::IndentDetect);
    t.with(|a| assert!(!a.doc().editor.insert_spaces));
    t.set_text("x\n   y\n      z\n");
    t.exec(Command::IndentDetect);
    t.with(|a| assert_eq!((a.doc().editor.insert_spaces, a.doc().editor.tab_width), (true, 3)));
    t.set_text("flat\ntext\n");
    t.exec(Command::IndentDetect);
    t.with(|a| {
        assert_eq!(a.status_msg, "No indented lines: the indentation is unchanged.");
        assert_eq!(a.doc().editor.tab_width, 3);
    });
    // Another tab keeps the settings; changing the settings does not change this tab.
    t.exec(Command::NewTab);
    t.with(|a| assert_eq!((a.doc().editor.insert_spaces, a.doc().editor.tab_width), (true, 4)));
    t.with(|a| {
        let mut s = a.settings.clone();
        s.tab_width = 6;
        a.apply_settings(s);
        assert_eq!(a.doc().editor.tab_width, 6);
        a.activate(0);
        assert_eq!(a.doc().editor.tab_width, 3);
    });
    // Back to the settings.
    t.exec(Command::IndentDefault);
    t.with(|a| {
        assert_eq!(a.doc().editor.tab_width, 6);
        assert_eq!(a.status_msg, "Indentation: spaces, 6 (from settings)");
    });
    t.exec(Command::IndentTabs);
    t.with(|a| {
        a.set_indent(None);
        assert!(a.doc().editor.insert_spaces);
    });
}

#[test]
fn indentation_is_kept_with_the_tab_and_chosen_from_the_status_bar() {
    let t = TestApp::new();
    t.set_text("hello");
    t.exec(Command::IndentTabs);
    t.exec(Command::IndentSize8);
    t.checkpoint();
    let dir = t.close();
    let t = TestApp::open_in(dir, &[]);
    t.with(|a| {
        let i = a.docs.active();
        a.ensure_loaded(i);
        assert_eq!(a.doc().indent, Some((false, 8)));
        assert_eq!((a.doc().editor.insert_spaces, a.doc().editor.tab_width), (false, 8));
    });
    // The status bar item opens the indentation menu.
    t.render();
    let r = t.with(|a| a.geom.status_hits.iter().find(|(_, k)| *k == lightpad::app::logic::StatusKind::Indent).map(|(r, _)| *r).unwrap());
    testkit::expect(Prompt::Popup("Indent Using Spaces".into()));
    t.with(|a| {
        let (x, y) = ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0);
        a.on_mouse_down(lightpad::app::input::Button::Left, x, y, false, false, false);
        a.on_mouse_up(lightpad::app::input::Button::Left, x, y);
    });
    t.with(|a| assert_eq!(a.doc().indent, Some((true, 8))));
    // A size out of range in the session is ignored.
    let mut m = t.with(|a| a.doc().meta());
    m.indent = Some((true, 99));
    let d = lightpad::document::Document::from_meta_lazy(m, lightpad::encoding::Encoding::Utf8, lightpad::encoding::LineEnding::CrLf);
    assert_eq!(d.indent, None);
}
