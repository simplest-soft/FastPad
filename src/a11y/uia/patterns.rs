//! Control patterns of elements: invoke, toggle, value and selection.

use super::variant::safearray_unknown;
use super::{element, element::Element_Impl, invalid_operation, post};
use crate::a11y::{Action, Role};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::UI::Accessibility::*;
use windows::core::{BOOL, BSTR, IUnknown, Interface, PCWSTR, Result};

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
