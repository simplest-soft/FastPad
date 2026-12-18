//! Session: restoring tabs, checkpoints for crash recovery, persistence events, window placement.

use super::{App, TIMER_CHECKPOINT, WM_APP_PERSIST, logic};
use crate::config::RestoreMode;
use crate::document::Document;
use crate::platform::{self, Answer, Buttons, Icon};
use crate::session::{LoadedSession, PersistMsg, Persister, SessionData, SessionDb, TabMeta, WindowPlacement};
use crate::tabs::ClosedTab;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

impl App {
    /// Restores the session (called right after the first paint).
    pub fn restore_session(&mut self, loaded: LoadedSession, files: &[PathBuf]) {
        let LoadedSession { data, crashed, rebuilt, orphans } = loaded;
        self.persist.crashed_previously = crashed;
        self.ws.next_doc_id = self.ws.next_doc_id.max(data.next_doc_id).max(1);
        let all_ids = data.tabs.iter().chain(data.closed.iter()).map(|t| t.doc_id).chain(orphans.iter().copied()).max().unwrap_or(0);
        self.ws.next_doc_id = self.ws.next_doc_id.max(all_ids + 1);
        // After a crash, unsaved work is always restored.
        let restore = self.wants_session_restored(data.tabs.len()) || (crashed && data.tabs.iter().any(|t| t.dirty));
        for m in data.closed.iter().cloned() {
            self.push_closed(m);
        }
        if restore {
            for m in data.tabs.iter().cloned() {
                self.push_lazy_doc(m);
            }
        } else {
            self.decline_session(&data.tabs);
        }
        // Orphan snapshots (no session entry) are recovered as untitled tabs.
        for doc in orphans {
            self.recover_orphan(doc);
        }
        if !self.ws.docs.is_empty() {
            let a = if restore { data.active.min(self.ws.docs.len() - 1) } else { self.ws.docs.len() - 1 };
            self.ws.docs.set_active(a);
            self.ensure_loaded(a);
            self.ensure_highlighter(a);
        }
        self.open_paths(files);
        if self.ws.docs.is_empty() {
            self.new_tab();
        }
        self.report_restore(rebuilt, crashed);
        self.persist.restored = true;
        self.on_tab_changed();
    }

    /// The restore setting; Ask asks when the session has tabs.
    fn wants_session_restored(&self, tabs: usize) -> bool {
        match self.settings.restore_session {
            RestoreMode::Always => true,
            RestoreMode::Never => false,
            RestoreMode::Ask if tabs == 0 => false,
            RestoreMode::Ask => {
                let question = format!("Restore the previous session ({tabs} tabs)?");
                platform::message_box(self.hwnd, &question, "Lightpad", Buttons::YesNo, Icon::Question) == Answer::Yes
            }
        }
    }

    fn push_closed(&mut self, meta: TabMeta) {
        let evicted = self.ws.closed.push(ClosedTab { meta, content: None });
        self.drop_closed(evicted);
    }

    /// Adds a tab whose content is loaded when first shown.
    fn push_lazy_doc(&mut self, meta: TabMeta) {
        let d = self.lazy_doc(meta);
        self.ws.docs.push(d);
    }

    fn lazy_doc(&self, meta: TabMeta) -> Document {
        let mut d = Document::from_meta_lazy(meta, self.settings.default_encoding, self.settings.default_line_ending);
        self.configure(&mut d);
        d
    }

    /// Declined sessions go to the closed-tab history (untitled tabs with nothing to recover
    /// are dropped).
    fn decline_session(&mut self, tabs: &[TabMeta]) {
        for m in tabs.iter().cloned() {
            if m.path.is_some() || m.has_recovery {
                self.push_closed(m);
            } else {
                self.persist.send(PersistMsg::Remove { doc: m.doc_id });
            }
        }
    }

    /// A recovery snapshot without a session entry, as the next untitled tab.
    fn recover_orphan(&mut self, doc: u64) {
        let meta = TabMeta { doc_id: doc, untitled: 0, dirty: true, has_recovery: true, ..Default::default() };
        let mut d = Document::from_meta_lazy(meta, self.settings.default_encoding, self.settings.default_line_ending);
        let used: Vec<u32> = self.ws.docs.iter().filter(|d| d.path.is_none()).map(|d| d.untitled).collect();
        d.untitled = logic::next_untitled(&used);
        self.configure(&mut d);
        self.ws.docs.push(d);
    }

    fn report_restore(&mut self, rebuilt: bool, crashed: bool) {
        if rebuilt {
            self.set_status("The session database could not be used (damaged, or written by another version) and has been rebuilt; the old file was kept next to it.");
        } else if crashed {
            self.set_status("Lightpad did not close properly last time; your tabs were recovered.");
        }
        self.persist.restored = true;
        self.on_tab_changed();
    }

    pub fn session_data(&self) -> SessionData {
        let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let window = unsafe { GetWindowPlacement(self.hwnd, &mut wp) }.ok().map(|_| {
            let r = wp.rcNormalPosition;
            WindowPlacement { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, maximized: wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 }
        });
        SessionData {
            tabs: self.ws.docs.iter().map(|d| d.meta()).collect(),
            active: self.ws.docs.active(),
            window,
            closed: self.ws.closed.metas(),
            next_doc_id: self.ws.next_doc_id,
        }
    }

    pub fn schedule_checkpoint(&mut self) {
        if !self.persist.restored {
            return;
        }
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_CHECKPOINT, self.settings.autosave_interval_ms, None);
        }
    }

    /// Sends the document's pending changes to the persistence thread.
    pub fn checkpoint_doc(&mut self, idx: usize, force: bool) {
        if let Some(d) = self.ws.docs.get_mut(idx) {
            self.persist.checkpoint(d, force);
        }
    }

    /// Checkpoints every document and saves the session metadata.
    pub fn checkpoint_all(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CHECKPOINT);
        }
        for i in 0..self.ws.docs.len() {
            self.checkpoint_doc(i, false);
        }
        // Remember the view state of the active tab.
        let data = self.session_data();
        save_window_file(&self.data_dir, data.window);
        self.persist.send(PersistMsg::Session(Box::new(data)));
    }

    pub fn handle_persist_events(&mut self) {
        for msg in self.persist.take_errors() {
            self.set_status(msg);
        }
    }

    /// Clean shutdown: final checkpoint, session save, clear the running flag.
    pub fn shutdown(&mut self) {
        self.checkpoint_all();
        self.persist.shutdown(true);
    }
}

/// session database is opened.
pub fn save_window_file(dir: &Path, w: Option<WindowPlacement>) {
    if let Some(w) = w
        && let Ok(json) = serde_json::to_vec(&w)
    {
        let p = dir.join("window.json");
        if std::fs::read(&p).ok().as_deref() != Some(&json[..]) {
            let _ = crate::storage::atomic_write(&p, &json);
        }
    }
}

pub fn load_window_file(dir: &Path) -> Option<WindowPlacement> {
    serde_json::from_slice(&std::fs::read(dir.join("window.json")).ok()?).ok()
}

/// Starts the persistence thread for an app (posting WM_APP_PERSIST on events).
pub fn start_persister(app: &mut App, db: SessionDb) {
    let (tx, rx) = std::sync::mpsc::channel();
    let hwnd = app.hwnd.0 as isize;
    let p = Persister::start(
        app.data_dir.clone(),
        db,
        tx,
        Box::new(move || unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_PERSIST, WPARAM(0), LPARAM(0));
        }),
    );
    app.persist.attach(p, rx);
}
