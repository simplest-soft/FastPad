//! The app's side of accessibility: describes the UI for UI Automation after each paint
//! ([`App::update_a11y`]) and carries out what assistive technology asks for
//! ([`App::run_a11y_actions`]).

mod actions;
mod caret;
mod compare_view;
mod queries;
mod regions;
mod snapshot;

use super::find::FindButton;
use super::logic::StatusKind;
use crate::a11y::Role;
use crate::ui::gfx::RectF;

/// What UI Automation needs from the window: the state shared with the providers' threads,
/// and where one-line fields, their caret and the status bar items were last painted.
#[derive(Default)]
pub struct UiaState {
    pub shared: crate::a11y::SharedRef,
    /// One-line fields (node id, line area, x of each character boundary).
    pub fields: Vec<(u32, RectF, Vec<f32>)>,
    /// The caret of the focused field.
    pub field_caret: Option<RectF>,
    /// Status bar items (area, kind, text).
    pub status: Vec<(RectF, StatusKind, String)>,
}

impl UiaState {
    /// Forgets the fields before a frame paints them again.
    pub fn begin_frame(&mut self) {
        self.fields.clear();
        self.field_caret = None;
    }
}

pub const TAB_LIST: u32 = 1;
pub const NEW_TAB: u32 = 2;
pub const PREVIEW_TOGGLE: u32 = 3;
pub const FIND_BAR: u32 = 10;
pub const EDITOR: u32 = 30;
pub const PREVIEW: u32 = 31;
pub const COMPARE: u32 = 32;
pub const COMPARE_STATUS: u32 = 86;
pub const COMPARE_LEFT: u32 = 87;
pub const COMPARE_RIGHT: u32 = 88;
pub const COMPARE_DIFFS: u32 = 89;
pub const COMPARE_BUTTON: u32 = 80;
const DIFF: u32 = 0x4000_0000;
/// Preview links: `LINK | index of the link's first rectangle`.
pub const LINK: u32 = 0x5000_0000;
/// Links listed for screen readers.
const MAX_LINKS: usize = 2000;
/// Differences listed for screen readers (the rest are reached with F8).
const MAX_DIFF_ITEMS: usize = 5000;
pub const KEYS: u32 = 40;
pub const KEYS_FILTER: u32 = 41;
pub const KEYS_LIST: u32 = 42;
pub const KEYS_CLOSE: u32 = 43;
pub const KEYS_MESSAGE: u32 = 44;
pub const KEYS_CHANGE: u32 = 45;
pub const KEYS_REMOVE: u32 = 46;
pub const KEYS_RESET: u32 = 47;
pub const STATUS: u32 = 60;
pub const STATUS_MESSAGE: u32 = 61;
pub const STATUS_ITEM: u32 = 70;
pub const TAB: u32 = 0x1000_0000;
pub const TAB_CLOSE: u32 = 0x2000_0000;
pub const SHORTCUT: u32 = 0x3000_0000;
const ID_MASK: u32 = 0x0FFF_FFFF;

/// Node id, name, role and keyboard shortcut of a find-bar control.
pub fn find_control(b: FindButton, replace_open: bool) -> (u32, &'static str, Role, &'static str) {
    match b {
        FindButton::FindField => (11, "Find", Role::Edit, "Ctrl+F"),
        FindButton::ReplaceField => (12, "Replace with", Role::Edit, "Ctrl+H"),
        FindButton::GotoField => (13, "Go to line", Role::Edit, "Ctrl+G"),
        FindButton::Case => (14, "Match case", Role::Toggle, "Alt+C"),
        FindButton::Word => (15, "Whole word", Role::Toggle, "Alt+W"),
        FindButton::Regex => (16, "Regular expression", Role::Toggle, "Alt+R"),
        FindButton::AllTabs => (17, "Search all tabs", Role::Toggle, "Alt+A"),
        FindButton::Prev => (18, "Previous match", Role::Button, "Shift+Enter"),
        FindButton::Next => (19, "Next match", Role::Button, "Enter"),
        FindButton::Close => (20, "Close", Role::Button, "Esc"),
        FindButton::ReplaceOne => (21, "Replace", Role::Button, "Enter"),
        FindButton::ReplaceAll => (22, "Replace all", Role::Button, "Ctrl+Enter"),
        FindButton::ToggleReplace => (23, if replace_open { "Hide replace" } else { "Show replace" }, Role::Toggle, "Ctrl+H"),
    }
}

const FIND_BUTTONS: [FindButton; 13] = [
    FindButton::FindField,
    FindButton::ReplaceField,
    FindButton::GotoField,
    FindButton::Case,
    FindButton::Word,
    FindButton::Regex,
    FindButton::AllTabs,
    FindButton::Prev,
    FindButton::Next,
    FindButton::Close,
    FindButton::ReplaceOne,
    FindButton::ReplaceAll,
    FindButton::ToggleReplace,
];

const STATUS_KINDS: [StatusKind; 10] = [
    StatusKind::Message,
    StatusKind::Position,
    StatusKind::Selection,
    StatusKind::Chars,
    StatusKind::Indent,
    StatusKind::Encoding,
    StatusKind::LineEnding,
    StatusKind::Language,
    StatusKind::Wrap,
    StatusKind::Modified,
];

fn status_help(k: StatusKind) -> &'static str {
    match k {
        StatusKind::Position => "Go to line",
        StatusKind::Indent => "Change indentation",
        StatusKind::Encoding => "Change encoding",
        StatusKind::LineEnding => "Change line endings",
        StatusKind::Language => "Change language",
        StatusKind::Wrap => "Toggle word wrap",
        _ => "",
    }
}

/// A colour as a Windows COLORREF (0x00BBGGRR), as UI Automation reports colours.
fn colorref(c: crate::ui::gfx::Color) -> u32 {
    u32::from(c.r) | u32::from(c.g) << 8 | u32::from(c.b) << 16
}

/// UTF-16 offset of each character boundary.
fn utf16_offsets(chars: impl Iterator<Item = char>) -> Vec<u32> {
    let mut v = vec![0u32];
    for ch in chars {
        v.push(v.last().unwrap() + ch.len_utf16() as u32);
    }
    v
}

/// The part of `r` inside `area`, if any.
fn clip(r: RectF, area: RectF) -> Option<RectF> {
    let c = RectF::new(r.l.max(area.l), r.t.max(area.t), r.r.min(area.r), r.b.min(area.b));
    (c.r > c.l && c.b > c.t).then_some(c)
}
