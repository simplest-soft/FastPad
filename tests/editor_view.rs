//! Editor line layout (`ui::editor_view`) edge cases: characters outside the BMP, empty and
//! out-of-range input, entries without a text layout, a viewport with no room.

use lightpad::syntax::{Span, Tok};
use lightpad::ui::editor_view::{self, EditorView, LayoutParams, LineEntry, Metrics, build_entry};
use lightpad::ui::gfx::Dw;
use ropey::Rope;

const M: Metrics = Metrics { line_h: 20.0, char_w: 8.0, baseline: 15.0 };

fn with_params(f: impl FnOnce(&LayoutParams)) {
    let dw = Dw::new().unwrap();
    let fmt = dw.text_format("Consolas", "Courier New", 14.0, false, false).unwrap();
    f(&LayoutParams { dw: &dw, fmt: &fmt, metrics: M, wrap_width: None, tab_width: 4 });
}

/// An entry whose text layout could not be created.
fn no_layout(text: &str) -> LineEntry {
    LineEntry { text: text.into(), layout: None, u16_of_char: None, chars: text.chars().count(), rows: 1, width: 0.0, long: false, serial: 0 }
}

#[test]
fn characters_outside_the_bmp_map_between_chars_and_utf16() {
    with_params(|p| {
        // 'a', U+1F600 (two UTF-16 units), 'b'.
        let e = build_entry(p, "a\u{1F600}b".into(), &[]);
        assert_eq!(e.chars, 3);
        assert_eq!(e.u16_of_char.as_deref(), Some(&[0, 1, 3, 4][..]));
        assert_eq!((e.to_u16(2), e.to_u16(9)), (3, 4));
        // Exact offsets, the middle of the surrogate pair, and past the end.
        assert_eq!((e.to_char(1), e.to_char(3), e.to_char(2), e.to_char(99)), (1, 2, 2, 3));
    });
}

#[test]
fn empty_colour_spans_are_skipped() {
    with_params(|p| {
        let spans = [Span { start: 2, end: 2, tok: Tok::Keyword }, Span { start: 0, end: 2, tok: Tok::String }];
        let e = build_entry(p, "abcd".into(), &spans);
        assert!(e.layout.is_some() && e.width > 0.0);
    });
}

#[test]
fn line_text_past_the_end_is_empty() {
    let rope = Rope::from_str("one\r\ntwo\n");
    assert_eq!(editor_view::line_text(&rope, 0), "one");
    assert_eq!(editor_view::line_text(&rope, 1), "two");
    assert_eq!(editor_view::line_text(&rope, 99), "");
}

#[test]
fn entries_without_a_layout_have_safe_answers() {
    let e = no_layout("text");
    assert_eq!(editor_view::entry_caret(&e, 2, &M, None, 5.0), (0.0, 5.0, M.line_h));
    assert_eq!(editor_view::entry_hit(&e, 30.0, 0.0, &M, None), 0);
    assert!(editor_view::entry_range_rects(&e, 0, 3, &M, None).is_empty());
    // An empty range has no rectangles, with or without a layout.
    assert!(editor_view::entry_range_rects(&e, 3, 3, &M, None).is_empty());
}

#[test]
fn a_viewport_with_no_room_still_places_the_first_line() {
    with_params(|p| {
        let rope = Rope::from_str("first\nsecond\nthird");
        let mut view = EditorView::default();
        // Nothing placed yet: any point maps to the start.
        assert_eq!(view.pos_at(&rope, 50.0, 50.0, &M, None), 0);
        let mut calls = Vec::new();
        let mut spans_for = |line: usize, texts: &[String]| {
            calls.push((line, texts.len()));
            vec![Vec::new(); texts.len()]
        };
        view.layout(p, &rope, 0.0, -50.0, 1, &mut spans_for);
        assert_eq!(view.placed.len(), 1);
        assert_eq!(view.placed[0].entry.text, "first");
        // Colours are asked once, for the estimated lines (at least two).
        assert_eq!(calls, vec![(0, 2)]);
    });
}
