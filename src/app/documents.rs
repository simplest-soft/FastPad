//! Documents: configuring, loading, activating, opening and inserting tabs.

use super::{App, logic};
use crate::document::Document;
use crate::encoding::Encoding;
use crate::platform::{self, Answer, Buttons, Icon};
use crate::recovery::RecoveryStore;
use crate::syntax::Lang;
use std::path::{Path, PathBuf};
use windows::Win32::UI::WindowsAndMessaging::*;

impl App {
    pub(super) fn configure(&self, d: &mut Document) {
        let (spaces, size) = d.indent.unwrap_or((self.settings.insert_spaces, self.settings.tab_width));
        d.editor.tab_width = size;
        d.editor.insert_spaces = spaces;
        d.editor.auto_indent = self.settings.auto_indent;
    }

    /// Sets the active document's indentation (`None`: back to the settings). Format
    /// Document, Reindent, Tab, auto-indent and how tabs are shown follow it.
    pub fn set_indent(&mut self, choice: Option<(bool, usize)>) {
        let d = self.ws.docs.current_mut();
        d.indent = choice;
        let (spaces, size) = choice.unwrap_or((self.settings.insert_spaces, self.settings.tab_width));
        d.editor.tab_width = size;
        d.editor.insert_spaces = spaces;
        self.view.clear();
        self.row_memo = None;
        self.set_status(format!("Indentation: {} {size}{}", if spaces { "spaces," } else { "tabs, size" }, if choice.is_none() { " (from settings)" } else { "" }));
        self.schedule_checkpoint();
    }

    pub fn ensure_highlighter(&mut self, idx: usize) {
        self.ws.ensure_highlighter(idx);
    }

    pub fn doc_lang(&self, idx: usize) -> Lang {
        self.ws.doc_lang(idx)
    }

    pub fn current_lang(&self) -> Lang {
        self.ws.current_lang()
    }

    pub fn new_tab(&mut self) -> usize {
        let n = self.ws.next_untitled();
        let id = self.ws.new_doc_id();
        let mut d = Document::new_untitled(id, n, self.settings.default_encoding, self.settings.default_line_ending);
        d.word_wrap = self.settings.word_wrap;
        self.configure(&mut d);
        let i = self.ws.insert_after_active(d);
        self.on_tab_changed();
        i
    }

    /// Ensures the active document is loaded (restored tabs load lazily).
    pub fn ensure_loaded(&mut self, idx: usize) {
        let Some(d) = self.ws.docs.get(idx) else { return };
        if d.loaded {
            return;
        }
        let id = d.id;
        let has_rec = d.has_recovery;
        let rope = if has_rec { RecoveryStore::open(&self.data_dir.join("recovery")).ok().and_then(|s| s.load(id)) } else { None };
        let (tw, sp, ai) = (self.settings.tab_width, self.settings.insert_spaces, self.settings.auto_indent);
        let d = self.ws.docs.get_mut(idx).unwrap();
        let r = d.finish_restore(rope);
        let (sp, tw) = d.indent.unwrap_or((sp, tw));
        d.editor.tab_width = tw;
        d.editor.insert_spaces = sp;
        d.editor.auto_indent = ai;
        if let Err(e) = r {
            self.set_status(e);
        }
        self.ensure_highlighter(idx);
    }

    pub fn activate(&mut self, i: usize) {
        if i >= self.ws.docs.len() {
            return;
        }
        self.ws.docs.set_active(i);
        self.ensure_loaded(i);
        self.on_tab_changed();
    }

    pub fn on_tab_changed(&mut self) {
        self.goal_cols = None;
        self.find.matches_valid = false;
        self.preview.invalidate();
        self.update_title();
        self.schedule_checkpoint();
        self.invalidate();
    }

    pub fn update_title(&mut self) {
        if self.ws.docs.is_empty() {
            return;
        }
        let d = self.doc();
        let t = logic::window_title(&d.title(), d.path.as_deref(), d.is_dirty());
        let w = platform::wide(&t);
        unsafe {
            let _ = SetWindowTextW(self.hwnd, windows::core::PCWSTR(w.as_ptr()));
        }
    }

    pub fn find_open(&self, path: &Path) -> Option<usize> {
        self.ws.find_open(path)
    }

    /// Opens files (or activates them when already open). Returns how many opened.
    pub fn open_paths(&mut self, paths: &[PathBuf]) -> usize {
        let mut n = 0;
        for p in paths {
            if self.open_path(p, None) {
                n += 1;
            }
        }
        n
    }

    pub fn open_path(&mut self, path: &Path, forced: Option<Encoding>) -> bool {
        if let Some(i) = self.find_open(path) {
            self.activate(i);
            return true;
        }
        if path.is_dir() {
            platform::error_box(self.hwnd, &format!("{} is a folder.", path.display()));
            return false;
        }
        if let Ok(m) = std::fs::metadata(path) {
            let mb = m.len() / (1024 * 1024);
            if mb >= self.settings.large_file_warning_mb {
                let a = platform::message_box(
                    self.hwnd,
                    &format!("{} is {} MB. Opening it may use a lot of memory.\n\nOpen it anyway?", path.display(), mb),
                    "Lightpad",
                    Buttons::YesNo,
                    Icon::Warning,
                );
                if a != Answer::Yes {
                    return false;
                }
            }
        }
        let id = self.ws.new_doc_id();
        match Document::open(id, path, forced, self.settings.default_line_ending) {
            Ok(mut d) => {
                d.word_wrap = self.settings.word_wrap;
                let i = self.insert_opened(d);
                // A Markdown file opens with its preview. (Restored tabs keep their own state.)
                if self.doc_lang(i) == Lang::Markdown {
                    self.ws.docs.get_mut(i).unwrap().preview = true;
                    self.preview.invalidate();
                    self.schedule_checkpoint();
                    self.invalidate();
                }
                true
            }
            Err(e) => {
                platform::error_box(self.hwnd, &format!("Cannot open {}:\n{e}", path.display()));
                false
            }
        }
    }

    /// Adds an opened document after the active tab, or in place of an empty, unmodified
    /// untitled tab, and activates it.
    pub fn insert_opened(&mut self, mut d: Document) -> usize {
        self.configure(&mut d);
        let i = self.ws.insert_opened(d);
        self.on_tab_changed();
        i
    }
}
