//! Compare view: two tabs, files, unsaved documents or selections, side by side with
//! synchronized scrolling, added/deleted/modified colouring and intra-line highlights.

use super::App;
use crate::diff::{DiffOptions, Hunk, HunkKind, char_diff};
use crate::platform;
use crate::ui::gfx::RectF;
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

/// Changed character ranges of one line pair (left, right).
pub type CharRanges = (Vec<Range<usize>>, Vec<Range<usize>>);

#[derive(Clone, Debug, Default)]
pub struct Side {
    pub title: String,
    pub doc: Option<u64>,
    /// Char range of the document that is compared (a selection), or None for all.
    pub range: Option<Range<usize>>,
    pub path: Option<std::path::PathBuf>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub l: Option<usize>,
    pub r: Option<usize>,
    pub kind: HunkKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareButton {
    IgnoreWs,
    IgnoreCase,
    Prev,
    Next,
    Refresh,
    Close,
}

#[derive(Default)]
pub struct CompareState {
    pub left: Side,
    pub right: Side,
    pub opts: DiffOptions,
    pub gen_: u64,
    pub rows: Vec<Row>,
    /// First row of each difference.
    pub diffs: Vec<usize>,
    pub left_lines: Vec<String>,
    pub right_lines: Vec<String>,
    pub scroll: f64,
    pub scroll_x: f32,
    pub computing: bool,
    pub millis: f64,
    pub char_cache: HashMap<usize, CharRanges>,
    pub hits: Vec<(RectF, CompareButton)>,
    pub current: Option<usize>,
    /// Both texts as ropes (one line per compared line), for screen readers.
    pub left_rope: ropey::Rope,
    pub right_rope: ropey::Rope,
    /// As last painted: the two panes, the gutter width and the text rows shown
    /// (row index, top).
    pub panes: [RectF; 2],
    pub gutter_w: f32,
    pub shown: Vec<(usize, f32)>,
}

impl CompareState {
    pub fn involves(&self, doc: u64) -> bool {
        self.left.doc == Some(doc) || self.right.doc == Some(doc)
    }

    /// Intra-line differences of a modified row (cached).
    pub fn char_ranges(&mut self, row: usize) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        if let Some(c) = self.char_cache.get(&row) {
            return c.clone();
        }
        let r = self.rows[row];
        let res = match (r.kind, r.l, r.r) {
            (HunkKind::Modified, Some(a), Some(b)) => char_diff(&self.left_lines[a], &self.right_lines[b], self.opts),
            _ => (Vec::new(), Vec::new()),
        };
        self.char_cache.insert(row, res.clone());
        res
    }

    /// Rows of difference `i`: from its first row to the next difference or equal row.
    pub fn diff_rows(&self, i: usize) -> Range<usize> {
        let start = self.diffs[i];
        let stop = self.diffs.get(i + 1).copied().unwrap_or(self.rows.len());
        let end = (start..stop).find(|&r| self.rows[r].kind == HunkKind::Equal).unwrap_or(stop);
        start..end
    }

    /// A spoken description of difference `i`, such as "Changed: left lines 3 to 4, right line 3".
    pub fn describe_diff(&self, i: usize) -> String {
        let rows = &self.rows[self.diff_rows(i)];
        let lines = |side: &str, it: &mut dyn Iterator<Item = usize>| -> Option<String> {
            let v: Vec<usize> = it.collect();
            let (a, b) = (*v.first()? + 1, *v.last()? + 1);
            Some(if a == b { format!("{side} line {a}") } else { format!("{side} lines {a} to {b}") })
        };
        let left = lines("left", &mut rows.iter().filter_map(|r| r.l));
        let right = lines("right", &mut rows.iter().filter_map(|r| r.r));
        let kind = match rows.first().map(|r| r.kind) {
            Some(HunkKind::Added) => "Added",
            Some(HunkKind::Deleted) => "Deleted",
            _ => "Changed",
        };
        let parts: Vec<String> = [left, right].into_iter().flatten().collect();
        format!("{kind}: {}", parts.join(", "))
    }
}

/// Aligned rows from hunks.
pub fn rows_from_hunks(hunks: &[Hunk]) -> (Vec<Row>, Vec<usize>) {
    let mut rows = Vec::new();
    let mut diffs = Vec::new();
    for h in hunks {
        if h.kind != HunkKind::Equal {
            diffs.push(rows.len());
        }
        match h.kind {
            HunkKind::Equal => {
                for (a, b) in h.a.clone().zip(h.b.clone()) {
                    rows.push(Row { l: Some(a), r: Some(b), kind: HunkKind::Equal });
                }
            }
            HunkKind::Deleted => {
                for a in h.a.clone() {
                    rows.push(Row { l: Some(a), r: None, kind: HunkKind::Deleted });
                }
            }
            HunkKind::Added => {
                for b in h.b.clone() {
                    rows.push(Row { l: None, r: Some(b), kind: HunkKind::Added });
                }
            }
            HunkKind::Modified => {
                let n = h.a.len().max(h.b.len());
                for k in 0..n {
                    let l = (k < h.a.len()).then(|| h.a.start + k);
                    let r = (k < h.b.len()).then(|| h.b.start + k);
                    rows.push(Row { l, r, kind: HunkKind::Modified });
                }
            }
        }
    }
    (rows, diffs)
}

