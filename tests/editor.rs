use lightpad::editor::movement::*;
use lightpad::editor::ops::*;
use lightpad::editor::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

fn ed(text: &str) -> Editor {
    let mut e = Editor::from_text(text);
    let t = Arc::new(AtomicU64::new(0));
    let t2 = t.clone();
    e.set_clock(Arc::new(move || t2.load(Ordering::SeqCst)));
    e
}

fn ed_clock(text: &str) -> (Editor, Arc<AtomicU64>) {
    let mut e = Editor::from_text(text);
    let t = Arc::new(AtomicU64::new(0));
    let t2 = t.clone();
    e.set_clock(Arc::new(move || t2.load(Ordering::SeqCst)));
    (e, t)
}

fn type_str(e: &mut Editor, s: &str) {
    for c in s.chars() {
        e.insert(&c.to_string());
    }
}

#[test]
fn typing_and_coalesced_undo() {
    let (mut e, clock) = ed_clock("");
    type_str(&mut e, "hello");
    assert_eq!(e.text(), "hello");
    clock.store(2000, Ordering::SeqCst);
    type_str(&mut e, "abc");
    assert_eq!(e.text(), "helloabc");
    assert!(e.undo());
    assert_eq!(e.text(), "hello");
    assert!(e.undo());
    assert_eq!(e.text(), "");
    assert!(!e.undo());
    assert!(e.redo());
    assert!(e.redo());
    assert_eq!(e.text(), "helloabc");
    assert!(!e.redo());
}

#[test]
fn space_breaks_typing_group() {
    let mut e = ed("");
    type_str(&mut e, "ab cd");
    e.undo();
    assert_eq!(e.text(), "ab");
}

#[test]
fn caret_move_seals_group() {
    let mut e = ed("");
    type_str(&mut e, "ab");
    e.move_carets(Motion::Left, false);
    type_str(&mut e, "x");
    assert_eq!(e.text(), "axb");
    e.undo();
    assert_eq!(e.text(), "ab");
}

#[test]
fn dirty_state_follows_undo() {
    let mut e = ed("x");
    let saved = e.state_id();
    type_str(&mut e, "a");
    assert_ne!(e.state_id(), saved);
    e.undo();
    assert_eq!(e.state_id(), saved);
    e.redo();
    assert_ne!(e.state_id(), saved);
}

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

#[test]
fn journal_records_changes_and_replays() {
    let mut e = ed("abc");
    e.set_caret(3);
    type_str(&mut e, "def");
    e.undo();
    let ops = e.take_journal();
    let mut r = ropey::Rope::from_str("abc");
    for op in &ops {
        r.remove(op.pos..op.pos + op.del);
        r.insert(op.pos, &op.text);
    }
    assert_eq!(r.to_string(), e.text());
    assert_eq!(e.journal_len(), 0);
}

#[test]
fn undo_memory_is_bounded() {
    let mut e = ed("");
    e.undo_limit = 10_000;
    for _ in 0..100 {
        e.insert(&"x".repeat(500));
    }
    assert!(e.undo_memory() <= 10_000 + 2000);
    let mut n = 0;
    while e.undo() {
        n += 1;
    }
    assert!(n < 100);
}

#[test]
fn map_pos_cases() {
    let edits = vec![(2..4, "xyz".to_string()), (6..6, "q".to_string())];
    assert_eq!(map_pos(1, &edits), 1);
    assert_eq!(map_pos(2, &edits), 2);
    assert_eq!(map_pos(3, &edits), 5);
    assert_eq!(map_pos(5, &edits), 6);
    assert_eq!(map_pos(6, &edits), 8);
    assert_eq!(map_pos(9, &edits), 11);
}

#[test]
fn split_lines_works() {
    assert_eq!(split_lines("a\r\nb\nc\r"), vec!["a", "b", "c"]);
    assert_eq!(split_lines("a\n\nb"), vec!["a", "", "b"]);
    assert!(split_lines("").is_empty());
}

#[test]
fn reset_and_replace_all() {
    let mut e = ed("abc");
    e.reset(ropey::Rope::from_str("xyz"));
    assert!(!e.can_undo());
    assert_eq!(e.text(), "xyz");
    e.set_caret(2);
    e.replace_all_undoable("12345");
    assert_eq!(e.primary().head, 2);
    e.undo();
    assert_eq!(e.text(), "xyz");
}

#[test]
fn movement_edges() {
    let r = ropey::Rope::from_str("a\rb");
    assert_eq!(next_grapheme(&r, 1), 2);
    assert_eq!(next_grapheme(&r, 9), 3);
    // A ZWJ at the very end, or before a line break, joins nothing.
    let r = ropey::Rope::from_str("a\u{200D}");
    assert_eq!(next_grapheme(&r, 0), 2);
    let r = ropey::Rope::from_str("a\u{200D}\n");
    assert_eq!(next_grapheme(&r, 0), 2);
    let r = ropey::Rope::from_str("  word");
    assert_eq!(next_word(&r, 0), 2);
    assert_eq!(next_word(&r, 99), 6);
    assert_eq!(prev_word(&r, 0), 0);
    assert_eq!(prev_word(&r, 2), 0);
    assert_eq!(word_at(&ropey::Rope::from_str(""), 0), (0, 0));
    let r = ropey::Rope::from_str("a\n\nb");
    assert_eq!(word_at(&r, 2), (2, 2));
    assert_eq!(line_end(&r, 99), 4);
}

