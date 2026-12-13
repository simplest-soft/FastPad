//! Find / replace bar (current tab or all tabs) and go-to-line bar.

use super::textinput::TextInput;
use super::{App, Focus};
use crate::editor::{After, EditKind, Selection};
use crate::search::{SearchOptions, Searcher};
use crate::shortcuts::Command;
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

impl App {
    pub fn open_find(&mut self, c: Command) {
        self.find.goto = None;
        self.find.open = true;
        self.find.replace = c == Command::Replace || (c == Command::FindInTabs && self.find.replace);
        if c == Command::FindInTabs {
            self.find.all_tabs = true;
        } else if c == Command::Find || c == Command::Replace {
            self.find.all_tabs = false;
        }
        // Prefill with the selection (single line) or the word under the caret.
        let e = &self.doc().editor;
        let p = e.primary();
        let pre = if !p.is_empty() {
            let t = e.rope.slice(p.range()).to_string();
            if t.contains(['\n', '\r']) || t.chars().count() > 200 { None } else { Some(t) }
        } else {
            let (a, b) = crate::editor::movement::word_at(&e.rope, p.head);
            if b > a && crate::editor::movement::is_word_char(e.rope.char(a)) { Some(e.rope.slice(a..b).to_string()) } else { None }
        };
        if let Some(t) = pre {
            let t = if self.find.regex { regex::escape(&t) } else { t };
            self.find.find.set_text(&t);
        }
        self.find.find.select_all();
        self.focus = if c == Command::Replace && !self.find.find.text().is_empty() { Focus::Replace } else { Focus::Find };
        self.find.matches_valid = false;
        self.invalidate();
    }

    pub fn close_find(&mut self) {
        self.find.open = false;
        self.find.goto = None;
        self.find.matches.clear();
        self.find.matches_valid = false;
        self.find.error = None;
        self.focus = super::Focus::Editor;
        self.invalidate();
    }

    pub fn open_goto(&mut self) {
        let mut t = TextInput::default();
        let e = &self.doc().editor;
        let l = e.line_of(e.primary().head) + 1;
        t.set_text(&l.to_string());
        self.find.goto = Some(t);
        self.focus = Focus::Goto;
        self.invalidate();
    }

    pub fn goto_submit(&mut self) {
        let Some(t) = self.find.goto.take() else { return };
        self.focus = Focus::Editor;
        match super::logic::parse_goto(&t.text()) {
            Some((line, col)) => {
                let e = &mut self.doc_mut().editor;
                let line = line.min(e.line_count() - 1);
                let start = e.line_start(line);
                let pos = (start + col.unwrap_or(0)).min(e.line_end(line));
                e.set_caret(pos);
                self.center_on_caret();
                self.after_move();
            }
            None => self.set_status("Enter a line number, optionally followed by :column."),
        }
        self.invalidate();
    }

    fn searcher(&mut self) -> Option<Searcher> {
        let o = self.find.options();
        if o.query.is_empty() {
            self.find.error = None;
            return None;
        }
        match Searcher::new(&o) {
            Ok(s) => {
                self.find.error = None;
                Some(s)
            }
            Err(e) => {
                self.find.error = Some(e);
                None
            }
        }
    }

    /// Recomputes match highlights for the active document (background for large ones).
    pub fn refresh_matches(&mut self) {
        if !self.find.open || self.docs.is_empty() {
            return;
        }
        let d = self.doc();
        let (id, version) = (d.id, d.editor.version);
        if self.find.matches_valid && self.find.matches_doc == id && self.find.matches_version == version {
            return;
        }
        self.find.matches_valid = true;
        self.find.matches_doc = id;
        self.find.matches_version = version;
        self.find.matches.clear();
        self.find.truncated = false;
        self.find.query_gen += 1;
        let Some(s) = self.searcher() else { return };
        let rope = self.doc().editor.rope.clone();
        if rope.len_bytes() > BACKGROUND_SEARCH_BYTES {
            self.find.searching = true;
            let g = self.find.query_gen;
            super::work::spawn(self, move || super::work::find_all_job(rope, s, id, version, g, MAX_MATCHES));
        } else {
            let text = rope.to_string();
            let mut v = Vec::new();
            for m in s.regex().find_iter(&text) {
                if v.len() >= MAX_MATCHES {
                    self.find.truncated = true;
                    break;
                }
                v.push(rope.byte_to_char(m.start())..rope.byte_to_char(m.end()));
            }
            self.find.matches = v;
        }
    }

