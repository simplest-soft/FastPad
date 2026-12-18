//! Clicks on the tab strip, the find bar and the go-to field.

use super::*;

#[test]
fn tab_strip_clicks() {
    let t = TestApp::new();
    t.render();
    let n = t.tab_count();
    t.with(|a| {
        let (x, y) = mid(a.geom.new_tab);
        assert_eq!(a.area_at(x, y), Area::NewTab, "{:?}", a.geom.new_tab);
        press(a, Button::Left, x, y);
    });
    assert_eq!(t.tab_count(), n + 1);
    t.render();
    // A double click on the empty part of the strip opens a tab too.
    t.with(|a| {
        let x = a.geom.new_tab.r + 10.0;
        let y = (a.geom.tab_bar.t + a.geom.tab_bar.b) / 2.0;
        assert_eq!(a.area_at(x, y), Area::TabStrip);
        forget_click(a);
        press(a, Button::Left, x, y);
        press(a, Button::Left, x, y);
    });
    assert_eq!(t.tab_count(), n + 2);
    t.render();
    // Middle click closes a tab.
    t.with(|a| {
        let s = a.geom.tabs[0];
        press(a, Button::Middle, s.x + 10.0, a.geom.tab_bar.t + 8.0);
    });
    assert_eq!(t.tab_count(), n + 1);
    // Right click: the tab menu, with file items for a saved file.
    let p = t.dir.join("menu.txt");
    std::fs::write(&p, "x").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&p)));
    t.render();
    for _ in 0..2 {
        testkit::expect(Prompt::Popup(String::new()));
        t.with(|a| {
            let s = *a.geom.tabs.last().unwrap();
            press(a, Button::Right, s.x + 10.0, a.geom.tab_bar.t + 8.0);
        });
        assert_eq!(testkit::pending(), 0);
        t.with(|a| a.activate(0));
        t.render();
    }
    testkit::expect(Prompt::Popup("Copy Path".into()));
    t.with(|a| {
        let i = a.ws.docs.len() - 1;
        let s = a.geom.tabs[i];
        press(a, Button::Right, s.x + 10.0, a.geom.tab_bar.t + 8.0);
    });
}

#[test]
fn find_bar_clicks() {
    let t = TestApp::new();
    t.set_text("one two one two");
    t.exec(Command::Replace);
    t.type_text("one");
    t.render();
    let hits: Vec<(RectF, FindButton)> = t.with(|a| a.find.hits.clone());
    let at = |b: FindButton| hits.iter().find(|(_, x)| *x == b).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        // Every toggle, then back.
        for b in [FindButton::Case, FindButton::Word, FindButton::Regex, FindButton::AllTabs] {
            let (x, y) = at(b);
            assert_eq!(a.area_at(x, y), Area::Find(b));
            press(a, Button::Left, x, y);
            forget_click(a);
            press(a, Button::Left, x, y);
            forget_click(a);
        }
        for b in [FindButton::Next, FindButton::Prev] {
            let (x, y) = at(b);
            press(a, Button::Left, x, y);
            forget_click(a);
        }
        // Clicking a field places the caret; a double click selects all of it.
        let (fx, fy) = at(FindButton::FindField);
        press(a, Button::Left, fx - 20.0, fy);
        press(a, Button::Left, fx - 20.0, fy);
        forget_click(a);
        let (rx, ry) = at(FindButton::ReplaceField);
        press(a, Button::Left, rx, ry);
        forget_click(a);
    });
    t.with(|a| {
        assert_eq!(a.focus, lightpad::app::Focus::Replace);
        a.find.find.set_text("one");
        a.find.repl.set_text("1");
    });
    t.render();
    let hits: Vec<(RectF, FindButton)> = t.with(|a| a.find.hits.clone());
    let at = |b: FindButton| hits.iter().find(|(_, x)| *x == b).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        let (x, y) = at(FindButton::ReplaceOne);
        press(a, Button::Left, x, y);
        forget_click(a);
        let (x, y) = at(FindButton::ReplaceAll);
        press(a, Button::Left, x, y);
        forget_click(a);
    });
    t.wait_work(10);
    assert_eq!(t.text(), "1 two 1 two");
    t.render();
    // The bar background, then a click in the text returns focus to the editor.
    t.with(|a| {
        let fb = a.geom.find_bar.unwrap();
        assert_eq!(a.area_at(fb.r - 2.0, fb.b - 2.0), Area::FindBar);
        press(a, Button::Left, fb.r - 2.0, fb.b - 2.0);
        forget_click(a);
        let (x, y) = mid(a.geom.text);
        press(a, Button::Left, x, y);
        assert_eq!(a.focus, lightpad::app::Focus::Editor);
    });
    // Toggle the replace row and close the bar.
    t.render();
    let hits: Vec<(RectF, FindButton)> = t.with(|a| a.find.hits.clone());
    let at = |b: FindButton| hits.iter().find(|(_, x)| *x == b).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        let (x, y) = at(FindButton::ToggleReplace);
        press(a, Button::Left, x, y);
        forget_click(a);
    });
    t.render();
    let hits: Vec<(RectF, FindButton)> = t.with(|a| a.find.hits.clone());
    let at = |b: FindButton| hits.iter().find(|(_, x)| *x == b).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        let (x, y) = at(FindButton::Close);
        press(a, Button::Left, x, y);
        assert!(a.geom.find_bar.is_none() || a.find.bar_height() == 0.0);
    });
}

#[test]
fn go_to_line_field_clicks() {
    let t = TestApp::new();
    t.set_text("a\nb\nc");
    t.exec(Command::GoToLine);
    t.type_text("2");
    t.render();
    let hits: Vec<(RectF, FindButton)> = t.with(|a| a.find.hits.clone());
    let (x, y) = hits.iter().find(|(_, b)| *b == FindButton::GotoField).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        press(a, Button::Left, x, y);
        // A click in the text closes it.
        forget_click(a);
        let (tx, ty) = mid(a.geom.text);
        press(a, Button::Left, tx, ty);
        assert!(a.find.goto.is_none());
    });
}
