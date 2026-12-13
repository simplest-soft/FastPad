//! UI Automation providers over the accessibility [`Snapshot`](super::Snapshot).
//!
//! Providers are free-threaded: UIA calls them on its own threads, they read the snapshot
//! under a lock, and requests that change the app are queued as [`Action`]s for the UI thread.

use super::text::{self, Unit};
use super::{Action, Node, ROOT, Role, SharedRef, Snapshot, WM_APP_A11Y, lock};
use crate::ui::gfx::RectF;
use std::mem::ManuallyDrop;
use std::sync::Mutex;
use windows::Win32::Foundation::{E_INVALIDARG, HWND, LPARAM, POINT, VARIANT_FALSE, VARIANT_TRUE, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARENUM, VARIANT, VT_BOOL, VT_BSTR, VT_I4, VT_R8, VT_UNKNOWN};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{BOOL, BSTR, Error, HRESULT, IUnknown, IUnknown_Vtbl, IUnknownImpl, Interface, PCWSTR, Ref, Result, implement, interface};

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

// ------------------------------------------------------------------ VARIANT and SAFEARRAY

fn variant(vt: VARENUM, set: impl FnOnce(&mut windows::Win32::System::Variant::VARIANT_0_0_0)) -> VARIANT {
    let mut v = VARIANT::default();
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = vt;
        set(&mut inner.Anonymous);
    }
    v
}

pub fn var_i4(x: i32) -> VARIANT {
    variant(VT_I4, |a| a.lVal = x)
}

pub fn var_r8(x: f64) -> VARIANT {
    variant(VT_R8, |a| a.dblVal = x)
}

pub fn var_bool(x: bool) -> VARIANT {
    variant(VT_BOOL, |a| a.boolVal = if x { VARIANT_TRUE } else { VARIANT_FALSE })
}

pub fn var_str(s: &str) -> VARIANT {
    variant(VT_BSTR, |a| a.bstrVal = ManuallyDrop::new(BSTR::from(s)))
}

fn var_unknown(u: IUnknown) -> VARIANT {
    variant(VT_UNKNOWN, |a| a.punkVal = ManuallyDrop::new(Some(u)))
}

fn safearray_i4(values: &[i32]) -> *mut SAFEARRAY {
    unsafe {
        let sa = SafeArrayCreateVector(VT_I4, 0, values.len() as u32);
        for (i, v) in values.iter().enumerate() {
            let _ = SafeArrayPutElement(sa, &(i as i32), v as *const i32 as *const _);
        }
        sa
    }
}

fn safearray_f64(values: &[f64]) -> *mut SAFEARRAY {
    unsafe {
        let sa = SafeArrayCreateVector(VT_R8, 0, values.len() as u32);
        for (i, v) in values.iter().enumerate() {
            let _ = SafeArrayPutElement(sa, &(i as i32), v as *const f64 as *const _);
        }
        sa
    }
}

fn safearray_unknown(items: &[IUnknown]) -> *mut SAFEARRAY {
    unsafe {
        let sa = SafeArrayCreateVector(VT_UNKNOWN, 0, items.len() as u32);
        for (i, u) in items.iter().enumerate() {
            // SafeArrayPutElement adds its own reference.
            let _ = SafeArrayPutElement(sa, &(i as i32), u.as_raw());
        }
        sa
    }
}

// ------------------------------------------------------------------ shared helpers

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

// ------------------------------------------------------------------ elements

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    IInvokeProvider,
    IToggleProvider,
    IValueProvider,
    ISelectionItemProvider,
    ISelectionProvider
)]
pub struct Element {
    shared: SharedRef,
    id: u32,
}

impl Element {
    fn node(&self) -> Result<Node> {
        let s = lock(&self.shared);
        if s.hwnd == 0 {
            return Err(not_available());
        }
        s.snap.node(self.id).cloned().ok_or_else(not_available)
    }