    pub fn apply_matches(&mut self, doc: u64, version: u64, query_gen: u64, ranges: Vec<Range<usize>>, truncated: bool) {
        if query_gen != self.find.query_gen || doc != self.find.matches_doc || version != self.find.matches_version {
            return;
        }
        self.find.searching = false;
        self.find.matches = ranges;
        self.find.truncated = truncated;
        self.invalidate();
    }

    /// "3 of 12" style counter.
    pub fn match_counter(&self) -> String {
        if let Some(e) = &self.find.error {
            return e.clone();
        }
        if self.find.searching {
            return "Searching...".into();
        }
        if self.find.find.text().is_empty() {
            return String::new();
        }
        let n = self.find.matches.len();
        if n == 0 {
            return "No results".into();
        }
        let p = self.doc().editor.primary();
        let cur = self.find.matches.iter().position(|m| m.start == p.start() && m.end == p.end());
        let more = if self.find.truncated { "+" } else { "" };
        match cur {
            Some(i) => format!("{} of {n}{more}", i + 1),
            None => format!("{n}{more} results"),
        }
    }

    /// Finds the next (or previous) match; in all-tabs mode moves across tabs.
    pub fn find_next(&mut self, forward: bool) {
        if self.find.find.text().is_empty() {
            self.open_find(Command::Find);
            return;
        }
        let Some(s) = self.searcher() else {
            self.invalidate();
            return;
        };
        let n = self.docs.len();
        let start_tab = self.docs.active();
        let tabs: Vec<usize> = if self.find.all_tabs {
            if forward { (0..=n).map(|k| (start_tab + k) % n).collect() } else { (0..=n).map(|k| (start_tab + n - k % n) % n).collect() }
        } else {
            vec![start_tab]
        };
        for (k, &ti) in tabs.iter().enumerate() {
            self.ensure_loaded(ti);
            let e = &self.docs.as_slice()[ti].editor;
            let text = e.text();
            let first = k == 0;
            let last = k == tabs.len() - 1;
            let found = if first {
                let p = e.primary();
                let wrap = !self.find.all_tabs;
                if forward {
                    let from = e.rope.char_to_byte(p.end());
                    let r = s.find_next(&text, from, wrap);
                    // Skip an empty match at the caret.
                    r.filter(|r| !(r.is_empty() && r.start == from && !p.is_empty()))
                } else {
                    s.find_prev(&text, e.rope.char_to_byte(p.start()), wrap)
                }
            } else if last && self.find.all_tabs {
                // Back in the starting tab: search the part before the caret (or after, backwards).
                let p = e.primary();
                if forward { s.find_next(&text, 0, false).filter(|r| r.start < e.rope.char_to_byte(p.start())) } else { s.find_prev(&text, text.len(), false) }
            } else if forward {
                s.find_next(&text, 0, false)
            } else {
                s.find_prev(&text, text.len() + 1, false)
            };
            if let Some(r) = found {
                let a = e.rope.byte_to_char(r.start);
                let b = e.rope.byte_to_char(r.end);
                if ti != self.docs.active() {
                    self.activate(ti);
                }
                self.doc_mut().editor.set_caret(a);
                self.doc_mut().editor.set_selections(vec![Selection::new(a, b)]);
                self.center_on_caret_if_hidden();
                self.after_move();
                return;
            }
        }
        self.set_status(format!("\"{}\" was not found.", self.find.find.text()));
    }

