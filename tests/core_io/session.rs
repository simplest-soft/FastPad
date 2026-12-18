//! Session database: round trips, rebuilds, orphans and the persistence thread.

use super::*;

#[test]
fn session_round_trip_and_running_flag() {
    let dir = TempDir::new("sess");
    let (db, loaded) = load_session(dir.path());
    assert!(db.uses_sqlite());
    assert!(!loaded.crashed);
    assert!(!loaded.rebuilt);
    let data = SessionData {
        tabs: vec![meta(1, None), meta(2, Some("C:\\x.txt"))],
        active: 1,
        window: Some(WindowPlacement { x: 1, y: 2, w: 300, h: 400, maximized: true }),
        closed: vec![meta(3, None)],
        next_doc_id: 4,
    };
    db.save(&data).unwrap();
    drop(db);
    // Not marked clean: next start reports a crash.
    let (db, loaded) = load_session(dir.path());
    assert!(loaded.crashed);
    assert_eq!(loaded.data, data);
    db.set_running(false);
    drop(db);
    let (_db, loaded) = load_session(dir.path());
    assert!(!loaded.crashed);
}

#[test]
fn corrupted_database_is_rebuilt() {
    let dir = TempDir::new("corrupt");
    std::fs::write(dir.join("session.db"), vec![0x42u8; 8192]).unwrap();
    let (db, loaded) = load_session(dir.path());
    assert!(loaded.rebuilt);
    assert!(db.uses_sqlite());
    assert!(loaded.data.tabs.is_empty());
    db.save(&SessionData { tabs: vec![meta(1, None)], ..Default::default() }).unwrap();
    assert_eq!(db.load().tabs.len(), 1);
}

#[test]
fn orphans_are_reported() {
    let dir = TempDir::new("orph");
    let mut s = RecoveryStore::open(&dir.join("recovery")).unwrap();
    s.write_snapshot(5, &Rope::from_str("lost")).unwrap();
    s.write_snapshot(1, &Rope::from_str("known")).unwrap();
    let (db, _) = load_session(dir.path());
    db.save(&SessionData { tabs: vec![meta(1, None)], ..Default::default() }).unwrap();
    let (_db, loaded) = load_session(dir.path());
    assert_eq!(loaded.orphans, vec![5]);
}

#[test]
fn persister_writes_checkpoints_and_session() {
    let dir = TempDir::new("pers");
    let (db, _) = load_session(dir.path());
    let (tx, rx) = std::sync::mpsc::channel();
    let p = Persister::start(dir.path().to_path_buf(), db, tx, Box::new(|| {}));
    let mut ed = lightpad::editor::Editor::from_text("abc");
    ed.take_journal();
    p.send(PersistMsg::Checkpoint { doc: 1, rope: ed.rope.clone(), ops: vec![], force_snapshot: false });
    ed.set_caret(3);
    ed.insert("d");
    p.send(PersistMsg::Checkpoint { doc: 1, rope: ed.rope.clone(), ops: ed.take_journal(), force_snapshot: false });
    p.send(PersistMsg::Session(Box::new(SessionData { tabs: vec![meta(1, None)], ..Default::default() })));
    p.flush();
    let store = RecoveryStore::open(&dir.join("recovery")).unwrap();
    assert_eq!(store.load(1).unwrap().to_string(), "abcd");
    p.send(PersistMsg::Remove { doc: 1 });
    p.shutdown(true);
    assert!(store.load(1).is_none());
    let evs: Vec<PersistEvent> = rx.try_iter().collect();
    assert!(evs.iter().filter(|e| matches!(e, PersistEvent::Checkpointed { .. })).count() == 2);
    let (_db, loaded) = load_session(dir.path());
    assert!(!loaded.crashed);
    assert_eq!(loaded.data.tabs.len(), 1);
}