    fn with_snap<R>(&self, f: impl FnOnce(&Snapshot) -> R) -> R {
        f(&lock(&self.shared).snap)
    }
}

fn control_type(role: Role) -> UIA_CONTROLTYPE_ID {
    match role {
        Role::Group => UIA_GroupControlTypeId,
        Role::TabList => UIA_TabControlTypeId,
        Role::TabItem => UIA_TabItemControlTypeId,
        Role::Button | Role::Toggle => UIA_ButtonControlTypeId,
        Role::Edit => UIA_EditControlTypeId,
        Role::Text => UIA_TextControlTypeId,
        Role::Document => UIA_DocumentControlTypeId,
        Role::Hyperlink => UIA_HyperlinkControlTypeId,
        Role::StatusBar => UIA_StatusBarControlTypeId,
        Role::List => UIA_ListControlTypeId,
        Role::ListItem => UIA_ListItemControlTypeId,
    }
}

/// Patterns a node supports.
pub fn supports(n: &Node, pattern: UIA_PATTERN_ID) -> bool {
    let text = pattern == UIA_TextPatternId || pattern == UIA_TextPattern2Id;
    match n.role {
        Role::Button => pattern == UIA_InvokePatternId,
        Role::Hyperlink => pattern == UIA_InvokePatternId || pattern == UIA_ValuePatternId,
        Role::Toggle => pattern == UIA_TogglePatternId,
        // Fields have the value pattern, and the text pattern for the caret and selection.
        Role::Edit => pattern == UIA_ValuePatternId || (text && n.text.is_some()),
        Role::TabItem | Role::ListItem => pattern == UIA_SelectionItemPatternId,
        Role::TabList | Role::List => pattern == UIA_SelectionPatternId,
        Role::Document => text,
        _ => false,
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        if self.id == ROOT {
            return none();
        }
        let n = self.node()?;
        if !supports(&n, pattern) {
            return none();
        }
        if pattern == UIA_TextPatternId || pattern == UIA_TextPattern2Id {
            let t: ITextProvider2 = TextPattern { shared: self.shared.clone(), id: self.id }.into();
            return t.cast();
        }
        self.to_interface::<IRawElementProviderSimple>().cast()
    }

    fn GetPropertyValue(&self, prop: UIA_PROPERTY_ID) -> Result<VARIANT> {
        if self.id == ROOT {
            // The window's own provider gives its name and type.
            return Ok(VARIANT::default());
        }
        let n = self.node()?;
        let focus = self.with_snap(|s| s.focus);
        Ok(match prop {
            UIA_ControlTypePropertyId => var_i4(control_type(n.role).0),
            UIA_NamePropertyId => var_str(&n.name),
            UIA_AutomationIdPropertyId => var_str(&automation_id(&n)),
            UIA_HelpTextPropertyId if !n.help.is_empty() => var_str(&n.help),
            UIA_AcceleratorKeyPropertyId if !n.accel.is_empty() => var_str(&n.accel),
            UIA_ItemStatusPropertyId if n.modified => var_str("Modified"),
            UIA_IsKeyboardFocusablePropertyId => var_bool(n.focusable),
            UIA_HasKeyboardFocusPropertyId => var_bool(focus == n.id),
            UIA_IsEnabledPropertyId | UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => var_bool(true),
            UIA_IsOffscreenPropertyId => var_bool(n.rect.is_empty()),
            UIA_IsPasswordPropertyId => var_bool(false),
            UIA_ValueValuePropertyId if matches!(n.role, Role::Edit | Role::Hyperlink) => var_str(&n.value),
            UIA_ValueIsReadOnlyPropertyId if matches!(n.role, Role::Edit | Role::Hyperlink) => var_bool(n.role == Role::Hyperlink),
            UIA_ToggleToggleStatePropertyId if n.role == Role::Toggle => var_i4(if n.on { ToggleState_On.0 } else { ToggleState_Off.0 }),
            UIA_SelectionItemIsSelectedPropertyId if matches!(n.role, Role::TabItem | Role::ListItem) => var_bool(n.on),
            UIA_FrameworkIdPropertyId => var_str("Lightpad"),
            UIA_ClassNamePropertyId => var_str(&format!("Lightpad.{:?}", n.role)),
            UIA_IsTextPattern2AvailablePropertyId | UIA_IsTextPatternAvailablePropertyId => var_bool(n.text.is_some()),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        if self.id == ROOT {
            let h = hwnd_of(&self.shared)?;
            return unsafe { UiaHostProviderFromHwnd(h) };
        }
        none()
    }
}

/// A stable identifier for tests and automation tools.
pub fn automation_id(n: &Node) -> String {
    match n.role {
        Role::TabItem => format!("Tab{}", n.id),
        Role::ListItem => format!("Shortcut{}", n.id),
        _ => n.name.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).collect::<Vec<_>>().join(""),
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, dir: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let target = self.with_snap(|s| {
            let me = s.node(self.id);
            if self.id != ROOT && me.is_none() {
                return None;
            }
            match dir {
                NavigateDirection_Parent if self.id != ROOT => me.map(|n| n.parent),
                NavigateDirection_NextSibling if self.id != ROOT => s.sibling(self.id, true),
                NavigateDirection_PreviousSibling if self.id != ROOT => s.sibling(self.id, false),
                NavigateDirection_FirstChild => s.children(self.id).next().map(|n| n.id),
                NavigateDirection_LastChild => s.children(self.id).last().map(|n| n.id),
                _ => None,
            }
        });
        match target {
            Some(t) => Ok(fragment(&self.shared, t)),
            None => none(),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        if self.id == ROOT {
            return Ok(std::ptr::null_mut());
        }
        Ok(safearray_i4(&[UiaAppendRuntimeId as i32, self.id as i32]))
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        if self.id == ROOT {
            return Ok(UiaRect::default());
        }
        let n = self.node()?;
        let h = hwnd_of(&self.shared)?;
        let scale = self.with_snap(|s| s.scale);
        Ok(to_screen(h, scale, n.rect))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        post(&self.shared, Action::Focus(self.id))
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Element { shared: self.shared.clone(), id: ROOT }.into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Element_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let h = hwnd_of(&self.shared)?;
        let (scale, hit) = self.with_snap(|s| {
            let (cx, cy) = to_client(h, s.scale, x, y);
            (s.scale, s.hit(cx, cy))
        });
        let _ = scale;
        if hit == ROOT { none() } else { Ok(fragment(&self.shared, hit)) }
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let f = self.with_snap(|s| if s.node(s.focus).is_some() { s.focus } else { ROOT });
        if f == ROOT { none() } else { Ok(fragment(&self.shared, f)) }
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        self.node()?;
        post(&self.shared, Action::Invoke(self.id))
    }
}

impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        self.node()?;
        post(&self.shared, Action::Invoke(self.id))
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.node()?.on { ToggleState_On } else { ToggleState_Off })
    }
}