#[test]
fn collapsing_and_odd_selection_inputs() {
    let mut e = ed("hello world");
    e.set_selections(vec![Selection::new(2, 5)]);
    e.move_carets(Motion::Right, false);
    assert_eq!(e.selections(), &[Selection::caret(5)]);
    e.move_carets(Motion::Right, false);
    assert_eq!(e.selections(), &[Selection::caret(6)]);
    e.set_selections(vec![Selection::new(2, 5)]);
    e.move_carets(Motion::Home, false);
    assert_eq!(e.selections(), &[Selection::caret(0)]);
    e.set_selections(Vec::new());
    assert_eq!(e.selections(), &[Selection::caret(0)]);
    e.set_selections_with_primary(vec![Selection::caret(1)], 7);
    assert_eq!(e.primary_index(), 0);
    // Overlapping edits keep the first; an edit list with no effect still applies the selection.
    e.edit(EditKind::Other, vec![(0..3, "X".into()), (2..5, "Y".into())], After::CaretAtEnd);
    assert_eq!(e.text(), "Xlo world");
    e.edit(EditKind::Other, vec![(1..1, String::new())], After::Explicit(vec![Selection::new(0, 2)]));
    assert_eq!(e.selections(), &[Selection::new(0, 2)]);
}

#[test]
fn line_operation_edges() {
    // A selection that ends at the start of the next line does not include that line; blocks on
    // adjacent lines merge.
    let mut e = ed("a\nb\nc\nd");
    e.set_selections(vec![Selection::new(0, 2), Selection::caret(3)]);
    assert_eq!(e.selected_line_blocks(), vec![(0, 1)]);
    // Ctrl+Backspace with a selection deletes the selection.
    let mut e = ed("one two");
    e.set_selections(vec![Selection::new(0, 3)]);
    e.delete_word(false);
    assert_eq!(e.text(), " two");
    // Tab with spaces goes to the next tab stop.
    let mut e = ed("ab");
    e.tab_width = 4;
    e.insert_spaces = true;
    e.set_selections(vec![Selection::caret(2)]);
    e.tab();
    assert_eq!(e.text(), "ab  ");
    // Indenting a block skips empty lines.
    let mut e = ed("x\n\ny");
    e.insert_spaces = true;
    e.tab_width = 2;
    e.set_selections(vec![Selection::new(0, 4)]);
    e.indent_lines();
    assert_eq!(e.text(), "  x\n\n  y");
    // Unindent: spaces then a tab inside one indent unit; lines without indentation stay.
    let mut e = ed(" \tx\ny");
    e.tab_width = 4;
    e.set_selections(vec![Selection::new(0, 5)]);
    e.unindent_lines();
    assert_eq!(e.text(), "x\ny");
}

#[test]
fn multi_block_line_operations() {
    let mut e = ed("a\nb\nc");
    e.set_selections(vec![Selection::caret(0), Selection::caret(4)]);
    e.duplicate_lines();
    assert_eq!(e.text(), "a\na\nb\nc\nc");
    let mut e = ed("a\nb\nc\nd\ne");
    e.set_selections(vec![Selection::caret(0), Selection::caret(4)]);
    e.move_lines(1);
    assert_eq!(e.text(), "b\na\nd\nc\ne");
    assert_eq!(e.selections(), &[Selection::caret(2), Selection::caret(6)]);
    let mut e = ed("a\nb");
    e.set_selections(vec![Selection::caret(0)]);
    e.move_lines(-1);
    assert_eq!(e.text(), "a\nb");
    // Join: trailing spaces of the line and leading spaces of the next collapse to one space.
    let mut e = ed("a  \n   b");
    e.set_selections(vec![Selection::caret(0)]);
    e.join_lines();
    assert_eq!(e.text(), "a b");
}

#[test]
fn whitespace_conversions_on_selections() {
    let mut e = ed("a  \nb  \nc  ");
    e.set_selections(vec![Selection::new(0, 5)]);
    e.trim_trailing_whitespace();
    assert_eq!(e.text(), "a\nb\nc  ");
    let mut e = ed("x\n\ty\n    z\n  w");
    e.tab_width = 4;
    e.set_selections(vec![Selection::new(0, e.len_chars())]);
    e.spaces_to_tabs();
    assert_eq!(e.text(), "x\n\ty\n\tz\n  w");
    // Copy without a selection: two carets on one line copy it once; the last line gets an EOL.
    let mut e = ed("ab\ncd");
    e.set_selections(vec![Selection::caret(3), Selection::caret(4)]);
    assert_eq!(e.caret_line_ranges(), vec![3..5]);
    assert_eq!(e.caret_lines_text(), "cd\n");
}
