//! Test seams (only with the `testkit` feature): a queue of answers for every interactive
//! prompt, records of opened URLs and process launches, and a scratch registry root.
//! An unexpected prompt panics with a clear message instead of hanging the test.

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

// ------------------------------------------------------------------ TestApp driver

use crate::app::App;
use crate::shortcuts::{Command, KeyChord};
use windows::Win32::Foundation::*;

static NEXT_DIR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A fresh, empty data folder for one test (never `%APPDATA%`).
pub fn temp_data_dir() -> PathBuf {
    let n = NEXT_DIR.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let d = std::env::temp_dir().join("lightpad-tests").join(format!("{}-{n}-{t}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("create test data dir");
    d
}

/// Drives a hidden main window in-process. One per thread.
pub struct TestApp {
    pub hwnd: HWND,
    pub dir: PathBuf,
    keep_dir: bool,
    closed: bool,
    /// The clipboard text from before the test, put back when the app is dropped: commands
    /// such as Copy, Cut and Copy Path must not leave test text on the user's clipboard.
    clipboard: Option<String>,
}

impl TestApp {
    /// A new app with an empty data folder.
    pub fn new() -> TestApp {
        Self::with_settings(None)
    }

    /// A new app whose settings.json contains `settings`.
    pub fn with_settings(settings: Option<&str>) -> TestApp {
        let dir = temp_data_dir();
        if let Some(s) = settings {
            std::fs::write(dir.join("settings.json"), s).expect("write settings");
        }
        Self::open_in(dir, &[])
    }

    /// Starts an app on an existing data folder (restores its session) and opens `files`.
    pub fn open_in(dir: PathBuf, files: &[PathBuf]) -> TestApp {
        reset();
        let clipboard = crate::platform::clipboard_get(HWND::default());
        // Make sure no previous app is left on this thread.
        crate::window::APP.with(|a| a.borrow_mut().take());
        let hwnd = crate::window::create_window(dir.clone(), false).expect("create window");
        unsafe {
            let _ = SetWindowPos(hwnd, None, 0, 0, 1000, 700, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE);
        }
        crate::window::start_session(hwnd, files);
        let t = TestApp { hwnd, dir, keep_dir: false, closed: false, clipboard };
        t.with(|a| {
            let mut rc = RECT::default();
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
            }
            a.client = ((rc.right - rc.left) as f32 / a.scale, (rc.bottom - rc.top) as f32 / a.scale);
            a.focused = true;
        });
        t.pump();
        t
    }

    pub fn with<R>(&self, f: impl FnOnce(&mut App) -> R) -> R {
        crate::window::with_app(f).expect("app is busy or missing")
    }

    /// Processes pending window messages (work results, persistence events, timers due).
    pub fn pump(&self) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    /// Pumps until background work has finished (or panics after `secs`).
    pub fn wait_work(&self, secs: u64) {
        let t = std::time::Instant::now();
        loop {
            self.pump();
            if self.with(|a| a.work.running) == 0 {
                return;
            }
            if t.elapsed().as_secs() >= secs {
                panic!("background work did not finish in {secs} s");
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    pub fn exec(&self, c: Command) {
        self.with(|a| a.exec(c));
        self.pump();
    }

    /// Presses a key chord like "Ctrl+Shift+K" or "Down".
    pub fn key(&self, chord: &str) -> bool {
        let k = KeyChord::parse(chord).unwrap_or_else(|| panic!("bad chord {chord}"));
        let r = self.with(|a| a.on_key_down(k.vk, k.ctrl, k.shift, k.alt));
        self.pump();
        r
    }

    /// Types text as WM_CHAR units ('\n' presses Enter).
    pub fn type_text(&self, s: &str) {
        for c in s.chars() {
            if c == '\n' {
                self.key("Enter");
                continue;
            }
            let mut buf = [0u16; 2];
            for u in c.encode_utf16(&mut buf) {
                let u = *u;
                self.with(|a| a.on_char(u));
            }
        }
        self.pump();
    }

    pub fn text(&self) -> String {
        self.with(|a| a.doc().editor.text())
    }

    pub fn set_text(&self, s: &str) {
        self.with(|a| {
            a.doc_mut().editor.replace_all_undoable(s);
            a.doc_mut().editor.set_caret(0);
            a.after_edit();
        });
    }

    pub fn caret(&self) -> usize {
        self.with(|a| a.doc().editor.primary().head)
    }

    pub fn set_caret(&self, pos: usize) {
        self.with(|a| {
            a.doc_mut().editor.set_caret(pos);
            a.after_move();
        });
    }

    pub fn tab_count(&self) -> usize {
        self.with(|a| a.docs.len())
    }

    pub fn titles(&self) -> Vec<String> {
        self.with(|a| a.docs.iter().map(|d| d.title()).collect())
    }

    /// Renders a frame and returns the colour at pixel (x, y).
    pub fn render(&self) {
        self.with(|a| a.render());
    }

    pub fn pixel(&self, x: f32, y: f32) -> Option<crate::ui::gfx::Color> {
        self.with(|a| {
            a.render();
            a.surface.pixel((x * a.scale) as i32, (y * a.scale) as i32)
        })
    }

    /// Saves the current frame as a 32-bit BMP (for looking at the UI).
    pub fn save_frame(&self, path: &Path) {
        let (w, h, px) = self.frame_pixels();
        let mut f = Vec::with_capacity(px.len() + 54);
        let size = 54 + px.len() as u32;
        f.extend_from_slice(b"BM");
        f.extend_from_slice(&size.to_le_bytes());
        f.extend_from_slice(&[0; 4]);
        f.extend_from_slice(&54u32.to_le_bytes());
        f.extend_from_slice(&40u32.to_le_bytes());
        f.extend_from_slice(&(w as i32).to_le_bytes());
        f.extend_from_slice(&(h as i32).to_le_bytes());
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&32u16.to_le_bytes());
        f.extend_from_slice(&[0; 24]);
        f.extend_from_slice(&px);
        let _ = std::fs::write(path, f);
    }

    /// Renders a frame (GDI renderer) and returns (width, height, bottom-up BGRA pixels).
    pub fn frame_pixels(&self) -> (u32, u32, Vec<u8>) {
        self.with(|a| {
            a.render();
            let Some(mdc) = a.surface.memory_dc() else { return (0, 0, Vec::new()) };
            let (w, h) = a.surface.frame_size();
            let mut px = vec![0u8; (w * h * 4) as usize];
            unsafe {
                use windows::Win32::Graphics::Gdi::*;
                let bmp = GetCurrentObject(mdc, OBJ_BITMAP);
                let mut bi = BITMAPINFO::default();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = w as i32;
                bi.bmiHeader.biHeight = h as i32;
                bi.bmiHeader.biPlanes = 1;
                bi.bmiHeader.biBitCount = 32;
                GetDIBits(mdc, HBITMAP(bmp.0), 0, h, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
            }
            (w, h, px)
        })
    }

    /// Asserts that the current frame (built from partial row repaints) is identical to a
    /// full repaint of the same state.
    pub fn assert_frame_matches_full_repaint(&self, what: &str) {
        let (w, h, partial) = self.frame_pixels();
        self.with(|a| {
            a.row_memo = None;
            a.frame_dirty = true;
        });
        let (_, _, full) = self.frame_pixels();
        if partial != full {
            // Set LIGHTPAD_FRAME_DUMP to a folder to look at both frames.
            if let Some(dir) = std::env::var_os("LIGHTPAD_FRAME_DUMP") {
                let dir = PathBuf::from(dir);
                for (name, px) in [("partial.bmp", &partial), ("full.bmp", &full)] {
                    let mut f = Vec::with_capacity(px.len() + 54);
                    f.extend_from_slice(b"BM");
                    f.extend_from_slice(&(54 + px.len() as u32).to_le_bytes());
                    f.extend_from_slice(&[0; 4]);
                    f.extend_from_slice(&54u32.to_le_bytes());
                    f.extend_from_slice(&40u32.to_le_bytes());
                    f.extend_from_slice(&(w as i32).to_le_bytes());
                    f.extend_from_slice(&(h as i32).to_le_bytes());
                    f.extend_from_slice(&1u16.to_le_bytes());
                    f.extend_from_slice(&32u16.to_le_bytes());
                    f.extend_from_slice(&[0; 24]);
                    f.extend_from_slice(px);
                    let _ = std::fs::write(dir.join(name), f);
                }
            }
            let first = partial.iter().zip(&full).position(|(x, y)| x != y).unwrap_or(0) / 4;
            let (x, y_up) = (first as u32 % w.max(1), first as u32 / w.max(1));
            panic!("{what}: partial frame differs from a full repaint at pixel ({x}, {})", h - 1 - y_up);
        }
    }

    /// Closes the app cleanly (like the user closing the window).
    pub fn close(mut self) -> PathBuf {
        self.shutdown_clean();
        self.keep_dir = true;
        self.dir.clone()
    }

    fn shutdown_clean(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        let ok = self.with(|a| a.confirm_close());
        assert!(ok, "closing was cancelled");
        self.with(|a| a.shutdown());
        self.restore_clipboard();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
        self.pump();
        crate::window::APP.with(|a| a.borrow_mut().take());
    }

    /// Simulates a crash: everything checkpointed so far is on disk, but the app never exits
    /// cleanly (the running flag stays set).
    pub fn crash(mut self) -> PathBuf {
        self.closed = true;
        self.keep_dir = true;
        self.with(|a| {
            a.checkpoint_all();
            if let Some(p) = a.persister.take() {
                p.flush();
                p.shutdown(false);
            }
        });
        self.restore_clipboard();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
        self.pump();
        crate::window::APP.with(|a| a.borrow_mut().take());
        self.dir.clone()
    }

    /// Puts back the clipboard text from before the test. Called while the window still exists:
    /// opened without a window, the clipboard can be emptied but not set. If the window is
    /// already gone, a temporary hidden window owns the restored text.
    fn restore_clipboard(&mut self) {
        let Some(text) = self.clipboard.take() else { return };
        use windows::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                crate::platform::clipboard_set(self.hwnd, &text);
            } else if let Ok(w) = CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) {
                crate::platform::clipboard_set(w, &text);
                let _ = DestroyWindow(w);
            }
        }
    }

    /// Forces pending checkpoints to disk.
    pub fn checkpoint(&self) {
        self.with(|a| {
            a.checkpoint_all();
            if let Some(p) = &a.persister {
                p.flush();
            }
        });
        self.pump();
    }
}

impl Default for TestApp {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        if !self.closed && !std::thread::panicking() {
            self.shutdown_clean();
        } else if !self.closed {
            self.closed = true;
            crate::window::APP.with(|a| {
                if let Ok(mut b) = a.try_borrow_mut() {
                    if let Some(app) = b.as_mut()
                        && let Some(p) = app.persister.take()
                    {
                        p.shutdown(true);
                    }
                    b.take();
                }
            });
            self.restore_clipboard();
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        self.restore_clipboard();
        if !self.keep_dir {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}
