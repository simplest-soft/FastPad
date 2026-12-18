//! Command helpers: editor operations, clipboard, language, the settings file, the Explorer menu.

use super::App;
use crate::platform;
use crate::syntax::Lang;

impl App {
    /// Runs an editor operation on the active document as one edit.
    pub fn edit_op<F: FnOnce(&mut crate::editor::Editor)>(&mut self, f: F) {
        let v = self.doc().editor.version;
        f(&mut self.doc_mut().editor);
        if self.doc().editor.version != v {
            self.after_edit();
        } else {
            self.after_move();
        }
    }

    /// Copy (or cut) the selection, or the caret lines when nothing is selected. Cut removes
    /// the text only once it is on the clipboard.
    pub fn copy(&mut self, cut: bool) {
        let ed = &self.doc().editor;
        let whole = !ed.has_selection();
        let text = if whole { ed.caret_lines_text() } else { ed.selected_text(self.doc().line_ending.as_str()) };
        if !platform::clipboard_set(self.hwnd, &text) {
            self.set_status(platform::CLIPBOARD_BUSY);
            return;
        }
        self.copied_whole_line = whole.then_some(text);
        if cut && whole {
            self.edit_op(|e| e.delete_caret_lines());
        } else if cut {
            self.edit_op(|e| e.replace_selections(crate::editor::EditKind::Other, |_, _| String::new()));
        }
    }

    pub fn paste(&mut self) {
        let text = match platform::clipboard_read(self.hwnd) {
            Ok(Some(t)) => t,
            Ok(None) => return,
            Err(_) => {
                self.set_status(platform::CLIPBOARD_BUSY);
                return;
            }
        };
        if text.is_empty() {
            return;
        }
        let whole = self.copied_whole_line.as_deref() == Some(text.as_str());
        self.edit_op(|e| e.paste(&text, whole));
    }

    pub fn set_language(&mut self, l: Option<Lang>) {
        let i = self.ws.docs.active();
        let d = self.doc_mut();
        d.language = l.map(|l| l.id().to_string());
        d.language_locked = l.is_some();
        self.ensure_highlighter(i);
        self.preview.invalidate();
        self.view.clear();
        self.schedule_checkpoint();
        self.invalidate();
    }

    pub fn open_settings(&mut self) {
        if !self.settings_path.exists() {
            let _ = std::fs::create_dir_all(&self.data_dir);
            if let Err(e) = crate::storage::atomic_write(&self.settings_path, crate::config::default_settings_text().as_bytes()) {
                platform::error_box(self.hwnd, &format!("Cannot create {}:\n{e}", self.settings_path.display()));
                return;
            }
        }
        let p = self.settings_path.clone();
        self.open_path(&p, None);
    }

    pub fn toggle_explorer_menu(&mut self) {
        if platform::is_packaged() {
            self.set_status("The installed package already adds \"Edit with Lightpad\" to Explorer.");
            return;
        }
        let installed = platform::context_menu_installed();
        match platform::set_context_menu(!installed, &platform::exe_path()) {
            Ok(()) => self.set_status(if installed { "\"Edit with Lightpad\" removed from Explorer." } else { "\"Edit with Lightpad\" added to Explorer (Show more options)." }),
            Err(e) => platform::error_box(self.hwnd, &e),
        }
    }
}
