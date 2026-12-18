//! File and tab commands: new, open, save, reload, reopen with an encoding, close, switch tabs.

use crate::app::App;
use crate::encoding::Encoding;
use crate::platform::{self, Answer, Buttons, Icon};
use crate::shortcuts::Command;
use std::path::Path;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

impl App {
    /// Runs a file command; commands of other areas are ignored.
    pub fn exec_file(&mut self, c: Command) {
        use Command::*;
        let active = self.ws.docs.active();
        match c {
            NewTab => {
                self.new_tab();
            }
            Open => self.open_with_dialog(),
            Save | SaveAs => {
                self.save_doc(active, c == SaveAs);
            }
            SaveAll => self.save_all(),
            Reload => self.reload_active(),
            ReopenUtf8 | ReopenUtf16Le | ReopenUtf16Be | ReopenAnsi => self.reopen_active_as(reopen_encoding(c)),
            CloseTab => {
                self.close_tab(active);
            }
            CloseOthers => self.close_other_tabs(),
            CloseAll => self.close_all_tabs(),
            ReopenClosed => self.reopen_closed(),
            Exit => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            NextTab | PrevTab => {
                let i = self.ws.docs.cycle(c == NextTab);
                self.activate(i);
            }
            CopyPath => self.copy_path(),
            OpenFolder => {
                if let Some(p) = self.doc().path.clone() {
                    platform::reveal_in_explorer(&p);
                }
            }
            _ => {}
        }
    }

    /// The Open dialog starts in the active document's folder.
    fn open_with_dialog(&mut self) {
        let dir = self.doc().path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf));
        let files = platform::open_files_dialog(self.hwnd, dir.as_deref());
        self.open_paths(&files);
    }

    /// Saves every unsaved document, stopping at the first that is cancelled or fails.
    fn save_all(&mut self) {
        for i in 0..self.ws.docs.len() {
            if self.ws.docs.as_slice()[i].is_dirty() {
                self.activate(i);
                if !self.save_doc(i, false) {
                    break;
                }
            }
        }
    }

    fn reload_active(&mut self) {
        if self.doc().path.is_some() && self.confirm_discard("Discard your unsaved changes and reload the file?") {
            self.reload(self.ws.docs.active(), None);
        }
    }

    fn reopen_active_as(&mut self, enc: Encoding) {
        if self.doc().path.is_none() {
            self.set_status("Reopen with encoding needs a saved file.");
            return;
        }
        if self.confirm_discard("Discard your unsaved changes and reopen the file?") {
            self.reload(self.ws.docs.active(), Some(enc));
        }
    }

    /// True when the active document has no unsaved changes, or the user agrees to lose them.
    fn confirm_discard(&self, question: &str) -> bool {
        !self.doc().is_dirty() || platform::message_box(self.hwnd, question, "Lightpad", Buttons::YesNo, Icon::Question) == Answer::Yes
    }

    /// Closes every tab but the active one (tabs whose closing is cancelled stay).
    fn close_other_tabs(&mut self) {
        let keep = self.doc().id;
        let mut i = 0;
        while i < self.ws.docs.len() {
            let closed = self.ws.docs.as_slice()[i].id != keep && self.close_tab(i);
            if !closed {
                i += 1;
            }
        }
    }

    /// Closes tabs until a single empty untitled one is left, or a close is cancelled.
    fn close_all_tabs(&mut self) {
        while self.ws.docs.len() > 1 || (self.ws.docs.len() == 1 && !self.is_blank_untitled()) {
            let n = self.ws.docs.len();
            if !self.close_tab(0) || (self.ws.docs.len() == n && n == 1) {
                break;
            }
        }
    }

    fn is_blank_untitled(&self) -> bool {
        self.doc().path.is_none() && self.doc().editor.len_chars() == 0
    }

    fn copy_path(&mut self) {
        if let Some(p) = self.doc().path.as_ref().map(|p| p.display().to_string()) {
            let ok = platform::clipboard_set(self.hwnd, &p);
            self.set_status(if ok { "Path copied." } else { platform::CLIPBOARD_BUSY });
        }
    }
}

fn reopen_encoding(c: Command) -> Encoding {
    match c {
        Command::ReopenUtf8 => Encoding::Utf8,
        Command::ReopenUtf16Le => Encoding::Utf16Le,
        Command::ReopenUtf16Be => Encoding::Utf16Be,
        _ => Encoding::Windows1252,
    }
}
