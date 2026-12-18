//! Every UI Automation element answers every property, pattern and navigation request without
//! failing, in each view (editor with find bar and preview, shortcuts editor, comparison); and
//! elements kept by a client fail cleanly once their node or the window is gone.

use lightpad::a11y::{ROOT, uia};
use lightpad::shortcuts::Command;
use lightpad::testkit::{self, Prompt, TestApp};
use windows::Win32::UI::Accessibility::*;
use windows::core::Interface;

const PROPERTIES: &[UIA_PROPERTY_ID] = &[
    UIA_NamePropertyId,
    UIA_ControlTypePropertyId,
    UIA_AutomationIdPropertyId,
    UIA_IsKeyboardFocusablePropertyId,
    UIA_HasKeyboardFocusPropertyId,
    UIA_IsEnabledPropertyId,
    UIA_IsControlElementPropertyId,
    UIA_IsContentElementPropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_FrameworkIdPropertyId,
    UIA_ClassNamePropertyId,
    UIA_HelpTextPropertyId,
    UIA_LocalizedControlTypePropertyId,
    UIA_ProcessIdPropertyId,
];

const PATTERNS: &[UIA_PATTERN_ID] =
    &[UIA_InvokePatternId, UIA_TogglePatternId, UIA_ValuePatternId, UIA_SelectionItemPatternId, UIA_SelectionPatternId, UIA_TextPatternId, UIA_TextPattern2Id, UIA_GridPatternId];

const DIRECTIONS: &[NavigateDirection] =
    &[NavigateDirection_Parent, NavigateDirection_NextSibling, NavigateDirection_PreviousSibling, NavigateDirection_FirstChild, NavigateDirection_LastChild];

fn root(t: &TestApp) -> IRawElementProviderFragment {
    t.render();
    t.with(|a| uia::element(&a.uia.shared, ROOT).cast().unwrap())
}

fn class_name(s: &IRawElementProviderSimple) -> String {
    let v = unsafe { s.GetPropertyValue(UIA_ClassNamePropertyId).unwrap() };
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        if inner.vt == windows::Win32::System::Variant::VT_BSTR { inner.Anonymous.bstrVal.to_string() } else { String::new() }
    }
}

/// Asks one element everything; returns its children.
fn ask_everything(f: &IRawElementProviderFragment) -> Vec<IRawElementProviderFragment> {
    let s: IRawElementProviderSimple = f.cast().unwrap();
    unsafe {
        let _ = s.ProviderOptions().unwrap();
        let _ = s.HostRawElementProvider();
        for &p in PROPERTIES {
            let _ = s.GetPropertyValue(p).unwrap();
        }
        for &p in PATTERNS {
            let _ = s.GetPatternProvider(p);
        }
        for &d in DIRECTIONS {
            let _ = f.Navigate(d);
        }
        let rect = f.BoundingRectangle().unwrap();
        // Text: the degenerate range at the element's centre, and its rectangles.
        if let Ok(u) = s.GetPatternProvider(UIA_TextPatternId)
            && let Ok(tp) = u.cast::<ITextProvider>()
        {
            let centre = UiaPoint { x: rect.left + rect.width / 2.0, y: rect.top + rect.height / 2.0 };
            if let Ok(r) = tp.RangeFromPoint(centre) {
                let _ = r.GetBoundingRectangles();
            }
            let _ = tp.DocumentRange().and_then(|r| r.GetBoundingRectangles());
        }
        let _ = f.GetRuntimeId();
        let _ = f.GetEmbeddedFragmentRoots();
        let _ = f.FragmentRoot().unwrap();
    }
    let mut kids = Vec::new();
    let mut c = unsafe { f.Navigate(NavigateDirection_FirstChild).ok() };
    while let Some(x) = c {
        c = unsafe { x.Navigate(NavigateDirection_NextSibling).ok() };
        kids.push(x);
    }
    kids
}

/// Walks the whole tree; returns the class names of the elements below the root.
fn walk(t: &TestApp) -> Vec<String> {
    let r = root(t);
    let mut names = Vec::new();
    let mut todo = ask_everything(&r);
    while let Some(f) = todo.pop() {
        names.push(class_name(&f.cast().unwrap()));
        todo.extend(ask_everything(&f));
    }
    names
}

#[test]
fn every_element_answers_in_every_view() {
    let t = TestApp::new();
    let md = t.dir.join("notes.md");
    std::fs::write(&md, "# Title\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n[a link](https://example.com)\n").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&md)));
    t.exec(Command::Replace);
    let editor_view = walk(&t);
    assert!(editor_view.iter().all(|c| c.starts_with("Lightpad.")), "{editor_view:?}");
    for role in ["TabItem", "Edit", "Document", "Hyperlink", "StatusBar", "Button"] {
        assert!(editor_view.iter().any(|c| c == &format!("Lightpad.{role}")), "no {role} in {editor_view:?}");
    }

    t.exec(Command::ShowShortcuts);
    let keys_view = walk(&t);
    for role in ["List", "ListItem"] {
        assert!(keys_view.iter().any(|c| c == &format!("Lightpad.{role}")), "no {role} in {keys_view:?}");
    }
    t.exec(Command::ShowShortcuts);

    t.exec(Command::NewTab);
    t.set_text("# Title\nchanged\n");
    testkit::expect(Prompt::Popup("Compare with notes.md".into()));
    t.exec(Command::Compare);
    t.wait_work(10);
    let compare_view = walk(&t);
    assert!(compare_view.len() > 5, "{compare_view:?}");
    assert_eq!(testkit::pending(), 0);
}

#[test]
fn kept_elements_fail_cleanly_once_their_node_or_window_is_gone() {
    let t = TestApp::new();
    t.exec(Command::ShowShortcuts);
    let r = root(&t);
    // An element of the shortcuts editor, kept after the editor closes.
    let mut todo = vec![r.clone()];
    let mut list_item = None;
    while let Some(f) = todo.pop() {
        if class_name(&f.cast().unwrap()) == "Lightpad.ListItem" {
            list_item = Some(f);
            break;
        }
        let mut c = unsafe { f.Navigate(NavigateDirection_FirstChild).ok() };
        while let Some(x) = c {
            c = unsafe { x.Navigate(NavigateDirection_NextSibling).ok() };
            todo.push(x);
        }
    }
    let item = list_item.expect("a shortcut in the list");
    t.exec(Command::ShowShortcuts);
    t.render();
    unsafe {
        assert!(item.Navigate(NavigateDirection_Parent).is_err());
        assert!(item.cast::<IRawElementProviderSimple>().unwrap().GetPropertyValue(UIA_NamePropertyId).is_err());
    }
    // The window is gone: an element whose node still existed fails too.
    let first = unsafe { r.Navigate(NavigateDirection_FirstChild).unwrap() };
    drop(t);
    unsafe {
        assert!(first.cast::<IRawElementProviderSimple>().unwrap().GetPropertyValue(UIA_NamePropertyId).is_err());
        assert!(first.BoundingRectangle().is_err());
    }
}
