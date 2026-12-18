//! UI Automation providers over the accessibility [`Snapshot`](super::Snapshot).
//!
//! Providers are free-threaded: UIA calls them on its own threads, they read the snapshot
//! under a lock, and requests that change the app are queued as [`Action`]s for the UI thread.

mod element;
mod patterns;
mod text_pattern;
mod text_range;
mod variant;

pub use element::{Element, automation_id, supports};
pub use text_range::{move_range, unit_of};
pub use variant::{var_bool, var_i4, var_r8, var_str};

use super::{Action, ROOT, Role, SharedRef, Snapshot, WM_APP_A11Y, lock};
use crate::ui::gfx::RectF;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{BSTR, Error, HRESULT, Result};

fn not_available() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}

fn invalid_operation() -> Error {
    Error::from_hresult(HRESULT(UIA_E_INVALIDOPERATION as i32))
}

/// A null interface with S_OK.
fn none<T>() -> Result<T> {
    Err(Error::empty())
}

fn hwnd_of(shared: &SharedRef) -> Result<HWND> {
    let h = lock(shared).hwnd;
    if h == 0 { Err(not_available()) } else { Ok(HWND(h as *mut _)) }
}

/// Queues an action for the UI thread.
fn post(shared: &SharedRef, a: Action) -> Result<()> {
    if lock(shared).hwnd == 0 {
        return Err(not_available());
    }
    wake(shared, |s| s.actions.push(a));
    Ok(())
}

/// Changes the shared state and makes sure a [`WM_APP_A11Y`] will handle it.
fn wake(shared: &SharedRef, f: impl FnOnce(&mut super::Shared)) {
    let h = {
        let mut s = lock(shared);
        f(&mut s);
        if s.posted || s.hwnd == 0 {
            return;
        }
        s.posted = true;
        s.hwnd
    };
    unsafe {
        let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_A11Y, WPARAM(0), LPARAM(0));
    }
}

/// Queues events for clients (when any listens).
pub fn queue(shared: &SharedRef, e: super::Event) {
    if matches!(&e, super::Event::Changes(c) if c.is_empty()) || !unsafe { UiaClientsAreListening() }.as_bool() {
        return;
    }
    wake(shared, |s| s.events.push(e));
}

/// Raises queued events. Call outside the app's borrow: raising can dispatch messages.
pub fn flush(shared: &SharedRef) {
    let (events, snap) = {
        let mut s = lock(shared);
        s.posted = false;
        if s.events.is_empty() {
            return;
        }
        (std::mem::take(&mut s.events), s.snap.clone())
    };
    for e in events {
        match e {
            super::Event::Changes(c) => raise(shared, &c, &snap),
            super::Event::Announce(t) => announce_now(shared, &t),
        }
    }
}

/// Client DIPs to screen pixels.
fn to_screen(hwnd: HWND, scale: f32, r: RectF) -> UiaRect {
    let mut p = POINT::default();
    unsafe {
        let _ = ClientToScreen(hwnd, &mut p);
    }
    let s = scale as f64;
    UiaRect { left: p.x as f64 + r.l as f64 * s, top: p.y as f64 + r.t as f64 * s, width: r.w() as f64 * s, height: r.h() as f64 * s }
}

/// Screen pixels to client DIPs.
fn to_client(hwnd: HWND, scale: f32, x: f64, y: f64) -> (f32, f32) {
    let mut p = POINT { x: x as i32, y: y as i32 };
    unsafe {
        let _ = ScreenToClient(hwnd, &mut p);
    }
    (p.x as f32 / scale, p.y as f32 / scale)
}

/// The provider for a node.
pub fn element(shared: &SharedRef, id: u32) -> IRawElementProviderSimple {
    Element { shared: shared.clone(), id }.into()
}

fn fragment(shared: &SharedRef, id: u32) -> IRawElementProviderFragment {
    Element { shared: shared.clone(), id }.into()
}

/// Raises the UIA events for what changed (only when a client listens).
fn raise(shared: &SharedRef, changes: &super::Changes, snap: &Snapshot) {
    unsafe {
        if !UiaClientsAreListening().as_bool() {
            return;
        }
        if changes.structure {
            let _ = UiaRaiseStructureChangedEvent(&element(shared, ROOT), StructureChangeType_ChildrenInvalidated, std::ptr::null_mut(), 0);
        }
        for &id in &changes.props {
            let Some(n) = snap.node(id) else { continue };
            let el = element(shared, id);
            match n.role {
                Role::Toggle => {
                    let (old, new) = (var_i4(if n.on { 0 } else { 1 }), var_i4(if n.on { 1 } else { 0 }));
                    let _ = UiaRaiseAutomationPropertyChangedEvent(&el, UIA_ToggleToggleStatePropertyId, &old, &new);
                }
                Role::TabItem | Role::ListItem if n.on => {
                    let _ = UiaRaiseAutomationEvent(&el, UIA_SelectionItem_ElementSelectedEventId);
                }
                Role::Edit => {
                    let (old, new) = (VARIANT::default(), var_str(&n.value));
                    let _ = UiaRaiseAutomationPropertyChangedEvent(&el, UIA_ValueValuePropertyId, &old, &new);
                    clear(new);
                }
                _ => {
                    let (old, new) = (VARIANT::default(), var_str(&n.name));
                    let _ = UiaRaiseAutomationPropertyChangedEvent(&el, UIA_NamePropertyId, &old, &new);
                    clear(new);
                }
            }
        }
        for &id in &changes.text {
            let _ = UiaRaiseAutomationEvent(&element(shared, id), UIA_Text_TextChangedEventId);
        }
        for &id in &changes.selection {
            let _ = UiaRaiseAutomationEvent(&element(shared, id), UIA_Text_TextSelectionChangedEventId);
        }
        if let Some(f) = changes.focus
            && snap.node(f).is_some()
        {
            let _ = UiaRaiseAutomationEvent(&element(shared, f), UIA_AutomationFocusChangedEventId);
        }
    }
}

/// Announces a status message (for example "Replaced 3 occurrence(s).").
pub fn announce(shared: &SharedRef, text: &str) {
    if !text.is_empty() {
        queue(shared, super::Event::Announce(text.to_string()));
    }
}

fn announce_now(shared: &SharedRef, text: &str) {
    unsafe {
        let _ = UiaRaiseNotificationEvent(&element(shared, ROOT), NotificationKind_Other, NotificationProcessing_MostRecent, &BSTR::from(text), &BSTR::from("LightpadStatus"));
    }
}

fn clear(mut v: VARIANT) {
    unsafe {
        let _ = windows::Win32::System::Variant::VariantClear(&mut v);
    }
}

/// Answers `WM_GETOBJECT` for the window's UIA root.
pub fn on_get_object(shared: &SharedRef, hwnd: HWND, wp: WPARAM, lp: LPARAM) -> Option<windows::Win32::Foundation::LRESULT> {
    if lp.0 as i32 != UiaRootObjectId {
        return None;
    }
    Some(unsafe { UiaReturnRawElementProvider(hwnd, wp, lp, &element(shared, ROOT)) })
}

/// Releases clients' references when the window goes away.
pub fn disconnect(shared: &SharedRef, hwnd: HWND) {
    lock(shared).hwnd = 0;
    unsafe {
        UiaReturnRawElementProvider(hwnd, WPARAM(0), LPARAM(0), None::<&IRawElementProviderSimple>);
        let _ = UiaDisconnectAllProviders();
    }
}
