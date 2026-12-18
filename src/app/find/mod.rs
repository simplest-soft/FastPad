//! Find / replace bar (current tab or all tabs) and go-to-line bar.

mod bar;
mod search;

use super::textinput::TextInput;
use crate::search::SearchOptions;
use crate::ui::gfx::RectF;
use std::ops::Range;

/// Documents larger than this are searched on a worker thread.
pub const BACKGROUND_SEARCH_BYTES: usize = 4 * 1024 * 1024;
/// Highlighted matches are capped.
pub const MAX_MATCHES: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindButton {
    Case,
    Word,
    Regex,
    AllTabs,
    Prev,
    Next,
    Close,
    ReplaceOne,
    ReplaceAll,
    ToggleReplace,
    FindField,
    ReplaceField,
    GotoField,
}

#[derive(Default)]
pub struct FindState {
    pub open: bool,
    pub replace: bool,
    pub all_tabs: bool,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub find: TextInput,
    pub repl: TextInput,
    pub goto: Option<TextInput>,
    pub matches: Vec<Range<usize>>,
    pub matches_valid: bool,
    pub matches_doc: u64,
    pub matches_version: u64,
    pub truncated: bool,
    pub searching: bool,
    pub error: Option<String>,
    pub query_gen: u64,
    pub hits: Vec<(RectF, FindButton)>,
    pub hover: Option<FindButton>,
}

impl FindState {
    pub fn options(&self) -> SearchOptions {
        SearchOptions { query: self.find.text(), case_sensitive: self.case, whole_word: self.word, regex: self.regex }
    }

    pub fn bar_height(&self) -> f32 {
        if self.goto.is_some() {
            34.0
        } else if !self.open {
            0.0
        } else if self.replace {
            66.0
        } else {
            34.0
        }
    }
}
