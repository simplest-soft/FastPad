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
        let a = self.ws.docs.active();
        match c {
            NewTab => {
                self.new_tab();
            }
            Open => {
                let dir = self.doc().path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf));
                let files = platform::open_files_dialog(self.hwnd, dir.as_deref());
                self.open_paths(&files);
            }
            Save => {
                self.save_doc(a, false);
            }
            SaveAs => {
                self.save_doc(a, true);
            }
            SaveAll => {
                for i in 0..self.ws.docs.len() {
                    if self.ws.docs.as_slice()[i].is_dirty() {
                        self.activate(i);
                        if !self.save_doc(i, false) {
                            break;
                        }
                    }
                }
            }
            Reload => {
                if self.doc().path.is_some() {
                    if self.doc().is_dirty()
                        && platform::message_box(self.hwnd, "Discard your unsaved changes and reload the file?", "Lightpad", Buttons::YesNo, Icon::Question) != Answer::Yes
                    {
                        return;
                    }
                    self.reload(a, None);
                }
            }
            ReopenUtf8 | ReopenUtf16Le | ReopenUtf16Be | ReopenAnsi => {
                let enc = match c {
                    ReopenUtf8 => Encoding::Utf8,
                    ReopenUtf16Le => Encoding::Utf16Le,
                    ReopenUtf16Be => Encoding::Utf16Be,
                    _ => Encoding::Windows1252,
                };
                if self.doc().path.is_none() {
                    self.set_status("Reopen with encoding needs a saved file.");
                    return;
                }
                if self.doc().is_dirty()
                    && platform::message_box(self.hwnd, "Discard your unsaved changes and reopen the file?", "Lightpad", Buttons::YesNo, Icon::Question) != Answer::Yes
                {
                    return;
                }
                self.reload(a, Some(enc));
            }
            CloseTab => {
                self.close_tab(a);
            }
            CloseOthers => {
                let keep = self.doc().id;
                let mut i = 0;
                while i < self.ws.docs.len() {
                    if self.ws.docs.as_slice()[i].id != keep {
                        if !self.close_tab(i) {
                            i += 1;
                        }
                    } else {
                        i += 1;
                    }
                }
            }
            CloseAll => {
                while self.ws.docs.len() > 1 || (self.ws.docs.len() == 1 && !(self.doc().path.is_none() && self.doc().editor.len_chars() == 0)) {
                    let n = self.ws.docs.len();
                    if !self.close_tab(0) || (self.ws.docs.len() == n && n == 1) {
                        break;
                    }
                }
            }
            ReopenClosed => self.reopen_closed(),
            Exit => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            NextTab | PrevTab => {
                let i = self.ws.docs.cycle(c == NextTab);
                self.activate(i);
            }
            CopyPath => {
                if let Some(p) = self.doc().path.as_ref().map(|p| p.display().to_string()) {
                    let ok = platform::clipboard_set(self.hwnd, &p);
                    self.set_status(if ok { "Path copied." } else { platform::CLIPBOARD_BUSY });
                }
            }
            OpenFolder => {
                if let Some(p) = self.doc().path.clone() {
                    platform::reveal_in_explorer(&p);
                }
            }
            _ => {}
        }
    }
}
