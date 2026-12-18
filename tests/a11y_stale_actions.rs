//! Requests from assistive technology can arrive after the UI changed: actions on tabs, buttons,
//! fields and rows that no longer exist (or are not shown) change nothing. A request to show an
//! editor line that is off screen scrolls to it.

use lightpad::a11y::Action;
use lightpad::app::a11y::{COMPARE_BUTTON, COMPARE_LEFT, EDITOR, KEYS_CHANGE, KEYS_FILTER, SHORTCUT, STATUS_ITEM, TAB, TAB_CLOSE};
use lightpad::app::{App, Focus};
use lightpad::testkit::{self, TestApp};

/// What an action could change, to check that nothing did.
fn state(a: &App) -> String {
    format!(
        "{} {} {:?} {:?} {:?} {} {} {} {} {:?}",
        a.ws.docs.len(),
        a.ws.docs.active(),
        a.doc().editor.text(),
        a.doc().editor.selections(),
        a.focus,
        a.doc().view.scroll_line,
        a.keys.is_some(),
        a.compare.is_some(),
        a.find.find.text(),
        a.find.goto.as_ref().map(|g| g.text())
    )
}

#[test]
fn actions_on_elements_that_are_gone_change_nothing() {
    let t = TestApp::new();
    t.set_text("some text\n");
    t.render();
    let before = t.with(|a| state(a));
    let gone = 0x0FFF_FFF0;
    let mut actions = vec![
        Action::Invoke(TAB | gone),
        Action::Focus(TAB | gone),
        Action::Invoke(TAB_CLOSE | gone),
        // The shortcuts editor, the comparison and the go-to-line bar are closed.
        Action::Invoke(SHORTCUT | 5),
        Action::Invoke(COMPARE_BUTTON),
        Action::ScrollTo(COMPARE_LEFT, 0),
        Action::Invoke(KEYS_CHANGE),
        Action::SetValue(13, "12".into()),
        Action::SetValue(KEYS_FILTER, "save".into()),
        // No such field.
        Action::SetValue(99, "x".into()),
    ];
    // Find-bar ids of no control (or of controls not shown).
    actions.extend((11..=23).map(Action::Focus));
    for action in actions {
        let what = format!("{action:?}");
        t.with(|a| {
            a.a11y_action(action);
            assert_eq!(state(a), before, "{what}");
        });
    }
    // Status items: those on the status bar take the focus; the others change nothing.
    for id in STATUS_ITEM..STATUS_ITEM + 10 {
        t.with(|a| {
            a.a11y_action(Action::Focus(id));
            if matches!(a.focus, Focus::Status(_)) {
                a.focus = Focus::Editor;
            }
            assert_eq!(state(a), before, "Focus({id})");
        });
    }
    assert_eq!(testkit::pending(), 0);
}

#[test]
fn showing_an_editor_line_off_screen_scrolls_to_it() {
    let t = TestApp::new();
    t.set_text(&"line\n".repeat(1000));
    t.render();
    let pos = t.with(|a| a.doc().editor.line_start(800));
    t.with(|a| a.a11y_action(Action::ScrollTo(EDITOR, pos)));
    t.with(|a| assert_eq!(a.doc().view.scroll_line, 797.0));
    // Already on screen: no scrolling.
    t.render();
    let pos = t.with(|a| a.doc().editor.line_start(801));
    t.with(|a| {
        a.a11y_action(Action::ScrollTo(EDITOR, pos));
        assert_eq!(a.doc().view.scroll_line, 797.0);
    });
}
