//! The open documents without the window: tabs, their highlighters, document ids and the
//! history of closed tabs. Settings and the screen are the App's business.

use crate::app::logic;
use crate::document::{Document, canonical_key};
use crate::syntax::{Highlighter, Lang};
use crate::tabs::{ClosedHistory, Tabs};
use std::collections::HashMap;
use std::path::Path;

pub struct Workspace {
    pub docs: Tabs<Document>,
    /// Highlighters by document id (loaded documents only).
    pub hl: HashMap<u64, Highlighter>,
    pub next_doc_id: u64,
    pub closed: ClosedHistory,
}

impl Workspace {
    /// An empty workspace remembering up to `closed_limit` closed tabs.
    pub fn new(closed_limit: usize) -> Workspace {
        Workspace { docs: Tabs::new(), hl: HashMap::new(), next_doc_id: 1, closed: ClosedHistory::new(closed_limit) }
    }

    pub fn new_doc_id(&mut self) -> u64 {
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        id
    }

    /// The number of the next untitled tab ("Untitled n"): the lowest one not in use.
    pub fn next_untitled(&self) -> u32 {
        let used: Vec<u32> = self.docs.iter().filter(|d| d.path.is_none()).map(|d| d.untitled).collect();
        logic::next_untitled(&used)
    }

    /// Language of a document: the locked choice, else detected from name and content.
    pub fn doc_lang(&self, idx: usize) -> Lang {
        let d = &self.docs.as_slice()[idx];
        if let Some(l) = d.language.as_deref().and_then(Lang::from_id) {
            return l;
        }
        let name = d.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let head: String = d.editor.rope.slice(..d.editor.len_chars().min(4096)).to_string();
        Lang::detect(name.as_deref(), &head)
    }

    /// Language of the active document's highlighter.
    pub fn current_lang(&self) -> Lang {
        self.docs.get(self.docs.active()).and_then(|d| self.hl.get(&d.id)).map(|h| h.lang).unwrap_or(Lang::Plain)
    }

    /// Creates or updates the highlighter of a loaded document.
    pub fn ensure_highlighter(&mut self, idx: usize) {
        let Some(d) = self.docs.get(idx) else { return };
        if !d.loaded {
            return;
        }
        let lang = self.doc_lang(idx);
        let id = d.id;
        self.hl.entry(id).and_modify(|h| h.set_lang(lang)).or_insert_with(|| Highlighter::new(lang));
    }

    /// The tab showing `path`, if open.
    pub fn find_open(&self, path: &Path) -> Option<usize> {
        let key = canonical_key(path);
        self.docs.position(|d| d.path.as_ref().is_some_and(|p| canonical_key(p) == key))
    }

    /// Adds a document after the active tab (first tab when empty), with its highlighter.
    pub fn insert_after_active(&mut self, d: Document) -> usize {
        let at = if self.docs.is_empty() { None } else { Some(self.docs.active() + 1) };
        let i = self.docs.insert(d, at);
        self.ensure_highlighter(i);
        i
    }

    /// Adds an opened document in place of an empty, unmodified untitled active tab, else
    /// after the active tab.
    pub fn insert_opened(&mut self, d: Document) -> usize {
        let replace = self.docs.get(self.docs.active()).is_some_and(|c| c.path.is_none() && c.loaded && c.editor.len_chars() == 0 && !c.editor.can_undo());
        if !replace {
            return self.insert_after_active(d);
        }
        let a = self.docs.active();
        let old = std::mem::replace(self.docs.get_mut(a).unwrap(), d);
        self.hl.remove(&old.id);
        self.ensure_highlighter(a);
        a
    }
}
