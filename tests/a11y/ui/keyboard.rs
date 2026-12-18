//! Keyboard access: F6 regions, the tab strip and status bar, the comparison, colours, preview scrolling and the context menu.

use super::*;

#[test]
fn f6_moves_between_editor_find_bar_tabs_and_status_bar() {
    let t = TestApp::new();
    t.render();
    let first_status = t.with(|a| a.status_targets()[0]);
    // Editor, tab strip (the active tab), status bar (its first clickable item), editor.
    t.key("F6");
    t.with(|a| assert_eq!(a.focus, Focus::TabStrip(0)));
    t.key("F6");
    t.with(|a| assert_eq!(a.focus, Focus::Status(first_status)));
    t.key("F6");
    t.with(|a| assert_eq!(a.focus, Focus::Editor));
    t.exec(Command::Find);
    t.with(|a| assert_eq!(a.focus, Focus::Find));
    t.key("F6");
    t.with(|a| assert_eq!(a.focus, Focus::TabStrip(0)));
    t.key("Shift+F6");
    t.with(|a| assert_eq!(a.focus, Focus::Find));
    t.key("Shift+F6");
    t.with(|a| assert_eq!(a.focus, Focus::Editor));
    t.key("Escape");
    t.exec(Command::GoToLine);
    t.key("F6");
    t.with(|a| assert_eq!(a.focus, Focus::TabStrip(0)));
    t.key("Shift+F6");
    t.with(|a| assert_eq!(a.focus, Focus::Goto));
}

