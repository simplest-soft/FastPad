//! Multiple carets, auto-indent, deletion and caret motion.

use super::*;

#[test]
fn multi_caret_typing() {
    let mut e = ed("ab\ncd\nef");
    e.set_selections(vec![Selection::caret(0), Selection::caret(3), Selection::caret(6)]);
    type_str(&mut e, "X");
    assert_eq!(e.text(), "Xab\nXcd\nXef");
    assert_eq!(e.selections().len(), 3);
    e.backspace();
    assert_eq!(e.text(), "ab\ncd\nef");
    e.undo();
    assert_eq!(e.text(), "Xab\nXcd\nXef");
}

#[test]
fn add_caret_vertical_and_merge() {
    let mut e = ed("abc\nabc\nabc");
    e.set_caret(1);
    e.add_caret_vertical(1);
    e.add_caret_vertical(1);
    assert_eq!(e.selections().len(), 3);
    e.add_caret_vertical(1);
    assert_eq!(e.selections().len(), 3);
    e.move_carets(Motion::DocStart, false);
    assert_eq!(e.selections().len(), 1);
}

#[test]
fn newline_auto_indent() {
    let mut e = ed("    foo");
    e.set_caret(7);
    e.newline("\r\n");
    assert_eq!(e.text(), "    foo\r\n    ");
    e.auto_indent = false;
    e.newline("\n");
    assert_eq!(e.text(), "    foo\r\n    \n");
}

#[test]
fn backspace_soft_tabs() {
    let mut e = ed("        x");
    e.set_caret(8);
    e.backspace();
    assert_eq!(e.text(), "    x");
    e.set_caret(3);
    e.backspace();
    assert_eq!(e.text(), " x");
}

#[test]
fn crlf_and_graphemes() {
    let e = ed("a\r\nb");
    assert_eq!(next_grapheme(&e.rope, 1), 3);
    assert_eq!(prev_grapheme(&e.rope, 3), 1);
    let e = ed("e\u{301}x👍🏽y🇫🇷z👨\u{200D}👩");
    let r = &e.rope;
    assert_eq!(next_grapheme(r, 0), 2);
    assert_eq!(next_grapheme(r, 3), 5);
    assert_eq!(prev_grapheme(r, 5), 3);
    assert_eq!(next_grapheme(r, 6), 8);
    assert_eq!(prev_grapheme(r, 8), 6);
    assert_eq!(next_grapheme(r, 9), 12);
    assert_eq!(prev_grapheme(r, 12), 9);
}

#[test]
fn delete_forward_and_words() {
    let mut e = ed("hello world, foo");
    e.set_caret(0);
    e.delete_word(true);
    assert_eq!(e.text(), "world, foo");
    e.move_carets(Motion::End, false);
    e.delete_word(false);
    assert_eq!(e.text(), "world, ");
    e.set_caret(0);
    e.delete_forward();
    assert_eq!(e.text(), "orld, ");
}

#[test]
fn word_motion() {
    let e = ed("foo.bar  baz\nqux");
    let r = &e.rope;
    assert_eq!(next_word(r, 0), 3);
    assert_eq!(next_word(r, 3), 4);
    assert_eq!(next_word(r, 4), 9);
    assert_eq!(next_word(r, 9), 12);
    assert_eq!(next_word(r, 12), 13);
    assert_eq!(prev_word(r, 13), 12);
    assert_eq!(prev_word(r, 12), 9);
    assert_eq!(prev_word(r, 9), 4);
    assert_eq!(word_at(r, 5), (4, 7));
    assert_eq!(word_at(r, 7), (4, 7));
}

#[test]
fn home_end_and_select() {
    let mut e = ed("   abc\nxyz");
    e.set_caret(5);
    e.move_carets(Motion::Home, false);
    assert_eq!(e.primary().head, 3);
    e.move_carets(Motion::Home, false);
    assert_eq!(e.primary().head, 0);
    e.move_carets(Motion::End, true);
    assert_eq!(e.selected_text(""), "   abc");
    e.select_line();
    assert_eq!(e.selected_text(""), "   abc\n");
    e.select_all();
    assert_eq!(e.selected_text(""), "   abc\nxyz");
}

#[test]
fn vertical_with_goal_and_tabs() {
    let mut e = ed("abcdef\nab\n\tx");
    e.set_caret(5);
    let goals = e.goal_columns();
    e.move_vertical(1, false, &goals);
    assert_eq!(e.primary().head, 9);
    e.move_vertical(1, false, &goals);
    assert_eq!(e.primary().head, 12);
    e.move_vertical(-5, false, &goals);
    assert_eq!(e.primary().head, 0);
    e.move_vertical(9, false, &goals);
    assert_eq!(e.primary().head, e.len_chars());
}
