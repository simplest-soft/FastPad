//! Test seams (only with the `testkit` feature): a queue of answers for every interactive
//! prompt, records of opened URLs and process launches, and a scratch registry root.
//! An unexpected prompt panics with a clear message instead of hanging the test.

mod app;

pub use app::{TestApp, temp_data_dir};

use crate::platform::{Answer, Buttons};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug)]
pub enum Prompt {
    /// Answer the next message box.
    Message(Answer),
    /// Files chosen in the next Open dialog (empty = cancelled).
    Open(Vec<PathBuf>),
    /// Path chosen in the next Save dialog (None = cancelled).
    Save(Option<PathBuf>),
    /// Font chosen in the next font dialog.
    Font(Option<(String, f32)>),
    /// Pick the popup-menu item with this label (without '&'); "" = dismiss.
    Popup(String),
    /// Result of the next external process.
    Process(Result<String, String>),
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Prompt>> = const { RefCell::new(VecDeque::new()) };
    static MESSAGES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static OPENED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static PROCESSES: RefCell<Vec<(String, Vec<String>, String)>> = const { RefCell::new(Vec::new()) };
    static SAVES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static REG_ROOT: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn expect(p: Prompt) {
    QUEUE.with(|q| q.borrow_mut().push_back(p));
}

pub fn pending() -> usize {
    QUEUE.with(|q| q.borrow().len())
}

/// Clears all queues and records.
pub fn reset() {
    QUEUE.with(|q| q.borrow_mut().clear());
    MESSAGES.with(|q| q.borrow_mut().clear());
    OPENED.with(|q| q.borrow_mut().clear());
    PROCESSES.with(|q| q.borrow_mut().clear());
    SAVES.with(|q| q.borrow_mut().clear());
}

/// Texts of message boxes shown so far.
pub fn messages() -> Vec<String> {
    MESSAGES.with(|m| m.borrow().clone())
}

pub fn take_messages() -> Vec<String> {
    MESSAGES.with(|m| std::mem::take(&mut *m.borrow_mut()))
}

/// URLs and paths passed to the shell.
pub fn opened() -> Vec<String> {
    OPENED.with(|m| m.borrow().clone())
}

/// (program, args, stdin) of processes run.
pub fn processes() -> Vec<(String, Vec<String>, String)> {
    PROCESSES.with(|m| m.borrow().clone())
}

/// Suggested names shown in Save dialogs.
pub fn save_suggestions() -> Vec<String> {
    SAVES.with(|m| m.borrow().clone())
}

/// Makes the next recovery journal append fail (on any thread).
pub fn fail_next_journal_append() {
    JOURNAL_FAULT.store(true, std::sync::atomic::Ordering::SeqCst);
}

static JOURNAL_FAULT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn take_journal_fault() -> bool {
    JOURNAL_FAULT.swap(false, std::sync::atomic::Ordering::SeqCst)
}

pub fn set_registry_root(root: Option<String>) {
    REG_ROOT.with(|r| *r.borrow_mut() = root);
}

pub(crate) fn registry_root() -> Option<String> {
    REG_ROOT.with(|r| r.borrow().clone())
}

fn pop(kind: &str, detail: &str) -> Prompt {
    QUEUE.with(|q| q.borrow_mut().pop_front()).unwrap_or_else(|| panic!("unexpected {kind}: {detail}"))
}

pub(crate) fn take_message(text: &str, buttons: Buttons) -> Answer {
    MESSAGES.with(|m| m.borrow_mut().push(text.to_string()));
    if buttons == Buttons::Ok && !matches!(QUEUE.with(|q| q.borrow().front().cloned()), Some(Prompt::Message(_))) {
        // Plain notifications need no queued answer.
        return Answer::Ok;
    }
    match pop("message box", text) {
        Prompt::Message(a) => a,
        other => panic!("expected {other:?} but a message box was shown: {text}"),
    }
}

pub(crate) fn take_open() -> Vec<PathBuf> {
    match pop("open dialog", "") {
        Prompt::Open(v) => v,
        other => panic!("expected {other:?} but an open dialog was shown"),
    }
}

pub(crate) fn take_save(suggested: &str) -> Option<PathBuf> {
    SAVES.with(|m| m.borrow_mut().push(suggested.to_string()));
    match pop("save dialog", suggested) {
        Prompt::Save(p) => p,
        other => panic!("expected {other:?} but a save dialog was shown for {suggested}"),
    }
}

pub(crate) fn take_font() -> Option<(String, f32)> {
    match pop("font dialog", "") {
        Prompt::Font(f) => f,
        other => panic!("expected {other:?} but a font dialog was shown"),
    }
}

/// The next queued answer is for a process (it stands in for a program that is not installed).
pub(crate) fn next_is_process() -> bool {
    matches!(QUEUE.with(|q| q.borrow().front().cloned()), Some(Prompt::Process(_)))
}

pub(crate) fn take_process(program: &Path, args: &[String], input: &str) -> Result<String, String> {
    PROCESSES.with(|m| m.borrow_mut().push((program.display().to_string(), args.to_vec(), input.to_string())));
    match pop("process", &program.display().to_string()) {
        Prompt::Process(r) => r,
        other => panic!("expected {other:?} but a process was started: {}", program.display()),
    }
}

pub(crate) fn record_open(target: &str) {
    OPENED.with(|m| m.borrow_mut().push(target.to_string()));
}

/// Labels of a menu's items (recursively) mapped to command ids.
pub fn menu_items(menu: HMENU) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    collect(menu, &mut out);
    out
}

fn collect(menu: HMENU, out: &mut Vec<(String, u32)>) {
    unsafe {
        let n = GetMenuItemCount(Some(menu));
        for i in 0..n.max(0) {
            let mut buf = [0u16; 256];
            let len = GetMenuStringW(menu, i as u32, Some(&mut buf), MF_BYPOSITION);
            let label = String::from_utf16_lossy(&buf[..len.max(0) as usize]).replace('&', "");
            let label = label.split('\t').next().unwrap_or("").to_string();
            let sub = GetSubMenu(menu, i);
            if !sub.is_invalid() {
                collect(sub, out);
            } else {
                let id = GetMenuItemID(menu, i);
                if id != u32::MAX && !label.is_empty() {
                    out.push((label, id));
                }
            }
        }
    }
}

pub(crate) fn take_popup(menu: HMENU) -> u32 {
    let items = menu_items(menu);
    let labels: Vec<&str> = items.iter().map(|(l, _)| l.as_str()).collect();
    match pop("popup menu", &format!("{labels:?}")) {
        Prompt::Popup(label) if label.is_empty() => 0,
        Prompt::Popup(label) => items.iter().find(|(l, _)| *l == label).map(|(_, id)| *id).unwrap_or_else(|| panic!("popup menu has no item {label:?}; items: {labels:?}")),
        other => panic!("expected {other:?} but a popup menu was shown: {labels:?}"),
    }
}