#[test]
fn tab_strip_and_status_bar_work_from_the_keyboard() {
    let t = TestApp::new();
    t.exec(Command::NewTab);
    t.exec(Command::NewTab);
    t.with(|a| a.focused = true);
    t.render();
    t.key("F6");
    t.with(|a| assert_eq!(a.focus, Focus::TabStrip(2)));
    // Arrows move the focus ring; the active tab changes only with Enter or Space.
    t.key("Left");
    t.key("Left");
    t.with(|a| assert_eq!((a.focus, a.ws.docs.active()), (Focus::TabStrip(0), 2)));
    t.key("Shift+Tab");
    t.with(|a| assert_eq!(a.focus, Focus::TabStrip(3)));
    t.key("Tab");
    t.key("Right");
    t.key("Up");
    t.key("Down");
    t.key("Space");
    t.with(|a| assert_eq!(a.ws.docs.active(), 1));
    t.key("Home");
    t.key("Enter");
    t.with(|a| assert_eq!(a.ws.docs.active(), 0));
    // A focus ring around the focused tab, and the system caret on it.
    let (r, accent) = t.with(|a| {
        a.render();
        assert!(a.sys_caret.is_some());
        (a.chrome_focus_rect().unwrap(), a.look.pal.accent)
    });
    assert_eq!(t.pixel(r.l + 0.5, r.t + r.h() / 2.0), Some(accent));
    // Typing and editing keys do nothing here; commands still work.
    t.type_text("x");
    assert_eq!(t.text(), "");
    assert!(!t.key("Ctrl+Left"));
    let root = root(&t);
    assert!(bool_prop(&find(&root, "Untitled 1").unwrap(), UIA_HasKeyboardFocusPropertyId));
    // Delete closes the focused tab; End then Enter is New tab.
    t.key("Delete");
    t.with(|a| assert_eq!(a.ws.docs.len(), 2));
    t.key("End");
    t.with(|a| assert_eq!(a.focus, Focus::TabStrip(2)));
    let root = super::ui::root(&t);
    assert!(bool_prop(&find(&root, "New tab").unwrap(), UIA_HasKeyboardFocusPropertyId));
    t.key("Enter");
    t.with(|a| assert_eq!((a.ws.docs.len(), a.focus), (3, Focus::Editor)));
    // The preview toggle is the last item when shown.
    t.with(|a| a.set_language(Some(lightpad::syntax::Lang::Markdown)));
    t.render();
    t.with(|a| a.focus = Focus::TabStrip(4));
    let root = super::ui::root(&t);
    assert!(bool_prop(&find(&root, "Markdown preview").unwrap(), UIA_HasKeyboardFocusPropertyId));
    t.key("Space");
    t.with(|a| assert!(a.doc().preview));
    t.key("Escape");
    t.with(|a| assert_eq!(a.focus, Focus::Editor));
    // The status bar: arrows between clickable items, Enter opens the item's menu.
    t.render();
    let targets = t.with(|a| a.status_targets());
    t.with(|a| a.focus = Focus::Status(targets[0]));
    t.key("Right");
    t.with(|a| assert_eq!(a.focus, Focus::Status(targets[1])));
    t.key("Left");
    t.key("Left");
    t.with(|a| assert_eq!(a.focus, Focus::Status(*targets.last().unwrap())));
    t.key("Tab");
    t.key("Shift+Tab");
    t.key("Home");
    t.key("End");
    t.key("Down");
    t.key("Up");
    t.with(|a| assert_eq!(a.focus, Focus::Status(*targets.last().unwrap())));
    let root = super::ui::root(&t);
    let wrap = find(&root, "Toggle word wrap").or_else(|| children(&find(&root, "Status").unwrap()).into_iter().find(|c| bool_prop(c, UIA_HasKeyboardFocusPropertyId)));
    assert!(wrap.is_some());
    let before = t.with(|a| a.wrap_on());
    t.with(|a| a.focus = Focus::Status(lightpad::app::logic::StatusKind::Wrap));
    t.key("Enter");
    t.with(|a| assert_ne!(a.wrap_on(), before));
    t.key("Escape");
    t.with(|a| assert_eq!(a.focus, Focus::Editor));
    // Focus from assistive technology.
    let root = super::ui::root(&t);
    let nt = find(&root, "New tab").unwrap();
    unsafe { nt.SetFocus().unwrap() };
    t.pump();
    t.with(|a| assert_eq!(a.focus, Focus::TabStrip(3)));
    let status_btn = children(&find(&super::ui::root(&t), "Status").unwrap()).into_iter().find(|c| bool_prop(c, UIA_IsKeyboardFocusablePropertyId)).unwrap();
    unsafe { status_btn.SetFocus().unwrap() };
    t.pump();
    t.with(|a| assert!(matches!(a.focus, Focus::Status(_))));
    let tab = find(&super::ui::root(&t), "Untitled 2").unwrap();
    unsafe { tab.SetFocus().unwrap() };
    t.pump();
    t.with(|a| assert_eq!(a.focus, Focus::TabStrip(0)));
    // Closing tabs keeps the focus on the strip.
    t.with(|a| {
        a.focus = Focus::TabStrip(9);
        a.render();
        assert_eq!(a.focus, Focus::TabStrip(a.tab_strip_len() - 1));
        a.focus = Focus::Status(lightpad::app::logic::StatusKind::Message);
        a.render();
        assert_eq!(a.focus, Focus::Editor);
    });
}

