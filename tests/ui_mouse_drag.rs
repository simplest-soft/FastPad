//! Mouse drags and hover that ui_mouse.rs does not reach: dragging the scroll bar thumbs, a tab
//! dragged within its own slot, hovering each kind of area, the compare view's empty corner,
//! and clicks in the find bar fields.

use lightpad::app::App;
use lightpad::app::find::FindButton;
use lightpad::app::input::{Area, Button};
use lightpad::app::paint::TEXT_PAD;
use lightpad::editor::Selection;
use lightpad::shortcuts::Command;
use lightpad::testkit::{self, Prompt, TestApp};
use lightpad::ui::gfx::RectF;

fn mid(r: RectF) -> (f32, f32) {
    ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0)
}

/// A long document without word wrap, rendered, so both scroll bars show.
fn scrollable() -> TestApp {
    let t = TestApp::with_settings(Some(r#"{"word_wrap": false}"#));
    t.set_text(&format!("{}\n{}", "x".repeat(600), "line\n".repeat(500)));
    t.with(|a| a.doc_mut().word_wrap = false);
    // The horizontal bar depends on the widest line measured by the previous layout.
    t.render();
    t.render();
    t
}

fn vthumb(a: &App) -> RectF {
    App::vthumb(a.geom.vscroll, a.doc().view.scroll_line, a.max_scroll(), a.visible_lines() as f64)
}

fn hthumb(a: &App) -> RectF {
    let content = a.view.max_width + TEXT_PAD * 2.0 + a.look.fonts.m.char_w * 4.0;
    App::hthumb(a.geom.hscroll.unwrap(), a.doc().view.scroll_x, content, a.geom.text.w())
}

#[test]
fn dragging_the_vertical_thumb_scrolls_proportionally() {
    let t = scrollable();
    t.with(|a| {
        let th = vthumb(a);
        let track = a.geom.vscroll;
        let (x, y) = mid(th);
        a.on_mouse_down(Button::Left, x, y, false, false, false);
        assert!(a.mouse.dragging_vscroll.is_some());
        // To the end of the track: the last line; back to the top: the first.
        a.on_mouse_move(x, track.b + 50.0);
        assert_eq!(a.doc().view.scroll_line, a.max_scroll());
        a.on_mouse_move(x, track.t - 50.0);
        assert_eq!(a.doc().view.scroll_line, 0.0);
        a.on_mouse_up(Button::Left, x, track.t);
        assert!(a.mouse.dragging_vscroll.is_none());
    });
}

#[test]
fn dragging_the_horizontal_thumb_scrolls_proportionally() {
    let t = scrollable();
    t.with(|a| {
        let th = hthumb(a);
        let track = a.geom.hscroll.unwrap();
        let (x, y) = mid(th);
        a.on_mouse_down(Button::Left, x, y, false, false, false);
        assert!(a.mouse.dragging_hscroll.is_some());
        a.on_mouse_move(track.r + 50.0, y);
        let right = a.doc().view.scroll_x;
        assert!(right > 0.0);
        a.on_mouse_move(track.l - 50.0, y);
        assert_eq!(a.doc().view.scroll_x, 0.0);
        a.on_mouse_up(Button::Left, track.l, y);
        assert!(a.mouse.dragging_hscroll.is_none());
    });
}

#[test]
fn a_tab_dragged_within_its_own_slot_stays() {
    let t = TestApp::new();
    t.exec(Command::NewTab);
    t.render();
    let titles = t.titles();
    t.with(|a| {
        let s = a.geom.tabs[0];
        let y = a.geom.tab_bar.t + 8.0;
        a.on_mouse_down(Button::Left, s.x + 10.0, y, false, false, false);
        // Far enough to start a drag, not far enough to reach the next tab.
        a.on_mouse_move(s.x + 20.0, y);
        assert!(a.mouse.drag_tab.is_some_and(|(i, _, moved)| i == 0 && moved));
        a.on_mouse_up(Button::Left, s.x + 20.0, y);
    });
    assert_eq!(t.titles(), titles);
}

#[test]
fn hovering_each_kind_of_area() {
    let t = TestApp::new();
    t.exec(Command::NewTab);
    t.exec(Command::Find);
    t.render();
    let spots: Vec<(f32, f32)> = t.with(|a| {
        let s = a.geom.tabs[0];
        let tab = (s.x + 10.0, a.geom.tab_bar.t + 8.0);
        let mut v = vec![tab];
        if let Some((r, _)) = a.find.hits.iter().find(|(_, b)| *b == FindButton::FindField) {
            v.push(mid(*r));
        }
        if let Some((r, _, _)) = a.uia.status.first() {
            v.push(mid(*r));
        }
        v
    });
    assert!(spots.len() == 3, "{spots:?}");
    for (x, y) in spots {
        t.with(|a| {
            a.on_mouse_move(x, y);
            assert_ne!(a.area_at(x, y), Area::None, "({x}, {y})");
        });
        t.render();
    }
    // Hovering a tab's close button and a compare button.
    t.with(|a| {
        let s = a.geom.tabs[0];
        let (cx, cy) = (s.x + s.w - 12.0, a.geom.tab_bar.t + 8.0);
        a.on_mouse_move(cx, cy);
    });
    testkit::expect(Prompt::Popup("Compare with Untitled 1".into()));
    t.exec(Command::Compare);
    t.wait_work(10);
    t.render();
    t.with(|a| {
        let (r, _) = a.compare.as_ref().unwrap().hits[0];
        a.on_mouse_move(mid(r).0, mid(r).1);
        // Outside the compare view's content (the status bar below it) is not "compare".
        let below = a.geom.content.b + 2.0;
        assert!(!matches!(a.area_at(a.geom.content.l + 5.0, below), Area::Compare | Area::CompareScroll));
    });
}

#[test]
fn clicks_in_the_find_fields() {
    let t = TestApp::new();
    t.exec(Command::Find);
    t.type_text("needle");
    t.render();
    t.with(|a| {
        let (r, _) = *a.find.hits.iter().find(|(_, b)| *b == FindButton::FindField).unwrap();
        // A click before the first character puts the caret at the start.
        a.on_mouse_down(Button::Left, r.l + 1.0, mid(r).1, false, false, false);
        a.on_mouse_up(Button::Left, r.l + 1.0, mid(r).1);
        assert_eq!(a.find.find.ed.primary(), Selection::caret(0));
    });
    // Go to Line has no field until it is opened: a click there does nothing.
    t.with(|a| {
        assert!(a.find.goto.is_none());
        let (r, _) = *a.find.hits.iter().find(|(_, b)| *b == FindButton::FindField).unwrap();
        a.find.hits.push((RectF::xywh(r.l, r.t + 400.0, r.w(), r.h()), FindButton::GotoField));
        let (x, y) = (r.l + 5.0, r.t + 400.0 + r.h() / 2.0);
        a.on_mouse_down(Button::Left, x, y, false, false, false);
        a.on_mouse_up(Button::Left, x, y);
        assert!(a.find.goto.is_none());
    });
}
