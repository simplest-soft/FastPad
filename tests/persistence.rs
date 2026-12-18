//! The link to the persistence thread without a window: which documents send what, recovery
//! data written and removed, events, and a thread that is not running.

use lightpad::app::persistence::Persistence;
use lightpad::document::Document;
use lightpad::editor::EditKind;
use lightpad::encoding::{Encoding, LineEnding};
use lightpad::recovery::RecoveryStore;
use lightpad::session::{PersistEvent, PersistMsg, Persister, SessionDb};

fn temp_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("lightpad-persist-{}-{:?}", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn typed(text: &str) -> Document {
    let mut d = Document::new_untitled(7, 1, Encoding::Utf8, LineEnding::CrLf);
    d.editor.replace_selections(EditKind::Typing, |_, _| text.into());
    d
}

#[test]
fn without_a_thread_nothing_is_sent() {
    let mut p = Persistence::default();
    let mut d = typed("abc");
    p.checkpoint(&mut d, true);
    assert!(!d.has_recovery);
    p.send(PersistMsg::Remove { doc: 1 });
    p.flush();
    p.shutdown(true);
    assert!(p.take_errors().is_empty());
}

#[test]
fn changed_documents_get_recovery_data_and_lose_it_once_clean() {
    let dir = temp_dir();
    let (db, _) = SessionDb::open(&dir);
    let (tx, rx) = std::sync::mpsc::channel();
    let mut p = Persistence::default();
    p.attach(Persister::start(dir.clone(), db, tx, Box::new(|| {})), rx);
    let mut d = typed("unsaved");
    p.checkpoint(&mut d, false);
    assert!(d.has_recovery && d.checkpoint_version == d.editor.version);
    p.flush();
    let store = RecoveryStore::open(&dir.join("recovery")).unwrap();
    assert_eq!(store.load(7).map(|r| r.to_string()).as_deref(), Some("unsaved"));
    // No change since: nothing to do unless forced.
    p.checkpoint(&mut d, false);
    // Undone back to empty: the recovery data goes.
    d.editor.undo();
    p.checkpoint(&mut d, false);
    assert!(!d.has_recovery);
    p.flush();
    assert!(RecoveryStore::open(&dir.join("recovery")).unwrap().load(7).is_none());
    // A document waiting to load is left alone.
    let mut lazy = typed("x");
    lazy.loaded = false;
    p.checkpoint(&mut lazy, true);
    assert!(!lazy.has_recovery);
    let _ = p.take_errors();
    assert!(p.last_checkpoint_us > 0);
    p.shutdown(true);
    assert!(p.persister.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn events_record_timings_and_return_errors() {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut p = Persistence { events: Some(rx), ..Default::default() };
    tx.send(PersistEvent::Checkpointed { doc: 1, micros: 1234 }).unwrap();
    tx.send(PersistEvent::Error("disk full".into())).unwrap();
    assert_eq!(p.take_errors(), ["disk full"]);
    assert_eq!(p.last_checkpoint_us, 1234);
    assert!(p.take_errors().is_empty());
}
