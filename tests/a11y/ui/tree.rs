//! The UIA tree: tabs, editor, status bar, find bar, shortcuts editor, preview and comparison.

use super::*;

#[test]
fn window_exposes_tabs_editor_and_status_bar() {
    let t = TestApp::new();
    t.set_text("hello world\nsecond line");
    t.exec(Command::NewTab);
    let root = root(&t);
    let names: Vec<String> = children(&root).iter().map(|c| str_prop(c, UIA_NamePropertyId)).collect();
    assert_eq!(names[0], "Open documents");
    assert!(names.contains(&"New tab".to_string()), "{names:?}");
    assert!(names.contains(&"Status".to_string()), "{names:?}");
    // Root: the window's own provider supplies the name and type.
    let simple: IRawElementProviderSimple = root.cast().unwrap();
    unsafe {
        assert!(simple.HostRawElementProvider().is_ok());
        assert_eq!(simple.ProviderOptions().unwrap(), ProviderOptions_ServerSideProvider);
        assert!(root.GetRuntimeId().unwrap().is_null());
    }
    // Tabs.
    let list = find(&root, "Open documents").unwrap();
    assert_eq!(i4_prop(&list, UIA_ControlTypePropertyId), UIA_TabControlTypeId.0);
    let tabs: Vec<IRawElementProviderFragment> = children(&list);
    assert_eq!(tabs.len(), 2);
    assert_eq!(i4_prop(&tabs[0], UIA_ControlTypePropertyId), UIA_TabItemControlTypeId.0);
    assert_eq!(str_prop(&tabs[0], UIA_ItemStatusPropertyId), "Modified");
    let item: ISelectionItemProvider = pattern(&tabs[0], UIA_SelectionItemPatternId).unwrap();
    unsafe {
        assert!(!item.IsSelected().unwrap().as_bool());
        item.Select().unwrap();
    }
    let sel: ISelectionProvider = pattern(&list, UIA_SelectionPatternId).unwrap();
    unsafe {
        assert!(!sel.CanSelectMultiple().unwrap().as_bool());
        assert!(sel.IsSelectionRequired().unwrap().as_bool());
    }
    t.pump();
    t.with(|a| assert_eq!(a.ws.docs.active(), 0));
    // Parent, siblings, root, bounding box, runtime id.
    unsafe {
        let parent = nav(&tabs[0], NavigateDirection_Parent).unwrap();
        assert_eq!(str_prop(&parent, UIA_NamePropertyId), "Open documents");
        assert!(nav(&tabs[1], NavigateDirection_NextSibling).is_none());
        assert!(nav(&tabs[0], NavigateDirection_PreviousSibling).is_none());
        assert!(nav(&root, NavigateDirection_Parent).is_none());
        assert!(tabs[0].FragmentRoot().is_ok());
        assert!(tabs[0].BoundingRectangle().unwrap().width > 0.0);
        assert!(!tabs[0].GetRuntimeId().unwrap().is_null());
        assert!(tabs[0].GetEmbeddedFragmentRoots().unwrap().is_null());
    }
    // The editor is a document with the text pattern, and has focus.
    let ed = find(&root, "Text editor").unwrap();
    assert_eq!(i4_prop(&ed, UIA_ControlTypePropertyId), UIA_DocumentControlTypeId.0);
    assert!(bool_prop(&ed, UIA_HasKeyboardFocusPropertyId));
    assert!(bool_prop(&ed, UIA_IsTextPattern2AvailablePropertyId));
    let froot: IRawElementProviderFragmentRoot = root.cast().unwrap();
    unsafe {
        let f = froot.GetFocus().unwrap();
        assert_eq!(str_prop(&f, UIA_NamePropertyId), "Text editor");
    }
    // Status items, the clickable ones as buttons.
    let status = find(&root, "Status").unwrap();
    let items = children(&status);
    let pos = items.iter().find(|c| str_prop(c, UIA_NamePropertyId).starts_with("Ln ")).expect("position item");
    assert_eq!(i4_prop(pos, UIA_ControlTypePropertyId), UIA_ButtonControlTypeId.0);
    assert_eq!(str_prop(pos, UIA_HelpTextPropertyId), "Go to line");
    // Closing a tab through its close button (answer "No" to saving).
    let close = find(&tabs[0], "Close Untitled 1").unwrap();
    let inv: IInvokeProvider = pattern(&close, UIA_InvokePatternId).unwrap();
    testkit::expect(Prompt::Message(lightpad::platform::Answer::No));
    unsafe { inv.Invoke().unwrap() };
    t.pump();
    assert_eq!(t.tab_count(), 1);
    // Gone elements report "not available".
    let s: IRawElementProviderSimple = tabs[0].cast().unwrap();
    t.render();
    unsafe {
        let e = s.GetPropertyValue(UIA_NamePropertyId).err().expect("element gone");
        assert_eq!(e.code().0 as u32, UIA_E_ELEMENTNOTAVAILABLE);
    }
}

