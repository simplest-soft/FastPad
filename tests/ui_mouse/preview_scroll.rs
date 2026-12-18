//! Preview links, scroll bars and auto-scroll while selecting.

use super::*;

#[test]
fn preview_links_open_files_next_to_the_document() {
    let t = TestApp::new();
    let other = t.dir.join("other.md");
    std::fs::write(&other, "# Other").unwrap();
    let doc = t.dir.join("doc.md");
    std::fs::write(&doc, "[other](other.md#top)\n\n[anchor](#here)\n\n[missing](missing.md)\n").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&doc)));
    // A Markdown file opens with its preview.
    t.with(|a| assert!(a.preview_visible()));
    t.render();
    let links: Vec<(RectF, String)> = t.with(|a| a.preview.links.clone());
    assert_eq!(links.len(), 3, "{links:?}");
    for (r, _) in links.iter().rev() {
        t.with(|a| {
            let p = a.geom.preview.unwrap();
            let (x, y) = (p.l + (r.l + r.r) / 2.0, p.t + (r.t + r.b) / 2.0 - a.preview.scroll);
            assert!(matches!(a.area_at(x, y), Area::PreviewLink(_)));
            forget_click(a);
            press(a, Button::Left, x, y);
        });
    }
    assert!(t.titles().iter().any(|x| x.contains("other.md")), "{:?}", t.titles());
}

#[test]
fn scroll_bar_clicks_and_drags() {
    let t = TestApp::with_settings(Some(r#"{"word_wrap": false}"#));
    let long = "x".repeat(600);
    t.set_text(&format!("{long}\n{}", "line\n".repeat(500)));
    t.with(|a| a.doc_mut().word_wrap = false);
    t.render();
    t.with(|a| {
        let v = a.geom.vscroll;
        // Below the thumb: a page down; on the thumb: drag.
        assert_eq!(a.area_at(v.l + 2.0, v.b - 5.0), Area::VScroll);
        press(a, Button::Left, v.l + 2.0, v.b - 5.0);
        assert!(a.doc().view.scroll_line > 0.0);
        forget_click(a);
        press(a, Button::Left, v.l + 2.0, v.t + 2.0);
        forget_click(a);
    });
    t.render();
    t.with(|a| {
        let v = a.geom.vscroll;
        let s = a.doc().view.scroll_line;
        let mut ty = v.t + 1.0;
        while ty < v.b && !matches!(a.area_at(v.l + 2.0, ty), Area::VScroll) {
            ty += 1.0;
        }
        a.on_mouse_down(Button::Left, v.l + 2.0, v.t + 3.0, false, false, false);
        a.on_mouse_move(v.l + 2.0, v.t + 200.0);
        a.on_mouse_up(Button::Left, v.l + 2.0, v.t + 200.0);
        assert!(a.doc().view.scroll_line >= s);
        forget_click(a);

        let h = a.geom.hscroll.expect("horizontal scroll bar");
        assert_eq!(a.area_at(h.r - 5.0, h.t + 2.0), Area::HScroll);
        press(a, Button::Left, h.r - 5.0, h.t + 2.0);
        assert!(a.doc().view.scroll_x > 0.0);
        forget_click(a);
        press(a, Button::Left, h.l + 2.0, h.t + 2.0);
        forget_click(a);
    });
    t.render();
    t.with(|a| {
        let h = a.geom.hscroll.unwrap();
        a.on_mouse_down(Button::Left, h.l + 3.0, h.t + 2.0, false, false, false);
        a.on_mouse_move(h.l + 300.0, h.t + 2.0);
        a.on_mouse_up(Button::Left, h.l + 300.0, h.t + 2.0);
        assert!(a.doc().view.scroll_x > 0.0);
    });
}

#[test]
fn auto_scroll_while_selecting_outside_the_text() {
    let t = TestApp::with_settings(Some(r#"{"word_wrap": false}"#));
    t.set_text(&format!("{}\n{}", "y".repeat(500), "line\n".repeat(300)));
    t.with(|a| a.doc_mut().word_wrap = false);
    t.render();
    t.with(|a| {
        let r = a.geom.text;
        let (x, y) = mid(r);
        a.on_mouse_down(Button::Left, x, r.t + 5.0, false, false, false);
        a.on_mouse_move(r.r + 40.0, r.t + 5.0);
        a.on_autoscroll();
        assert!(a.doc().view.scroll_x > 0.0);
        a.mouse.pos = (x, r.b + 40.0);
        a.on_autoscroll();
        assert!(a.doc().view.scroll_line > 0.0);
        a.mouse.pos = (r.l - 40.0, r.t - 40.0);
        a.on_autoscroll();
        // Back inside: the timer stops.
        a.mouse.pos = (x, y);
        a.on_autoscroll();
        // The wheel while selecting extends the selection.
        a.on_wheel(-120, false, false, false, x, y);
        a.on_mouse_up(Button::Left, x, y);
    });
}
