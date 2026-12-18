//! Mouse and keyboard input. `area_at` is shared by clicks, hover and the cursor shape.

mod chars;
mod hit_test;
mod keyboard;
mod menus;
mod mouse_down;
mod mouse_drag;
mod mouse_up_wheel;

use super::compare::CompareButton;
use super::find::FindButton;
use super::logic::StatusKind;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SelectMode {
    #[default]
    Char,
    Word,
    Line,
    /// Alt+drag: a rectangle of text, one selection per line.
    Column,
}

#[derive(Default)]
pub struct MouseState {
    pub selecting: bool,
    /// Last caret position reported to the IME (device pixels).
    pub ime_pos: Option<(i32, i32)>,
    /// Column selection anchor: (line, display column).
    pub column_anchor: (usize, usize),
    pub select_mode: SelectMode,
    /// Range selected by the initial double/triple click (kept while dragging).
    pub select_origin: (usize, usize),
    /// Index of the selection being dragged.
    pub drag_sel: usize,
    pub dragging_divider: bool,
    pub dragging_vscroll: Option<f32>,
    pub dragging_hscroll: Option<f32>,
    pub dragging_compare_scroll: bool,
    pub drag_tab: Option<(usize, f32, bool)>,
    pub hover_tab: Option<usize>,
    pub hover_close: Option<usize>,
    pub hover_new_tab: bool,
    pub hover_preview_button: bool,
    pub hover_vscroll: bool,
    pub hover_hscroll: bool,
    pub hover_status: Option<StatusKind>,
    pub hover_compare: Option<CompareButton>,
    pub last_click: Option<(Instant, f32, f32, u32)>,
    pub pos: (f32, f32),
    pub tracking: bool,
    pub high_surrogate: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Area {
    None,
    Tab(usize),
    TabClose(usize),
    NewTab,
    PreviewButton,
    TabStrip,
    Find(FindButton),
    FindBar,
    Text,
    Gutter,
    VScroll,
    HScroll,
    Divider,
    PreviewLink(usize),
    Preview,
    Status(StatusKind),
    StatusBar,
    CompareButton(CompareButton),
    CompareScroll,
    Keys(super::keys::KeysHit),
    Compare,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}