#[test]
fn editor_text_pattern_reads_moves_and_selects() {
    let t = TestApp::new();
    t.set_text("one two three\nfour five");
    t.set_caret(4);
    let root = root(&t);
    let ed = find(&root, "Text editor").unwrap();
    let tp: ITextProvider2 = pattern(&ed, UIA_TextPattern2Id).unwrap();
    unsafe {
        let doc = tp.DocumentRange().unwrap();
        assert_eq!(range_text(&doc), "one two three\nfour five");
        assert_eq!(doc.GetText(3).unwrap().to_string(), "one");
        assert_eq!(tp.SupportedTextSelection().unwrap(), SupportedTextSelection_Multiple);
        // Caret and selection.
        let mut active = windows::core::BOOL(0);
        let caret = tp.GetCaretRange(&mut active).unwrap();
        assert!(active.as_bool());
        caret.ExpandToEnclosingUnit(TextUnit_Word).unwrap();
        assert_eq!(range_text(&caret), "two ");
        caret.ExpandToEnclosingUnit(TextUnit_Line).unwrap();
        assert_eq!(range_text(&caret), "one two three\n");
        assert_eq!(caret.Move(TextUnit_Line, 1).unwrap(), 1);
        assert_eq!(range_text(&caret), "four five");
        assert_eq!(caret.Move(TextUnit_Line, 1).unwrap(), 0);
        // Endpoints.
        let r = doc.Clone().unwrap();
        assert_eq!(r.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Word, -2).unwrap(), -2);
        assert_eq!(range_text(&r), "one two three\n");
        assert!(r.CompareEndpoints(TextPatternRangeEndpoint_Start, &doc, TextPatternRangeEndpoint_Start).unwrap() == 0);
        assert!(r.CompareEndpoints(TextPatternRangeEndpoint_End, &doc, TextPatternRangeEndpoint_End).unwrap() < 0);
        assert!(!r.Compare(&doc).unwrap().as_bool());
        assert!(doc.Compare(&doc.Clone().unwrap()).unwrap().as_bool());
        r.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &caret, TextPatternRangeEndpoint_Start).unwrap();
        assert_eq!(range_text(&r), "");
        // Search and select through the range.
        let hit = doc.FindText(&BSTR::from("FIVE"), false, true).unwrap();
        assert_eq!(range_text(&hit), "five");
        assert!(doc.FindText(&BSTR::from("FIVE"), false, false).is_err());
        assert!(hit.FindAttribute(UIA_IsReadOnlyAttributeId, &VARIANT::default(), false).is_err());
        let ro = hit.GetAttributeValue(UIA_IsReadOnlyAttributeId).unwrap();
        assert!(!ro.Anonymous.Anonymous.Anonymous.boolVal.as_bool());
        assert!(hit.GetAttributeValue(UIA_FontNameAttributeId).is_ok());
        hit.Select().unwrap();
        assert!(hit.AddToSelection().is_err());
        assert!(hit.RemoveFromSelection().is_err());
        hit.ScrollIntoView(true).unwrap();
        assert!(!hit.GetBoundingRectangles().unwrap().is_null());
        assert!(!hit.GetChildren().unwrap().is_null());
        assert!(hit.GetEnclosingElement().is_ok());
        assert!(!tp.GetSelection().unwrap().is_null());
        assert!(!tp.GetVisibleRanges().unwrap().is_null());
        assert!(tp.RangeFromPoint(UiaPoint { x: 0.0, y: 0.0 }).is_ok());
    }
    t.pump();
    t.with(|a| {
        let p = a.doc().editor.primary();
        assert_eq!((p.start(), p.end()), (19, 23));
    });
    // Typing updates the text the pattern reads.
    t.type_text("!");
    t.render();
    unsafe {
        assert_eq!(range_text(&tp.DocumentRange().unwrap()), "one two three\nfour !");
    }
}

