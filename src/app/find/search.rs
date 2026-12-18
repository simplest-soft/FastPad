//! Opening the bars, searching, the match counter, find next/previous and replacing.

use super::{BACKGROUND_SEARCH_BYTES, MAX_MATCHES};
use crate::app::textinput::TextInput;
use crate::app::{App, Focus};
use crate::editor::{After, EditKind, Selection};
use crate::search::Searcher;
use crate::shortcuts::Command;
use std::ops::Range;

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
        self.focus = crate::app::Focus::Editor;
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
        match crate::app::logic::parse_goto(&t.text()) {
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

    pub(super) fn searcher(&mut self) -> Option<Searcher> {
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
        if !self.find.open || self.ws.docs.is_empty() {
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
            crate::app::work::spawn(self, move || crate::app::work::find_all_job(rope, s, id, version, g, MAX_MATCHES));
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
        let tabs = self.tabs_to_search(forward);
        for (k, &ti) in tabs.iter().enumerate() {
            self.ensure_loaded(ti);
            let pass = if k == 0 {
                TabPass::FromCaret
            } else if k == tabs.len() - 1 && self.find.all_tabs {
                TabPass::BackToCaret
            } else {
                TabPass::Whole
            };
            if let Some(r) = self.find_in_tab(&s, ti, pass, forward) {
                self.select_match(ti, r);
                return;
            }
        }
        self.set_status(format!("\"{}\" was not found.", self.find.find.text()));
    }

    /// The active tab; in all-tabs mode every tab in the search direction, ending back at the
    /// active one.
    fn tabs_to_search(&self, forward: bool) -> Vec<usize> {
        let n = self.ws.docs.len();
        let start_tab = self.ws.docs.active();
        if !self.find.all_tabs {
            vec![start_tab]
        } else if forward {
            (0..=n).map(|k| (start_tab + k) % n).collect()
        } else {
            (0..=n).map(|k| (start_tab + n - k % n) % n).collect()
        }
    }

    /// The next match in tab `ti` as a byte range.
    fn find_in_tab(&self, s: &Searcher, ti: usize, pass: TabPass, forward: bool) -> Option<Range<usize>> {
        let e = &self.ws.docs.as_slice()[ti].editor;
        let text = e.text();
        let p = e.primary();
        match (pass, forward) {
            (TabPass::FromCaret, true) => {
                let from = e.rope.char_to_byte(p.end());
                // Skip an empty match at the caret.
                s.find_next(&text, from, !self.find.all_tabs).filter(|r| !(r.is_empty() && r.start == from && !p.is_empty()))
            }
            (TabPass::FromCaret, false) => s.find_prev(&text, e.rope.char_to_byte(p.start()), !self.find.all_tabs),
            (TabPass::BackToCaret, true) => s.find_next(&text, 0, false).filter(|r| r.start < e.rope.char_to_byte(p.start())),
            (TabPass::BackToCaret, false) => s.find_prev(&text, text.len(), false),
            (TabPass::Whole, true) => s.find_next(&text, 0, false),
            (TabPass::Whole, false) => s.find_prev(&text, text.len() + 1, false),
        }
    }

    /// Selects the match `r` (bytes) of tab `ti`, switching to it.
    fn select_match(&mut self, ti: usize, r: Range<usize>) {
        let rope = &self.ws.docs.as_slice()[ti].editor.rope;
        let (a, b) = (rope.byte_to_char(r.start), rope.byte_to_char(r.end));
        if ti != self.ws.docs.active() {
            self.activate(ti);
        }
        self.doc_mut().editor.set_caret(a);
        self.doc_mut().editor.set_selections(vec![Selection::new(a, b)]);
        self.center_on_caret_if_hidden();
        self.after_move();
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
        let tabs: Vec<usize> = if self.find.all_tabs { (0..self.ws.docs.len()).collect() } else { vec![self.ws.docs.active()] };
        let mut total = 0;
        let mut tabs_changed = 0;
        for ti in tabs {
            self.ensure_loaded(ti);
            let e = &self.ws.docs.as_slice()[ti].editor;
            let text = e.text();
            let reps = s.replace_all(&text, &template);
            if reps.is_empty() {
                continue;
            }
            let edits: Vec<(Range<usize>, String)> = reps.into_iter().map(|(r, t)| (e.rope.byte_to_char(r.start)..e.rope.byte_to_char(r.end), t)).collect();
            total += edits.len();
            tabs_changed += 1;
            let ed = &mut self.ws.docs.get_mut(ti).unwrap().editor;
            ed.edit(EditKind::Other, edits, After::Map);
            let id = self.ws.docs.as_slice()[ti].id;
            if let Some(h) = self.ws.hl.get_mut(&id) {
                h.invalidate_from(0);
            }
            let _ = self.ws.docs.get_mut(ti).unwrap().editor.take_dirty_line();
        }
        self.after_edit();
        self.set_status(if self.find.all_tabs { format!("Replaced {total} occurrence(s) in {tabs_changed} tab(s).") } else { format!("Replaced {total} occurrence(s).") });
    }
}

/// Which part of a tab a search step looks at.
#[derive(Clone, Copy)]
enum TabPass {
    /// The starting tab, from the caret (wrapping around unless searching all tabs).
    FromCaret,
    /// Another tab, whole.
    Whole,
    /// Back in the starting tab (all tabs): the part before the caret, or after it backwards.
    BackToCaret,
}