impl IValueProvider_Impl for Element_Impl {
    fn SetValue(&self, val: &PCWSTR) -> Result<()> {
        if self.node()?.role != Role::Edit {
            return Err(windows::core::HRESULT(UIA_E_NOTSUPPORTED as i32).into());
        }
        let v = if val.is_null() { String::new() } else { unsafe { val.to_string() }.unwrap_or_default() };
        post(&self.shared, Action::SetValue(self.id, v))
    }

    fn Value(&self) -> Result<BSTR> {
        Ok(BSTR::from(self.node()?.value))
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        // Links show their address read-only.
        Ok((self.node()?.role != Role::Edit).into())
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> {
        self.node()?;
        post(&self.shared, Action::Invoke(self.id))
    }

    fn AddToSelection(&self) -> Result<()> {
        if self.node()?.on { Ok(()) } else { Err(invalid_operation()) }
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        if self.node()?.on { Err(invalid_operation()) } else { Ok(()) }
    }

    fn IsSelected(&self) -> Result<BOOL> {
        Ok(self.node()?.on.into())
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        Ok(element(&self.shared, self.node()?.parent))
    }
}

impl ISelectionProvider_Impl for Element_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let ids: Vec<u32> = self.with_snap(|s| s.children(self.id).filter(|n| n.on).map(|n| n.id).collect());
        let items: Vec<IUnknown> = ids.iter().map(|&i| element(&self.shared, i).cast().unwrap()).collect();
        Ok(safearray_unknown(&items))
    }

    fn CanSelectMultiple(&self) -> Result<BOOL> {
        Ok(false.into())
    }

    fn IsSelectionRequired(&self) -> Result<BOOL> {
        Ok(true.into())
    }
}

