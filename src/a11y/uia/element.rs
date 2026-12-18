//! Elements: one provider per snapshot node, with its properties, navigation and focus.

use super::{fragment, hwnd_of, none, not_available, post, to_client, to_screen};
use super::{
    text_pattern::TextPattern,
    variant::{safearray_i4, var_bool, var_i4, var_str},
};
use crate::a11y::{Action, Node, ROOT, Role, SharedRef, Snapshot, lock};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::core::{IUnknown, IUnknownImpl, Interface, Result, implement};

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
    pub(super) shared: SharedRef,
    pub(super) id: u32,
}

impl Element {
    pub(super) fn node(&self) -> Result<Node> {
        let s = lock(&self.shared);
        if s.hwnd == 0 {
            return Err(not_available());
        }
        s.snap.node(self.id).cloned().ok_or_else(not_available)
    }

    pub(super) fn with_snap<R>(&self, f: impl FnOnce(&Snapshot) -> R) -> R {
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
