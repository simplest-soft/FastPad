//! The link to the persistence thread: what to send for a document's changes (journal ops, a
//! snapshot, or removing its recovery data), the events coming back, and the session state.

use crate::document::Document;
use crate::session::{PersistEvent, PersistMsg, Persister};
use std::sync::mpsc::Receiver;

#[derive(Default)]
pub struct Persistence {
    /// The persistence thread (None before the session is restored and after shutdown).
    pub persister: Option<Persister>,
    pub events: Option<Receiver<PersistEvent>>,
    /// Duration of the last checkpoint, in microseconds.
    pub last_checkpoint_us: u64,
    /// The session was restored: checkpoints may start.
    pub restored: bool,
    /// The previous run did not shut down cleanly.
    pub crashed_previously: bool,
}

impl Persistence {
    pub fn attach(&mut self, p: Persister, events: Receiver<PersistEvent>) {
        self.persister = Some(p);
        self.events = Some(events);
    }

    /// Sends a message to the persistence thread, when it runs.
    pub fn send(&self, msg: PersistMsg) {
        if let Some(p) = &self.persister {
            p.send(msg);
        }
    }

    /// Waits until the thread has written everything sent so far.
    pub fn flush(&self) {
        if let Some(p) = &self.persister {
            p.flush();
        }
    }

    /// Sends a loaded document's changes since its last checkpoint (`force`: even without
    /// changes). Documents that need no recovery data have theirs removed.
    pub fn checkpoint(&self, d: &mut Document, force: bool) {
        let Some(p) = &self.persister else { return };
        if !d.loaded {
            return;
        }
        let changed = d.editor.version != d.checkpoint_version;
        if !changed && !force {
            return;
        }
        let ops = d.editor.take_journal();
        let replaced = d.editor.take_snapshot_needed();
        d.checkpoint_version = d.editor.version;
        if d.needs_recovery() {
            let first = !d.has_recovery || replaced;
            if changed || first {
                p.send(PersistMsg::Checkpoint { doc: d.id, rope: d.editor.rope.clone(), ops, force_snapshot: first });
            }
            d.has_recovery = true;
        } else if d.has_recovery {
            p.send(PersistMsg::Remove { doc: d.id });
            d.has_recovery = false;
        }
    }

    /// Takes the events that arrived: records checkpoint timings, returns error messages.
    pub fn take_errors(&mut self) -> Vec<String> {
        let Some(rx) = &self.events else { return Vec::new() };
        let mut errors = Vec::new();
        for e in rx.try_iter() {
            match e {
                PersistEvent::Error(msg) => errors.push(msg),
                PersistEvent::Checkpointed { micros, .. } => self.last_checkpoint_us = micros,
            }
        }
        errors
    }

    /// Stops the thread after it wrote everything (`clean`: this run ended normally).
    pub fn shutdown(&mut self, clean: bool) {
        if let Some(p) = self.persister.take() {
            p.shutdown(clean);
        }
    }
}
