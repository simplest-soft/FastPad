//! Opening and saving edge cases, files changed or deleted by other programs, reopening closed
//! tabs, cut/paste of whole lines, and the renderer override.

use lightpad::platform::Answer;
use lightpad::shortcuts::Command;
use lightpad::testkit::{self, Prompt, TestApp};

fn messages_with(s: &str) -> usize {
    testkit::take_messages().iter().filter(|m| m.contains(s)).count()
}

#[test]
fn folders_and_locked_files_cannot_be_opened() {
    let t = TestApp::new();
    testkit::take_messages();
    let dir = t.dir.join("a folder");
    std::fs::create_dir(&dir).unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&dir)));
    assert_eq!(messages_with("is a folder"), 1);
    // A file another program holds open without sharing.
    let locked = t.dir.join("locked.txt");
    std::fs::write(&locked, "x").unwrap();
    {
        use std::os::windows::fs::OpenOptionsExt;
        let _h = std::fs::OpenOptions::new().read(true).share_mode(0).open(&locked).unwrap();
        t.with(|a| a.open_paths(std::slice::from_ref(&locked)));
    }
    assert_eq!(messages_with("Cannot open"), 1);
    assert_eq!(t.tab_count(), 1);
}

#[test]
fn saving_to_a_missing_folder_fails() {
    let t = TestApp::new();
    t.set_text("text");
    testkit::take_messages();
    testkit::expect(Prompt::Save(Some(t.dir.join("missing").join("x.txt"))));
    t.exec(Command::SaveAs);
    assert_eq!(messages_with("Cannot save"), 1);
    t.with(|a| assert!(a.doc().is_dirty()));
}

#[test]
fn saving_over_a_file_changed_by_another_program_asks_first() {
    let t = TestApp::new();
    let p = t.dir.join("shared.txt");
    std::fs::write(&p, "original").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&p)));
    t.type_text("mine ");
    std::fs::write(&p, "theirs, longer").unwrap();
    testkit::expect(Prompt::Message(Answer::No));
    t.exec(Command::Save);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "theirs, longer");
    testkit::expect(Prompt::Message(Answer::Yes));
    t.exec(Command::Save);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "mine original");
}

#[test]
fn external_changes_to_modified_and_deleted_files() {
    let t = TestApp::new();
    let p = t.dir.join("ext.txt");
    std::fs::write(&p, "one").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&p)));
    // Changed on disk while also changed here: the question mentions the unsaved changes.
    t.type_text("x");
    std::fs::write(&p, "changed on disk").unwrap();
    testkit::take_messages();
    testkit::expect(Prompt::Message(Answer::No));
    t.with(|a| a.check_external_changes());
    assert_eq!(messages_with("lose your unsaved changes"), 1);
    assert_eq!(t.text(), "xone");
    // Deleted, and the user does not keep it: the tab closes.
    std::fs::remove_file(&p).unwrap();
    testkit::expect(Prompt::Message(Answer::No));
    t.with(|a| a.check_external_changes());
    assert!(!t.titles().iter().any(|x| x.contains("ext.txt")), "{:?}", t.titles());
}

#[test]
fn reopening_closed_tabs() {
    let t = TestApp::new();
    t.exec(Command::ReopenClosed);
    assert_eq!(t.with(|a| a.status_msg.clone()), "No closed tabs to reopen.");
    let p = t.dir.join("r.txt");
    std::fs::write(&p, "r").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&p)));
    t.exec(Command::CloseTab);
    // Opened again before reopening: the open tab is activated instead of a second copy.
    t.with(|a| a.open_paths(std::slice::from_ref(&p)));
    t.with(|a| a.new_tab());
    let n = t.tab_count();
    t.exec(Command::ReopenClosed);
    assert_eq!(t.tab_count(), n);
    assert!(t.titles()[t.with(|a| a.ws.docs.active())].contains("r.txt"));
}

/// Restores the clipboard text a test replaced.
struct ClipboardGuard(Option<String>, windows::Win32::Foundation::HWND);
impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        if let Some(s) = &self.0 {
            lightpad::platform::clipboard_set(self.1, s);
        }
    }
}

#[test]
fn cut_without_a_selection_takes_the_line_and_empty_paste_does_nothing() {
    let t = TestApp::new();
    let _guard = ClipboardGuard(lightpad::platform::clipboard_get(t.hwnd), t.hwnd);
    t.set_text("first\nsecond\n");
    t.set_caret(2);
    t.exec(Command::Cut);
    assert_eq!(t.text(), "second\n");
    assert_eq!(lightpad::platform::clipboard_get(t.hwnd).as_deref(), Some("first\n"));
    lightpad::platform::clipboard_set(t.hwnd, "");
    t.exec(Command::Paste);
    assert_eq!(t.text(), "second\n");
}

#[test]
fn renderer_environment_override() {
    // SAFETY: the UI tests run on one thread (--test-threads=1); nothing else reads it meanwhile.
    unsafe { std::env::set_var("LIGHTPAD_RENDERER", "gdi") };
    let t = TestApp::with_settings(Some(r#"{"renderer": "direct2d"}"#));
    assert!(!t.with(|a| a.surface.is_d2d()));
    drop(t);
    unsafe { std::env::set_var("LIGHTPAD_RENDERER", "D2D") };
    let t = TestApp::new();
    assert!(t.with(|a| a.surface.is_d2d()));
    t.render();
    drop(t);
    unsafe { std::env::remove_var("LIGHTPAD_RENDERER") };
}
