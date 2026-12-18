//! The text pattern of documents and fields: selection, visible ranges, points, the caret.

use super::{hwnd_of, not_available, to_client};
use super::{text_range::TextRange, variant::safearray_unknown};
use crate::a11y::{SharedRef, lock};
use std::sync::Mutex;
use windows::Win32::Foundation::{E_INVALIDARG, LPARAM, WPARAM};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::UI::Accessibility::*;
use windows::core::{BOOL, IUnknown, Interface, Ref, Result, implement};

/// The text of a document node: a copy of the rope (cheap) and its state.
pub(super) struct DocView {
    pub(super) rope: ropey::Rope,
    pub(super) selections: Vec<(usize, usize)>,
    pub(super) caret: usize,
    pub(super) read_only: bool,
    pub(super) geom: crate::a11y::TextGeom,
    pub(super) focused: bool,
    pub(super) scale: f32,
    pub(super) exact: bool,
    pub(super) attrs: (String, f64, u32, u32),
}

pub(super) fn doc_view(shared: &SharedRef, id: u32) -> Result<DocView> {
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
pub(super) fn ask(shared: &SharedRef, query: crate::a11y::Query) -> Option<crate::a11y::Answer> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows::Win32::UI::WindowsAndMessaging::{SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW};
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    // One question at a time.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let h = hwnd_of(shared).ok()?;
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    {
        let mut s = crate::a11y::lock(shared);
        s.query = Some((token, query));
        s.answer = None;
    }
    let mut result = 0usize;
    unsafe {
        let _ = SendMessageTimeoutW(h, crate::a11y::WM_APP_A11Y_QUERY, WPARAM(token), LPARAM(0), SMTO_BLOCK | SMTO_ABORTIFHUNG, 300, Some(&mut result));
    }
    let mut s = crate::a11y::lock(shared);
    s.query = None;
    match s.answer.take() {
        Some((t, a)) if t == token => Some(a),
        _ => None,
    }
}

pub(super) fn range(shared: &SharedRef, id: u32, a: usize, b: usize) -> ITextRangeProvider {
    TextRange { shared: shared.clone(), id, ends: Mutex::new((a.min(b), a.max(b))) }.into()
}

#[implement(ITextProvider, ITextProvider2)]
pub(super) struct TextPattern {
    pub(super) shared: SharedRef,
    pub(super) id: u32,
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
        let exact = if d.exact { ask(&self.shared, crate::a11y::Query::Point(self.id, x, y)) } else { None };
        let g = &d.geom;
        let p = match exact {
            Some(crate::a11y::Answer::Pos(p)) => p,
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
