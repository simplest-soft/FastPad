//! Comparing in the app: choosing what to compare, running the diff, navigating and options.

use super::{CompareButton, CompareState, Side, rows_from_hunks, side_for_file};
use crate::app::App;
use crate::diff::Hunk;
use crate::platform;
use std::ops::Range;

const MENU_TAB_BASE: u32 = 9000;
const MENU_FILE: u32 = 8990;
const MENU_TWO_FILES: u32 = 8991;
const MENU_TWO_SELECTIONS: u32 = 8992;

impl App {
    /// Ctrl+D: choose what to compare.
    pub fn compare_prompt(&mut self) {
        let cur = self.ws.docs.active();
        let others: Vec<usize> = (0..self.ws.docs.len()).filter(|&i| i != cur).collect();
        let labels: Vec<String> = others.iter().map(|&i| format!("Compare with {}", self.ws.docs.as_slice()[i].title())).collect();
        let menu = crate::ui::menu::build_list_popup(&labels, MENU_TAB_BASE);
        self.append_compare_choices(menu, !labels.is_empty());
        let (x, y) = self.popup_point();
        let id = platform::track_popup(self.hwnd, menu, x, y);
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyMenu(menu);
        }
        match id {
            0 => {}
            MENU_FILE => self.compare_with_file(cur),
            MENU_TWO_FILES => self.compare_two_files(),
            MENU_TWO_SELECTIONS => self.compare_two_selections(),
            id if id >= MENU_TAB_BASE => {
                if let Some(&other) = others.get((id - MENU_TAB_BASE) as usize) {
                    self.compare_tabs(cur, other);
                }
            }
            _ => {}
        }
    }

    /// The file choices after the tabs, and the two selections when there are exactly two.
    fn append_compare_choices(&self, menu: windows::Win32::UI::WindowsAndMessaging::HMENU, after_tabs: bool) {
        use crate::platform::wide;
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::core::PCWSTR;
        let two_selections = self.doc().editor.selections().iter().filter(|s| !s.is_empty()).count() == 2;
        let items =
            [("Compare with File...", MENU_FILE, true), ("Compare Two Files...", MENU_TWO_FILES, true), ("Compare the Two Selections", MENU_TWO_SELECTIONS, two_selections)];
        unsafe {
            if after_tabs {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            }
            for (label, id, _) in items.into_iter().filter(|item| item.2) {
                let w = wide(label);
                let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
            }
        }
    }

    fn compare_with_file(&mut self, cur: usize) {
        let files = platform::open_files_dialog(self.hwnd, None);
        let Some(f) = files.first() else { return };
        let l = self.side_for_doc(cur, true);
        match side_for_file(f) {
            Ok(r) => self.start_compare(l, r),
            Err(e) => platform::error_box(self.hwnd, &e),
        }
    }

    fn compare_two_files(&mut self) {
        let files = platform::open_files_dialog(self.hwnd, None);
        if files.len() == 2 {
            match (side_for_file(&files[0]), side_for_file(&files[1])) {
                (Ok(l), Ok(r)) => self.start_compare(l, r),
                (Err(e), _) | (_, Err(e)) => platform::error_box(self.hwnd, &e),
            }
        } else if !files.is_empty() {
            platform::error_box(self.hwnd, "Select exactly two files.");
        }
    }

    fn compare_two_selections(&mut self) {
        let d = self.doc();
        let sels: Vec<_> = d.editor.selections().iter().filter(|s| !s.is_empty()).copied().collect();
        let side = |k: usize| Side {
            title: format!("{} (selection {})", d.title(), k + 1),
            doc: Some(d.id),
            range: Some(sels[k].range()),
            path: d.path.clone(),
            text: d.editor.rope.slice(sels[k].range()).to_string(),
        };
        let (l, r) = (side(0), side(1));
        self.start_compare(l, r);
    }

    /// Compares two tabs; selections in both tabs compare the selections.
    fn compare_tabs(&mut self, cur: usize, other: usize) {
        self.ensure_loaded(other);
        let docs = self.ws.docs.as_slice();
        let both_selected = docs[cur].editor.has_selection() && docs[other].editor.has_selection();
        let l = self.side_for_doc(cur, !both_selected);
        let r = self.side_for_doc(other, !both_selected);
        self.start_compare(l, r);
    }

    fn side_for_doc(&self, i: usize, whole: bool) -> Side {
        let d = &self.ws.docs.as_slice()[i];
        let sel = d.editor.primary();
        if !whole && !sel.is_empty() {
            Side {
                title: format!("{} (selection)", d.title()),
                doc: Some(d.id),
                range: Some(sel.range()),
                path: d.path.clone(),
                text: d.editor.rope.slice(sel.range()).to_string(),
            }
        } else {
            Side { title: d.title(), doc: Some(d.id), range: None, path: d.path.clone(), text: d.editor.text() }
        }
    }

    pub fn start_compare(&mut self, left: Side, right: Side) {
        let opts = self.compare.as_ref().map(|c| c.opts).unwrap_or_default();
        let gen_ = self.compare.as_ref().map(|c| c.gen_ + 1).unwrap_or(1);
        self.compare = Some(CompareState { left, right, opts, gen_, computing: true, ..Default::default() });
        self.run_diff();
    }

    fn run_diff(&mut self) {
        let Some(c) = &mut self.compare else { return };
        c.gen_ += 1;
        c.computing = true;
        let (l, r, o, g) = (c.left.text.clone(), c.right.text.clone(), c.opts, c.gen_);
        crate::app::work::spawn(self, move || crate::app::work::diff_job(l, r, o, g));
        self.set_status("Comparing...");
    }

    pub fn apply_diff(&mut self, gen_: u64, hunks: Vec<Hunk>, left: Vec<String>, right: Vec<String>, millis: f64) {
        let Some(c) = &mut self.compare else { return };
        if c.gen_ != gen_ {
            return;
        }
        let (rows, diffs) = rows_from_hunks(&hunks);
        c.rows = rows;
        c.diffs = diffs;
        c.left_rope = ropey::Rope::from_str(&left.join("\n"));
        c.right_rope = ropey::Rope::from_str(&right.join("\n"));
        c.left_lines = left;
        c.right_lines = right;
        c.char_cache.clear();
        c.computing = false;
        c.millis = millis;
        c.scroll = c.scroll.min(c.rows.len().saturating_sub(1) as f64);
        c.current = None;
        let n = c.diffs.len();
        let msg = if n == 0 { "The documents are identical.".to_string() } else { format!("{n} difference(s) ({millis:.0} ms)") };
        self.set_status(msg);
        if n > 0 && self.compare.as_ref().unwrap().scroll == 0.0 {
            self.compare_nav(true);
        }
        self.invalidate();
    }

    pub fn compare_nav(&mut self, forward: bool) {
        let Some(c) = &self.compare else { return };
        if c.diffs.is_empty() {
            return;
        }
        let next = match c.current {
            None => {
                if forward {
                    c.diffs.iter().position(|&r| r as f64 >= c.scroll).unwrap_or(0)
                } else {
                    c.diffs.len() - 1
                }
            }
            Some(i) => {
                if forward {
                    (i + 1) % c.diffs.len()
                } else {
                    (i + c.diffs.len() - 1) % c.diffs.len()
                }
            }
        };
        self.compare_goto(next);
    }

    /// Makes difference `i` the current one and scrolls to it.
    pub fn compare_goto(&mut self, i: usize) {
        let visible = self.compare_visible_rows();
        let Some(c) = &mut self.compare else { return };
        if i >= c.diffs.len() {
            return;
        }
        c.current = Some(i);
        c.scroll = (c.diffs[i] as f64 - (visible as f64 / 3.0)).max(0.0);
        let msg = format!("Difference {} of {}. {}", i + 1, c.diffs.len(), c.describe_diff(i));
        self.set_status(msg);
    }

    /// Reloads both sides from their open documents and recomputes.
    pub fn compare_refresh(&mut self) {
        let Some(c) = &self.compare else { return };
        let (ld, lr, rd, rr) = (c.left.doc, c.left.range.clone(), c.right.doc, c.right.range.clone());
        let refresh = |app: &App, doc: Option<u64>, range: Option<Range<usize>>| -> Option<String> {
            let d = app.ws.docs.iter().find(|d| Some(d.id) == doc)?;
            Some(match range {
                Some(r) => d.editor.rope.slice(r.start.min(d.editor.len_chars())..r.end.min(d.editor.len_chars())).to_string(),
                None => d.editor.text(),
            })
        };
        let lt = refresh(self, ld, lr);
        let rt = refresh(self, rd, rr);
        let c = self.compare.as_mut().unwrap();
        if let Some(t) = lt {
            c.left.text = t;
        } else if let Some(p) = &c.left.path
            && let Ok(s) = side_for_file(p)
        {
            c.left.text = s.text;
        }
        if let Some(t) = rt {
            c.right.text = t;
        } else if let Some(p) = &c.right.path
            && let Ok(s) = side_for_file(p)
        {
            c.right.text = s.text;
        }
        self.run_diff();
    }

    pub fn compare_toggle(&mut self, whitespace: bool) {
        let Some(c) = &mut self.compare else { return };
        if whitespace {
            c.opts.ignore_whitespace = !c.opts.ignore_whitespace;
        } else {
            c.opts.ignore_case = !c.opts.ignore_case;
        }
        self.run_diff();
    }

    pub fn compare_button(&mut self, b: CompareButton) {
        match b {
            CompareButton::IgnoreWs => self.compare_toggle(true),
            CompareButton::IgnoreCase => self.compare_toggle(false),
            CompareButton::Prev => self.compare_nav(false),
            CompareButton::Next => self.compare_nav(true),
            CompareButton::Refresh => self.compare_refresh(),
            CompareButton::Close => {
                self.compare = None;
                self.set_status("");
            }
        }
        self.invalidate();
    }

    pub fn compare_visible_rows(&self) -> usize {
        ((self.geom.content.h() - 30.0) / self.look.fonts.m.line_h).max(1.0) as usize
    }

    pub fn compare_scroll_by(&mut self, rows: f64) {
        let Some(c) = &mut self.compare else { return };
        let max = c.rows.len().saturating_sub(1) as f64;
        c.scroll = (c.scroll + rows).clamp(0.0, max);
        self.invalidate();
    }
}