    /// Replaces the current match (if selected) and moves to the next one.
    pub fn replace_one(&mut self) {
        let Some(s) = self.searcher() else { return };
        let e = &self.doc().editor;
        let p = e.primary();
        let text = e.text();
        let (bs, be) = (e.rope.char_to_byte(p.start()), e.rope.char_to_byte(p.end()));
        let is_match = s.find_next(&text, bs, false).is_some_and(|r| r.start == bs && r.end == be);
        if is_match {
            let rep = s.replacement(&text, bs..be, &self.find.repl.text());
            let n = rep.chars().count();
            let start = p.start();
            self.doc_mut().editor.edit(EditKind::Other, vec![(p.range(), rep)], After::Explicit(vec![Selection::caret(start + n)]));
            self.after_edit();
        }
        self.find_next(true);
    }

    /// Replaces every match in the active tab (or all tabs).
    pub fn replace_all(&mut self) {
        let Some(s) = self.searcher() else {
            self.invalidate();
            return;
        };
        let template = self.find.repl.text();
        let tabs: Vec<usize> = if self.find.all_tabs { (0..self.docs.len()).collect() } else { vec![self.docs.active()] };
        let mut total = 0;
        let mut tabs_changed = 0;
        for ti in tabs {
            self.ensure_loaded(ti);
            let e = &self.docs.as_slice()[ti].editor;
            let text = e.text();
            let reps = s.replace_all(&text, &template);
            if reps.is_empty() {
                continue;
            }
            let edits: Vec<(Range<usize>, String)> = reps.into_iter().map(|(r, t)| (e.rope.byte_to_char(r.start)..e.rope.byte_to_char(r.end), t)).collect();
            total += edits.len();
            tabs_changed += 1;
            let ed = &mut self.docs.get_mut(ti).unwrap().editor;
            ed.edit(EditKind::Other, edits, After::Map);
            let id = self.docs.as_slice()[ti].id;
            if let Some(h) = self.hl.get_mut(&id) {
                h.invalidate_from(0);
            }
            let _ = self.docs.get_mut(ti).unwrap().editor.take_dirty_line();
        }
        self.after_edit();
        self.set_status(if self.find.all_tabs { format!("Replaced {total} occurrence(s) in {tabs_changed} tab(s).") } else { format!("Replaced {total} occurrence(s).") });
    }

    /// Activates a find-bar button.
    pub fn find_button(&mut self, b: FindButton) {
        match b {
            FindButton::Case => self.find.case = !self.find.case,
            FindButton::Word => self.find.word = !self.find.word,
            FindButton::Regex => self.find.regex = !self.find.regex,
            FindButton::AllTabs => self.find.all_tabs = !self.find.all_tabs,
            FindButton::Prev => self.find_next(false),
            FindButton::Next => self.find_next(true),
            FindButton::Close => self.close_find(),
            FindButton::ReplaceOne => self.replace_one(),
            FindButton::ReplaceAll => self.replace_all(),
            FindButton::ToggleReplace => self.find.replace = !self.find.replace,
            FindButton::FindField => self.focus = Focus::Find,
            FindButton::ReplaceField => self.focus = Focus::Replace,
            FindButton::GotoField => self.focus = Focus::Goto,
        }
        self.find.matches_valid = false;
        self.invalidate();
    }

