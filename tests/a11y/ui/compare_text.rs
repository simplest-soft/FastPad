//! The comparison sides, text attributes and text rectangles.

use super::*;

#[test]
fn compare_view_exposes_both_sides_and_the_differences() {
    let t = TestApp::new();
    t.set_text("one\ntwo\nthree\nfour\nsix");
    t.exec(Command::NewTab);
    t.set_text("one\n2\nthree\nfour\nfive\nsix");
    t.with(|a| a.activate(0));
    testkit::expect(Prompt::Popup("Compare with Untitled 2".into()));
    t.key("Ctrl+D");
    t.wait_work(10);
    let root = root(&t);
    let view = find(&root, "Compare view").expect("compare view");
    // The left side has focus and is a read-only document with the text.
    let left = find(&view, "Left side: Untitled 1").unwrap();
    assert!(bool_prop(&left, UIA_HasKeyboardFocusPropertyId));
    let tp: ITextProvider2 = pattern(&left, UIA_TextPattern2Id).unwrap();
    unsafe {
        assert_eq!(range_text(&tp.DocumentRange().unwrap()), "one\ntwo\nthree\nfour\nsix");
        assert_eq!(tp.SupportedTextSelection().unwrap(), SupportedTextSelection_None);
        // The first difference was selected on opening: it is the selection.
        let sel = tp.GetCaretRange(std::ptr::null_mut()).unwrap();
        sel.ExpandToEnclosingUnit(TextUnit_Line).unwrap();
        assert_eq!(range_text(&sel), "two\n");
        assert!(!tp.GetVisibleRanges().unwrap().is_null());
        let r = tp.DocumentRange().unwrap();
        assert!(!r.GetBoundingRectangles().unwrap().is_null());
        r.ScrollIntoView(true).unwrap();
    }
    let right = find(&view, "Right side: Untitled 2").unwrap();
    let tp2: ITextProvider = pattern(&right, UIA_TextPatternId).unwrap();
    unsafe { assert!(range_text(&tp2.DocumentRange().unwrap()).contains("five")) };
    // The differences, described.
    let list = find(&view, "Differences").unwrap();
    let items: Vec<String> = children(&list).iter().map(|c| str_prop(c, UIA_NamePropertyId)).collect();
    assert_eq!(items, vec!["Difference 1 of 2. Changed: left line 2, right line 2", "Difference 2 of 2. Added: right line 5"]);
    assert!(find(&view, "2 difference(s)").is_some());
    let second: ISelectionItemProvider = pattern(&children(&list)[1], UIA_SelectionItemPatternId).unwrap();
    unsafe { second.Select().unwrap() };
    t.pump();
    t.with(|a| {
        assert_eq!(a.compare.as_ref().unwrap().current, Some(1));
        assert_eq!(a.status_msg, "Difference 2 of 2. Added: right line 5");
    });
    // Buttons.
    let root = super::ui::root(&t);
    let ws = find(&root, "Ignore whitespace").unwrap();
    let tg: IToggleProvider = pattern(&ws, UIA_TogglePatternId).unwrap();
    unsafe { tg.Toggle().unwrap() };
    t.wait_work(10);
    t.with(|a| assert!(a.compare.as_ref().unwrap().opts.ignore_whitespace));
    let prev = find(&super::ui::root(&t), "Previous difference").unwrap();
    assert_eq!(str_prop(&prev, UIA_AcceleratorKeyPropertyId), "Shift+F8");
    unsafe { ws.SetFocus().unwrap() };
    t.pump();
    unsafe { left.SetFocus().unwrap() };
    t.pump();
    let close = find(&super::ui::root(&t), "Close comparison").unwrap();
    let inv: IInvokeProvider = pattern(&close, UIA_InvokePatternId).unwrap();
    unsafe { inv.Invoke().unwrap() };
    t.pump();
    t.with(|a| assert!(a.compare.is_none()));
}