// ------------------------------------------------------------------ text pattern

/// The text of a document node: a copy of the rope (cheap) and its state.
struct DocView {
    rope: ropey::Rope,
    selections: Vec<(usize, usize)>,
    caret: usize,
    read_only: bool,
    geom: super::TextGeom,
    focused: bool,
    scale: f32,
    exact: bool,
    attrs: (String, f64, u32, u32),
}

fn doc_view(shared: &SharedRef, id: u32) -> Result<DocView> {
    let s = lock(shared);
    if s.hwnd == 0 {
        return Err(not_available());
    }
    let t = s.snap.text_of(id).ok_or_else(not_available)?;
    Ok(DocView {
        rope: t.rope.clone(),
        selections: t.selections.clone(),
        caret: t.caret,
        read_only: t.read_only,
        geom: t.geom.clone(),
        focused: s.snap.focus == id,
        scale: s.snap.scale,
        exact: t.exact,
        attrs: (t.font.clone(), t.font_size, t.fg, t.bg),
    })
}

/// Asks the UI thread (which has the text layouts) for exact positions. `None` when it is busy
/// or does not answer within a short time; callers then use the snapshot's estimate.
fn ask(shared: &SharedRef, query: super::Query) -> Option<super::Answer> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows::Win32::UI::WindowsAndMessaging::{SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW};
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    // One question at a time.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let h = hwnd_of(shared).ok()?;
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    {
        let mut s = super::lock(shared);
        s.query = Some((token, query));
        s.answer = None;
    }
    let mut result = 0usize;
    unsafe {
        let _ = SendMessageTimeoutW(h, super::WM_APP_A11Y_QUERY, WPARAM(token), LPARAM(0), SMTO_BLOCK | SMTO_ABORTIFHUNG, 300, Some(&mut result));
    }
    let mut s = super::lock(shared);
    s.query = None;
    match s.answer.take() {
        Some((t, a)) if t == token => Some(a),
        _ => None,
    }
}

fn range(shared: &SharedRef, id: u32, a: usize, b: usize) -> ITextRangeProvider {
    TextRange { shared: shared.clone(), id, ends: Mutex::new((a.min(b), a.max(b))) }.into()
}

#[implement(ITextProvider, ITextProvider2)]
struct TextPattern {
    shared: SharedRef,
    id: u32,
}