    /// Keys while a bar field has focus. Returns true when handled.
    pub fn bar_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        let k = VIRTUAL_KEY(vk);
        if k == VK_ESCAPE {
            self.close_find();
            return true;
        }
        if k == VK_TAB && !ctrl && !alt {
            self.bar_tab(shift);
            return true;
        }
        if let Focus::FindButton(b) = self.focus
            && !alt
        {
            if matches!(k, VK_RETURN | VK_SPACE) && !ctrl {
                self.find_button(b);
                self.invalidate();
                return true;
            }
            return false;
        }
        if self.focus == Focus::Goto {
            if k == VK_RETURN {
                self.goto_submit();
                return true;
            }
            if let Some(t) = &mut self.find.goto {
                let r = t.key(self.hwnd, vk, ctrl, shift);
                self.invalidate();
                return !matches!(r, super::textinput::InputEvent::None);
            }
            return false;
        }
        if alt {
            let b = match vk as u8 {
                b'C' => Some(FindButton::Case),
                b'W' => Some(FindButton::Word),
                b'R' => Some(FindButton::Regex),
                b'A' => Some(FindButton::AllTabs),
                _ => None,
            };
            if let Some(b) = b {
                self.find_button(b);
                return true;
            }
            return false;
        }
        if k == VK_RETURN {
            if self.focus == Focus::Replace {
                if ctrl { self.replace_all() } else { self.replace_one() }
            } else {
                self.find_next(!shift);
            }
            return true;
        }
        let hwnd = self.hwnd;
        let field = if self.focus == Focus::Replace { &mut self.find.repl } else { &mut self.find.find };
        let r = field.key(hwnd, vk, ctrl, shift);
        if matches!(r, super::textinput::InputEvent::Changed) && self.focus == Focus::Find {
            self.find.matches_valid = false;
            self.incremental_find();
        }
        self.invalidate();
        !matches!(r, super::textinput::InputEvent::None)
    }

    /// Controls of the bar in Tab order: the fields, then the buttons.
    pub fn bar_tab_order(&self) -> Vec<FindButton> {
        use FindButton::*;
        if self.find.goto.is_some() {
            return vec![GotoField, Close];
        }
        if !self.find.open {
            return Vec::new();
        }
        let r = self.find.replace;
        [FindField, ReplaceField, Case, Word, Regex, AllTabs, Prev, Next, ReplaceOne, ReplaceAll, ToggleReplace, Close]
            .into_iter()
            .filter(|b| r || !matches!(b, ReplaceField | ReplaceOne | ReplaceAll))
            .collect()
    }

    /// Tab and Shift+Tab: the next or previous control of the bar.
    pub fn bar_tab(&mut self, back: bool) {
        let order = self.bar_tab_order();
        if order.is_empty() {
            return;
        }
        let here = match self.focus {
            Focus::Find => Some(FindButton::FindField),
            Focus::Replace => Some(FindButton::ReplaceField),
            Focus::Goto => Some(FindButton::GotoField),
            Focus::FindButton(b) => Some(b),
            _ => None,
        };
        let n = order.len();
        let i = here.and_then(|h| order.iter().position(|&b| b == h)).unwrap_or(0);
        let next = order[if back { (i + n - 1) % n } else { (i + 1) % n }];
        self.focus_bar_control(next);
    }

    /// Gives a bar control keyboard focus (without pressing it).
    pub fn focus_bar_control(&mut self, b: FindButton) {
        self.focus = match b {
            FindButton::FindField => Focus::Find,
            FindButton::ReplaceField => Focus::Replace,
            FindButton::GotoField => Focus::Goto,
            b => Focus::FindButton(b),
        };
        self.invalidate();
    }

    pub fn bar_char(&mut self, c: char) {
        let r = match self.focus {
            Focus::FindButton(_) => return,
            Focus::Goto => match &mut self.find.goto {
                Some(t) => t.char(c),
                None => return,
            },
            Focus::Replace => self.find.repl.char(c),
            _ => self.find.find.char(c),
        };
        if matches!(r, super::textinput::InputEvent::Changed) && self.focus == Focus::Find {
            self.find.matches_valid = false;
            self.incremental_find();
        }
        self.invalidate();
    }

    /// While typing in the find field, selects the first match from the selection start.
    pub fn incremental_find(&mut self) {
        if self.find.all_tabs {
            return;
        }
        let Some(s) = self.searcher() else { return };
        let e = &self.doc().editor;
        if e.rope.len_bytes() > BACKGROUND_SEARCH_BYTES {
            return;
        }
        let text = e.text();
        let from = e.rope.char_to_byte(e.primary().start());
        if let Some(r) = s.find_next(&text, from, true) {
            let (a, b) = (e.rope.byte_to_char(r.start), e.rope.byte_to_char(r.end));
            self.doc_mut().editor.set_selections(vec![Selection::new(a, b)]);
            self.center_on_caret_if_hidden();
        }
    }
}
