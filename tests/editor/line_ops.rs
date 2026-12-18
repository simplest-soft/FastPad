//! Indentation, line operations, case, whitespace and line endings, clipboard lines.

use super::*;

#[test]
fn indent_unindent() {
    let mut e = ed("a\nb\nc");
    e.set_selections(vec![Selection::new(0, 5)]);
    e.tab();
    assert_eq!(e.text(), "    a\n    b\n    c");
    e.unindent_lines();
    assert_eq!(e.text(), "a\nb\nc");
    e.insert_spaces = false;
    e.set_caret(0);
    e.tab();
    assert_eq!(e.text(), "\ta\nb\nc");
    e.unindent_lines();
    assert_eq!(e.text(), "a\nb\nc");
}

#[test]
fn line_operations() {
    let mut e = ed("one\r\ntwo\r\nthree");
    e.set_caret(5);
    e.duplicate_lines();
    assert_eq!(e.text(), "one\r\ntwo\r\ntwo\r\nthree");
    e.move_lines(-1);
    assert_eq!(e.line_of(e.primary().head), 1);
    e.delete_lines();
    assert_eq!(e.text(), "one\r\ntwo\r\nthree");
    e.set_caret(0);
    e.move_lines(1);
    assert_eq!(e.text(), "two\r\none\r\nthree");
    assert_eq!(e.line_of(e.primary().head), 1);
    e.set_caret(0);
    e.join_lines();
    assert_eq!(e.text(), "two one\r\nthree");
    e.set_caret(e.len_chars());
    e.delete_lines();
    assert_eq!(e.text(), "two one");
}

#[test]
fn case_and_whitespace() {
    let mut e = ed("hello wORLD  \t\nstraße x");
    e.set_selections(vec![Selection::new(0, 11)]);
    e.convert_case(CaseKind::Title);
    assert_eq!(e.line_text(0), "Hello World  \t");
    e.convert_case(CaseKind::Upper);
    assert_eq!(e.line_text(0), "HELLO WORLD  \t");
    e.set_caret(e.line_start(1) + 2);
    e.convert_case(CaseKind::Upper);
    assert_eq!(e.line_text(1), "STRASSE x");
    e.trim_trailing_whitespace();
    assert_eq!(e.line_text(0), "HELLO WORLD");
    assert_eq!(convert_case_str("ABC", CaseKind::Lower), "abc");
}

#[test]
fn tabs_spaces_conversion() {
    let mut e = ed("\tx\ta\n        y");
    e.tab_width = 4;
    e.tabs_to_spaces();
    assert_eq!(e.text(), "    x   a\n        y");
    e.spaces_to_tabs();
    assert_eq!(e.text(), "\tx   a\n\t\ty");
}

#[test]
fn line_endings_conversion() {
    let mut e = ed("a\r\nb\nc\rd");
    e.convert_line_endings("\n");
    assert_eq!(e.text(), "a\nb\nc\nd");
    assert_eq!(e.first_line_ending(), Some("\n"));
    e.convert_line_endings("\r\n");
    assert_eq!(e.text(), "a\r\nb\r\nc\r\nd");
    assert_eq!(e.line_count(), 4);
}

#[test]
fn copy_cut_paste_lines() {
    let mut e = ed("a\nb\nc");
    e.set_caret(2);
    assert_eq!(e.caret_lines_text(), "b\n");
    e.delete_caret_lines();
    assert_eq!(e.text(), "a\nc");
    e.paste("b\n", true);
    assert_eq!(e.text(), "a\nb\nc");
    e.set_selections(vec![Selection::caret(0), Selection::caret(2)]);
    e.paste("1\n2", false);
    assert_eq!(e.text(), "1a\n2b\nc");
    e.set_caret(0);
    e.paste("zz", false);
    assert_eq!(e.text(), "zz1a\n2b\nc");
}