#[test]
fn find_bar_controls_have_names_states_and_actions() {
    let t = TestApp::new();
    t.set_text("alpha beta alpha");
    t.exec(Command::Replace);
    let root = root(&t);
    let bar = find(&root, "Find and replace").expect("find bar");
    let names: Vec<String> = children(&bar).iter().map(|c| str_prop(c, UIA_NamePropertyId)).collect();
    for n in [
        "Find",
        "Replace with",
        "Match case",
        "Whole word",
        "Regular expression",
        "Search all tabs",
        "Previous match",
        "Next match",
        "Close",
        "Replace",
        "Replace all",
        "Hide replace",
    ] {
        assert!(names.iter().any(|x| x == n), "missing {n}: {names:?}");
    }
    // The word at the caret was taken as the search, so focus is in the Replace field.
    assert!(bool_prop(&find(&bar, "Replace with").unwrap(), UIA_HasKeyboardFocusPropertyId));
    let field = find(&bar, "Find").unwrap();
    assert!(!bool_prop(&field, UIA_HasKeyboardFocusPropertyId));
    assert_eq!(str_prop(&field, UIA_AcceleratorKeyPropertyId), "Ctrl+F");
    let v: IValueProvider = pattern(&field, UIA_ValuePatternId).unwrap();
    unsafe {
        assert!(!v.IsReadOnly().unwrap().as_bool());
        v.SetValue(windows::core::w!("alpha")).unwrap();
    }
    t.pump();
    t.with(|a| assert_eq!(a.find.find.text(), "alpha"));
    t.render();
    unsafe { assert_eq!(v.Value().unwrap().to_string(), "alpha") };
    // Toggles.
    let case = find(&bar, "Match case").unwrap();
    assert_eq!(str_prop(&case, UIA_AcceleratorKeyPropertyId), "Alt+C");
    let tg: IToggleProvider = pattern(&case, UIA_TogglePatternId).unwrap();
    unsafe {
        assert_eq!(tg.ToggleState().unwrap(), ToggleState_Off);
        tg.Toggle().unwrap();
    }
    t.pump();
    t.render();
    unsafe { assert_eq!(tg.ToggleState().unwrap(), ToggleState_On) };
    // Clients focus a control before using it: that must not press it (found with the
    // UI Automation client in scripts\e2e.ps1).
    unsafe { case.SetFocus().unwrap() };
    t.pump();
    t.render();
    unsafe { assert_eq!(tg.ToggleState().unwrap(), ToggleState_On) };
    // Buttons.
    let next = find(&bar, "Next match").unwrap();
    let inv: IInvokeProvider = pattern(&next, UIA_InvokePatternId).unwrap();
    unsafe { inv.Invoke().unwrap() };
    t.pump();
    t.with(|a| assert!(a.doc().editor.has_selection()));
    // Replace field and focus moves.
    let repl = find(&bar, "Replace with").unwrap();
    let v: IValueProvider = pattern(&repl, UIA_ValuePatternId).unwrap();
    unsafe {
        v.SetValue(windows::core::w!("x")).unwrap();
        repl.SetFocus().unwrap();
    }
    t.pump();
    t.with(|a| {
        assert_eq!(a.find.repl.text(), "x");
        assert_eq!(a.focus, Focus::Replace);
    });
    let ed = find(&root, "Text editor").unwrap();
    unsafe { ed.SetFocus().unwrap() };
    t.pump();
    t.with(|a| assert_eq!(a.focus, Focus::Editor));
    // Patterns a control does not have.
    let s: IRawElementProviderSimple = next.cast().unwrap();
    unsafe { assert!(s.GetPatternProvider(UIA_TogglePatternId).is_err()) };
    // Go to line.
    t.exec(Command::GoToLine);
    let root = super::ui::root(&t);
    let g = find(&root, "Go to line").expect("go to bar");
    let field = find(&g, "Go to line").unwrap();
    assert!(str_prop(&field, UIA_HelpTextPropertyId).contains("line:column"));
    let v: IValueProvider = pattern(&field, UIA_ValuePatternId).unwrap();
    unsafe { v.SetValue(windows::core::w!("1")).unwrap() };
    t.pump();
    t.with(|a| assert_eq!(a.find.goto.as_ref().unwrap().text(), "1"));
}

