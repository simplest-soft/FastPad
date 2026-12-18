//! Word wrap, zoom, theme colours, mouse selection, tab bar and context menu.

use super::*;

#[test]
fn word_wrap_and_long_lines_render() {
    let t = TestApp::new();
    let long: String = "word ".repeat(2000); // 10 000 chars: long-line grid mode
    t.set_text(&format!("short\n{long}\nend"));
    t.exec(Command::WordWrap);
    t.with(|a| {
        assert!(a.doc().word_wrap);
        a.render();
        let p = a.view.placed_line(1).expect("line 1 placed");
        assert!(p.entry.long);
        assert!(p.entry.rows > 10);
    });
    t.key("Ctrl+End");
    t.with(|a| {
        a.render();
        // The caret line is visible after moving to the end.
        assert!(a.view.placed_line(2).is_some());
        assert!(!a.caret_rects.is_empty());
    });
}

#[test]
fn zoom_changes_font_size() {
    let t = TestApp::new();
    let h0 = t.with(|a| a.look.fonts.m.line_h);
    t.key("Ctrl+=");
    t.key("Ctrl+=");
    let h1 = t.with(|a| a.look.fonts.m.line_h);
    assert!(h1 > h0);
    t.key("Ctrl+0");
    assert_eq!(t.with(|a| a.look.fonts.m.line_h), h0);
}

#[test]
fn renders_theme_colours() {
    let t = TestApp::with_settings(Some(r#"{ "theme": "dark" }"#));
    let bg = t.with(|a| a.look.pal.bg);
    let (x, y) = t.with(|a| {
        a.render();
        (a.geom.text.r - 30.0, a.geom.text.b - 10.0)
    });
    assert_eq!(t.pixel(x, y), Some(bg));
    t.exec(Command::ThemeLight);
    let bg2 = t.with(|a| a.look.pal.bg);
    assert_ne!(bg, bg2);
    assert_eq!(t.pixel(x, y), Some(bg2));
}

#[test]
fn mouse_click_double_click_and_drag_select() {
    let t = TestApp::new();
    t.set_text("hello world\nsecond line");
    let (x0, y0, cw, lh) = t.with(|a| {
        a.render();
        (a.geom.text.l + lightpad::app::paint::TEXT_PAD, a.geom.text.t, a.look.fonts.m.char_w, a.look.fonts.m.line_h)
    });
    use lightpad::app::input::Button;
    t.with(|a| {
        a.on_mouse_down(Button::Left, x0 + cw * 7.2, y0 + lh * 0.5, false, false, false);
        a.on_mouse_up(Button::Left, x0 + cw * 7.2, y0 + lh * 0.5);
    });
    assert_eq!(t.caret(), 7);
    t.with(|a| {
        a.mouse.last_click = None;
        a.on_mouse_down(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5, false, false, false);
        a.on_mouse_up(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5);
        a.on_mouse_down(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5, false, false, false);
        a.on_mouse_up(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5);
        assert_eq!(a.doc().editor.primary(), Selection::new(0, 5));
        a.mouse.last_click = None;
        a.on_mouse_down(Button::Left, x0, y0 + lh * 0.5, false, false, false);
        a.on_mouse_move(x0 + cw * 3.0, y0 + lh * 1.5);
        a.on_mouse_up(Button::Left, x0 + cw * 3.0, y0 + lh * 1.5);
        assert_eq!(a.doc().editor.primary(), Selection::new(0, 15));
        // Ctrl+click adds a caret.
        a.mouse.last_click = None;
        a.on_mouse_down(Button::Left, x0 + cw * 8.0, y0 + lh * 0.5, false, false, false);
        a.on_mouse_up(Button::Left, x0 + cw * 8.0, y0 + lh * 0.5);
        a.mouse.last_click = None;
        a.on_mouse_down(Button::Left, x0 + cw * 2.0, y0 + lh * 1.5, true, false, false);
        a.on_mouse_up(Button::Left, x0 + cw * 2.0, y0 + lh * 1.5);
        assert_eq!(a.doc().editor.selections().len(), 2);
    });
}

#[test]
fn tab_bar_click_close_and_reorder() {
    let t = TestApp::new();
    t.exec(Command::NewTab);
    t.exec(Command::NewTab);
    assert_eq!(t.titles(), vec!["Untitled 1", "Untitled 2", "Untitled 3"]);
    use lightpad::app::input::Button;
    t.with(|a| {
        a.render();
        let s0 = a.geom.tabs[0];
        let y = a.geom.tab_bar.t + 16.0;
        a.on_mouse_down(Button::Left, s0.x + 10.0, y, false, false, false);
        assert_eq!(a.ws.docs.active(), 0);
        // Drag the first tab to the end.
        let last = a.geom.tabs[2];
        a.on_mouse_move(last.x + last.w - 5.0, y);
        a.on_mouse_up(Button::Left, last.x + last.w - 5.0, y);
        assert_eq!(a.doc().title(), "Untitled 1");
        assert_eq!(a.ws.docs.active(), 2);
        a.render();
        let c = a.geom.tab_close[0];
        a.on_mouse_down(Button::Left, c.l + 5.0, c.t + 5.0, false, false, false);
        assert_eq!(a.ws.docs.len(), 2);
    });
}

#[test]
fn context_menu_uses_the_popup_queue() {
    let t = TestApp::new();
    t.set_text("abc");
    t.with(|a| a.doc_mut().editor.select_all());
    testkit::expect(Prompt::Popup("UPPER CASE".into()));
    use lightpad::app::input::Button;
    t.with(|a| {
        a.render();
        let (x, y) = (a.geom.text.l + 10.0, a.geom.text.t + 5.0);
        a.on_mouse_down(Button::Right, x, y, false, false, false);
    });
    assert_eq!(t.text(), "ABC");
    assert_eq!(testkit::pending(), 0);
}

#[test]
fn closing_a_dirty_tab_without_history_asks() {
    let t = TestApp::with_settings(Some(r#"{ "remember_closed_tabs": false }"#));
    t.type_text("unsaved");
    testkit::expect(Prompt::Message(Answer::Cancel));
    t.exec(Command::CloseTab);
    assert_eq!(t.text(), "unsaved");
    testkit::expect(Prompt::Message(Answer::No));
    t.exec(Command::CloseTab);
    assert_eq!(t.text(), "");
}
