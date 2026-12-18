//! Background search, reload and per-document indentation.

use super::*;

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
        let i = a.ws.docs.active();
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
