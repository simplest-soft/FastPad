//! Saving, closing and reopening tabs, and files changed outside the editor.

use super::App;
use crate::config::Settings;
use crate::document::{DiskState, Document, canonical_key};
use crate::editor::Selection;
use crate::encoding::{Encoding, first_unencodable};
use crate::platform::{self, Answer, Buttons, Icon};
use crate::session::PersistMsg;
use crate::tabs::ClosedTab;
use std::path::{Path, PathBuf};

impl App {
    /// Saves the document at `idx`; `save_as` always asks for a path. Returns false if cancelled
    /// or failed.
    pub fn save_doc(&mut self, idx: usize, save_as: bool) -> bool {
        self.ensure_loaded(idx);
        let path = self.ws.docs.as_slice()[idx].path.clone();
        let Some(target) = self.choose_save_path(idx, save_as) else { return false };
        if !self.confirm_encoding_loss(idx) {
            return false;
        }
        let same_file = !save_as && path.as_deref() == Some(target.as_path());
        if same_file && !self.confirm_overwrite_changed(idx, &target) {
            return false;
        }
        if let Err(e) = self.ws.docs.get_mut(idx).unwrap().save_to(&target) {
            platform::error_box(self.hwnd, &format!("Cannot save {}:\n{e}", target.display()));
            return false;
        }
        self.after_save(idx, &target);
        true
    }

