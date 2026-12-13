//! Failure paths of the session store, the persistence thread and the storage helpers.

mod common;

use common::TempDir;
use lightpad::editor::JournalOp;
use lightpad::recovery::RecoveryStore;
use lightpad::session::*;
use lightpad::storage::sqlite::Connection;
use ropey::Rope;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

fn tab(id: u64) -> TabMeta {
    TabMeta { doc_id: id, ..Default::default() }
}

/// Waits until the persistence thread has exited (it owns the events sender).
fn wait_for_exit(rx: &Receiver<PersistEvent>) -> Vec<PersistEvent> {
    let mut evs = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(e) => evs.push(e),
            Err(RecvTimeoutError::Disconnected) => return evs,
            Err(RecvTimeoutError::Timeout) => panic!("the persistence thread did not exit"),
        }
    }
}

#[test]
fn failed_save_rolls_back() {
    let dir = TempDir::new("sess-rollback");
    let (db, _) = load_session(dir.path());
    db.save(&SessionData { tabs: vec![tab(1)], ..Default::default() }).unwrap();
    let c = Connection::open(&dir.join("session.db")).unwrap();
    c.execute_batch("DROP TABLE closed").unwrap();
    assert!(db.save(&SessionData { tabs: vec![tab(1), tab(2)], ..Default::default() }).is_err());
    assert_eq!(db.load().tabs.len(), 1);
    // A row that is not JSON is skipped.
    c.execute_batch("INSERT INTO tabs(position, data) VALUES(5, 42)").unwrap();
    assert_eq!(db.load().tabs.len(), 1);
    // A save error is reported by the persistence thread.
    let (tx, rx) = std::sync::mpsc::channel();
    let p = Persister::start(dir.path().to_path_buf(), db, tx, Box::new(|| {}));
    p.send(PersistMsg::Session(Box::default()));
    p.shutdown(true);
    let evs: Vec<PersistEvent> = rx.try_iter().collect();
    assert!(evs.iter().any(|e| matches!(e, PersistEvent::Error(m) if m.starts_with("Cannot save the session"))), "{evs:?}");
}

#[test]
fn recovery_folder_that_cannot_be_opened() {
    let dir = TempDir::new("sess-norec");
    std::fs::write(dir.join("recovery"), b"not a folder").unwrap();
    let (db, loaded) = load_session(dir.path());
    assert!(loaded.orphans.is_empty());
    let (tx, rx) = std::sync::mpsc::channel();
    let p = Persister::start(dir.path().to_path_buf(), db, tx, Box::new(|| {}));
    p.send(PersistMsg::Checkpoint { doc: 1, rope: Rope::from_str("x"), ops: vec![], force_snapshot: true });
    p.send(PersistMsg::Remove { doc: 1 });
    p.flush();
    p.shutdown(true);
    let evs: Vec<PersistEvent> = rx.try_iter().collect();
    assert_eq!(evs.len(), 1, "{evs:?}");
    assert!(matches!(&evs[0], PersistEvent::Error(m) if m.starts_with("Cannot open the recovery folder")));
}

#[test]
fn checkpoint_failures_are_reported() {
    let dir = TempDir::new("sess-ckfail");
    let (db, _) = load_session(dir.path());
    // A folder where the journal file should go makes the snapshot fail.
    std::fs::create_dir_all(dir.join("recovery").join("d7.g1.jrnl")).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let p = Persister::start(dir.path().to_path_buf(), db, tx, Box::new(|| {}));
    p.send(PersistMsg::Checkpoint { doc: 7, rope: Rope::from_str("x"), ops: vec![], force_snapshot: false });
    p.shutdown(false);
    let evs: Vec<PersistEvent> = rx.try_iter().collect();
    assert!(matches!(&evs[..], [PersistEvent::Error(m)] if m.starts_with("Cannot write recovery data")), "{evs:?}");
}

#[cfg(feature = "testkit")]
#[test]
fn failed_journal_append_falls_back_to_a_snapshot() {
    let dir = TempDir::new("sess-append");
    let (db, _) = load_session(dir.path());
    let (tx, rx) = std::sync::mpsc::channel();
    let p = Persister::start(dir.path().to_path_buf(), db, tx, Box::new(|| {}));
    p.send(PersistMsg::Checkpoint { doc: 1, rope: Rope::from_str("ab"), ops: vec![], force_snapshot: false });
    p.flush();
    lightpad::testkit::fail_next_journal_append();
    let op = JournalOp { pos: 2, del: 0, text: "c".into() };
    p.send(PersistMsg::Checkpoint { doc: 1, rope: Rope::from_str("abc"), ops: vec![op], force_snapshot: false });
    p.shutdown(true);
    assert_eq!(rx.try_iter().filter(|e| matches!(e, PersistEvent::Checkpointed { .. })).count(), 2);
    assert_eq!(RecoveryStore::open(&dir.join("recovery")).unwrap().load(1).unwrap().to_string(), "abc");
}