impl ITextProvider_Impl for TextPattern_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let d = doc_view(&self.shared, self.id)?;
        let sels = if d.selections.is_empty() { vec![(d.caret, d.caret)] } else { d.selections.clone() };
        let items: Vec<IUnknown> = sels.iter().map(|&(a, b)| range(&self.shared, self.id, a, b).cast().unwrap()).collect();
        Ok(safearray_unknown(&items))
    }

    fn GetVisibleRanges(&self) -> Result<*mut SAFEARRAY> {
        let d = doc_view(&self.shared, self.id)?;
        let (a, b) = match (d.geom.lines.first(), d.geom.lines.last()) {
            (Some(f), Some(l)) => (f.0, (l.0 + l.1).min(d.rope.len_chars())),
            _ => (0, d.rope.len_chars()),
        };
        Ok(safearray_unknown(&[range(&self.shared, self.id, a, b).cast()?]))
    }

    fn RangeFromChild(&self, _child: Ref<IRawElementProviderSimple>) -> Result<ITextRangeProvider> {
        Err(E_INVALIDARG.into())
    }

    fn RangeFromPoint(&self, point: &UiaPoint) -> Result<ITextRangeProvider> {
        let d = doc_view(&self.shared, self.id)?;
        let h = hwnd_of(&self.shared)?;
        let (x, y) = to_client(h, d.scale, point.x, point.y);
        let exact = if d.exact { ask(&self.shared, super::Query::Point(self.id, x, y)) } else { None };
        let g = &d.geom;
        let p = match exact {
            Some(super::Answer::Pos(p)) => p,
            _ => {
                let y = y.clamp(g.lines.first().map_or(0.0, |l| l.2), g.lines.last().map_or(0.0, |l| l.2 + l.3.max(1) as f32 * g.line_h - 1.0));
                g.pos_at(&d.rope, x, y).unwrap_or(0)
            }
        }
        .min(d.rope.len_chars());
        Ok(range(&self.shared, self.id, p, p))
    }

    fn DocumentRange(&self) -> Result<ITextRangeProvider> {
        let d = doc_view(&self.shared, self.id)?;
        Ok(range(&self.shared, self.id, 0, d.rope.len_chars()))
    }

    fn SupportedTextSelection(&self) -> Result<SupportedTextSelection> {
        let d = doc_view(&self.shared, self.id)?;
        Ok(if d.read_only { SupportedTextSelection_None } else { SupportedTextSelection_Multiple })
    }
}

impl ITextProvider2_Impl for TextPattern_Impl {
    fn RangeFromAnnotation(&self, _el: Ref<IRawElementProviderSimple>) -> Result<ITextRangeProvider> {
        Err(E_INVALIDARG.into())
    }

    fn GetCaretRange(&self, isactive: *mut BOOL) -> Result<ITextRangeProvider> {
        let d = doc_view(&self.shared, self.id)?;
        if !isactive.is_null() {
            unsafe { *isactive = d.focused.into() };
        }
        Ok(range(&self.shared, self.id, d.caret, d.caret))
    }
}

/// Lets a range read another range's endpoints (only ranges made here implement it).
#[interface("74f7e8eb-19d7-40db-b3fa-34dabff568e6")]
unsafe trait ILightpadRange: IUnknown {
    fn ends(&self, doc: *mut u32, start: *mut usize, end: *mut usize);
}

#[implement(ITextRangeProvider, ILightpadRange)]
struct TextRange {
    shared: SharedRef,
    id: u32,
    ends: Mutex<(usize, usize)>,
}

impl ILightpadRange_Impl for TextRange_Impl {
    unsafe fn ends(&self, doc: *mut u32, start: *mut usize, end: *mut usize) {
        let (a, b) = *self.ends.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            *doc = self.id;
            *start = a;
            *end = b;
        }
    }
}

/// An I4 VARIANT's value.
fn var_i4_of(v: &VARIANT) -> Option<i32> {
    unsafe { (v.Anonymous.Anonymous.vt == VT_I4).then(|| v.Anonymous.Anonymous.Anonymous.lVal) }
}

impl TextRange {
    /// Colour runs of `a..b` from the UI thread (syntax colours), when it can tell.
    fn runs(&self, d: &DocView, a: usize, b: usize) -> Option<Vec<(usize, usize, u32)>> {
        if !d.exact {
            return None;
        }
        match ask(&self.shared, super::Query::Runs(self.id, a, b)) {
            Some(super::Answer::Runs(v)) => Some(v),
            _ => None,
        }
    }
}

