//! The edit journal, undo memory, position mapping and edge cases.

use super::*;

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
