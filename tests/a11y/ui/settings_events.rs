//! Windows accessibility settings, the system caret, events and actions from assistive technology.

use super::*;

#[test]
fn windows_text_size_scales_the_chrome() {
    let t = TestApp::new();
    let before = t.with(|a| {
        a.render();
        (a.geom.tab_bar.h(), a.geom.status.unwrap().h(), a.look.fonts.ui_m.line_h)
    });
    t.with(|a| a.set_a11y_settings(settings(|s| s.text_scale = 1.5)));
    t.exec(Command::Replace);
    t.with(|a| {
        a.render();
        assert!((a.geom.tab_bar.h() - before.0 * 1.5).abs() < 0.01);
        assert!((a.geom.status.unwrap().h() - before.1 * 1.5).abs() < 0.01);
        assert!(a.look.fonts.ui_m.line_h > before.2 * 1.3);
        // Every find-bar control fits in the bar.
        let bar = a.geom.find_bar.unwrap();
        for (r, _) in &a.find.hits {
            assert!(r.t >= bar.t && r.b <= bar.b + 0.01, "{r:?} outside {bar:?}");
        }
    });
    t.exec(Command::ShowShortcuts);
    t.with(|a| {
        a.render();
        let rows = a.keys_rows_visible();
        a.set_a11y_settings(A11ySettings::default());
        a.render();
        assert!(a.keys_rows_visible() > rows);
    });
}

#[test]
fn contrast_theme_caret_and_blink_settings_apply() {
    let t = TestApp::new();
    t.with(|a| {
        a.set_a11y_settings(settings(|s| s.high_contrast = true));
        assert!(a.look.pal.high_contrast);
        a.set_a11y_settings(settings(|s| {
            s.caret_width = 4;
            s.caret_blink_ms = None;
        }));
        assert!(!a.look.pal.high_contrast);
        assert!(!a.caret.blinking, "blinking is off in Windows");
        a.render();
        let w = a.caret_rects[0].w();
        assert!((w - 4.0).abs() < 0.01, "caret width {w}");
        a.set_a11y_settings(A11ySettings::default());
        a.reset_blink();
        assert!(a.caret.blinking);
        // Same settings again: nothing to do.
        a.set_a11y_settings(A11ySettings::default());
        a.refresh_system_settings();
    });
}

#[test]
fn system_caret_follows_the_drawn_caret() {
    let t = TestApp::new();
    t.set_text("abc");
    t.set_caret(2);
    t.render();
    let first = t.with(|a| a.sys_caret).expect("system caret");
    t.set_caret(0);
    t.render();
    let second = t.with(|a| a.sys_caret).unwrap();
    assert!(second.0 < first.0);
    t.with(|a| {
        a.drop_system_caret();
        assert!(a.sys_caret.is_none());
        a.drop_system_caret();
    });
}

#[test]
fn events_are_raised_after_the_app_borrow() {
    let t = TestApp::new();
    // Events wait in the queue (when a UIA client listens on this machine) and are raised by
    // the next WM_APP_A11Y, outside the app's borrow.
    let shared = t.with(|a: &mut App| {
        a.set_status("Saved.");
        a.render();
        uia::announce(&a.uia.shared, "hello");
        uia::announce(&a.uia.shared, "");
        // Unknown actions are ignored.
        a.a11y_action(ax::Action::Invoke(999_999));
        a.a11y_action(ax::Action::Select(999, 0, 0));
        a.run_a11y_actions();
        a.uia.shared.clone()
    });
    t.pump();
    let s = ax::lock(&shared);
    assert!(s.events.is_empty() && !s.posted);
    assert!(s.actions.is_empty());
}