/// The value of a text attribute, if supported.
fn attribute(d: &DocView, attr: UIA_TEXTATTRIBUTE_ID) -> Option<VARIANT> {
    let (font, size, fg, bg) = &d.attrs;
    Some(match attr {
        UIA_IsReadOnlyAttributeId => var_bool(d.read_only),
        UIA_FontNameAttributeId if !font.is_empty() => var_str(font),
        UIA_FontSizeAttributeId if *size > 0.0 => var_r8(*size),
        UIA_ForegroundColorAttributeId if !font.is_empty() => var_i4(*fg as i32),
        UIA_BackgroundColorAttributeId if !font.is_empty() => var_i4(*bg as i32),
        UIA_IsItalicAttributeId | UIA_IsHiddenAttributeId | UIA_IsSubscriptAttributeId | UIA_IsSuperscriptAttributeId if !font.is_empty() => var_bool(false),
        _ => return None,
    })
}

/// Whether two VARIANTs of the kinds used for attributes are equal.
fn same_variant(a: &VARIANT, b: &VARIANT) -> bool {
    unsafe {
        let (x, y) = (&a.Anonymous.Anonymous, &b.Anonymous.Anonymous);
        if x.vt != y.vt {
            return false;
        }
        match x.vt {
            VT_I4 => x.Anonymous.lVal == y.Anonymous.lVal,
            VT_BOOL => x.Anonymous.boolVal.as_bool() == y.Anonymous.boolVal.as_bool(),
            VT_R8 => (x.Anonymous.dblVal - y.Anonymous.dblVal).abs() < 1e-6,
            VT_BSTR => x.Anonymous.bstrVal.to_string().eq_ignore_ascii_case(&y.Anonymous.bstrVal.to_string()),
            _ => false,
        }
    }
}

/// UIA text units to ours. Units not supported use the next larger one (Format: Word).
pub fn unit_of(u: TextUnit) -> Unit {
    match u {
        TextUnit_Character => Unit::Char,
        TextUnit_Format | TextUnit_Word => Unit::Word,
        TextUnit_Line | TextUnit_Paragraph => Unit::Line,
        _ => Unit::Document,
    }
}

fn other_ends(r: Ref<ITextRangeProvider>, my_doc: u32) -> Result<(usize, usize)> {
    let r = r.ok()?;
    let lr: ILightpadRange = r.cast().map_err(|_| Error::from(E_INVALIDARG))?;
    let (mut d, mut a, mut b) = (0u32, 0usize, 0usize);
    unsafe { lr.ends(&mut d, &mut a, &mut b) };
    if d != my_doc {
        return Err(E_INVALIDARG.into());
    }
    Ok((a, b))
}

impl TextRange {
    fn get(&self, len: usize) -> (usize, usize) {
        let (a, b) = *self.ends.lock().unwrap_or_else(|e| e.into_inner());
        (a.min(len), b.min(len))
    }

    fn set(&self, a: usize, b: usize) {
        *self.ends.lock().unwrap_or_else(|e| e.into_inner()) = (a.min(b), a.max(b));
    }
}

/// Moves a range by `count` units the way UIA expects (see `ITextRangeProvider::Move`).
pub fn move_range(rope: &ropey::Rope, (a, b): (usize, usize), unit: Unit, count: i32) -> ((usize, usize), i32) {
    let len = rope.len_chars();
    if count == 0 || unit == Unit::Document {
        return ((a, b), 0);
    }
    if a == b {
        let (p, n) = text::move_by(rope, a, unit, count);
        return ((p, p), n);
    }
    // Non-degenerate: from the start of the unit, move whole units, then span one unit.
    let mut p = text::enclosing(rope, a, unit).0;
    let mut moved = 0;
    while moved < count.unsigned_abs() as i32 {
        let next = if count > 0 { text::next_boundary(rope, p, unit).filter(|&n| n < len) } else { text::prev_boundary(rope, p, unit) };
        match next {
            Some(n) => p = n,
            None => break,
        }
        moved += 1;
    }
    let end = text::next_boundary(rope, p, unit).unwrap_or(len);
    ((p, end), if count < 0 { -moved } else { moved })
}

