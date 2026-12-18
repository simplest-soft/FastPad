//! Text ranges: moving, comparing, attributes, finding text, rectangles and selecting.

use super::{clear, element, hwnd_of, invalid_operation, none, post, to_screen};
use super::{
    text_pattern::{DocView, ask, doc_view, range},
    variant::{safearray_f64, safearray_unknown, var_bool, var_i4, var_r8, var_str, var_unknown},
};
use crate::a11y::text::{self, Unit};
use crate::a11y::{Action, SharedRef};
use std::sync::Mutex;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_BSTR, VT_I4, VT_R8};
use windows::Win32::UI::Accessibility::*;
use windows::core::{BOOL, BSTR, Error, IUnknown, IUnknown_Vtbl, Interface, Ref, Result, implement, interface};

/// Lets a range read another range's endpoints (only ranges made here implement it).
#[interface("74f7e8eb-19d7-40db-b3fa-34dabff568e6")]
unsafe trait ILightpadRange: IUnknown {
    fn ends(&self, doc: *mut u32, start: *mut usize, end: *mut usize);
}

#[implement(ITextRangeProvider, ILightpadRange)]
pub(super) struct TextRange {
    pub(super) shared: SharedRef,
    pub(super) id: u32,
    pub(super) ends: Mutex<(usize, usize)>,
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
        match ask(&self.shared, crate::a11y::Query::Runs(self.id, a, b)) {
            Some(crate::a11y::Answer::Runs(v)) => Some(v),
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
        let exact = if d.exact { ask(&self.shared, crate::a11y::Query::Rects(self.id, a, b)) } else { None };
        let rects = match exact {
            Some(crate::a11y::Answer::Rects(r)) => r,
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