#[test]
fn selection_patterns_hit_testing_and_window_messages() {
    let t = TestApp::new();
    t.set_text("abc");
    t.exec(Command::NewTab);
    let root = root(&t);
    let list = find(&root, "Open documents").unwrap();
    let tabs = children(&list);
    // Automation ids are stable and unique per kind.
    assert!(str_prop(&tabs[0], UIA_AutomationIdPropertyId).starts_with("Tab"));
    let newtab = find(&root, "New tab").unwrap();
    assert_eq!(str_prop(&newtab, UIA_AutomationIdPropertyId), "Newtab");
    assert_eq!(str_prop(&newtab, UIA_FrameworkIdPropertyId), "Lightpad");
    assert!(!bool_prop(&newtab, UIA_IsOffscreenPropertyId));
    let sel: ISelectionProvider = pattern(&list, UIA_SelectionPatternId).unwrap();
    let active: ISelectionItemProvider = pattern(&tabs[1], UIA_SelectionItemPatternId).unwrap();
    let other: ISelectionItemProvider = pattern(&tabs[0], UIA_SelectionItemPatternId).unwrap();
    unsafe {
        assert!(!sel.GetSelection().unwrap().is_null());
        assert!(active.IsSelected().unwrap().as_bool());
        assert!(active.AddToSelection().is_ok());
        assert!(active.RemoveFromSelection().is_err());
        assert!(other.AddToSelection().is_err());
        assert!(other.RemoveFromSelection().is_ok());
        assert!(active.SelectionContainer().is_ok());
        let tp: ITextProvider2 = pattern(&find(&root, "Text editor").unwrap(), UIA_TextPattern2Id).unwrap();
        assert!(tp.RangeFromChild(None).is_err());
        assert!(tp.RangeFromAnnotation(None).is_err());
        assert!(tp.GetCaretRange(std::ptr::null_mut()).is_ok());
    }
    // Hit testing in screen pixels.
    let froot: IRawElementProviderFragmentRoot = root.cast().unwrap();
    unsafe {
        let r = tabs[1].BoundingRectangle().unwrap();
        let hit = froot.ElementProviderFromPoint(r.left + r.width / 2.0, r.top + r.height / 2.0).unwrap();
        assert_eq!(str_prop(&hit, UIA_NamePropertyId), "Untitled 2");
        assert!(froot.ElementProviderFromPoint(-30000.0, -30000.0).is_err());
    }
    // WM_GETOBJECT: only the UIA root object id is answered.
    let (hwnd, shared) = t.with(|a| (a.hwnd, a.uia.shared.clone()));
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    assert!(uia::on_get_object(&shared, hwnd, WPARAM(0), LPARAM(-4)).is_none());
    assert!(uia::on_get_object(&shared, hwnd, WPARAM(0), LPARAM(UiaRootObjectId as isize)).is_some());
    // The real settings can be read (values depend on the machine).
    let s = lightpad::platform::a11y_settings();
    assert!((1.0..=2.25).contains(&s.text_scale) && (1..=20).contains(&s.caret_width));
    let _ = lightpad::platform::sys_color(5);
}

#[test]
fn more_actions_from_assistive_technology() {
    let t = TestApp::new();
    t.set_text("abc");
    let root = root(&t);
    let invoke = |name: &str| {
        let r = super::ui::root(&t);
        let el = find(&r, name).unwrap_or_else(|| panic!("no {name}"));
        let inv: IInvokeProvider = pattern(&el, UIA_InvokePatternId).unwrap();
        unsafe { inv.Invoke().unwrap() };
        t.pump();
    };
    invoke("New tab");
    assert_eq!(t.tab_count(), 2);
    // Focusing a tab activates it.
    let list = find(&super::ui::root(&t), "Open documents").unwrap();
    unsafe { children(&list)[0].SetFocus().unwrap() };
    t.pump();
    t.with(|a| assert_eq!(a.ws.docs.active(), 0));
    // Status items: word wrap, and a non-clickable one.
    let wrap = t.with(|a| a.doc().word_wrap);
    let status = find(&super::ui::root(&t), "Status").unwrap();
    for c in children(&status) {
        if str_prop(&c, UIA_HelpTextPropertyId) == "Toggle word wrap" {
            let inv: IInvokeProvider = pattern(&c, UIA_InvokePatternId).unwrap();
            unsafe { inv.Invoke().unwrap() };
        }
    }
    t.pump();
    t.with(|a| assert_ne!(a.doc().word_wrap, wrap));
    t.with(|a| a.a11y_action(ax::Action::Invoke(70 + 3)));
    // Shortcuts editor: change (then cancel), remove and reset.
    t.exec(Command::ShowShortcuts);
    invoke("Change shortcut");
    t.with(|a| assert!(a.keys.as_ref().unwrap().recording.is_some()));
    t.key("Escape");
    invoke("Remove shortcut");
    invoke("Reset shortcut");
    t.with(|a| a.a11y_action(ax::Action::Invoke(43)));
    t.with(|a| assert!(a.keys.is_none()));
    drop(root);
}
