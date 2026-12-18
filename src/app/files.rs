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
        let hwnd = self.hwnd;
        let (path, title, dir) = {
            let d = &self.ws.docs.as_slice()[idx];
            (d.path.clone(), d.title(), d.path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)))
        };
        let target = if save_as || path.is_none() {
            let suggested = if path.is_some() { title.clone() } else { format!("{title}.txt") };
            match platform::save_file_dialog(hwnd, &suggested, dir.as_deref()) {
                Some(p) => p,
                None => return false,
            }
        } else {
            path.clone().unwrap()
        };
        // Warn about characters the encoding cannot represent.
        let enc = self.ws.docs.as_slice()[idx].encoding;
        if let Some((pos, ch)) = first_unencodable(&self.ws.docs.as_slice()[idx].editor.rope, enc) {
            let line = self.ws.docs.as_slice()[idx].editor.line_of(pos) + 1;
            let a = platform::message_box(
                hwnd,
                &format!(
                    "The character '{ch}' (U+{:04X}) on line {line} cannot be saved in {}.\n\nYes: save as UTF-8 instead\nNo: save anyway (unsupported characters become '?')",
                    ch as u32,
                    enc.name()
                ),
                "Lightpad",
                Buttons::YesNoCancel,
                Icon::Warning,
            );
            match a {
                Answer::Yes => self.ws.docs.get_mut(idx).unwrap().encoding = Encoding::Utf8,
                Answer::No => {}
                _ => return false,
            }
        }
        // Warn before overwriting a file that changed on disk.
        if !save_as && path.as_deref() == Some(target.as_path()) {
            let d = &self.ws.docs.as_slice()[idx];
            if d.disk_state() == DiskState::Modified {
                let a = platform::message_box(
                    hwnd,
                    &format!("{} has been changed by another program since it was opened.\n\nOverwrite it?", target.display()),
                    "Lightpad",
                    Buttons::YesNo,
                    Icon::Warning,
                );
                if a != Answer::Yes {
                    return false;
                }
            }
        }
        let r = self.ws.docs.get_mut(idx).unwrap().save_to(&target);
        match r {
            Err(e) => {
                platform::error_box(hwnd, &format!("Cannot save {}:\n{e}", target.display()));
                false
            }
            Ok(()) => {
                let d = &self.ws.docs.as_slice()[idx];
                let id = d.id;
                if d.has_recovery {
                    self.ws.docs.get_mut(idx).unwrap().has_recovery = false;
                    self.persist.send(PersistMsg::Remove { doc: id });
                }
                if self.ws.docs.as_slice()[idx].language.is_none() {
                    self.ensure_highlighter(idx);
                }
                let is_settings = canonical_key(&target) == canonical_key(&self.settings_path);
                self.set_status(format!("Saved {}", target.display()));
                self.update_title();
                self.schedule_checkpoint();
                if is_settings {
                    let loaded = Settings::load(&self.settings_path);
                    // Unknown keys are ignored; say so where keyboard users see it too.
                    let text = self.ws.docs.as_slice()[idx].editor.rope.to_string();
                    let unknown: Vec<String> = crate::config::unknown_keys(&text).into_iter().map(|k| format!("\"{}\"", k.2)).collect();
                    if !unknown.is_empty() {
                        self.set_status(format!("Saved {}. Unknown settings ignored: {}", target.display(), unknown.join(", ")));
                    }
                    self.settings_errors.extend(loaded.errors);
                    self.apply_settings(loaded.settings);
                    self.report_settings_errors();
                }
                true
            }
        }
    }

    /// Closes the tab at `idx`. A tab with unsaved changes asks first (Save, Don't Save,
    /// Cancel); unsaved content not saved still goes to the closed-tab history. Returns false if
    /// cancelled.
    pub fn close_tab(&mut self, idx: usize) -> bool {
        if idx >= self.ws.docs.len() {
            return false;
        }
        let dirty = self.ws.docs.as_slice()[idx].is_dirty();
        if dirty {
            let title = self.ws.docs.as_slice()[idx].title();
            let a = platform::message_box(self.hwnd, &format!("Save changes to {title}?"), "Lightpad", Buttons::YesNoCancel, Icon::Question);
            match a {
                Answer::Yes => {
                    if !self.save_doc(idx, false) {
                        return false;
                    }
                }
                Answer::No => {}
                _ => return false,
            }
        }
        self.checkpoint_doc(idx, true);
        let d = self.ws.docs.remove(idx);
        self.ws.hl.remove(&d.id);
        let empty_untitled = d.path.is_none() && d.loaded && d.editor.len_chars() == 0;
        if !empty_untitled && self.ws.closed.limit > 0 {
            let content = if d.loaded && d.is_dirty() { Some(d.editor.rope.clone()) } else { None };
            let mut meta = d.meta();
            meta.has_recovery = d.has_recovery || (d.loaded && d.is_dirty());
            let evicted = self.ws.closed.push(ClosedTab { meta, content });
            self.drop_closed(evicted);
        } else if d.has_recovery {
            self.persist.send(PersistMsg::Remove { doc: d.id });
        }
        if self.compare.as_ref().is_some_and(|c| c.involves(d.id)) {
            // Keep the comparison (it holds snapshots); refresh will skip the closed doc.
        }
        if self.ws.docs.is_empty() {
            self.new_tab();
        } else {
            let a = self.ws.docs.active();
            self.activate(a);
        }
        self.schedule_checkpoint();
        true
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
                DiskState::Modified => {
                    let q = if dirty {
                        format!("{} has been changed by another program.\n\nReload it and lose your unsaved changes?", path.display())
                    } else {
                        format!("{} has been changed by another program.\n\nReload it?", path.display())
                    };
                    if platform::message_box(self.hwnd, &q, "Lightpad", Buttons::YesNo, Icon::Question) == Answer::Yes {
                        self.reload(i, None);
                    }
                }
                DiskState::Deleted => {
                    let q = format!("{} has been deleted or moved.\n\nKeep it open in the editor?", path.display());
                    if platform::message_box(self.hwnd, &q, "Lightpad", Buttons::YesNo, Icon::Question) == Answer::Yes {
                        // Keep: the content now differs from disk, so it is kept as unsaved.
                        let d = self.ws.docs.get_mut(i).unwrap();
                        d.recovered = true;
                        self.schedule_checkpoint();
                    } else {
                        let d = self.ws.docs.get_mut(i).unwrap();
                        d.recovered = false;
                        d.saved_state = d.editor.state_id();
                        self.close_tab(i);
                        return self.check_external_changes();
                    }
                }
                DiskState::Same => {}
            }
        }
        self.update_title();
        self.invalidate();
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