const MENU_TAB_BASE: u32 = 9000;
const MENU_FILE: u32 = 8990;
const MENU_TWO_FILES: u32 = 8991;
const MENU_TWO_SELECTIONS: u32 = 8992;

impl App {
    /// Ctrl+D: choose what to compare.
    pub fn compare_prompt(&mut self) {
        let cur = self.docs.active();
        let mut labels = Vec::new();
        let mut targets = Vec::new();
        for (i, d) in self.docs.iter().enumerate() {
            if i != cur {
                labels.push(format!("Compare with {}", d.title()));
                targets.push(i);
            }
        }
        let menu = crate::ui::menu::build_list_popup(&labels, MENU_TAB_BASE);
        unsafe {
            use crate::platform::wide;
            use windows::Win32::UI::WindowsAndMessaging::*;
            use windows::core::PCWSTR;
            if !labels.is_empty() {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            }
            let w = wide("Compare with File...");
            let _ = AppendMenuW(menu, MF_STRING, MENU_FILE as usize, PCWSTR(w.as_ptr()));
            let w = wide("Compare Two Files...");
            let _ = AppendMenuW(menu, MF_STRING, MENU_TWO_FILES as usize, PCWSTR(w.as_ptr()));
            let sels = self.doc().editor.selections().iter().filter(|s| !s.is_empty()).count();
            if sels == 2 {
                let w = wide("Compare the Two Selections");
                let _ = AppendMenuW(menu, MF_STRING, MENU_TWO_SELECTIONS as usize, PCWSTR(w.as_ptr()));
            }
        }
        let (x, y) = self.popup_point();
        let id = platform::track_popup(self.hwnd, menu, x, y);
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyMenu(menu);
        }
        match id {
            0 => {}
            MENU_FILE => {
                let files = platform::open_files_dialog(self.hwnd, None);
                if let Some(f) = files.first() {
                    let l = self.side_for_doc(cur, true);
                    match side_for_file(f) {
                        Ok(r) => self.start_compare(l, r),
                        Err(e) => platform::error_box(self.hwnd, &e),
                    }
                }
            }
            MENU_TWO_FILES => {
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
            MENU_TWO_SELECTIONS => {
                let d = self.doc();
                let s: Vec<_> = d.editor.selections().iter().filter(|s| !s.is_empty()).copied().collect();
                let side = |k: usize| Side {
                    title: format!("{} (selection {})", d.title(), k + 1),
                    doc: Some(d.id),
                    range: Some(s[k].range()),
                    path: d.path.clone(),
                    text: d.editor.rope.slice(s[k].range()).to_string(),
                };
                let (l, r) = (side(0), side(1));
                self.start_compare(l, r);
            }
            id if id >= MENU_TAB_BASE => {
                let Some(&other) = targets.get((id - MENU_TAB_BASE) as usize) else { return };
                self.ensure_loaded(other);
                // Selections in both tabs compare the selections.
                let both_sel = self.docs.as_slice()[cur].editor.has_selection() && self.docs.as_slice()[other].editor.has_selection();
                let l = self.side_for_doc(cur, !both_sel);
                let r = self.side_for_doc(other, !both_sel);
                self.start_compare(l, r);
            }
            _ => {}
        }
    }

    fn side_for_doc(&self, i: usize, whole: bool) -> Side {
        let d = &self.docs.as_slice()[i];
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
        super::work::spawn(self, move || super::work::diff_job(l, r, o, g));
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
            let d = app.docs.iter().find(|d| Some(d.id) == doc)?;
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
        ((self.geom.content.h() - 30.0) / self.fonts.m.line_h).max(1.0) as usize
    }

    pub fn compare_scroll_by(&mut self, rows: f64) {
        let Some(c) = &mut self.compare else { return };
        let max = c.rows.len().saturating_sub(1) as f64;
        c.scroll = (c.scroll + rows).clamp(0.0, max);
        self.invalidate();
    }
}

pub fn side_for_file(p: &Path) -> Result<Side, String> {
    let d = crate::encoding::read_file(p, None).map_err(|e| format!("Cannot open {}: {e}", p.display()))?;
    Ok(Side { title: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), doc: None, range: None, path: Some(p.to_path_buf()), text: d.rope.to_string() })
}