    /// The document's own path, or one asked for with the Save As dialog (always when
    /// `save_as`). None if cancelled.
    fn choose_save_path(&self, idx: usize, save_as: bool) -> Option<PathBuf> {
        let d = &self.ws.docs.as_slice()[idx];
        match &d.path {
            Some(p) if !save_as => Some(p.clone()),
            path => {
                let title = d.title();
                let suggested = if path.is_some() { title } else { format!("{title}.txt") };
                let dir = path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf));
                platform::save_file_dialog(self.hwnd, &suggested, dir.as_deref())
            }
        }
    }

    /// Warns about characters the encoding cannot represent: Yes switches to UTF-8, No saves
    /// anyway. False if cancelled.
    fn confirm_encoding_loss(&mut self, idx: usize) -> bool {
        let d = &self.ws.docs.as_slice()[idx];
        let enc = d.encoding;
        let Some((pos, ch)) = first_unencodable(&d.editor.rope, enc) else { return true };
        let line = d.editor.line_of(pos) + 1;
        let question = format!(
            "The character '{ch}' (U+{:04X}) on line {line} cannot be saved in {}.\n\nYes: save as UTF-8 instead\nNo: save anyway (unsupported characters become '?')",
            ch as u32,
            enc.name()
        );
        match platform::message_box(self.hwnd, &question, "Lightpad", Buttons::YesNoCancel, Icon::Warning) {
            Answer::Yes => self.ws.docs.get_mut(idx).unwrap().encoding = Encoding::Utf8,
            Answer::No => {}
            _ => return false,
        }
        true
    }

    /// Asks before overwriting a file that changed on disk. False if not confirmed.
    fn confirm_overwrite_changed(&self, idx: usize, target: &Path) -> bool {
        if self.ws.docs.as_slice()[idx].disk_state() != DiskState::Modified {
            return true;
        }
        let question = format!("{} has been changed by another program since it was opened.\n\nOverwrite it?", target.display());
        platform::message_box(self.hwnd, &question, "Lightpad", Buttons::YesNo, Icon::Warning) == Answer::Yes
    }

    /// Drops the recovery copy, reports the save, and applies the settings file when it was
    /// the one saved.
    fn after_save(&mut self, idx: usize, target: &Path) {
        let d = self.ws.docs.get_mut(idx).unwrap();
        if d.has_recovery {
            d.has_recovery = false;
            let doc = d.id;
            self.persist.send(PersistMsg::Remove { doc });
        }
        if self.ws.docs.as_slice()[idx].language.is_none() {
            self.ensure_highlighter(idx);
        }
        self.set_status(format!("Saved {}", target.display()));
        self.update_title();
        self.schedule_checkpoint();
        if canonical_key(target) == canonical_key(&self.settings_path) {
            self.reload_saved_settings(idx, target);
        }
    }

    /// Applies the settings file just saved. Unknown keys are ignored; the status bar says so
    /// where keyboard users see it too.
    fn reload_saved_settings(&mut self, idx: usize, target: &Path) {
        let loaded = Settings::load(&self.settings_path);
        let text = self.ws.docs.as_slice()[idx].editor.rope.to_string();
        let unknown: Vec<String> = crate::config::unknown_keys(&text).into_iter().map(|k| format!("\"{}\"", k.2)).collect();
        if !unknown.is_empty() {
            self.set_status(format!("Saved {}. Unknown settings ignored: {}", target.display(), unknown.join(", ")));
        }
        self.settings_errors.extend(loaded.errors);
        self.apply_settings(loaded.settings);
        self.report_settings_errors();
    }

    /// Closes the tab at `idx`. A tab with unsaved changes asks first (Save, Don't Save,
    /// Cancel); unsaved content not saved still goes to the closed-tab history. Returns false if
    /// cancelled.
    pub fn close_tab(&mut self, idx: usize) -> bool {
        if idx >= self.ws.docs.len() {
            return false;
        }
        if self.ws.docs.as_slice()[idx].is_dirty() && !self.offer_save_before_close(idx) {
            return false;
        }
        self.checkpoint_doc(idx, true);
        let d = self.ws.docs.remove(idx);
        self.ws.hl.remove(&d.id);
        // A comparison involving the document is kept (it holds snapshots); refresh skips it.
        self.remember_closed(d);
        if self.ws.docs.is_empty() {
            self.new_tab();
        } else {
            let a = self.ws.docs.active();
            self.activate(a);
        }
        self.schedule_checkpoint();
        true
    }

    /// Save, Don't Save or Cancel. False if cancelled or the save failed.
    fn offer_save_before_close(&mut self, idx: usize) -> bool {
        let title = self.ws.docs.as_slice()[idx].title();
        match platform::message_box(self.hwnd, &format!("Save changes to {title}?"), "Lightpad", Buttons::YesNoCancel, Icon::Question) {
            Answer::Yes => self.save_doc(idx, false),
            Answer::No => true,
            _ => false,
        }
    }

    /// Puts a closed document in the closed-tab history, with its unsaved content (empty
    /// untitled tabs are not kept); otherwise drops its recovery copy.
    fn remember_closed(&mut self, d: Document) {
        let empty_untitled = d.path.is_none() && d.loaded && d.editor.len_chars() == 0;
        if !empty_untitled && self.ws.closed.limit > 0 {
            let unsaved = d.loaded && d.is_dirty();
            let content = unsaved.then(|| d.editor.rope.clone());
            let mut meta = d.meta();
            meta.has_recovery = d.has_recovery || unsaved;
            let evicted = self.ws.closed.push(ClosedTab { meta, content });
            self.drop_closed(evicted);
        } else if d.has_recovery {
            self.persist.send(PersistMsg::Remove { doc: d.id });
        }
    }

    pub(super) fn drop_closed(&mut self, evicted: Vec<ClosedTab>) {
        for t in evicted.iter().filter(|t| t.meta.has_recovery) {
            self.persist.send(PersistMsg::Remove { doc: t.meta.doc_id });
        }
    }

    pub fn reopen_closed(&mut self) {
        let Some(t) = self.ws.closed.pop() else {
            self.set_status("No closed tabs to reopen.");
            return;
        };
        if let Some(p) = t.meta.path.as_ref().map(PathBuf::from)
            && t.content.is_none()
            && !t.meta.dirty
            && let Some(i) = self.find_open(&p)
        {
            self.activate(i);
            return;
        }
        let mut d = Document::from_meta_lazy(t.meta.clone(), self.settings.default_encoding, self.settings.default_line_ending);
        self.configure(&mut d);
        let at = Some(self.ws.docs.active() + 1);
        let i = self.ws.docs.insert(d, at);
        if let Some(rope) = t.content {
            let d = self.ws.docs.get_mut(i).unwrap();
            let r = d.finish_restore(Some(rope));
            if let Err(e) = r {
                self.set_status(e);
            }
            self.ensure_highlighter(i);
        }
        self.activate(i);
    }

    /// Called when the window regains focus: detects external changes and deletions.
    pub fn check_external_changes(&mut self) {
        for i in 0..self.ws.docs.len() {
            let d = &self.ws.docs.as_slice()[i];
            if !d.loaded || d.path.is_none() {
                continue;
            }
            let st = d.disk_state();
            if st == DiskState::Same || st == d.disk_notified {
                continue;
            }
            let path = d.path.clone().unwrap();
            let dirty = d.is_dirty();
            self.ws.docs.get_mut(i).unwrap().disk_notified = st;
            match st {
                DiskState::Modified => self.offer_reload(i, &path, dirty),
                DiskState::Deleted => {
                    if !self.offer_keep_deleted(i, &path) {
                        // The tab was closed: the indexes after it moved.
                        return self.check_external_changes();
                    }
                }
                DiskState::Same => {}
            }
        }
        self.update_title();
        self.invalidate();
    }

    /// Asks whether to reload a document whose file changed on disk.
    fn offer_reload(&mut self, i: usize, path: &Path, dirty: bool) {
        let question = if dirty {
            format!("{} has been changed by another program.\n\nReload it and lose your unsaved changes?", path.display())
        } else {
            format!("{} has been changed by another program.\n\nReload it?", path.display())
        };
        if platform::message_box(self.hwnd, &question, "Lightpad", Buttons::YesNo, Icon::Question) == Answer::Yes {
            self.reload(i, None);
        }
    }

    /// Asks whether to keep a document whose file was deleted. Kept, its content now differs
    /// from disk, so it is kept as unsaved; otherwise its tab is closed (and false returned).
    fn offer_keep_deleted(&mut self, i: usize, path: &Path) -> bool {
        let question = format!("{} has been deleted or moved.\n\nKeep it open in the editor?", path.display());
        let keep = platform::message_box(self.hwnd, &question, "Lightpad", Buttons::YesNo, Icon::Question) == Answer::Yes;
        let d = self.ws.docs.get_mut(i).unwrap();
        d.recovered = keep;
        if keep {
            self.schedule_checkpoint();
        } else {
            d.saved_state = d.editor.state_id();
            self.close_tab(i);
        }
        keep
    }

    pub fn reload(&mut self, idx: usize, forced: Option<Encoding>) {
        let Some(path) = self.ws.docs.get(idx).and_then(|d| d.path.clone()) else { return };
        let sels = self.ws.docs.as_slice()[idx].editor.selections().to_vec();
        let r = self.ws.docs.get_mut(idx).unwrap().load_from(&path, forced);
        match r {
            Ok(()) => {
                let d = self.ws.docs.get_mut(idx).unwrap();
                let len = d.editor.len_chars();
                d.editor.set_selections(sels.into_iter().map(|s| Selection::new(s.anchor.min(len), s.head.min(len))).collect());
                if let Some(h) = self.ws.hl.get_mut(&d.id) {
                    h.invalidate_from(0);
                }
                self.set_status(format!("Reloaded {}", path.display()));
                self.after_edit();
            }
            Err(e) => platform::error_box(self.hwnd, &format!("Cannot reload {}:\n{e}", path.display())),
        }
    }
}
