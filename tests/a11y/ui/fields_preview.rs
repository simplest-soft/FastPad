//! Find fields, the preview with its links, selection outlines and target sizes.

use super::*;

#[test]
fn find_fields_have_the_text_pattern_and_the_system_caret() {
    let t = TestApp::new();
    t.exec(Command::Find);
    t.type_text("hello");
    t.with(|a| a.focused = true);
    let root = root(&t);
    let field = find(&root, "Find").unwrap();
    assert!(bool_prop(&field, UIA_IsTextPatternAvailablePropertyId));
    let tp: ITextProvider = pattern(&field, UIA_TextPatternId).unwrap();
    unsafe {
        assert_eq!(range_text(&tp.DocumentRange().unwrap()), "hello");
        let sel = tp.GetSelection().unwrap();
        assert!(!sel.is_null());
    }
    // Exact character positions inside the field.
    let r = rects(&text_range(&field, 1, 2));
    let fr = unsafe { field.BoundingRectangle().unwrap() };
    assert_eq!(r.len(), 1);
    assert!(r[0][0] > fr.left && r[0][0] + r[0][2] < fr.left + fr.width && r[0][2] > 1.0, "{r:?} in {fr:?}");
    unsafe {
        let p = tp.RangeFromPoint(UiaPoint { x: r[0][0] + 1.0, y: r[0][1] + 2.0 }).unwrap();
        p.ExpandToEnclosingUnit(TextUnit_Character).unwrap();
        assert_eq!(range_text(&p), "e");
        let p = tp.RangeFromPoint(UiaPoint { x: fr.left + fr.width - 2.0, y: r[0][1] + 2.0 }).unwrap();
        assert_eq!(range_text(&p), "");
    }
    // The hidden system caret is the field's caret (for magnifiers).
    t.with(|a| {
        let c = a.uia.field_caret.unwrap();
        let s = a.sys_caret.unwrap();
        assert_eq!(s.0, (c.l * a.scale).round() as i32);
        assert_eq!(s.1, (c.t * a.scale).round() as i32);
    });
    // A focused bar button has keyboard focus for assistive technology too.
    t.key("Tab");
    let root = super::ui::root(&t);
    let case = find(&root, "Match case").unwrap();
    assert!(bool_prop(&case, UIA_HasKeyboardFocusPropertyId));
    assert!(bool_prop(&case, UIA_IsKeyboardFocusablePropertyId));
    let next = find(&root, "Next match").unwrap();
    unsafe { next.SetFocus().unwrap() };
    t.pump();
    t.with(|a| assert_eq!(a.focus, Focus::FindButton(lightpad::app::find::FindButton::Next)));
    // The shortcuts filter is a text field too.
    t.exec(Command::ShowShortcuts);
    t.type_text("sav");
    let root = super::ui::root(&t);
    let f = find(&root, "Filter shortcuts").unwrap();
    let tp: ITextProvider = pattern(&f, UIA_TextPatternId).unwrap();
    unsafe { assert_eq!(range_text(&tp.DocumentRange().unwrap()), "sav") };
}

