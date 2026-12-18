//! Text units, search, moves and geometry for UI Automation ranges.

use super::*;

#[test]
fn word_boundaries_follow_uia_conventions() {
    let r = Rope::from_str("let x = foo(1);\n  bar");
    // Words start at letters/punctuation runs; trailing spaces belong to the word.
    assert_eq!(text::enclosing(&r, 1, Unit::Word), (0, 4));
    assert_eq!(text::enclosing(&r, 4, Unit::Word), (4, 6));
    assert_eq!(text::enclosing(&r, 8, Unit::Word), (8, 11));
    assert_eq!(text::enclosing(&r, 11, Unit::Word), (11, 12));
    assert_eq!(text::next_boundary(&r, 0, Unit::Word), Some(4));
    assert_eq!(text::prev_boundary(&r, 4, Unit::Word), Some(0));
    // A line break ends a word; the next line's indentation starts one.
    assert!(text::is_boundary(&r, 16, Unit::Word));
    assert_eq!(text::next_boundary(&r, r.len_chars(), Unit::Word), None);
    assert_eq!(text::prev_boundary(&r, 0, Unit::Word), None);
    assert!(!text::is_boundary(&r, 99, Unit::Word));
}

#[test]
fn line_char_and_document_units() {
    let r = Rope::from_str("ab\ncd\n\nef");
    assert_eq!(text::enclosing(&r, 1, Unit::Line), (0, 3));
    assert_eq!(text::enclosing(&r, 3, Unit::Line), (3, 6));
    assert_eq!(text::enclosing(&r, 6, Unit::Line), (6, 7));
    assert_eq!(text::enclosing(&r, 8, Unit::Line), (7, 9));
    assert_eq!(text::enclosing(&r, 9, Unit::Line), (7, 9));
    assert_eq!(text::enclosing(&r, 4, Unit::Char), (4, 5));
    assert_eq!(text::enclosing(&r, 4, Unit::Document), (0, 9));
    assert_eq!(text::move_by(&r, 0, Unit::Line, 2), (6, 2));
    assert_eq!(text::move_by(&r, 6, Unit::Line, -5), (0, -2));
    assert_eq!(text::move_by(&r, 0, Unit::Line, 10), (9, 4));
    assert_eq!(text::move_by(&r, 2, Unit::Char, -1), (1, -1));
    assert_eq!(text::move_by(&r, 2, Unit::Document, 1), (9, 1));
    assert_eq!(text::prev_boundary(&r, 5, Unit::Document), Some(0));
    assert!(text::is_boundary(&r, 3, Unit::Line));
    assert!(!text::is_boundary(&r, 4, Unit::Line));
    assert!(!text::is_boundary(&r, 4, Unit::Document));
    assert!(text::is_boundary(&r, 4, Unit::Char));
}

#[test]
fn text_search_in_a_range() {
    let r = Rope::from_str("Foo bar foo BAR");
    assert_eq!(text::find(&r, 0, 15, "foo", false, false), Some((8, 11)));
    assert_eq!(text::find(&r, 0, 15, "foo", false, true), Some((0, 3)));
    assert_eq!(text::find(&r, 0, 15, "bar", true, true), Some((12, 15)));
    assert_eq!(text::find(&r, 4, 7, "bar", false, false), Some((4, 7)));
    assert_eq!(text::find(&r, 0, 15, "", false, false), None);
    assert_eq!(text::find(&r, 0, 2, "Foo", false, false), None);
}

#[test]
fn range_move_follows_uia_rules() {
    let r = Rope::from_str("one two three\nfour");
    // A degenerate range stays degenerate.
    assert_eq!(uia::move_range(&r, (0, 0), Unit::Word, 2), ((8, 8), 2));
    // A non-degenerate range becomes the unit it lands on.
    assert_eq!(uia::move_range(&r, (1, 2), Unit::Word, 1), ((4, 8), 1));
    assert_eq!(uia::move_range(&r, (4, 8), Unit::Word, -1), ((0, 4), -1));
    assert_eq!(uia::move_range(&r, (0, 3), Unit::Line, 1), ((14, 18), 1));
    // It cannot move past the last unit.
    assert_eq!(uia::move_range(&r, (14, 18), Unit::Line, 1), ((14, 18), 0));
    assert_eq!(uia::move_range(&r, (0, 3), Unit::Document, 1), ((0, 3), 0));
    assert_eq!(uia::move_range(&r, (0, 3), Unit::Word, 0), ((0, 3), 0));
    assert_eq!(uia::unit_of(TextUnit_Format), Unit::Word);
    assert_eq!(uia::unit_of(TextUnit_Paragraph), Unit::Line);
    assert_eq!(uia::unit_of(TextUnit_Page), Unit::Document);
    assert_eq!(uia::unit_of(TextUnit_Character), Unit::Char);
}

#[test]
fn text_geometry_places_ranges() {
    let rope = Rope::from_str("a\tb\nxyz");
    let g = TextGeom {
        area: RectF::new(0.0, 0.0, 500.0, 500.0),
        lines: vec![(0, 3, 10.0, 1), (4, 3, 30.0, 1)],
        x0: 5.0,
        char_w: 10.0,
        line_h: 20.0,
        wrap_cols: None,
        tab_width: 4,
        ..Default::default()
    };
    // The tab spans to column 4.
    assert_eq!(g.rects(&rope, 2, 3), vec![RectF::new(45.0, 10.0, 55.0, 30.0)]);
    assert_eq!(g.rects(&rope, 0, 6), vec![RectF::new(5.0, 10.0, 55.0, 30.0), RectF::new(5.0, 30.0, 25.0, 50.0)]);
    // A caret is a thin rectangle.
    assert_eq!(g.rects(&rope, 5, 5), vec![RectF::new(15.0, 30.0, 16.0, 50.0)]);
    assert!(g.rects(&rope, 9, 9).is_empty());
    assert_eq!(g.pos_at(&rope, 46.0, 15.0), Some(2));
    assert_eq!(g.pos_at(&rope, 26.0, 35.0), Some(6));
    assert_eq!(g.pos_at(&rope, 26.0, 300.0), None);
    // Wrapped rows.
    let rope = Rope::from_str("abcdefgh");
    let g = TextGeom { lines: vec![(0, 8, 0.0, 2)], wrap_cols: Some(5), ..g };
    assert_eq!(g.rects(&rope, 3, 7), vec![RectF::new(35.0, 0.0, 55.0, 20.0), RectF::new(5.0, 20.0, 25.0, 40.0)]);
    assert_eq!(g.pos_at(&rope, 15.0, 25.0), Some(6));
}
