//! UI Automation providers of a live window: the tree, patterns, keyboard access and settings.

use super::*;
use lightpad::app::{App, Focus};
use lightpad::platform::A11ySettings;
use lightpad::shortcuts::Command;
use lightpad::testkit::{self, Prompt, TestApp};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_APPS;
use windows::core::{BSTR, Interface};

mod compare_text;
mod fields_preview;
mod keyboard;
mod settings_events;
mod tree;

fn root(t: &TestApp) -> IRawElementProviderFragment {
    t.with(|a| {
        a.render();
        uia::element(&a.uia.shared, ROOT).cast().unwrap()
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

fn settings(f: impl FnOnce(&mut A11ySettings)) -> A11ySettings {
    let mut s = A11ySettings::default();
    f(&mut s);
    s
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