#[test]
fn compare_scroll_into_view_moves_to_the_line() {
    let t = TestApp::new();
    let long: String = (0..400).map(|i| format!("line {i}\n")).collect();
    t.set_text(&long);
    t.exec(Command::NewTab);
    t.set_text(&long.replace("line 350\n", "changed\n"));
    t.with(|a| a.activate(0));
    testkit::expect(Prompt::Popup("Compare with Untitled 2".into()));
    t.key("Ctrl+D");
    t.wait_work(10);
    t.with(|a| {
        a.compare.as_mut().unwrap().scroll = 0.0;
        a.render();
        let pos = a.compare.as_ref().unwrap().left_rope.line_to_char(200);
        a.a11y_action(ax::Action::ScrollTo(87, pos));
        assert!(a.compare.as_ref().unwrap().scroll > 100.0);
    });
}

#[test]
fn text_attributes_are_reported_and_found() {
    let t = TestApp::new();
    t.set_text("abc");
    let root = root(&t);
    let ed = find(&root, "Text editor").unwrap();
    let r = text_range(&ed, 0, 3);
    let (family, fg) = t.with(|a| (a.settings.font_family.clone(), a.look.pal.fg));
    unsafe {
        assert_eq!(attr(&r, UIA_FontNameAttributeId).Anonymous.Anonymous.Anonymous.bstrVal.to_string(), family);
        assert_eq!(attr(&r, UIA_FontSizeAttributeId).Anonymous.Anonymous.Anonymous.dblVal, 11.0);
        let rgb = u32::from(fg.r) | u32::from(fg.g) << 8 | u32::from(fg.b) << 16;
        assert_eq!(attr(&r, UIA_ForegroundColorAttributeId).Anonymous.Anonymous.Anonymous.lVal as u32, rgb);
        assert_eq!(attr(&r, UIA_BackgroundColorAttributeId).Anonymous.Anonymous.vt, windows::Win32::System::Variant::VT_I4);
        assert!(!attr(&r, UIA_IsItalicAttributeId).Anonymous.Anonymous.Anonymous.boolVal.as_bool());
        assert!(!attr(&r, UIA_IsReadOnlyAttributeId).Anonymous.Anonymous.Anonymous.boolVal.as_bool());
        // Others are not supported (the reserved value, an object).
        assert_eq!(attr(&r, UIA_CultureAttributeId).Anonymous.Anonymous.vt, windows::Win32::System::Variant::VT_UNKNOWN);
        // Attributes are uniform: a search finds the whole range or nothing.
        let found = r.FindAttribute(UIA_FontNameAttributeId, &uia::var_str(&family.to_uppercase()), false).unwrap();
        assert_eq!(range_text(&found), "abc");
        assert!(r.FindAttribute(UIA_FontSizeAttributeId, &uia::var_r8(11.0), true).is_ok_and(|x| !x.as_raw().is_null()));
        assert!(r.FindAttribute(UIA_FontSizeAttributeId, &uia::var_r8(12.0), false).is_err_and(|e| e.code().is_ok()));
        assert!(r.FindAttribute(UIA_IsReadOnlyAttributeId, &uia::var_bool(false), false).is_ok());
        assert!(r.FindAttribute(UIA_IsReadOnlyAttributeId, &uia::var_i4(0), false).is_err_and(|e| e.code().is_ok()));
        assert!(r.FindAttribute(UIA_ForegroundColorAttributeId, &uia::var_i4(rgb as i32), false).is_ok());
        assert!(r.FindAttribute(UIA_CultureAttributeId, &uia::var_i4(0), false).is_err_and(|e| e.code().is_ok()));
        assert!(r.FindAttribute(UIA_FontNameAttributeId, &VARIANT::default(), false).is_err_and(|e| e.code().is_ok()));
        // An empty range has no attribute runs.
        let empty = text_range(&ed, 1, 1);
        assert!(empty.FindAttribute(UIA_IsReadOnlyAttributeId, &uia::var_bool(false), false).is_err_and(|e| e.code().is_ok()));
    }
    // The preview is read-only, in its own font.
    t.with(|a| a.set_language(Some(lightpad::syntax::Lang::Markdown)));
    t.exec(Command::MarkdownPreview);
    let root = super::ui::root(&t);
    let pv = children(&root).into_iter().filter(|c| i4_prop(c, UIA_ControlTypePropertyId) == UIA_DocumentControlTypeId.0).nth(1).unwrap();
    let r = text_range(&pv, 0, 2);
    unsafe {
        assert!(attr(&r, UIA_IsReadOnlyAttributeId).Anonymous.Anonymous.Anonymous.boolVal.as_bool());
        assert_eq!(attr(&r, UIA_FontNameAttributeId).Anonymous.Anonymous.Anonymous.bstrVal.to_string(), "Segoe UI");
    }
}

