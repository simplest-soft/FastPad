//! UI tests: editing, find/replace, clipboard, view. Run with
//! `cargo test --release --features testkit -- --test-threads=1`.

use lightpad::editor::Selection;
use lightpad::platform::Answer;
use lightpad::shortcuts::Command;
use lightpad::testkit::{self, Prompt, TestApp};

mod column_clipboard;
mod find;
mod keys;
mod repaint;
mod view_mouse;

/// Saves and restores the user's clipboard text around a test.
struct ClipboardGuard(Option<String>, windows::Win32::Foundation::HWND);

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        if let Some(s) = &self.0 {
            lightpad::platform::clipboard_set(self.1, s);
        }
    }
}

/// Holds the clipboard open on another thread (as clipboard history or a clipboard manager
/// does) until dropped.
struct ClipboardHolder(Option<std::sync::mpsc::Sender<()>>, Option<std::thread::JoinHandle<()>>);

impl ClipboardHolder {
    fn new() -> Self {
        let (opened_tx, opened_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let h = std::thread::spawn(move || unsafe {
            use windows::Win32::System::DataExchange::*;
            OpenClipboard(None).expect("open clipboard");
            opened_tx.send(()).unwrap();
            let _ = done_rx.recv();
            let _ = CloseClipboard();
        });
        opened_rx.recv().unwrap();
        ClipboardHolder(Some(done_tx), Some(h))
    }
}

impl Drop for ClipboardHolder {
    fn drop(&mut self) {
        drop(self.0.take());
        let _ = self.1.take().unwrap().join();
    }
}
