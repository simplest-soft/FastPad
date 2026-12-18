//! Partial repaints of changed rows match full frames.

use super::*;

#[test]
fn partial_row_repaints_match_full_frames() {
    let t = TestApp::new();
    let body: String = (0..300).map(|n| format!("fn line_{n}(x: u32) -> u32 {{ x * {n} }} // comment 😀\n")).collect();
    t.set_text(&body);
    t.with(|a| a.set_language(Some(lightpad::syntax::Lang::Rust)));
    t.frame_pixels();
    type Step<'a> = (&'a str, Box<dyn Fn(&TestApp)>);
    let steps: Vec<Step> = vec![
        ("typing", Box::new(|t: &TestApp| t.type_text("let v = 1;"))),
        (
            "enter",
            Box::new(|t: &TestApp| {
                t.key("Enter");
            }),
        ),
        (
            "backspace",
            Box::new(|t: &TestApp| {
                t.key("Backspace");
            }),
        ),
        (
            "caret down",
            Box::new(|t: &TestApp| {
                t.key("Down");
                t.key("Down");
            }),
        ),
        (
            "shift select",
            Box::new(|t: &TestApp| {
                t.key("Shift+Down");
                t.key("Shift+End");
            }),
        ),
        (
            "collapse",
            Box::new(|t: &TestApp| {
                t.key("Left");
            }),
        ),
        (
            "block comment",
            Box::new(|t: &TestApp| {
                t.key("Ctrl+Home");
                t.type_text("/*");
            }),
        ),
        (
            "uncomment",
            Box::new(|t: &TestApp| {
                t.key("Backspace");
                t.key("Backspace");
            }),
        ),
        (
            "multi caret",
            Box::new(|t: &TestApp| {
                t.exec(Command::AddCaretBelow);
                t.exec(Command::AddCaretBelow);
                t.type_text("x");
            }),
        ),
        (
            "delete line",
            Box::new(|t: &TestApp| {
                t.key("Escape");
                t.key("Ctrl+Shift+K");
            }),
        ),
        (
            "scroll",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(7.0));
            }),
        ),
        (
            "scroll back",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(-3.0));
            }),
        ),
        (
            "page down",
            Box::new(|t: &TestApp| {
                t.key("PageDown");
            }),
        ),
        (
            "page up",
            Box::new(|t: &TestApp| {
                t.key("PageUp");
            }),
        ),
        (
            "fractional scroll",
            Box::new(|t: &TestApp| {
                t.with(|a| {
                    let s = a.doc().view.scroll_line;
                    a.set_scroll(s + 0.37);
                });
            }),
        ),
        (
            "whole scroll after fraction",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(2.0));
            }),
        ),
        (
            "caret below view",
            Box::new(|t: &TestApp| {
                for _ in 0..40 {
                    t.key("Down");
                }
            }),
        ),
        (
            "scroll to end",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(10_000.0));
            }),
        ),
        (
            "scroll from end",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(-4.0));
            }),
        ),
        (
            "find",
            Box::new(|t: &TestApp| {
                t.key("Ctrl+F");
                t.type_text("line_1");
            }),
        ),
        (
            "find next",
            Box::new(|t: &TestApp| {
                t.key("Enter");
            }),
        ),
        (
            "close find",
            Box::new(|t: &TestApp| {
                t.key("Escape");
            }),
        ),
        (
            "wrap",
            Box::new(|t: &TestApp| {
                t.exec(Command::WordWrap);
                t.type_text(&"wide ".repeat(60));
            }),
        ),
        (
            "wrapped scroll",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(3.0));
            }),
        ),
        (
            "wrapped scroll back",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(-2.0));
            }),
        ),
        (
            "end",
            Box::new(|t: &TestApp| {
                t.key("Ctrl+End");
                t.key("Ctrl+Shift+Home");
            }),
        ),
        (
            "shrink",
            Box::new(|t: &TestApp| {
                t.key("Delete");
            }),
        ),
    ];
    for (name, step) in steps {
        step(&t);
        t.assert_frame_matches_full_repaint(name);
    }
}
