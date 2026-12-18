//! VARIANT and SAFEARRAY values for UI Automation.

use std::mem::ManuallyDrop;
use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARENUM, VARIANT, VT_BOOL, VT_BSTR, VT_I4, VT_R8, VT_UNKNOWN};
use windows::core::{BSTR, IUnknown, Interface};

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

pub(super) fn var_unknown(u: IUnknown) -> VARIANT {
    variant(VT_UNKNOWN, |a| a.punkVal = ManuallyDrop::new(Some(u)))
}

pub(super) fn safearray_i4(values: &[i32]) -> *mut SAFEARRAY {
    unsafe {
        let sa = SafeArrayCreateVector(VT_I4, 0, values.len() as u32);
        for (i, v) in values.iter().enumerate() {
            let _ = SafeArrayPutElement(sa, &(i as i32), v as *const i32 as *const _);
        }
        sa
    }
}

pub(super) fn safearray_f64(values: &[f64]) -> *mut SAFEARRAY {
    unsafe {
        let sa = SafeArrayCreateVector(VT_R8, 0, values.len() as u32);
        for (i, v) in values.iter().enumerate() {
            let _ = SafeArrayPutElement(sa, &(i as i32), v as *const f64 as *const _);
        }
        sa
    }
}

pub(super) fn safearray_unknown(items: &[IUnknown]) -> *mut SAFEARRAY {
    unsafe {
        let sa = SafeArrayCreateVector(VT_UNKNOWN, 0, items.len() as u32);
        for (i, u) in items.iter().enumerate() {
            // SafeArrayPutElement adds its own reference.
            let _ = SafeArrayPutElement(sa, &(i as i32), u.as_raw());
        }
        sa
    }
}