#[test]
fn shortcuts_editor_is_a_filterable_list() {
    let t = TestApp::new();
    t.exec(Command::ShowShortcuts);
    let root = root(&t);
    let panel = find(&root, "Keyboard shortcuts").unwrap();
    let filter = find(&panel, "Filter shortcuts").unwrap();
    assert!(bool_prop(&filter, UIA_HasKeyboardFocusPropertyId));
    let v: IValueProvider = pattern(&filter, UIA_ValuePatternId).unwrap();
    unsafe { v.SetValue(windows::core::w!("save")).unwrap() };
    t.pump();
    let root = super::ui::root(&t);
    let list = find(&root, "Commands").unwrap();
    let items = children(&list);
    assert!(items.len() >= 2);
    assert!(str_prop(&items[0], UIA_NamePropertyId).starts_with("Save, Ctrl+S"), "{}", str_prop(&items[0], UIA_NamePropertyId));
    assert_eq!(i4_prop(&items[0], UIA_ControlTypePropertyId), UIA_ListItemControlTypeId.0);
    let second: ISelectionItemProvider = pattern(&items[1], UIA_SelectionItemPatternId).unwrap();
    unsafe { second.Select().unwrap() };
    t.pump();
    t.with(|a| assert_eq!(a.keys.as_ref().unwrap().selected, 1));
    let root = super::ui::root(&t);
    assert!(find(&root, "Change shortcut").is_some());
    let close = find(&root, "Close").unwrap();
    let inv: IInvokeProvider = pattern(&close, UIA_InvokePatternId).unwrap();
    unsafe { inv.Invoke().unwrap() };
    t.pump();
    t.with(|a| assert!(a.keys.is_none()));
}

#[test]
fn markdown_preview_and_compare_are_exposed() {
    let t = TestApp::new();
    t.with(|a| a.set_language(Some(lightpad::syntax::Lang::Markdown)));
    t.set_text("# Title\n\n- one\n- two\n");
    t.exec(Command::MarkdownPreview);
    let root = root(&t);
    let toggle = find(&root, "Markdown preview").unwrap();
    // The toggle button comes first (tab bar), then the preview document.
    assert_eq!(i4_prop(&toggle, UIA_ControlTypePropertyId), UIA_ButtonControlTypeId.0);
    let docs: Vec<IRawElementProviderFragment> = children(&root).into_iter().filter(|c| i4_prop(c, UIA_ControlTypePropertyId) == UIA_DocumentControlTypeId.0).collect();
    assert_eq!(docs.len(), 2);
    let tp: ITextProvider = pattern(&docs[1], UIA_TextPatternId).unwrap();
    unsafe {
        let text = range_text(&tp.DocumentRange().unwrap());
        assert!(text.contains("Title\n") && text.contains("\u{2022} one\n"), "{text:?}");
        assert_eq!(tp.SupportedTextSelection().unwrap(), SupportedTextSelection_None);
        assert!(tp.DocumentRange().unwrap().Select().is_err());
    }
    let tg: IToggleProvider = pattern(&toggle, UIA_TogglePatternId).unwrap();
    unsafe {
        assert_eq!(tg.ToggleState().unwrap(), ToggleState_On);
        tg.Toggle().unwrap();
    }
    t.pump();
    t.with(|a| assert!(!a.doc().preview));
}
