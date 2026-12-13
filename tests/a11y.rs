//! Accessibility: colour contrast, text units for UI Automation, the UIA tree and its
//! patterns, keyboard access, and Windows accessibility settings.

use lightpad::a11y::text::{self, Unit};
use lightpad::a11y::uia;
use lightpad::a11y::{self as ax, DocText, Node, ROOT, Role, Snapshot, TextGeom};
use lightpad::app::logic;
use lightpad::syntax::{Span, TOK_COUNT, Tok};
use lightpad::ui::gfx::{Color, RectF, contrast_ratio, rgb};
use lightpad::ui::theme::Palette;
use ropey::Rope;
use windows::Win32::UI::Accessibility::*;

// ------------------------------------------------------------------ contrast

/// Text pairs (4.5:1) and control pairs (3:1) every palette must meet.
fn check_palette(name: &str, p: &Palette) {
    let mut fails = Vec::new();
    let mut text = |what: &str, fg: Color, bg: Color| {
        let r = contrast_ratio(fg, bg);
        if r < 4.5 {
            fails.push(format!("{name}: {what} {r:.2} < 4.5"));
        }
    };
    text("fg/bg", p.fg, p.bg);
    text("fg/current_line", p.fg, p.current_line);
    text("muted/bg", p.muted, p.bg);
    text("muted/chrome", p.muted, p.chrome_bg);
    text("muted/input", p.muted, p.input_bg);
    text("gutter", p.gutter_fg, p.gutter_bg);
    text("gutter active", p.gutter_fg_active, p.gutter_bg);
    text("tab active", p.tab_fg, p.tab_active_bg);
    text("tab inactive", p.tab_fg_inactive, p.chrome_bg);
    text("tab hover", p.tab_fg_inactive, p.tab_hover_bg);
    text("status", p.status_fg, p.status_bg);
    text("status hover", p.status_fg, p.status_hover);
    text("input", p.fg, p.input_bg);
    text("button", p.fg, p.button_bg);
    text("button hover", p.fg, p.button_hover);
    text("button on", p.fg, p.button_on);
    text("find match", p.fg, p.find_match);
    text("find current", p.fg, p.find_current);
    text("link", p.link, p.bg);
    text("error/bg", p.error, p.bg);
    text("error/chrome", p.error, p.chrome_bg);
    text("selected text", p.selection_fg, p.selection);
    text("selected text (unfocused)", p.selection_fg, p.selection_inactive);
    text("fg/code", p.fg, p.code_bg);
    for (what, bg) in [("diff added", p.diff_added), ("diff deleted", p.diff_deleted), ("diff modified", p.diff_modified), ("diff char", p.diff_char)] {
        text(what, p.fg, bg);
    }
    for t in 0..TOK_COUNT {
        if t == Tok::Selected as usize {
            continue;
        }
        let c = if t == Tok::Normal as usize { p.fg } else { p.tokens[t] };
        text(&format!("token {t}/bg"), c, p.bg);
        text(&format!("token {t}/current line"), c, p.current_line);
    }
    let mut ui = |what: &str, a: Color, b: Color| {
        let r = contrast_ratio(a, b);
        if r < 3.0 {
            fails.push(format!("{name}: {what} {r:.2} < 3"));
        }
    };
    ui("input border/input", p.input_border, p.input_bg);
    ui("input border/chrome", p.input_border, p.chrome_bg);
    ui("focused border/input", p.accent, p.input_bg);
    ui("focused border/chrome", p.accent, p.chrome_bg);
    ui("scroll thumb", p.scroll_thumb, p.bg);
    ui("find outline/bg", p.find_border, p.bg);
    ui("caret/bg", p.caret, p.bg);
    ui("caret/current line", p.caret, p.current_line);
    ui("quote bar", p.quote_bar, p.bg);
    ui("selection outline/bg", p.selection_border, p.bg);
    ui("selection outline/current line", p.selection_border, p.current_line);
    ui("unfocused selection outline/bg", p.selection_border_inactive, p.bg);
    ui("unfocused selection outline/current line", p.selection_border_inactive, p.current_line);
    ui("focus ring/status", p.accent, p.status_bg);
    ui("focus ring/tab", p.accent, p.tab_active_bg);
    ui("focus ring/button", p.accent, p.button_bg);
    ui("focus ring/preview", p.accent, p.bg);
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

#[test]
fn light_and_dark_palettes_meet_contrast_minimums() {
    check_palette("light", &Palette::light());
    check_palette("dark", &Palette::dark());
}

/// The "Night sky" and "Desert" contrast themes of Windows 11.
fn contrast_theme(dark: bool) -> impl Fn(i32) -> Color {
    move |i| {
        let c = match (dark, i) {
            (true, 5 | 15) => 0x000000,
            (true, 8 | 18) => 0xFFFFFF,
            (true, 13) => 0xD6B4FD,
            (true, 14) => 0x2B2B2B,
            (true, 17) => 0xA6A6A6,
            (true, 26) => 0x8080FF,
            (false, 5 | 15) => 0xFFFAEF,
            (false, 8 | 18) => 0x3D3D3D,
            (false, 13) => 0x903909,
            (false, 14) => 0xFFF5E3,
            (false, 17) => 0x676767,
            (false, 26) => 0x1C5E75,
            _ => 0x808080,
        };
        rgb(c)
    }
}

#[test]
fn high_contrast_palette_uses_system_colours() {
    for dark in [true, false] {
        let sys = contrast_theme(dark);
        let p = Palette::high_contrast(&sys);
        assert!(p.high_contrast);
        assert_eq!(p.dark, dark);
        assert_eq!(p.bg, sys(5));
        assert_eq!(p.fg, sys(8));
        assert_eq!(p.selection, sys(13));
        assert_eq!(p.selection_fg, sys(14));
        assert_eq!(p.link, sys(26));
        // No syntax colours: every token is the window text colour, except links.
        for (t, &got) in p.tokens.iter().enumerate() {
            let want = if t == Tok::Link as usize {
                sys(26)
            } else if t == Tok::Selected as usize {
                sys(14)
            } else {
                sys(8)
            };
            assert_eq!(got, want, "token {t}");
        }
        assert_eq!(p.slots()[Tok::Selected as usize], sys(14));
    }
}

#[test]
fn contrast_ratio_matches_wcag_examples() {
    assert!((contrast_ratio(rgb(0x000000), rgb(0xFFFFFF)) - 21.0).abs() < 0.01);
    assert!((contrast_ratio(rgb(0x777777), rgb(0xFFFFFF)) - 4.48).abs() < 0.01);
    assert!((contrast_ratio(rgb(0xFFFFFF), rgb(0xFFFFFF)) - 1.0).abs() < 1e-9);
}

#[test]
fn selected_text_gets_its_own_colour() {
    let spans = [Span { start: 0, end: 5, tok: Tok::Keyword }, Span { start: 6, end: 10, tok: Tok::String }];
    let out = logic::overlay_selected(&spans, &[(3, 8)]);
    assert_eq!(out, vec![Span { start: 0, end: 3, tok: Tok::Keyword }, Span { start: 3, end: 8, tok: Tok::Selected }, Span { start: 8, end: 10, tok: Tok::String }]);
    // Several ranges, one inside a span.
    let out = logic::overlay_selected(&[Span { start: 0, end: 10, tok: Tok::Comment }], &[(2, 3), (5, 7)]);
    let toks: Vec<(u32, u32, Tok)> = out.iter().map(|s| (s.start, s.end, s.tok)).collect();
    assert_eq!(toks, vec![(0, 2, Tok::Comment), (2, 3, Tok::Selected), (3, 5, Tok::Comment), (5, 7, Tok::Selected), (7, 10, Tok::Comment)]);
    // Empty ranges are ignored.
    assert_eq!(logic::overlay_selected(&spans, &[(4, 4)]), spans.to_vec());
}

// ------------------------------------------------------------------ text units

#[test]
fn word_boundaries_follow_uia_conventions() {
    let r = Rope::from_str("let x = foo(1);\n  bar");
    // Words start at letters/punctuation runs; trailing spaces belong to the word.
    assert_eq!(text::enclosing(&r, 1, Unit::Word), (0, 4));
    assert_eq!(text::enclosing(&r, 4, Unit::Word), (4, 6));
    assert_eq!(text::enclosing(&r, 8, Unit::Word), (8, 11));
    assert_eq!(text::enclosing(&r, 11, Unit::Word), (11, 12));
    assert_eq!(text::next_boundary(&r, 0, Unit::Word), Some(4));
    assert_eq!(text::prev_boundary(&r, 4, Unit::Word), Some(0));
    // A line break ends a word; the next line's indentation starts one.
    assert!(text::is_boundary(&r, 16, Unit::Word));
    assert_eq!(text::next_boundary(&r, r.len_chars(), Unit::Word), None);
    assert_eq!(text::prev_boundary(&r, 0, Unit::Word), None);
    assert!(!text::is_boundary(&r, 99, Unit::Word));
}

#[test]
fn line_char_and_document_units() {
    let r = Rope::from_str("ab\ncd\n\nef");
    assert_eq!(text::enclosing(&r, 1, Unit::Line), (0, 3));
    assert_eq!(text::enclosing(&r, 3, Unit::Line), (3, 6));
    assert_eq!(text::enclosing(&r, 6, Unit::Line), (6, 7));
    assert_eq!(text::enclosing(&r, 8, Unit::Line), (7, 9));
    assert_eq!(text::enclosing(&r, 9, Unit::Line), (7, 9));
    assert_eq!(text::enclosing(&r, 4, Unit::Char), (4, 5));
    assert_eq!(text::enclosing(&r, 4, Unit::Document), (0, 9));
    assert_eq!(text::move_by(&r, 0, Unit::Line, 2), (6, 2));
    assert_eq!(text::move_by(&r, 6, Unit::Line, -5), (0, -2));
    assert_eq!(text::move_by(&r, 0, Unit::Line, 10), (9, 4));
    assert_eq!(text::move_by(&r, 2, Unit::Char, -1), (1, -1));
    assert_eq!(text::move_by(&r, 2, Unit::Document, 1), (9, 1));
    assert_eq!(text::prev_boundary(&r, 5, Unit::Document), Some(0));
    assert!(text::is_boundary(&r, 3, Unit::Line));
    assert!(!text::is_boundary(&r, 4, Unit::Line));
    assert!(!text::is_boundary(&r, 4, Unit::Document));
    assert!(text::is_boundary(&r, 4, Unit::Char));
}

#[test]
fn text_search_in_a_range() {
    let r = Rope::from_str("Foo bar foo BAR");
    assert_eq!(text::find(&r, 0, 15, "foo", false, false), Some((8, 11)));
    assert_eq!(text::find(&r, 0, 15, "foo", false, true), Some((0, 3)));
    assert_eq!(text::find(&r, 0, 15, "bar", true, true), Some((12, 15)));
    assert_eq!(text::find(&r, 4, 7, "bar", false, false), Some((4, 7)));
    assert_eq!(text::find(&r, 0, 15, "", false, false), None);
    assert_eq!(text::find(&r, 0, 2, "Foo", false, false), None);
}

#[test]
fn range_move_follows_uia_rules() {
    let r = Rope::from_str("one two three\nfour");
    // A degenerate range stays degenerate.
    assert_eq!(uia::move_range(&r, (0, 0), Unit::Word, 2), ((8, 8), 2));
    // A non-degenerate range becomes the unit it lands on.
    assert_eq!(uia::move_range(&r, (1, 2), Unit::Word, 1), ((4, 8), 1));
    assert_eq!(uia::move_range(&r, (4, 8), Unit::Word, -1), ((0, 4), -1));
    assert_eq!(uia::move_range(&r, (0, 3), Unit::Line, 1), ((14, 18), 1));
    // It cannot move past the last unit.
    assert_eq!(uia::move_range(&r, (14, 18), Unit::Line, 1), ((14, 18), 0));
    assert_eq!(uia::move_range(&r, (0, 3), Unit::Document, 1), ((0, 3), 0));
    assert_eq!(uia::move_range(&r, (0, 3), Unit::Word, 0), ((0, 3), 0));
    assert_eq!(uia::unit_of(TextUnit_Format), Unit::Word);
    assert_eq!(uia::unit_of(TextUnit_Paragraph), Unit::Line);
    assert_eq!(uia::unit_of(TextUnit_Page), Unit::Document);
    assert_eq!(uia::unit_of(TextUnit_Character), Unit::Char);
}

#[test]
fn text_geometry_places_ranges() {
    let rope = Rope::from_str("a\tb\nxyz");
    let g = TextGeom {
        area: RectF::new(0.0, 0.0, 500.0, 500.0),
        lines: vec![(0, 3, 10.0, 1), (4, 3, 30.0, 1)],
        x0: 5.0,
        char_w: 10.0,
        line_h: 20.0,
        wrap_cols: None,
        tab_width: 4,
        ..Default::default()
    };
    // The tab spans to column 4.
    assert_eq!(g.rects(&rope, 2, 3), vec![RectF::new(45.0, 10.0, 55.0, 30.0)]);
    assert_eq!(g.rects(&rope, 0, 6), vec![RectF::new(5.0, 10.0, 55.0, 30.0), RectF::new(5.0, 30.0, 25.0, 50.0)]);
    // A caret is a thin rectangle.
    assert_eq!(g.rects(&rope, 5, 5), vec![RectF::new(15.0, 30.0, 16.0, 50.0)]);
    assert!(g.rects(&rope, 9, 9).is_empty());
    assert_eq!(g.pos_at(&rope, 46.0, 15.0), Some(2));
    assert_eq!(g.pos_at(&rope, 26.0, 35.0), Some(6));
    assert_eq!(g.pos_at(&rope, 26.0, 300.0), None);
    // Wrapped rows.
    let rope = Rope::from_str("abcdefgh");
    let g = TextGeom { lines: vec![(0, 8, 0.0, 2)], wrap_cols: Some(5), ..g };
    assert_eq!(g.rects(&rope, 3, 7), vec![RectF::new(35.0, 0.0, 55.0, 20.0), RectF::new(5.0, 20.0, 25.0, 40.0)]);
    assert_eq!(g.pos_at(&rope, 15.0, 25.0), Some(6));
}

#[test]
fn snapshot_tree_navigation_and_changes() {
    let mut s = Snapshot { scale: 1.0, ..Default::default() };
    s.nodes.push(Node::new(ROOT, ROOT, Role::Group, "w", RectF::new(0.0, 0.0, 100.0, 100.0)));
    s.nodes.push(Node::new(1, ROOT, Role::TabList, "tabs", RectF::new(0.0, 0.0, 100.0, 20.0)));
    s.nodes.push(Node::new(2, 1, Role::TabItem, "a", RectF::new(0.0, 0.0, 50.0, 20.0)));
    s.nodes.push(Node::new(3, 1, Role::TabItem, "b", RectF::new(50.0, 0.0, 100.0, 20.0)));
    let mut ed = Node::new(4, ROOT, Role::Document, "doc", RectF::new(0.0, 20.0, 100.0, 100.0));
    ed.text = Some(0);
    s.nodes.push(ed);
    s.texts.push(DocText { rope: Rope::from_str("hi"), ..Default::default() });
    assert_eq!(s.children(ROOT).map(|n| n.id).collect::<Vec<_>>(), vec![1, 4]);
    assert_eq!(s.sibling(2, true), Some(3));
    assert_eq!(s.sibling(3, true), None);
    assert_eq!(s.sibling(2, false), None);
    assert_eq!(s.sibling(4, false), Some(1));
    assert_eq!(s.hit(60.0, 10.0), 3);
    assert_eq!(s.hit(10.0, 50.0), 4);
    assert_eq!(s.hit(500.0, 500.0), ROOT);
    assert!(s.text_of(4).is_some() && s.text_of(2).is_none());

    let mut n = s.clone();
    n.focus = 4;
    n.nodes[2].on = true;
    n.texts[0].version = 1;
    n.texts[0].caret = 1;
    let c = ax::diff(&s, &n);
    assert_eq!(c.focus, Some(4));
    assert_eq!(c.props, vec![2]);
    assert_eq!(c.text, vec![4]);
    assert_eq!(c.selection, vec![4]);
    assert!(!c.structure);
    n.nodes.pop();
    assert!(ax::diff(&s, &n).structure);
}

// ------------------------------------------------------------------ UI Automation providers

#[cfg(feature = "testkit")]
mod ui {
    use super::*;
    use lightpad::app::{App, Focus};
    use lightpad::platform::A11ySettings;
    use lightpad::shortcuts::Command;
    use lightpad::testkit::{self, Prompt, TestApp};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_APPS;
    use windows::core::{BSTR, Interface};

    fn root(t: &TestApp) -> IRawElementProviderFragment {
        t.with(|a| {
            a.render();
            uia::element(&a.uia, ROOT).cast().unwrap()
        })
    }

    fn prop(f: &IRawElementProviderFragment, id: UIA_PROPERTY_ID) -> VARIANT {
        let s: IRawElementProviderSimple = f.cast().unwrap();
        unsafe { s.GetPropertyValue(id).unwrap() }
    }

    fn str_prop(f: &IRawElementProviderFragment, id: UIA_PROPERTY_ID) -> String {
        let v = prop(f, id);
        unsafe {
            let inner = &v.Anonymous.Anonymous;
            if inner.vt == windows::Win32::System::Variant::VT_BSTR { inner.Anonymous.bstrVal.to_string() } else { String::new() }
        }
    }

    fn i4_prop(f: &IRawElementProviderFragment, id: UIA_PROPERTY_ID) -> i32 {
        unsafe { prop(f, id).Anonymous.Anonymous.Anonymous.lVal }
    }

    fn bool_prop(f: &IRawElementProviderFragment, id: UIA_PROPERTY_ID) -> bool {
        unsafe { prop(f, id).Anonymous.Anonymous.Anonymous.boolVal.as_bool() }
    }

    fn nav(f: &IRawElementProviderFragment, d: NavigateDirection) -> Option<IRawElementProviderFragment> {
        unsafe { f.Navigate(d).ok() }
    }

    fn children(f: &IRawElementProviderFragment) -> Vec<IRawElementProviderFragment> {
        let mut v = Vec::new();
        let mut c = nav(f, NavigateDirection_FirstChild);
        while let Some(x) = c {
            c = nav(&x, NavigateDirection_NextSibling);
            v.push(x);
        }
        v
    }

    /// Depth-first search by name.
    fn find(f: &IRawElementProviderFragment, name: &str) -> Option<IRawElementProviderFragment> {
        for c in children(f) {
            if str_prop(&c, UIA_NamePropertyId) == name {
                return Some(c);
            }
            if let Some(x) = find(&c, name) {
                return Some(x);
            }
        }
        None
    }

    fn pattern<I: Interface>(f: &IRawElementProviderFragment, id: UIA_PATTERN_ID) -> Option<I> {
        let s: IRawElementProviderSimple = f.cast().unwrap();
        unsafe { s.GetPatternProvider(id).ok().map(|u| u.cast().unwrap()) }
    }

    fn range_text(r: &ITextRangeProvider) -> String {
        unsafe { r.GetText(-1).unwrap().to_string() }
    }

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
        t.with(|a| assert_eq!(a.docs.active(), 0));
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
        t.with(|a| assert_eq!((a.focus, a.docs.active()), (Focus::TabStrip(0), 2)));
        t.key("Shift+Tab");
        t.with(|a| assert_eq!(a.focus, Focus::TabStrip(3)));
        t.key("Tab");
        t.key("Right");
        t.key("Up");
        t.key("Down");
        t.key("Space");
        t.with(|a| assert_eq!(a.docs.active(), 1));
        t.key("Home");
        t.key("Enter");
        t.with(|a| assert_eq!(a.docs.active(), 0));
        // A focus ring around the focused tab, and the system caret on it.
        let (r, accent) = t.with(|a| {
            a.render();
            assert!(a.sys_caret.is_some());
            (a.chrome_focus_rect().unwrap(), a.pal.accent)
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
        t.with(|a| assert_eq!(a.docs.len(), 2));
        t.key("End");
        t.with(|a| assert_eq!(a.focus, Focus::TabStrip(2)));
        let root = super::ui::root(&t);
        assert!(bool_prop(&find(&root, "New tab").unwrap(), UIA_HasKeyboardFocusPropertyId));
        t.key("Enter");
        t.with(|a| assert_eq!((a.docs.len(), a.focus), (3, Focus::Editor)));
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
            (a.chrome_focus_rect().unwrap(), a.pal.accent)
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
            (c(a.pal.fg), c(a.pal.tokens[Tok::Keyword as usize]))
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

    fn settings(f: impl FnOnce(&mut A11ySettings)) -> A11ySettings {
        let mut s = A11ySettings::default();
        f(&mut s);
        s
    }

    #[test]
    fn windows_text_size_scales_the_chrome() {
        let t = TestApp::new();
        let before = t.with(|a| {
            a.render();
            (a.geom.tab_bar.h(), a.geom.status.unwrap().h(), a.fonts.ui_m.line_h)
        });
        t.with(|a| a.set_a11y_settings(settings(|s| s.text_scale = 1.5)));
        t.exec(Command::Replace);
        t.with(|a| {
            a.render();
            assert!((a.geom.tab_bar.h() - before.0 * 1.5).abs() < 0.01);
            assert!((a.geom.status.unwrap().h() - before.1 * 1.5).abs() < 0.01);
            assert!(a.fonts.ui_m.line_h > before.2 * 1.3);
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
            assert!(a.pal.high_contrast);
            a.set_a11y_settings(settings(|s| {
                s.caret_width = 4;
                s.caret_blink_ms = None;
            }));
            assert!(!a.pal.high_contrast);
            assert!(!a.blinking, "blinking is off in Windows");
            a.render();
            let w = a.caret_rects[0].w();
            assert!((w - 4.0).abs() < 0.01, "caret width {w}");
            a.set_a11y_settings(A11ySettings::default());
            a.reset_blink();
            assert!(a.blinking);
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
            uia::announce(&a.uia, "hello");
            uia::announce(&a.uia, "");
            // Unknown actions are ignored.
            a.a11y_action(ax::Action::Invoke(999_999));
            a.a11y_action(ax::Action::Select(999, 0, 0));
            a.run_a11y_actions();
            a.uia.clone()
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
        let (hwnd, shared) = t.with(|a| (a.hwnd, a.uia.clone()));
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
        t.with(|a| assert_eq!(a.docs.active(), 0));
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

    /// A range of characters `a..b` of a node's text.
    fn text_range(f: &IRawElementProviderFragment, a: i32, b: i32) -> ITextRangeProvider {
        let tp: ITextProvider = pattern(f, UIA_TextPatternId).unwrap();
        unsafe {
            let r = tp.DocumentRange().unwrap();
            r.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Document, -1).unwrap();
            r.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, b).unwrap();
            r.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, a).unwrap();
            r
        }
    }

    /// Bounding rectangles (screen pixels, l t w h) of a range.
    fn rects(r: &ITextRangeProvider) -> Vec<[f64; 4]> {
        unsafe {
            let sa = r.GetBoundingRectangles().unwrap();
            let n = windows::Win32::System::Ole::SafeArrayGetUBound(sa, 1).map(|u| u + 1).unwrap_or(0);
            let mut out = Vec::new();
            let mut v = vec![0f64; n as usize];
            for (i, x) in v.iter_mut().enumerate() {
                let idx = i as i32;
                windows::Win32::System::Ole::SafeArrayGetElement(sa, &idx, x as *mut f64 as *mut _).unwrap();
            }
            let _ = windows::Win32::System::Ole::SafeArrayDestroy(sa);
            for c in v.chunks(4) {
                out.push([c[0], c[1], c[2], c[3]]);
            }
            out
        }
    }

    fn attr(r: &ITextRangeProvider, id: UIA_TEXTATTRIBUTE_ID) -> VARIANT {
        unsafe { r.GetAttributeValue(id).unwrap() }
    }

    #[test]
    fn text_attributes_are_reported_and_found() {
        let t = TestApp::new();
        t.set_text("abc");
        let root = root(&t);
        let ed = find(&root, "Text editor").unwrap();
        let r = text_range(&ed, 0, 3);
        let (family, fg) = t.with(|a| (a.settings.font_family.clone(), a.pal.fg));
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
        let (cw, scale) = t.with(|a| (a.fonts.m.char_w, a.scale));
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
            ax::answer_query(&a.uia, 12345, |_| panic!("no question pending"));
            ax::lock(&a.uia).query = Some((7, ax::Query::Rects(0, 0, 0)));
            ax::answer_query(&a.uia, 8, |_| panic!("wrong token"));
            let shared = a.uia.clone();
            ax::answer_query(&shared, 7, |q| a.a11y_query(q));
            assert!(ax::lock(&a.uia).answer.is_none());
            assert!(a.a11y_query(&ax::Query::Point(lightpad::app::a11y::PREVIEW, 0.0, 0.0)).is_none());
        });
    }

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
            let c = a.field_caret.unwrap();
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
            (r, a.pal.selection_border, a.pal.selection)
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
            a.pal.selection_border_inactive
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
        let base = t.with(|a| a.fonts.m.line_h);
        t.with(|a| a.set_a11y_settings(settings(|s| s.text_scale = 1.5)));
        let big = t.with(|a| a.fonts.m.line_h);
        assert!(big > base * 1.3, "{base} -> {big}");
        let mut s = t.with(|a| a.settings.clone());
        s.follow_text_size = false;
        t.with(|a| a.apply_settings(s));
        let off = t.with(|a| a.fonts.m.line_h);
        assert!((off - base).abs() < 0.01);
        assert!(!lightpad::config::Settings::parse("{\"follow_text_size\": false}").settings.follow_text_size);
    }
}
