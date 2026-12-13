//! Tab order, active tab and the closed-tab history.

use crate::session::TabMeta;
use ropey::Rope;
use std::collections::VecDeque;

/// An ordered list of tabs with an active index.
pub struct Tabs<T> {
    items: Vec<T>,
    active: usize,
}

impl<T> Default for Tabs<T> {
    fn default() -> Self {
        Tabs { items: Vec::new(), active: 0 }
    }
}

impl<T> Tabs<T> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn active(&self) -> usize {
        self.active
    }
    pub fn set_active(&mut self, i: usize) {
        if i < self.items.len() {
            self.active = i;
        }
    }
    pub fn get(&self, i: usize) -> Option<&T> {
        self.items.get(i)
    }
    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        self.items.get_mut(i)
    }
    pub fn current(&self) -> &T {
        &self.items[self.active]
    }
    pub fn current_mut(&mut self) -> &mut T {
        &mut self.items[self.active]
    }
    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.items.iter()
    }
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.items.iter_mut()
    }
    pub fn as_slice(&self) -> &[T] {
        &self.items
    }

    /// Inserts after the active tab (or at the end when `at_end`) and activates it.
    pub fn insert(&mut self, item: T, at: Option<usize>) -> usize {
        let i = at.unwrap_or(self.items.len()).min(self.items.len());
        self.items.insert(i, item);
        self.active = i;
        i
    }

    pub fn push(&mut self, item: T) -> usize {
        self.insert(item, None)
    }

    /// Removes a tab. The tab to its right becomes active (or the left one at the end).
    pub fn remove(&mut self, i: usize) -> T {
        let item = self.items.remove(i);
        if self.items.is_empty() {
            self.active = 0;
        } else if i < self.active || self.active >= self.items.len() {
            self.active = self.active.saturating_sub(1);
        }
        item
    }

    /// Moves the tab at `from` to `to`, keeping the same tab active.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.items.len() || to >= self.items.len() || from == to {
            return;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        let a = self.active;
        self.active = if a == from {
            to
        } else if from < a && to >= a {
            a - 1
        } else if from > a && to <= a {
            a + 1
        } else {
            a
        };
    }

    /// Next (or previous) tab index, wrapping around.
    pub fn cycle(&self, forward: bool) -> usize {
        let n = self.items.len().max(1);
        if forward { (self.active + 1) % n } else { (self.active + n - 1) % n }
    }

    pub fn position<P: FnMut(&T) -> bool>(&self, p: P) -> Option<usize> {
        self.items.iter().position(p)
    }
}

/// A closed tab: its metadata and, while in memory, its content.
#[derive(Clone)]
pub struct ClosedTab {
    pub meta: TabMeta,
    /// Content kept for unsaved documents (also in the recovery store).
    pub content: Option<Rope>,
}

/// Most recently closed tabs (newest last), bounded.
pub struct ClosedHistory {
    items: VecDeque<ClosedTab>,
    pub limit: usize,
}

impl ClosedHistory {
    pub fn new(limit: usize) -> Self {
        ClosedHistory { items: VecDeque::new(), limit }
    }
    /// Adds a closed tab; returns entries evicted by the limit.
    pub fn push(&mut self, t: ClosedTab) -> Vec<ClosedTab> {
        self.items.push_back(t);
        self.trim()
    }
    pub fn trim(&mut self) -> Vec<ClosedTab> {
        let mut out = Vec::new();
        while self.items.len() > self.limit {
            out.extend(self.items.pop_front());
        }
        out
    }
    pub fn pop(&mut self) -> Option<ClosedTab> {
        self.items.pop_back()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn metas(&self) -> Vec<TabMeta> {
        self.items.iter().map(|t| t.meta.clone()).collect()
    }
    pub fn clear(&mut self) -> Vec<ClosedTab> {
        self.items.drain(..).collect()
    }
}
