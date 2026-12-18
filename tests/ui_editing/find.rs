//! Find, replace, find in all tabs and go to line.

use super::*;

#[test]
fn find_next_previous_and_counter() {
    let t = TestApp::new();
    t.set_text("cat dog cat bird cat");
    t.key("Ctrl+F");
    t.with(|a| assert!(a.find.open));
    t.type_text("cat");
    t.key("Enter");
    t.with(|a| {
        assert_eq!(a.doc().editor.primary(), Selection::new(8, 11));
        a.refresh_matches();
        assert_eq!(a.find.matches.len(), 3);
        assert_eq!(a.match_counter(), "2 of 3");
    });
    t.key("Shift+Enter");
    t.with(|a| assert_eq!(a.doc().editor.primary(), Selection::new(0, 3)));
    t.key("Escape");
    t.with(|a| assert!(!a.find.open));
}

#[test]
fn replace_all_with_regex_groups_is_one_undo() {
    let t = TestApp::new();
    t.set_text("a=1, b=2");
    t.key("Ctrl+H");
    t.with(|a| {
        a.find.regex = true;
        a.find.find.set_text(r"(\w)=(\d)");
        a.find.repl.set_text("$2:$1");
        a.replace_all();
    });
    assert_eq!(t.text(), "1:a, 2:b");
    t.key("Escape");
    t.key("Ctrl+Z");
    assert_eq!(t.text(), "a=1, b=2");
}

#[test]
fn invalid_regex_shows_a_friendly_error() {
    let t = TestApp::new();
    t.set_text("x");
    t.exec(Command::Find);
    t.with(|a| {
        a.find.regex = true;
        a.find.find.set_text("(");
        a.find.matches_valid = false;
        a.refresh_matches();
        assert!(a.find.error.is_some());
        assert!(a.match_counter().starts_with("Invalid regular expression"), "{}", a.match_counter());
    });
}

#[test]
fn find_in_all_tabs_moves_between_tabs_and_replaces_everywhere() {
    let t = TestApp::new();
    t.set_text("nothing here");
    t.exec(Command::NewTab);
    t.set_text("x needle y");
    t.exec(Command::NewTab);
    t.set_text("needle needle");
    t.with(|a| a.activate(0));
    t.exec(Command::FindInTabs);
    t.with(|a| {
        a.find.find.set_text("needle");
        a.find_next(true);
        assert_eq!(a.ws.docs.active(), 1);
        assert_eq!(a.doc().editor.primary(), Selection::new(2, 8));
        a.find.repl.set_text("pin");
        a.replace_all();
        assert_eq!(a.ws.docs.as_slice()[1].editor.text(), "x pin y");
        assert_eq!(a.ws.docs.as_slice()[2].editor.text(), "pin pin");
    });
}

#[test]
fn go_to_line_and_column() {
    let t = TestApp::new();
    t.set_text("a\nbb\nccc\ndddd");
    t.key("Ctrl+G");
    t.with(|a| assert!(a.find.goto.is_some()));
    t.key("Ctrl+A");
    t.type_text("3:2");
    t.key("Enter");
    assert_eq!(t.caret(), 6);
    t.with(|a| assert!(a.find.goto.is_none()));
}