impl ITextRangeProvider_Impl for TextRange_Impl {
    fn Clone(&self) -> Result<ITextRangeProvider> {
        let (a, b) = self.get(usize::MAX);
        Ok(range(&self.shared, self.id, a, b))
    }

    fn Compare(&self, other: Ref<ITextRangeProvider>) -> Result<BOOL> {
        let mine = self.get(usize::MAX);
        Ok(other_ends(other, self.id).map(|o| o == mine).unwrap_or(false).into())
    }

    fn CompareEndpoints(&self, ep: TextPatternRangeEndpoint, other: Ref<ITextRangeProvider>, oep: TextPatternRangeEndpoint) -> Result<i32> {
        let (a, b) = self.get(usize::MAX);
        let (c, d) = other_ends(other, self.id)?;
        let mine = if ep == TextPatternRangeEndpoint_Start { a } else { b };
        let theirs = if oep == TextPatternRangeEndpoint_Start { c } else { d };
        Ok((mine as i64 - theirs as i64).clamp(i32::MIN as i64, i32::MAX as i64) as i32)
    }

    fn ExpandToEnclosingUnit(&self, unit: TextUnit) -> Result<()> {
        let d = doc_view(&self.shared, self.id)?;
        let (a, _) = self.get(d.rope.len_chars());
        let (s, e) = text::enclosing(&d.rope, a, unit_of(unit));
        self.set(s, e);
        Ok(())
    }

    fn FindAttribute(&self, attr: UIA_TEXTATTRIBUTE_ID, val: &VARIANT, backward: BOOL) -> Result<ITextRangeProvider> {
        let d = doc_view(&self.shared, self.id)?;
        let (a, b) = self.get(d.rope.len_chars());
        // Text colour varies with the syntax: the first (or last) run of that colour.
        if attr == UIA_ForegroundColorAttributeId
            && let Some(runs) = self.runs(&d, a, b)
        {
            let want = var_i4_of(val);
            let mut it: Box<dyn Iterator<Item = &(usize, usize, u32)>> = if backward.as_bool() { Box::new(runs.iter().rev()) } else { Box::new(runs.iter()) };
            return match it.find(|r| Some(r.2 as i32) == want && r.0 < r.1) {
                Some(&(s, e, _)) => Ok(range(&self.shared, self.id, s, e)),
                None => none(),
            };
        }
        // Other attributes are the same for the whole text: the range matches entirely or not at all.
        match attribute(&d, attr) {
            Some(mine) if a < b && same_variant(&mine, val) => {
                clear(mine);
                Ok(range(&self.shared, self.id, a, b))
            }
            Some(mine) => {
                clear(mine);
                none()
            }
            None => none(),
        }
    }

    fn FindText(&self, needle: &BSTR, backward: BOOL, ignore_case: BOOL) -> Result<ITextRangeProvider> {
        let d = doc_view(&self.shared, self.id)?;
        let (a, b) = self.get(d.rope.len_chars());
        match text::find(&d.rope, a, b, &needle.to_string(), backward.as_bool(), ignore_case.as_bool()) {
            Some((s, e)) => Ok(range(&self.shared, self.id, s, e)),
            None => none(),
        }
    }

    fn GetAttributeValue(&self, attr: UIA_TEXTATTRIBUTE_ID) -> Result<VARIANT> {
        let d = doc_view(&self.shared, self.id)?;
        if attr == UIA_ForegroundColorAttributeId {
            let (a, b) = self.get(d.rope.len_chars());
            if let Some(runs) = self.runs(&d, a, b) {
                let first = runs.first().map(|r| r.2);
                return Ok(match first {
                    Some(c) if runs.iter().all(|r| r.2 == c) => var_i4(c as i32),
                    Some(_) => var_unknown(unsafe { UiaGetReservedMixedAttributeValue()? }),
                    None => var_i4(d.attrs.2 as i32),
                });
            }
        }
        match attribute(&d, attr) {
            Some(v) => Ok(v),
            None => Ok(var_unknown(unsafe { UiaGetReservedNotSupportedValue()? })),
        }
    }

