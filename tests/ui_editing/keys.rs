//! Typing, caret movement, multiple carets, line operations and the clipboard.

use super::*;

#[test]
fn typing_undo_redo() {
    let t = TestApp::new();
    assert_eq!(t.tab_count(), 1);
    t.type_text("hello world");
    assert_eq!(t.text(), "hello world");
    t.key("Ctrl+Z");
    // A space seals the typing group: "world" is undone first.
    assert_eq!(t.text(), "hello ");
    t.key("Ctrl+Z");
    assert_eq!(t.text(), "");
    t.key("Ctrl+Y");
    assert_eq!(t.text(), "hello ");
    t.with(|a| assert!(a.doc().is_dirty()));
}

#[test]
fn enter_auto_indents_with_document_line_ending() {
    let t = TestApp::new();
    t.type_text("    a\nb");
    assert_eq!(t.text(), "    a\r\n    b");
}

#[test]
fn surrogate_pairs_and_emoji_type_as_one_char() {
    let t = TestApp::new();
    t.type_text("a😀b");
    assert_eq!(t.text(), "a😀b");
    t.key("Left");
    t.key("Left");
    assert_eq!(t.caret(), 1);
    t.key("Backspace");
    assert_eq!(t.text(), "😀b");
}

#[test]
fn caret_movement_and_selection() {
    let t = TestApp::new();
    t.set_text("one two\nthree");
    t.key("Ctrl+Right");
    assert_eq!(t.caret(), 4);
    t.key("Shift+End");
    t.with(|a| assert_eq!(a.doc().editor.primary(), Selection::new(4, 7)));
    t.key("Down");
    assert_eq!(t.caret(), 13); // column 7 clamps to the end of "three"
    t.key("Ctrl+Home");
    assert_eq!(t.caret(), 0);
    t.key("Ctrl+End");
    assert_eq!(t.caret(), 13);
    t.key("Ctrl+A");
    t.with(|a| assert_eq!(a.doc().editor.primary(), Selection::new(0, 13)));
    t.key("Escape");
    t.with(|a| assert!(!a.doc().editor.has_selection()));
}

#[test]
fn vertical_movement_keeps_goal_column() {
    let t = TestApp::new();
    t.set_text("abcdef\nab\nabcdef");
    t.set_caret(5);
    t.key("Down");
    assert_eq!(t.caret(), 9); // end of "ab"
    t.key("Down");
    assert_eq!(t.caret(), 15); // back to column 5
}

#[test]
fn multiple_carets_type_everywhere() {
    let t = TestApp::new();
    t.set_text("a\nb\nc");
    t.exec(Command::AddCaretBelow);
    t.exec(Command::AddCaretBelow);
    t.with(|a| assert_eq!(a.doc().editor.selections().len(), 3));
    t.type_text("-");
    assert_eq!(t.text(), "-a\n-b\n-c");
    t.key("Escape");
    t.with(|a| assert_eq!(a.doc().editor.selections().len(), 1));
}

#[test]
fn line_operations_by_shortcut() {
    let t = TestApp::new();
    t.set_text("one\ntwo\nthree");
    t.key("Ctrl+Shift+D");
    assert_eq!(t.text(), "one\none\ntwo\nthree");
    t.key("Ctrl+Shift+K");
    assert_eq!(t.text(), "one\ntwo\nthree");
    // The caret is on "two" after deleting the duplicate.
    t.key("Ctrl+Shift+Down");
    assert_eq!(t.text(), "one\nthree\ntwo");
    t.with(|a| a.doc_mut().editor.select_all());
    t.exec(Command::UpperCase);
    assert_eq!(t.text(), "ONE\nTHREE\nTWO");
}

#[test]
fn tab_indents_selected_lines() {
    let t = TestApp::new();
    t.set_text("a\nb");
    t.key("Ctrl+A");
    t.key("Tab");
    assert_eq!(t.text(), "    a\n    b");
    t.key("Shift+Tab");
    assert_eq!(t.text(), "a\nb");
}

#[test]
fn clipboard_copy_cut_paste_and_whole_line() {
    let t = TestApp::new();
    let _g = ClipboardGuard(lightpad::platform::clipboard_get(t.hwnd), t.hwnd);
    t.set_text("alpha\nbeta");
    t.key("Ctrl+C"); // no selection: copies the line
    t.set_caret(8);
    t.key("Ctrl+V"); // whole line pasted above the caret line
    assert_eq!(t.text(), "alpha\nalpha\nbeta");
    t.with(|a| {
        a.doc_mut().editor.set_selections(vec![Selection::new(0, 5)]);
    });
    t.key("Ctrl+X");
    assert_eq!(t.text(), "\nalpha\nbeta");
    assert_eq!(lightpad::platform::clipboard_get(t.hwnd).as_deref(), Some("alpha"));
    t.key("Ctrl+V");
    assert_eq!(t.text(), "alpha\nalpha\nbeta");
}