#[test]
fn compare_view_sides_and_toolbar_take_focus() {
    let t = TestApp::new();
    t.set_text("one\ntwo\tx");
    t.exec(Command::NewTab);
    t.set_text("one\n2\tx");
    t.with(|a| a.activate(0));
    testkit::expect(Prompt::Popup("Compare with Untitled 2".into()));
    t.key("Ctrl+D");
    t.wait_work(10);
    t.with(|a| a.focused = true);
    t.render();
    // Tab: left side, right side, then the toolbar.
    t.key("Tab");
    t.with(|a| assert_eq!(a.focus, Focus::CompareRight));
    let root = root(&t);
    assert!(bool_prop(&find(&root, "Right side: Untitled 2").unwrap(), UIA_HasKeyboardFocusPropertyId));
    let (r, accent) = t.with(|a| {
        a.render();
        (a.chrome_focus_rect().unwrap(), a.look.pal.accent)
    });
    assert_eq!(t.pixel(r.l + 0.5, r.t + 10.0), Some(accent));
    t.key("Down");
    t.type_text("q");
    t.key("Tab");
    t.with(|a| assert_eq!(a.focus, Focus::CompareButton(lightpad::app::compare::CompareButton::IgnoreWs)));
    let root = super::ui::root(&t);
    assert!(bool_prop(&find(&root, "Ignore whitespace").unwrap(), UIA_HasKeyboardFocusPropertyId));
    t.key("Space");
    t.wait_work(10);
    t.with(|a| assert!(a.compare.as_ref().unwrap().opts.ignore_whitespace));
    assert!(!t.key("Left"));
    t.key("Shift+Tab");
    t.key("Shift+Tab");
    t.with(|a| assert_eq!(a.focus, Focus::Editor));
    t.key("Shift+Tab");
    t.with(|a| assert_eq!(a.focus, Focus::CompareButton(lightpad::app::compare::CompareButton::Close)));
    // Esc from a control goes back to the left side first.
    t.key("Escape");
    t.with(|a| assert!(a.focus == Focus::Editor && a.compare.is_some()));
    assert!(!t.key("Enter"));
    // Hit testing on a side uses the text layout.
    let root = super::ui::root(&t);
    let right = find(&root, "Right side: Untitled 2").unwrap();
    let tp: ITextProvider = pattern(&right, UIA_TextPatternId).unwrap();
    let x = rects(&text_range(&right, 6, 7));
    unsafe {
        let p = tp.RangeFromPoint(UiaPoint { x: x[0][0] + 1.0, y: x[0][1] + 2.0 }).unwrap();
        p.ExpandToEnclosingUnit(TextUnit_Character).unwrap();
        assert_eq!(range_text(&p), "x");
        let p = tp.RangeFromPoint(UiaPoint { x: x[0][0] + 1.0, y: 100_000.0 }).unwrap();
        p.ExpandToEnclosingUnit(TextUnit_Character).unwrap();
    }
    // UIA focus on the right side and on a toolbar button.
    unsafe { right.SetFocus().unwrap() };
    t.pump();
    t.with(|a| assert_eq!(a.focus, Focus::CompareRight));
    unsafe { find(&super::ui::root(&t), "Refresh").unwrap().SetFocus().unwrap() };
    t.pump();
    t.with(|a| assert_eq!(a.focus, Focus::CompareButton(lightpad::app::compare::CompareButton::Refresh)));
    // Close, from its button.
    t.with(|a| a.focus = Focus::CompareButton(lightpad::app::compare::CompareButton::Close));
    t.key("Enter");
    t.with(|a| assert!(a.compare.is_none() && a.focus == Focus::Editor));
    t.with(|a| {
        a.focus = Focus::CompareRight;
        a.render();
        assert_eq!(a.focus, Focus::Editor);
    });
}

