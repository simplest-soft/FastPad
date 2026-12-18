//! Wheel zoom, the preview, the comparison view and the preview button.

use super::*;

#[test]
fn wheel_zoom_preview_and_compare() {
    let t = TestApp::new();
    t.set_text("# Title\n\ntext\n");
    t.with(|a| a.set_language(Some(Lang::Markdown)));
    t.exec(Command::MarkdownPreview);
    t.render();
    t.with(|a| {
        let (x, y) = mid(a.geom.text);
        a.on_wheel(120, false, true, false, x, y);
        assert_eq!(a.look.zoom, 1.0);
        a.on_wheel(-120, false, true, false, x, y);
        assert_eq!(a.look.zoom, 0.0);
        let (px, py) = mid(a.geom.preview.unwrap());
        a.preview.scroll = 100.0;
        a.on_wheel(120, false, false, false, px, py);
        assert!(a.preview.scroll < 100.0);
    });
    t.exec(Command::MarkdownPreview);
    // Comparison: vertical and horizontal wheel.
    t.with(|a| {
        use lightpad::editor::Selection;
        a.doc_mut().editor.set_selections(vec![Selection::new(0, 7), Selection::new(9, 13)]);
    });
    testkit::expect(Prompt::Popup("Compare the Two Selections".into()));
    t.exec(Command::Compare);
    t.wait_work(10);
    t.render();
    t.with(|a| {
        let (x, y) = mid(a.geom.content);
        a.on_wheel(-120, false, false, false, x, y);
        a.on_wheel(120, true, false, false, x, y);
        a.on_wheel(120, false, false, true, x, y);
        assert!(a.compare.as_ref().unwrap().scroll_x > 0.0);
    });
}

#[test]
fn compare_view_clicks_and_keys() {
    let t = TestApp::new();
    let f = t.dir.join("other.txt");
    let left: String = (0..200).map(|i| format!("line {i}\n")).collect();
    let right = left.replace("line 50\n", "changed 50\n").replace("line 150\n", "changed 150\n");
    std::fs::write(&f, right).unwrap();
    t.set_text(&left);
    testkit::expect(Prompt::Popup("Compare with File...".into()));
    testkit::expect(Prompt::Open(vec![f]));
    t.exec(Command::Compare);
    t.wait_work(10);
    t.render();
    let hits: Vec<(RectF, CompareButton)> = t.with(|a| a.compare.as_ref().unwrap().hits.clone());
    for b in [CompareButton::Next, CompareButton::Prev, CompareButton::IgnoreCase, CompareButton::IgnoreWs, CompareButton::Refresh] {
        let (x, y) = hits.iter().find(|(_, k)| *k == b).map(|(r, _)| mid(*r)).unwrap_or_else(|| panic!("no {b:?}"));
        t.with(|a| {
            assert_eq!(a.area_at(x, y), Area::CompareButton(b));
            forget_click(a);
            press(a, Button::Left, x, y);
        });
        t.wait_work(10);
        t.render();
    }
    // The scroll strip on the right: click and drag.
    t.with(|a| {
        let c = a.geom.content;
        let x = c.r - 3.0;
        assert_eq!(a.area_at(x, c.b - 20.0), Area::CompareScroll);
        forget_click(a);
        a.on_mouse_down(Button::Left, x, c.b - 20.0, false, false, false);
        a.on_mouse_move(x, c.t + 60.0);
        a.on_mouse_up(Button::Left, x, c.t + 60.0);
        let (mx, my) = mid(c);
        assert_eq!(a.area_at(mx, my), Area::Compare);
        press(a, Button::Left, mx, my);
    });
    for k in ["Down", "Up", "PageDown", "PageUp", "Ctrl+End", "Ctrl+Home", "Ctrl+Shift+F24"] {
        t.key(k);
    }
    t.with(|a| assert_eq!(a.compare.as_ref().unwrap().scroll, 0.0));
    let (x, y) = hits.iter().find(|(_, k)| *k == CompareButton::Close).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        forget_click(a);
        press(a, Button::Left, x, y);
        assert!(a.compare.is_none());
    });
}

#[test]
fn markdown_preview_button_in_the_tab_bar() {
    let t = TestApp::new();
    t.set_text("# Title\n\nSome text.\n");
    // Not Markdown: no button.
    t.render();
    t.with(|a| assert!(a.geom.preview_button.is_none()));
    t.with(|a| a.set_language(Some(Lang::Markdown)));
    t.render();
    let pb = t.with(|a| {
        let pb = a.geom.preview_button.expect("button for Markdown");
        assert!(pb.r <= a.geom.tab_bar.r && pb.l > a.geom.new_tab.r);
        assert!(!a.preview_visible());
        pb
    });
    let (x, y) = mid(pb);
    t.with(|a| {
        assert_eq!(a.area_at(x, y), Area::PreviewButton);
        a.on_mouse_move(x, y);
        assert!(a.mouse.hover_preview_button);
        press(a, Button::Left, x, y);
        assert!(a.preview_visible());
    });
    t.render();
    if let Some(dir) = std::env::var_os("LIGHTPAD_FRAME_DUMP") {
        t.save_frame(&std::path::PathBuf::from(dir).join("preview-button.bmp"));
    }
    t.with(|a| {
        // Still at the right end with the preview open; a second click hides it.
        assert_eq!(a.geom.preview_button, Some(pb));
        a.on_mouse_leave();
        assert!(!a.mouse.hover_preview_button);
        press(a, Button::Left, x, y);
        assert!(!a.preview_visible());
        a.new_tab();
        // For the frame dump: the mouse on the new tab's close button.
        let act = a.ws.docs.active();
        a.mouse.hover_tab = Some(act);
        a.mouse.hover_close = Some(act);
    });
    if let Some(dir) = std::env::var_os("LIGHTPAD_FRAME_DUMP") {
        t.save_frame(&std::path::PathBuf::from(dir).join("tab-close.bmp"));
    }
}