#[test]
fn markdown_preview_takes_focus_and_exposes_links() {
    let t = TestApp::new();
    t.with(|a| a.set_language(Some(lightpad::syntax::Lang::Markdown)));
    let mut md = String::from("# Title\n\nSee [the docs](https://example.com/docs) and [notes](#notes).\n\n");
    for i in 0..150 {
        md.push_str(&format!("Paragraph {i}.\n\n"));
    }
    md.push_str("[last](mailto:x@example.com)\n");
    t.set_text(&md);
    t.exec(Command::MarkdownPreview);
    t.with(|a| a.focused = true);
    let root = root(&t);
    // Links are hyperlinks inside the preview.
    let link = find(&root, "the docs").expect("link");
    assert_eq!(i4_prop(&link, UIA_ControlTypePropertyId), UIA_HyperlinkControlTypeId.0);
    assert_eq!(str_prop(&link, UIA_ValueValuePropertyId), "https://example.com/docs");
    let inv: IInvokeProvider = pattern(&link, UIA_InvokePatternId).unwrap();
    unsafe { inv.Invoke().unwrap() };
    t.pump();
    assert!(testkit::opened().contains(&"https://example.com/docs".to_string()));
    assert!(find(&root, "last").is_some());
    // F6 moves focus to the preview, where keys scroll and Tab walks the links.
    t.key("F6");
    t.with(|a| assert_eq!(a.focus, Focus::Preview));
    let root = super::ui::root(&t);
    let pv = children(&root)
        .into_iter()
        .find(|c| str_prop(c, UIA_NamePropertyId) == "Markdown preview" && i4_prop(c, UIA_ControlTypePropertyId) == UIA_DocumentControlTypeId.0)
        .unwrap();
    assert!(bool_prop(&pv, UIA_HasKeyboardFocusPropertyId));
    // Its text has a geometry now.
    assert!(!rects(&text_range(&pv, 0, 5)).is_empty());
    let tp: ITextProvider = pattern(&pv, UIA_TextPatternId).unwrap();
    let r0 = rects(&text_range(&pv, 0, 1))[0];
    unsafe {
        let p = tp.RangeFromPoint(UiaPoint { x: r0[0] + 1.0, y: r0[1] + 2.0 }).unwrap();
        p.ExpandToEnclosingUnit(TextUnit_Character).unwrap();
        assert_eq!(range_text(&p), "T");
    }
    let before = t.text();
    t.type_text("zz");
    assert_eq!(t.text(), before, "typing does not edit the hidden editor");
    assert!(!t.key("Left"));
    t.key("Down");
    t.key("PageDown");
    t.with(|a| assert!(a.preview.scroll > 0.0));
    t.key("Ctrl+End");
    let end = t.with(|a| a.preview.scroll);
    t.key("PageUp");
    t.key("Up");
    t.with(|a| assert!(a.preview.scroll < end));
    t.key("Ctrl+Home");
    t.with(|a| assert_eq!(a.preview.scroll, 0.0));
    t.key("Tab");
    t.with(|a| assert_eq!(a.preview.focus_link, Some(0)));
    t.render();
    let root = super::ui::root(&t);
    assert!(bool_prop(&find(&root, "the docs").unwrap(), UIA_HasKeyboardFocusPropertyId));
    t.key("Shift+Tab");
    t.with(|a| assert_eq!(a.preview.focus_link.map(|i| a.preview.links[i].1.clone()), Some("mailto:x@example.com".to_string())));
    t.with(|a| assert!(a.preview.scroll > 0.0, "the focused link is scrolled into view"));
    t.render();
    t.with(|a| assert!(a.sys_caret.is_some()));
    t.key("Enter");
    assert!(testkit::opened().contains(&"mailto:x@example.com".to_string()));
    t.key("Tab");
    t.key("Tab");
    t.key("Enter");
    // A same-page link opens nothing.
    assert_eq!(testkit::opened().len(), 2);
    // Commands still work; Esc returns to the editor.
    t.key("Ctrl+F");
    t.with(|a| assert_eq!(a.focus, Focus::Find));
    // F6 cycles editor, bar, preview, tab strip and status bar.
    t.key("F6");
    t.with(|a| assert_eq!(a.focus, Focus::Preview));
    t.key("F6");
    t.with(|a| assert_eq!(a.focus, Focus::TabStrip(0)));
    t.key("Shift+F6");
    t.with(|a| assert_eq!(a.focus, Focus::Preview));
    t.key("Escape");
    t.with(|a| assert_eq!(a.focus, Focus::Editor));
    // Focus from assistive technology.
    let root = super::ui::root(&t);
    let link = find(&root, "notes").unwrap();
    unsafe { link.SetFocus().unwrap() };
    t.pump();
    t.with(|a| assert_eq!(a.focus, Focus::Preview));
    unsafe { find(&super::ui::root(&t), "Text editor").unwrap().SetFocus().unwrap() };
    t.pump();
    unsafe { pv.SetFocus().unwrap() };
    t.pump();
    t.with(|a| assert_eq!((a.focus, a.preview.focus_link), (Focus::Preview, None)));
    // Closing the preview gives focus back to the editor.
    t.exec(Command::MarkdownPreview);
    t.render();
    t.with(|a| assert_eq!(a.focus, Focus::Editor));
    t.key("Escape");
    t.with(|a| assert!(!a.preview_key(0x41, false, false, false)));
}

#[test]
fn selections_are_outlined() {
    let t = TestApp::new();
    t.set_text("abc\nabcdef\nab");
    t.with(|a| {
        a.doc_mut().editor.set_selections(vec![lightpad::editor::Selection::new(1, 8)]);
        a.focused = true;
        a.render();
    });
    let (r, border, sel) = t.with(|a| {
        let r = match a.a11y_query(&ax::Query::Rects(lightpad::app::a11y::EDITOR, 4, 5)) {
            Some(ax::Answer::Rects(v)) => v[0],
            _ => panic!(),
        };
        (r, a.look.pal.selection_border, a.look.pal.selection)
    });
    // The left edge of the second row (the selection starts at its first character there).
    let edge = (0..4).map(|k| t.pixel(r.l - 1.0 + k as f32 * 0.5, r.t + r.h() / 2.0)).collect::<Vec<_>>();
    assert!(edge.contains(&Some(border)), "{edge:?}");
    // Just inside the edge: the selection colour.
    assert_eq!(t.pixel(r.l + 1.5, r.t + 1.5), Some(sel));
    // Without focus, a grey outline.
    let inactive = t.with(|a| {
        a.focused = false;
        a.render();
        a.look.pal.selection_border_inactive
    });
    let edge = (0..4).map(|k| t.pixel(r.l - 1.0 + k as f32 * 0.5, r.t + r.h() / 2.0)).collect::<Vec<_>>();
    assert!(!edge.contains(&Some(border)), "{edge:?}");
    assert!(edge.contains(&Some(inactive)), "{edge:?}");
    // Extending the selection redraws the outline of the rows around it.
    t.with(|a| {
        a.focused = true;
        a.render();
        a.doc_mut().editor.set_selections(vec![lightpad::editor::Selection::new(1, 13)]);
        a.render();
    });
}

#[test]
fn tab_close_targets_are_24_dips() {
    let t = TestApp::new();
    t.exec(Command::NewTab);
    let r = t.with(|a| {
        a.render();
        a.geom.tab_close[1]
    });
    assert_eq!((r.w(), r.h()), (24.0, 24.0));
    t.with(|a| assert!(matches!(a.area_at(r.l + 1.0, r.t + 1.0), lightpad::app::input::Area::TabClose(1))));
}

#[test]
fn windows_text_size_enlarges_the_editor_font_unless_turned_off() {
    let t = TestApp::new();
    let base = t.with(|a| a.look.fonts.m.line_h);
    t.with(|a| a.set_a11y_settings(settings(|s| s.text_scale = 1.5)));
    let big = t.with(|a| a.look.fonts.m.line_h);
    assert!(big > base * 1.3, "{base} -> {big}");
    let mut s = t.with(|a| a.settings.clone());
    s.follow_text_size = false;
    t.with(|a| a.apply_settings(s));
    let off = t.with(|a| a.look.fonts.m.line_h);
    assert!((off - base).abs() < 0.01);
    assert!(!lightpad::config::Settings::parse("{\"follow_text_size\": false}").settings.follow_text_size);
}