#[test]
fn idle_sync_and_dropped_persisters() {
    let dir = TempDir::new("sess-idle");
    let (db, _) = load_session(dir.path());
    let (tx, rx) = std::sync::mpsc::channel();
    let p = Persister::start(dir.path().to_path_buf(), db, tx, Box::new(|| {}));
    let op = |pos: usize, t: &str| vec![JournalOp { pos, del: 0, text: t.into() }];
    p.send(PersistMsg::Checkpoint { doc: 1, rope: Rope::from_str("a"), ops: vec![], force_snapshot: false });
    // An appended record waits for the sync interval, then is forced to disk while idle.
    p.send(PersistMsg::Checkpoint { doc: 1, rope: Rope::from_str("ab"), ops: op(1, "b"), force_snapshot: false });
    std::thread::sleep(lightpad::recovery::SYNC_INTERVAL + Duration::from_millis(300));
    // Dropped with records still waiting: the thread writes nothing more and exits.
    p.send(PersistMsg::Checkpoint { doc: 1, rope: Rope::from_str("abc"), ops: op(2, "c"), force_snapshot: false });
    drop(p);
    assert_eq!(wait_for_exit(&rx).len(), 3);
    assert_eq!(RecoveryStore::open(&dir.join("recovery")).unwrap().load(1).unwrap().to_string(), "abc");
    // Dropped while idle.
    let (db, _) = load_session(dir.path());
    let (tx, rx) = std::sync::mpsc::channel();
    drop(Persister::start(dir.path().to_path_buf(), db, tx, Box::new(|| {})));
    assert!(wait_for_exit(&rx).is_empty());
}

/// Runs in a child process with SQLite disabled, so the JSON fallback is used.
#[test]
fn session_without_sqlite_uses_json_files() {
    if std::env::var_os("LIGHTPAD_NO_SQLITE").is_none() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["session_without_sqlite_uses_json_files", "--exact", "--test-threads=1", "--nocapture"])
            .env("LIGHTPAD_NO_SQLITE", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
        return;
    }
    assert!(!lightpad::storage::sqlite::available());
    assert!(Connection::open(std::path::Path::new("x.db")).is_err());
    let dir = TempDir::new("sess-json");
    let (db, loaded) = load_session(dir.path());
    assert!(!db.uses_sqlite());
    assert!(!loaded.crashed);
    let data = SessionData { tabs: vec![tab(1), tab(2)], active: 1, next_doc_id: 3, ..Default::default() };
    db.save(&data).unwrap();
    drop(db);
    let (db, loaded) = load_session(dir.path());
    assert!(loaded.crashed);
    assert_eq!(loaded.data, data);
    db.set_running(false);
    // Write errors come back as text.
    std::fs::remove_file(dir.join("session.json")).unwrap();
    std::fs::create_dir(dir.join("session.json")).unwrap();
    assert!(db.save(&data).is_err());
}

#[test]
fn storage_helpers() {
    use lightpad::storage::*;
    let mut c = Crc32::default();
    c.update(b"123456789");
    assert_eq!(c.finish(), 0xCBF4_3926);
    let (dir, _) = data_dir();
    assert!(dir.ends_with(APP_FOLDER) || dir.ends_with("data") || std::env::var_os(DATA_DIR_ENV).is_some());
    // Replacing a folder with a file fails cleanly.
    let t = TempDir::new("storage-dir");
    let target = t.join("folder");
    std::fs::create_dir(&target).unwrap();
    assert!(atomic_write(&target, b"x").is_err());
    assert!(target.is_dir());
}

#[test]
fn a_database_with_another_table_layout_is_set_aside_and_rebuilt() {
    if !lightpad::storage::sqlite::available() {
        return;
    }
    // As written by an earlier build: tabs keyed by a required doc_id column.
    let d = TempDir::new("old-layout");
    {
        let c = Connection::open(&d.join("session.db")).unwrap();
        c.execute_batch("CREATE TABLE tabs(doc_id INTEGER NOT NULL, position INTEGER, data TEXT); INSERT INTO tabs VALUES(1, 0, 'x');").unwrap();
    }
    let (db, rebuilt) = SessionDb::open(d.path());
    assert!(rebuilt);
    assert!(db.uses_sqlite());
    let s = SessionData { tabs: vec![tab(5)], next_doc_id: 6, ..Default::default() };
    db.save(&s).unwrap();
    assert_eq!(db.load().tabs.len(), 1);
    drop(db);
    // The old file is kept, and the new database opens without another rebuild.
    let kept = std::fs::read_dir(d.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("session.db.corrupt-")).count();
    assert!(kept >= 1);
    let (db, rebuilt) = SessionDb::open(d.path());
    assert!(!rebuilt);
    assert_eq!(db.load().tabs[0].doc_id, 5);
}