    fn GetBoundingRectangles(&self) -> Result<*mut SAFEARRAY> {
        let d = doc_view(&self.shared, self.id)?;
        let h = hwnd_of(&self.shared)?;
        let (a, b) = self.get(d.rope.len_chars());
        let exact = if d.exact { ask(&self.shared, super::Query::Rects(self.id, a, b)) } else { None };
        let rects = match exact {
            Some(super::Answer::Rects(r)) => r,
            _ => d.geom.rects(&d.rope, a, b),
        };
        let mut v = Vec::new();
        for r in rects {
            let s = to_screen(h, d.scale, r);
            v.extend([s.left, s.top, s.width, s.height]);
        }
        Ok(safearray_f64(&v))
    }

    fn GetEnclosingElement(&self) -> Result<IRawElementProviderSimple> {
        Ok(element(&self.shared, self.id))
    }

    fn GetText(&self, max: i32) -> Result<BSTR> {
        let d = doc_view(&self.shared, self.id)?;
        let (a, b) = self.get(d.rope.len_chars());
        let b = if max >= 0 { b.min(a + max as usize) } else { b };
        let s: String = d.rope.slice(a..b).chars().collect();
        // `max` counts UTF-16 units.
        let s: String = if max >= 0 {
            let mut n = 0;
            s.chars()
                .take_while(|c| {
                    n += c.len_utf16();
                    n <= max as usize
                })
                .collect()
        } else {
            s
        };
        Ok(BSTR::from(s))
    }

    fn Move(&self, unit: TextUnit, count: i32) -> Result<i32> {
        let d = doc_view(&self.shared, self.id)?;
        let cur = self.get(d.rope.len_chars());
        let ((a, b), n) = move_range(&d.rope, cur, unit_of(unit), count);
        self.set(a, b);
        Ok(n)
    }

    fn MoveEndpointByUnit(&self, ep: TextPatternRangeEndpoint, unit: TextUnit, count: i32) -> Result<i32> {
        let d = doc_view(&self.shared, self.id)?;
        let (a, b) = self.get(d.rope.len_chars());
        let start = ep == TextPatternRangeEndpoint_Start;
        let (p, n) = text::move_by(&d.rope, if start { a } else { b }, unit_of(unit), count);
        let (a, b) = if start { (p, b.max(p)) } else { (a.min(p), p) };
        self.set(a, b);
        Ok(n)
    }

    fn MoveEndpointByRange(&self, ep: TextPatternRangeEndpoint, other: Ref<ITextRangeProvider>, oep: TextPatternRangeEndpoint) -> Result<()> {
        let (a, b) = self.get(usize::MAX);
        let (c, d) = other_ends(other, self.id)?;
        let p = if oep == TextPatternRangeEndpoint_Start { c } else { d };
        let (a, b) = if ep == TextPatternRangeEndpoint_Start { (p, b.max(p)) } else { (a.min(p), p) };
        self.set(a, b);
        Ok(())
    }

    fn Select(&self) -> Result<()> {
        let d = doc_view(&self.shared, self.id)?;
        if d.read_only {
            return Err(invalid_operation());
        }
        let (a, b) = self.get(d.rope.len_chars());
        post(&self.shared, Action::Select(self.id, a, b))
    }

    fn AddToSelection(&self) -> Result<()> {
        Err(invalid_operation())
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        Err(invalid_operation())
    }

    fn ScrollIntoView(&self, _top: BOOL) -> Result<()> {
        let (a, _) = self.get(usize::MAX);
        post(&self.shared, Action::ScrollTo(self.id, a))
    }

    fn GetChildren(&self) -> Result<*mut SAFEARRAY> {
        Ok(safearray_unknown(&[]))
    }
}

// ------------------------------------------------------------------ events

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
