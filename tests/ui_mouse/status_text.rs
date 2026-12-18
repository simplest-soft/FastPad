//! Clicks on the status bar, the gutter and the text; cursor shapes.

use super::*;

#[test]
fn status_bar_clicks() {
    let t = TestApp::new();
    t.set_text("text");
    t.render();
    let hits: Vec<(RectF, StatusKind)> = t.with(|a| a.geom.status_hits.clone());
    let at = |k: StatusKind| hits.iter().find(|(_, x)| *x == k).map(|(r, _)| mid(*r));
    for k in [StatusKind::Indent, StatusKind::Encoding, StatusKind::LineEnding, StatusKind::Language] {
        let (x, y) = at(k).unwrap_or_else(|| panic!("no {k:?} in {hits:?}"));
        testkit::expect(Prompt::Popup(String::new()));
        t.with(|a| {
            assert_eq!(a.area_at(x, y), Area::Status(k));
            press(a, Button::Left, x, y);
            forget_click(a);
        });
        assert_eq!(testkit::pending(), 0, "{k:?}");
    }
    // Choosing from the encoding menu.
    testkit::expect(Prompt::Popup("UTF-16 LE".into()));
    let (x, y) = at(StatusKind::Encoding).unwrap();
    t.with(|a| {
        press(a, Button::Left, x, y);
        forget_click(a);
    });
    let wrap = t.with(|a| a.doc().word_wrap);
    let (x, y) = at(StatusKind::Wrap).unwrap();
    t.with(|a| {
        press(a, Button::Left, x, y);
        forget_click(a);
    });
    assert_eq!(t.with(|a| a.doc().word_wrap), !wrap);
    let (x, y) = at(StatusKind::Position).unwrap();
    t.with(|a| {
        press(a, Button::Left, x, y);
        forget_click(a);
        assert!(a.find.goto.is_some());
    });
    // Other parts of the bar do nothing.
    t.render();
    t.with(|a| {
        let s = a.geom.status.unwrap();
        let hits = a.geom.status_hits.clone();
        for (r, k) in hits {
            if !matches!(k, StatusKind::Indent | StatusKind::Encoding | StatusKind::LineEnding | StatusKind::Language | StatusKind::Wrap | StatusKind::Position) {
                let (x, y) = mid(r);
                press(a, Button::Left, x, y);
                forget_click(a);
            }
        }
        let x = (s.l + 1.0..s.r).step_by_f32(4.0).into_iter().find(|&x| a.area_at(x, s.t + 2.0) == Area::StatusBar);
        if let Some(x) = x {
            press(a, Button::Left, x, s.t + 2.0);
        }
    });
}