#[test]
fn syntax_colours_are_text_attributes() {
    let t = TestApp::new();
    t.with(|a| a.set_language(Some(lightpad::syntax::Lang::Rust)));
    t.set_text("fn main() {}\n// note\n");
    let root = root(&t);
    let ed = find(&root, "Text editor").unwrap();
    let (fg, kw) = t.with(|a| {
        let c = |c: Color| u32::from(c.r) | u32::from(c.g) << 8 | u32::from(c.b) << 16;
        (c(a.look.pal.fg), c(a.look.pal.tokens[Tok::Keyword as usize]))
    });
    unsafe {
        // "fn" is a keyword; the whole line has several colours.
        assert_eq!(attr(&text_range(&ed, 0, 2), UIA_ForegroundColorAttributeId).Anonymous.Anonymous.Anonymous.lVal as u32, kw);
        assert_eq!(attr(&text_range(&ed, 0, 12), UIA_ForegroundColorAttributeId).Anonymous.Anonymous.vt, windows::Win32::System::Variant::VT_UNKNOWN);
        assert_eq!(attr(&text_range(&ed, 3, 3), UIA_ForegroundColorAttributeId).Anonymous.Anonymous.Anonymous.lVal as u32, fg);
        // FindAttribute finds a run of that colour, forwards or backwards.
        let doc = text_range(&ed, 0, 21);
        let f = doc.FindAttribute(UIA_ForegroundColorAttributeId, &uia::var_i4(kw as i32), false).unwrap();
        assert_eq!(range_text(&f), "fn");
        let b = doc.FindAttribute(UIA_ForegroundColorAttributeId, &uia::var_i4(fg as i32), true).unwrap();
        assert!(!range_text(&b).is_empty());
        assert!(doc.FindAttribute(UIA_ForegroundColorAttributeId, &uia::var_i4(0x123456), false).is_err_and(|e| e.code().is_ok()));
        assert!(doc.FindAttribute(UIA_ForegroundColorAttributeId, &uia::var_bool(true), false).is_err_and(|e| e.code().is_ok()));
    }
    // While the app is busy, the default colour.
    t.with(|_| unsafe {
        let v = attr(&text_range(&ed, 0, 2), UIA_ForegroundColorAttributeId);
        assert_eq!(v.Anonymous.Anonymous.Anonymous.lVal as u32, fg);
    });
    t.with(|a| {
        // Plain text: one run. Highlighting off: one run.
        a.settings.syntax_highlighting = false;
        match a.a11y_query(&ax::Query::Runs(lightpad::app::a11y::EDITOR, 0, 5)) {
            Some(ax::Answer::Runs(r)) => assert_eq!(r.len(), 1),
            _ => panic!(),
        }
    });
}

#[test]
fn screen_readers_can_scroll_the_preview() {
    let t = TestApp::new();
    t.with(|a| a.set_language(Some(lightpad::syntax::Lang::Markdown)));
    let md: String = (0..200).map(|i| format!("Paragraph {i}.\n\n")).collect();
    t.set_text(&md);
    t.exec(Command::MarkdownPreview);
    let root = root(&t);
    let pv = children(&root)
        .into_iter()
        .find(|c| str_prop(c, UIA_NamePropertyId) == "Markdown preview" && i4_prop(c, UIA_ControlTypePropertyId) == UIA_DocumentControlTypeId.0)
        .unwrap();
    let tp: ITextProvider = pattern(&pv, UIA_TextPatternId).unwrap();
    unsafe {
        let r = tp.RangeFromPoint(UiaPoint { x: 0.0, y: 0.0 }).unwrap();
        drop(r);
        let r = tp.DocumentRange().unwrap();
        let found = r.FindText(&BSTR::from("Paragraph 150."), false, false).unwrap();
        found.ScrollIntoView(true).unwrap();
    }
    t.pump();
    t.with(|a| assert!(a.preview.scroll > 100.0));
    // Already on screen: no scrolling.
    let s = t.with(|a| {
        a.preview_scroll_to(a.preview.text.len());
        a.preview.scroll
    });
    t.with(|a| {
        a.preview_scroll_to(0);
        assert!(a.preview.scroll < s);
        let now = a.preview.scroll;
        a.preview_scroll_to(1);
        assert_eq!(a.preview.scroll, now);
    });
}

#[test]
fn context_menu_opens_from_the_keyboard() {
    let t = TestApp::new();
    t.set_text("abc def");
    t.render();
    testkit::expect(Prompt::Popup("Select All".into()));
    assert!(t.key("Shift+F10"));
    t.with(|a| assert_eq!(a.doc().editor.primary().end() - a.doc().editor.primary().start(), 7));
    t.set_caret(0);
    testkit::expect(Prompt::Popup(String::new()));
    t.with(|a| a.on_key_down(VK_APPS.0, false, false, false));
    assert_eq!(testkit::pending(), 0);
    // Not from the find bar.
    t.exec(Command::Find);
    t.with(|a| a.keyboard_context_menu());
}
