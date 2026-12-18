//! Column selection, a busy clipboard and the unsaved-tab dot.

use super::*;

#[test]
fn alt_drag_selects_a_column_and_types_on_every_line() {
    let t = TestApp::new();
    t.set_text("abcdef\nab\nabcdef\nabcdef");
    let (x0, y0, cw, lh) = t.with(|a| {
        a.render();
        (a.geom.text.l + lightpad::app::paint::TEXT_PAD, a.geom.text.t, a.look.fonts.m.char_w, a.look.fonts.m.line_h)
    });
    use lightpad::app::input::Button;
    t.with(|a| {
        a.on_mouse_down(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5, false, false, true);
        a.on_mouse_move(x0 + cw * 4.0, y0 + lh * 3.5);
        a.on_mouse_up(Button::Left, x0 + cw * 4.0, y0 + lh * 3.5);
        let sels = a.doc().editor.selections().to_vec();
        // Line 2 ("ab") is shorter than the column: its selection is clamped to its end.
        assert_eq!(sels, vec![Selection::new(1, 4), Selection::new(8, 9), Selection::new(11, 14), Selection::new(18, 21)]);
    });
    t.type_text("X");
    assert_eq!(t.text(), "aXef\naX\naXef\naXef");
    // Dragging upwards works too.
    t.with(|a| {
        a.mouse.last_click = None;
        a.on_mouse_down(Button::Left, x0 + cw * 2.0, y0 + lh * 2.5, false, false, true);
        a.on_mouse_move(x0 + cw * 1.0, y0 + lh * 0.5);
        a.on_mouse_up(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5);
        assert_eq!(a.doc().editor.selections().len(), 3);
    });
}

#[test]
fn busy_clipboard_is_reported_and_cut_keeps_the_text() {
    use std::sync::atomic::Ordering;
    let t = TestApp::new();
    let _g = ClipboardGuard(lightpad::platform::clipboard_get(t.hwnd), t.hwnd);
    let path = t.dir.join("p.txt");
    std::fs::write(&path, "alpha\nbeta").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&path)));
    let status = |t: &TestApp| t.with(|a| a.status_msg.clone());
    let tries = lightpad::platform::CLIPBOARD_TRIES.swap(3, Ordering::Relaxed);
    {
        let _held = ClipboardHolder::new();
        // Cut of a selection and of a whole line: nothing is removed.
        t.with(|a| a.doc_mut().editor.set_selections(vec![Selection::new(0, 5)]));
        t.key("Ctrl+X");
        assert_eq!(t.text(), "alpha\nbeta");
        assert_eq!(status(&t), lightpad::platform::CLIPBOARD_BUSY);
        t.set_caret(0);
        t.key("Ctrl+X");
        assert_eq!(t.text(), "alpha\nbeta");
        // Paste and Copy Path say so too.
        t.with(|a| a.status_msg.clear());
        t.key("Ctrl+V");
        assert_eq!(t.text(), "alpha\nbeta");
        assert_eq!(status(&t), lightpad::platform::CLIPBOARD_BUSY);
        t.with(|a| a.status_msg.clear());
        t.exec(Command::CopyPath);
        assert_eq!(status(&t), lightpad::platform::CLIPBOARD_BUSY);
        // The find field keeps its text as well.
        t.exec(Command::Find);
        t.type_text("needle");
        t.key("Ctrl+A");
        t.key("Ctrl+X");
        t.with(|a| assert_eq!(a.find.find.text(), "needle"));
        t.key("Escape");
    }
    lightpad::platform::CLIPBOARD_TRIES.store(tries, Ordering::Relaxed);
    // Free again: Cut works.
    t.set_caret(0);
    t.key("Ctrl+X");
    assert_eq!(t.text(), "beta");
    assert!(lightpad::platform::clipboard_get(t.hwnd).unwrap().starts_with("alpha"));
}

#[test]
fn unsaved_tab_shows_a_round_dot() {
    let t = TestApp::new();
    t.type_text("unsaved");
    let (cr, fg) = t.with(|a| {
        a.render();
        (a.geom.tab_close[0], a.look.pal.tab_fg)
    });
    let (cx, cy) = (cr.l + cr.w() / 2.0, cr.t + cr.h() / 2.0);
    let bg = t.pixel(cr.l + 1.0, cr.t + 1.0);
    // Filled in the middle, out to its radius on the axes...
    assert_eq!(t.pixel(cx, cy), Some(fg));
    assert_eq!(t.pixel(cx - 3.0, cy), Some(fg));
    assert_eq!(t.pixel(cx, cy + 2.0), Some(fg));
    // ...but not in the corners of its bounding square: a circle, not a square.
    for (dx, dy) in [(-4.0, -4.0), (3.5, -4.0), (-4.0, 3.5), (3.5, 3.5)] {
        assert_eq!(t.pixel(cx + dx, cy + dy), bg, "({dx}, {dy})");
    }
}