#[test]
fn gutter_text_and_selection_clicks() {
    let t = TestApp::new();
    t.set_text("first line\nsecond line\nthird line\n");
    t.render();
    t.with(|a| {
        let g = a.geom.gutter;
        let lh = a.look.fonts.m.line_h;
        let gy = a.geom.text.t + lh * 1.5;
        assert_eq!(a.area_at(g.l + 2.0, gy), Area::Gutter);
        press(a, Button::Left, g.l + 2.0, gy);
        assert_eq!(a.doc().editor.selected_text("\n"), "second line\n");
        // Shift: extend by whole lines, down and up.
        forget_click(a);
        a.on_mouse_down(Button::Left, g.l + 2.0, a.geom.text.t + lh * 2.5, false, true, false);
        a.on_mouse_up(Button::Left, g.l + 2.0, a.geom.text.t + lh * 2.5);
        assert_eq!(a.doc().editor.selected_text("\n"), "second line\nthird line\n");
        forget_click(a);
        a.on_mouse_down(Button::Left, g.l + 2.0, a.geom.text.t + lh * 0.5, false, true, false);
        a.on_mouse_up(Button::Left, g.l + 2.0, a.geom.text.t + lh * 0.5);
        assert!(a.doc().editor.selected_text("\n").starts_with("first line"));

        // Text: click, shift+click, ctrl+click adds a caret and ctrl+click on it removes it.
        let x0 = a.geom.text.l + 30.0;
        forget_click(a);
        press(a, Button::Left, x0, a.geom.text.t + lh * 0.5);
        forget_click(a);
        a.on_mouse_down(Button::Left, x0, a.geom.text.t + lh * 1.5, false, true, false);
        a.on_mouse_up(Button::Left, x0, a.geom.text.t + lh * 1.5);
        assert!(a.doc().editor.has_selection());
        forget_click(a);
        press(a, Button::Left, x0, a.geom.text.t + lh * 0.5);
        forget_click(a);
        a.on_mouse_down(Button::Left, x0, a.geom.text.t + lh * 1.5, true, false, false);
        a.on_mouse_up(Button::Left, x0, a.geom.text.t + lh * 1.5);
        assert_eq!(a.doc().editor.selections().len(), 2);
        forget_click(a);
        a.on_mouse_down(Button::Left, x0, a.geom.text.t + lh * 1.5, true, false, false);
        a.on_mouse_up(Button::Left, x0, a.geom.text.t + lh * 1.5);
        assert_eq!(a.doc().editor.selections().len(), 1);

        // Below the last line: the end of the document.
        forget_click(a);
        press(a, Button::Left, x0 + 500.0, a.geom.text.b - 5.0);
        assert_eq!(a.doc().editor.primary().head, a.doc().editor.len_chars());

        // Double click then drag selects by words; triple click by lines.
        forget_click(a);
        let y = a.geom.text.t + lh * 0.5;
        a.on_mouse_down(Button::Left, x0, y, false, false, false);
        a.on_mouse_up(Button::Left, x0, y);
        a.on_mouse_down(Button::Left, x0, y, false, false, false);
        a.on_mouse_move(x0, a.geom.text.t + lh * 1.5);
        a.on_mouse_move(a.geom.text.l + 1.0, y);
        a.on_mouse_up(Button::Left, a.geom.text.l + 1.0, y);
        a.on_mouse_down(Button::Left, x0, y, false, false, false);
        a.on_mouse_move(x0, a.geom.text.t + lh * 2.5);
        a.on_mouse_move(x0, y);
        a.on_mouse_up(Button::Left, x0, y);
        assert!(a.doc().editor.selected_text("\n").starts_with("first line"));

        // Right click inside the selection keeps it; outside moves the caret.
    });
    testkit::expect(Prompt::Popup(String::new()));
    testkit::expect(Prompt::Popup(String::new()));
    t.with(|a| {
        let lh = a.look.fonts.m.line_h;
        let x0 = a.geom.text.l + 30.0;
        a.on_mouse_down(Button::Right, x0, a.geom.text.t + lh * 0.5, false, false, false);
        assert!(a.doc().editor.has_selection());
        a.on_mouse_down(Button::Right, x0, a.geom.text.t + lh * 2.5, false, false, false);
        assert!(!a.doc().editor.has_selection());
    });
}

#[test]
fn cursor_shapes() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let t = TestApp::new();
    t.set_text("# Title\n\n[link](https://example.com)\n");
    t.with(|a| a.set_language(Some(Lang::Markdown)));
    t.exec(Command::MarkdownPreview);
    t.render();
    t.with(|a| {
        let (x, y) = mid(a.geom.text);
        assert_eq!(a.cursor_for(x, y), IDC_IBEAM);
        let g = a.geom.gutter;
        assert_eq!(a.cursor_for(g.l + 1.0, g.t + 5.0), IDC_ARROW);
        let d = a.geom.divider.unwrap();
        assert_eq!(a.cursor_for((d.l + d.r) / 2.0, d.t + 50.0), IDC_SIZEWE);
        let (sx, sy) = mid(a.geom.status_hits[0].0);
        assert_eq!(a.cursor_for(sx, sy), IDC_HAND);
        let p = a.geom.preview.unwrap();
        let (lr, _) = a.preview.links[0].clone();
        assert_eq!(a.cursor_for(p.l + (lr.l + lr.r) / 2.0, p.t + (lr.t + lr.b) / 2.0 - a.preview.scroll), IDC_HAND);
        assert_eq!(a.cursor_for(p.r - 5.0, p.b - 5.0), IDC_ARROW);
        a.mouse.selecting = true;
        assert_eq!(a.cursor_for(1.0, 1.0), IDC_IBEAM);
        a.mouse.selecting = false;
        a.mouse.dragging_divider = true;
        assert_eq!(a.cursor_for(1.0, 1.0), IDC_SIZEWE);
        a.mouse.dragging_divider = false;
        assert_eq!(a.area_at(-5.0, -5.0), Area::None);
    });
}
