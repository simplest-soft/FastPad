//! Selections: setting, adding and normalizing them.

use super::{Editor, Selection};

impl Editor {
    pub fn selections(&self) -> &[Selection] {
        &self.sels
    }

    pub fn primary_index(&self) -> usize {
        self.primary
    }

    pub fn primary(&self) -> Selection {
        self.sels[self.primary]
    }

    /// Sets the selections (clamped, sorted and merged). The last one becomes primary unless
    /// `primary` is given. Seals the current undo group.
    pub fn set_selections(&mut self, sels: Vec<Selection>) {
        self.set_selections_raw(sels, true);
    }

    pub fn set_selections_with_primary(&mut self, sels: Vec<Selection>, primary: usize) {
        let p = sels.get(primary).copied();
        self.set_selections_raw(sels, true);
        if let Some(p) = p {
            let p = Selection::new(p.anchor.min(self.len_chars()), p.head.min(self.len_chars()));
            // The (possibly merged) selection that contains the requested primary.
            self.primary = self.sels.iter().position(|s| s.start() <= p.start() && p.end() <= s.end()).unwrap_or(self.primary);
        }
    }

    pub(super) fn set_selections_raw(&mut self, sels: Vec<Selection>, seal: bool) {
        let max = self.rope.len_chars();
        let mut v: Vec<Selection> =
            if sels.is_empty() { vec![Selection::caret(0)] } else { sels.into_iter().map(|s| Selection::new(s.anchor.min(max), s.head.min(max))).collect() };
        let last = *v.last().unwrap();
        v.sort_by_key(|s| (s.start(), s.end()));
        let mut merged: Vec<Selection> = Vec::with_capacity(v.len());
        for s in v {
            if let Some(m) = merged.last_mut() {
                let overlap =
                    s.start() < m.end() || (s.start() == m.end() && (s.is_empty() || m.is_empty()) && s.start() == m.start()) || (s.start() == m.start() && s.end() == m.end());
                if overlap {
                    let start = m.start().min(s.start());
                    let end = m.end().max(s.end());
                    let forward = m.head >= m.anchor;
                    *m = if forward { Selection::new(start, end) } else { Selection::new(end, start) };
                    continue;
                }
            }
            merged.push(s);
        }
        self.primary = merged.iter().position(|s| s.start() <= last.start() && last.end() <= s.end()).unwrap_or(merged.len() - 1);
        self.sels = merged;
        if seal {
            self.sealed = true;
        }
    }

    pub fn set_caret(&mut self, pos: usize) {
        self.set_selections(vec![Selection::caret(pos)]);
    }

    /// Adds a selection (multi-caret) and makes it primary.
    pub fn add_selection(&mut self, sel: Selection) {
        let mut v = self.sels.clone();
        v.push(sel);
        self.set_selections(v);
    }

    /// Breaks the current undo group so the next edit starts a new one.
    pub fn seal_undo(&mut self) {
        self.sealed = true;
    }
}