#[test]
fn text_rectangles_come_from_the_text_layouts() {
    let t = TestApp::new();
    // A wide character: twice a column on screen, one character in the text.
    t.set_text("a\u{6F22}b\n\tx");
    let root = root(&t);
    let ed = find(&root, "Text editor").unwrap();
    let (cw, scale) = t.with(|a| (a.look.fonts.m.char_w, a.scale));
    let wide = rects(&text_range(&ed, 1, 2));
    assert_eq!(wide.len(), 1);
    assert!(wide[0][2] > 1.4 * f64::from(cw * scale), "{wide:?} vs column {cw}");
    // Two lines: one rectangle each; the tab spans to the tab stop.
    assert_eq!(rects(&text_range(&ed, 0, 7)).len(), 2);
    let tab = rects(&text_range(&ed, 4, 5));
    assert!(tab[0][2] > 3.5 * f64::from(cw * scale), "{tab:?}");
    // An empty range is a thin rectangle at its position.
    let caret = rects(&text_range(&ed, 2, 2));
    assert_eq!(caret.len(), 1);
    assert!((caret[0][0] - (wide[0][0] + wide[0][2])).abs() < 1.5);
    // Hit testing uses the layouts too: the right half of the wide character is still it.
    let tp: ITextProvider = pattern(&ed, UIA_TextPatternId).unwrap();
    unsafe {
        let r = tp.RangeFromPoint(UiaPoint { x: wide[0][0] + wide[0][2] * 0.3, y: wide[0][1] + 2.0 }).unwrap();
        r.ExpandToEnclosingUnit(TextUnit_Character).unwrap();
        assert_eq!(range_text(&r), "\u{6F22}");
    }
    // While the app is busy, positions are estimated from the snapshot.
    let busy = t.with(|_| rects(&text_range(&ed, 1, 2)));
    assert_eq!(busy.len(), 1);
    // Long lines and wrapped long lines.
    let long = "y".repeat(12_000);
    t.set_text(&long);
    let root = super::ui::root(&t);
    let ed = find(&root, "Text editor").unwrap();
    assert_eq!(rects(&text_range(&ed, 0, 3)).len(), 1);
    t.exec(Command::WordWrap);
    let root = super::ui::root(&t);
    let ed = find(&root, "Text editor").unwrap();
    assert!(rects(&text_range(&ed, 0, 400)).len() > 1);
    // Answers only go to the question they belong to.
    t.with(|a| {
        ax::answer_query(&a.uia.shared, 12345, |_| panic!("no question pending"));
        ax::lock(&a.uia.shared).query = Some((7, ax::Query::Rects(0, 0, 0)));
        ax::answer_query(&a.uia.shared, 8, |_| panic!("wrong token"));
        let shared = a.uia.shared.clone();
        ax::answer_query(&shared, 7, |q| a.a11y_query(q));
        assert!(ax::lock(&a.uia.shared).answer.is_none());
        assert!(a.a11y_query(&ax::Query::Point(lightpad::app::a11y::PREVIEW, 0.0, 0.0)).is_none());
    });
}
