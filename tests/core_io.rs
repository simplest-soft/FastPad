mod common;

use common::{Rng, TempDir};
use lightpad::document::*;
use lightpad::editor::{JournalOp, Selection};
use lightpad::encoding::*;
use lightpad::recovery::*;
use lightpad::session::*;
use lightpad::storage::*;
use lightpad::tabs::*;
use ropey::Rope;

// ---------- encoding ----------

#[test]
fn sniff_boms_and_utf16() {
    assert_eq!(sniff(b"\xEF\xBB\xBFabc"), Encoding::Utf8Bom);
    assert_eq!(sniff(b"\xFF\xFEa\0"), Encoding::Utf16LeBom);
    assert_eq!(sniff(b"\xFE\xFF\0a"), Encoding::Utf16BeBom);
    assert_eq!(sniff(b"h\0e\0l\0l\0o\0"), Encoding::Utf16Le);
    assert_eq!(sniff(b"\0h\0e\0l\0l\0o"), Encoding::Utf16Be);
    assert_eq!(sniff(b"hello"), Encoding::Utf8);
    assert_eq!(sniff(b""), Encoding::Utf8);
}

#[test]
fn round_trip_every_encoding() {
    let text = "héllo €\r\nwörld\n\rlast";
    for enc in ALL_ENCODINGS {
        let rope = Rope::from_str(text);
        let bytes = encode(&rope, enc);
        let back = decode(&bytes, enc).unwrap();
        assert_eq!(back.to_string(), text, "{enc:?}");
        if enc != Encoding::Utf16Le && enc != Encoding::Utf16Be && enc != Encoding::Windows1252 && enc != Encoding::Utf8 {
            assert_eq!(decode_auto(&bytes).encoding, enc);
        }
    }
}

#[test]
fn surrogates_across_chunks() {
    let text = "a😀b".to_string();
    let bytes = encode(&Rope::from_str(&text), Encoding::Utf16LeBom);
    let mut d = Decoder::new(Encoding::Utf16LeBom);
    let mut out = String::new();
    for (i, b) in bytes.iter().enumerate() {
        out.push_str(d.push(&[*b], i == bytes.len() - 1).unwrap());
    }
    assert_eq!(out, text);
    // Lone surrogate and odd trailing byte become U+FFFD.
    let r = decode(&[0x00, 0xD8, 0x41, 0x00, 0x42], Encoding::Utf16Le).unwrap();
    assert_eq!(r.to_string(), "\u{FFFD}A\u{FFFD}");
}

#[test]
fn utf8_split_across_chunks_and_invalid() {
    let s = "€uro";
    let b = s.as_bytes();
    let mut d = Decoder::new(Encoding::Utf8);
    let mut out = String::new();
    out.push_str(d.push(&b[..1], false).unwrap());
    out.push_str(d.push(&b[1..], true).unwrap());
    assert_eq!(out, s);
    assert!(decode(b"ab\xFFc", Encoding::Utf8).is_err());
    let auto = decode_auto(b"caf\xE9 \x80");
    assert_eq!(auto.encoding, Encoding::Windows1252);
    assert_eq!(auto.rope.to_string(), "café €");
}

#[test]
fn cp1252_is_lossless_for_all_bytes() {
    let bytes: Vec<u8> = (0..=255u8).collect();
    let r = decode(&bytes, Encoding::Windows1252).unwrap();
    assert_eq!(encode(&r, Encoding::Windows1252), bytes);
    assert_eq!(first_unencodable(&r, Encoding::Windows1252), None);
    let r = Rope::from_str("ab€c日d");
    assert_eq!(first_unencodable(&r, Encoding::Windows1252), Some((4, '日')));
    assert_eq!(first_unencodable(&r, Encoding::Utf8), None);
    assert_eq!(encode(&r, Encoding::Windows1252), b"ab\x80c?d");
}

#[test]
fn line_ending_detection_and_names() {
    assert_eq!(detect_line_ending(&Rope::from_str("a\r\nb\r\nc\n")), Some(LineEnding::CrLf));
    assert_eq!(detect_line_ending(&Rope::from_str("a\nb\n")), Some(LineEnding::Lf));
    assert_eq!(detect_line_ending(&Rope::from_str("a\rb\r")), Some(LineEnding::Cr));
    assert_eq!(detect_line_ending(&Rope::from_str("ab")), None);
    assert_eq!(LineEnding::parse("LF"), Some(LineEnding::Lf));
    assert_eq!(LineEnding::parse("crlf").unwrap().as_str(), "\r\n");
    assert_eq!(LineEnding::parse("x"), None);
    assert_eq!(Encoding::parse("utf-8"), Some(Encoding::Utf8));
    assert_eq!(Encoding::parse("UTF-8 BOM"), Some(Encoding::Utf8Bom));
    assert_eq!(Encoding::parse("ansi"), Some(Encoding::Windows1252));
    assert_eq!(Encoding::parse("nope"), None);
    for e in ALL_ENCODINGS {
        assert_eq!(Encoding::parse(e.name()), Some(e));
    }
}

#[test]
fn read_file_large_and_fallback() {
    let dir = TempDir::new("enc");
    let p = dir.join("big.txt");
    let line = "Ünïcödé line with text\r\n";
    // Over 8 MB: the rope is built on several threads.
    let text = line.repeat(400_000);
    std::fs::write(&p, &text).unwrap();
    let d = read_file(&p, None).unwrap();
    assert_eq!(d.encoding, Encoding::Utf8);
    assert_eq!(d.rope.len_bytes(), text.len());
    // Invalid byte far beyond the first chunk falls back to 1252.
    let mut bytes = text.clone().into_bytes();
    bytes.push(0xFF);
    std::fs::write(&p, &bytes).unwrap();
    let d = read_file(&p, None).unwrap();
    assert_eq!(d.encoding, Encoding::Windows1252);
    assert_eq!(encode(&d.rope, Encoding::Windows1252).len(), bytes.len());
    let d = read_file(&p, Some(Encoding::Windows1252)).unwrap();
    assert_eq!(d.encoding, Encoding::Windows1252);
    // Forcing UTF-8 on invalid bytes is an error, not a silent fallback.
    assert!(read_file(&p, Some(Encoding::Utf8)).is_err_and(|e| e.kind() == std::io::ErrorKind::InvalidData));
    // One huge line: no place to cut, so it is decoded in one piece.
    let long = "x".repeat(9 << 20);
    std::fs::write(&p, &long).unwrap();
    assert_eq!(read_file(&p, None).unwrap().rope.len_bytes(), long.len());
}

// ---------- storage ----------

#[test]
fn crc_matches_known_value() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    let mut c = Crc32::new();
    c.update(b"12345");
    c.update(b"6789");
    assert_eq!(c.finish(), 0xCBF4_3926);
}

#[test]
fn data_dir_resolution() {
    let dir = TempDir::new("dd");
    let (p, s) = resolve_data_dir(Some("X:\\env".into()), Some(dir.path()), Some("C:\\AppData".into()));
    assert_eq!((p, s), ("X:\\env".into(), DataDirSource::Environment));
    let (p, s) = resolve_data_dir(Some("".into()), Some(dir.path()), Some("C:\\AppData".into()));
    assert_eq!(s, DataDirSource::AppData);
    assert_eq!(p, std::path::PathBuf::from("C:\\AppData").join("Lightpad"));
    std::fs::write(dir.join("portable"), "").unwrap();
    let (p, s) = resolve_data_dir(None, Some(dir.path()), None);
    assert_eq!((p, s), (dir.join("data"), DataDirSource::Portable));
    std::fs::remove_file(dir.join("portable")).unwrap();
    std::fs::create_dir(dir.join("data")).unwrap();
    assert_eq!(resolve_data_dir(None, Some(dir.path()), None).1, DataDirSource::Portable);
    assert_eq!(resolve_data_dir(None, None, None).1, DataDirSource::AppData);
}

#[test]
fn atomic_write_preserves_attributes_and_survives_faults() {
    let dir = TempDir::new("aw");
    let p = dir.join("f.txt");
    atomic_write(&p, b"one").unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), b"one");
    set_file_attributes(&p, ATTR_HIDDEN);
    atomic_write(&p, b"two").unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), b"two");
    assert!(file_attributes(&p).unwrap() & ATTR_HIDDEN != 0);
    for fault in [WriteFault::WriteTemp, WriteFault::BeforeRename] {
        inject_write_fault(fault);
        assert!(atomic_write(&p, b"three").is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
    }
    let leftovers = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(leftovers, 1);
    set_file_attributes(&p, ATTR_READONLY);
    let e = atomic_write(&p, b"x").unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied);
    set_file_attributes(&p, 0);
    assert!(atomic_write(&dir.join("missing\\sub\\f.txt"), b"x").is_err());
}

#[test]
fn file_stamp_changes() {
    let dir = TempDir::new("st");
    let p = dir.join("a");
    assert!(FileStamp::of(&p).is_none());
    std::fs::write(&p, "abc").unwrap();
    let s = FileStamp::of(&p).unwrap();
    assert_eq!(s.size, 3);
}

#[test]
fn sqlite_basic_and_errors() {
    use lightpad::storage::sqlite::*;
    assert!(available());
    let dir = TempDir::new("sq");
    let c = Connection::open(&dir.join("t.db")).unwrap();
    c.execute_batch("CREATE TABLE t(a INTEGER, b TEXT, c BLOB, d)").unwrap();
    c.execute("INSERT INTO t VALUES(?1, ?2, ?3, ?4)", &[Value::Int(7), Value::Text("hé"), Value::Blob(&[1, 2]), Value::Null]).unwrap();
    let rows = c.query("SELECT a, b, c, d, 1.5 FROM t", &[]).unwrap();
    assert_eq!(rows[0][0], Col::Int(7));
    assert_eq!(rows[0][1].as_str(), "hé");
    assert_eq!(rows[0][2], Col::Blob(vec![1, 2]));
    assert_eq!(rows[0][3], Col::Null);
    // Empty text and blob values come back as null pointers from SQLite.
    let rows = c.query("SELECT '', X''", &[]).unwrap();
    assert_eq!(rows[0], vec![Col::Text(String::new()), Col::Blob(vec![])]);
    // Errors: NUL bytes, too many parameters, a constraint violation.
    assert!(Connection::open(std::path::Path::new("a\0b.db")).is_err());
    assert!(c.execute_batch("SELECT 1;\0").is_err());
    assert!(c.query("SELECT 1\0", &[]).is_err());
    assert!(c.query("SELECT ?1", &[Value::Int(1), Value::Int(2)]).is_err());
    c.execute_batch("CREATE TABLE u(x INTEGER PRIMARY KEY)").unwrap();
    c.execute("INSERT INTO u VALUES(1)", &[]).unwrap();
    let e: String = c.execute("INSERT INTO u VALUES(1)", &[]).unwrap_err().into();
    assert!(e.contains("UNIQUE"), "{e}");
    assert!(c.execute_batch("NOT SQL").is_err());
    assert!(c.query("SELECT * FROM missing", &[]).is_err());
    assert!(c.execute("INSERT INTO t VALUES(?1)", &[Value::Int(1), Value::Int(2)]).is_err());
    assert!(Connection::open(&dir.join("no\\such\\dir\\x.db")).is_err());
}

// ---------- recovery ----------

#[test]
fn snapshot_journal_replay() {
    let dir = TempDir::new("rec");
    let mut s = RecoveryStore::open(dir.path()).unwrap();
    assert!(s.needs_snapshot(1));
    s.write_snapshot(1, &Rope::from_str("hello")).unwrap();
    s.append(1, &[JournalOp { pos: 5, del: 0, text: " world".into() }]).unwrap();
    s.append(1, &[JournalOp { pos: 0, del: 1, text: "J".into() }]).unwrap();
    assert_eq!(s.load(1).unwrap().to_string(), "Jello world");
    assert!(!s.needs_snapshot(1));
    // A new store (after restart) still loads, and appends need a new snapshot.
    let mut s2 = RecoveryStore::open(dir.path()).unwrap();
    assert_eq!(s2.load(1).unwrap().to_string(), "Jello world");
    assert!(s2.append(1, &[]).is_err());
    s2.write_snapshot(1, &Rope::from_str("v2")).unwrap();
    s2.write_snapshot(1, &Rope::from_str("v3")).unwrap();
    assert_eq!(s2.load(1).unwrap().to_string(), "v3");
    // Only two generations are kept.
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, 4);
    assert_eq!(s2.list_docs(), vec![1]);
    assert!(s2.has_doc(1));
    s2.remove(1);
    assert!(s2.load(1).is_none());
    assert!(!s2.has_doc(1));
}

#[test]
fn torn_journal_and_corrupt_snapshot_fallback() {
    let dir = TempDir::new("torn");
    let mut s = RecoveryStore::open(dir.path()).unwrap();
    s.write_snapshot(2, &Rope::from_str("base")).unwrap();
    s.append(2, &[JournalOp { pos: 4, del: 0, text: "1".into() }]).unwrap();
    s.append(2, &[JournalOp { pos: 5, del: 0, text: "2".into() }]).unwrap();
    let j = dir.join("d2.g1.jrnl");
    let mut bytes = std::fs::read(&j).unwrap();
    bytes.truncate(bytes.len() - 3);
    std::fs::write(&j, &bytes).unwrap();
    assert_eq!(s.load(2).unwrap().to_string(), "base1");
    // Corrupt record checksum stops replay too.
    let n = bytes.len();
    bytes[n - 1] ^= 0xFF;
    std::fs::write(&j, &bytes).unwrap();
    assert_eq!(s.load(2).unwrap().to_string(), "base1");
    // A corrupt newest snapshot falls back to the previous generation.
    s.write_snapshot(2, &Rope::from_str("newer")).unwrap();
    let b = dir.join("d2.g2.base");
    let mut bb = std::fs::read(&b).unwrap();
    let l = bb.len();
    bb[l - 1] ^= 1;
    std::fs::write(&b, &bb).unwrap();
    assert_eq!(s.load(2).unwrap().to_string(), "base1");
    // Garbage everywhere: nothing loads.
    std::fs::write(dir.join("d2.g1.base"), b"junk").unwrap();
    assert!(s.load(2).is_none());
    std::fs::write(dir.join("unrelated.txt"), b"x").unwrap();
    assert_eq!(s.list_docs(), vec![2]);
}

#[test]
fn replay_rejects_out_of_bounds_and_wrong_base() {
    let mut r = Rope::from_str("abc");
    assert_eq!(replay(&mut r, b"garbage", 0), 0);
    let dir = TempDir::new("oob");
    let mut s = RecoveryStore::open(dir.path()).unwrap();
    s.write_snapshot(3, &Rope::from_str("abc")).unwrap();
    s.append(3, &[JournalOp { pos: 10, del: 5, text: "x".into() }]).unwrap();
    assert_eq!(s.load(3).unwrap().to_string(), "abc");
}

#[test]
fn random_journal_matches_editor() {
    let dir = TempDir::new("rj");
    let mut rng = Rng(0x1234_5678);
    let mut s = RecoveryStore::open(dir.path()).unwrap();
    let mut ed = lightpad::editor::Editor::from_text("start\n");
    s.write_snapshot(9, &ed.rope).unwrap();
    for round in 0..50 {
        for _ in 0..5 {
            let len = ed.len_chars() as u64;
            let a = rng.below(len + 1) as usize;
            let b = (a + rng.below(4) as usize).min(len as usize);
            ed.set_selections(vec![Selection::new(a, b)]);
            match rng.below(4) {
                0 => ed.backspace(),
                1 => ed.insert("é\r\n"),
                2 => {
                    ed.undo();
                }
                _ => ed.insert("xy"),
            }
        }
        s.append(9, &ed.take_journal()).unwrap();
        if round % 17 == 0 {
            s.write_snapshot(9, &ed.rope).unwrap();
        }
        assert_eq!(s.load(9).unwrap(), ed.rope);
    }
}

// ---------- session ----------

fn meta(id: u64, path: Option<&str>) -> TabMeta {
    TabMeta { doc_id: id, path: path.map(String::from), untitled: id as u32, selections: vec![Selection::new(1, 2)], scroll_line: 3.5, ..Default::default() }
}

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

// ---------- document ----------

#[test]
fn document_open_save_dirty_and_disk_state() {
    let dir = TempDir::new("doc");
    let p = dir.join("a.txt");
    std::fs::write(&p, b"\xEF\xBB\xBFline1\nline2").unwrap();
    let mut d = Document::open(1, &p, None, LineEnding::CrLf).unwrap();
    assert_eq!(d.encoding, Encoding::Utf8Bom);
    assert_eq!(d.line_ending, LineEnding::Lf);
    assert_eq!(d.title(), "a.txt");
    assert!(!d.is_dirty());
    d.editor.set_caret(0);
    d.editor.insert("X");
    assert!(d.is_dirty());
    assert!(d.needs_recovery());
    d.save_to(&p).unwrap();
    assert!(!d.is_dirty());
    assert_eq!(std::fs::read(&p).unwrap(), b"\xEF\xBB\xBFXline1\nline2");
    assert_eq!(d.disk_state(), DiskState::Same);
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&p, b"changed!!").unwrap();
    assert_eq!(d.disk_state(), DiskState::Modified);
    std::fs::remove_file(&p).unwrap();
    assert_eq!(d.disk_state(), DiskState::Deleted);
    let mut u = Document::new_untitled(2, 3, Encoding::Utf8, LineEnding::CrLf);
    assert_eq!(u.title(), "Untitled 3");
    assert!(!u.is_dirty());
    u.editor.insert("x");
    assert!(u.is_dirty());
    assert_eq!(u.disk_state(), DiskState::Same);
    assert!(Document::open(3, &dir.join("missing.txt"), None, LineEnding::CrLf).is_err());
}

#[test]
fn lazy_restore_paths() {
    let dir = TempDir::new("lazy");
    let p = dir.join("f.txt");
    std::fs::write(&p, "file text").unwrap();
    let mut m = meta(7, Some(p.to_str().unwrap()));
    m.dirty = true;
    m.has_recovery = true;
    m.selections = vec![Selection::new(0, 4)];
    let mut d = Document::from_meta_lazy(m.clone(), Encoding::Utf8, LineEnding::CrLf);
    assert!(!d.loaded);
    assert!(d.is_dirty());
    assert_eq!(d.meta().doc_id, 7);
    d.finish_restore(Some(Rope::from_str("recovered"))).unwrap();
    assert_eq!(d.editor.text(), "recovered");
    assert!(d.is_dirty());
    assert_eq!(d.editor.selected_text(""), "reco");
    // Missing recovery for a dirty file: loads the file and reports it.
    let mut d = Document::from_meta_lazy(m.clone(), Encoding::Utf8, LineEnding::CrLf);
    assert!(d.finish_restore(None).is_err());
    assert_eq!(d.editor.text(), "file text");
    // Missing file.
    let mut m2 = meta(8, Some(dir.join("gone.txt").to_str().unwrap()));
    m2.dirty = false;
    let mut d = Document::from_meta_lazy(m2, Encoding::Utf8, LineEnding::CrLf);
    assert!(d.finish_restore(None).is_err());
    // Untitled without content.
    let mut m3 = meta(9, None);
    m3.dirty = true;
    let mut d = Document::from_meta_lazy(m3, Encoding::Utf8, LineEnding::CrLf);
    assert!(d.finish_restore(None).is_err());
    assert!(d.finish_restore(None).is_ok());
}

#[test]
fn canonical_keys_match_short_names_and_case() {
    let dir = TempDir::new("canon");
    let p = dir.join("Long File Name.txt");
    std::fs::write(&p, "x").unwrap();
    let upper = std::path::PathBuf::from(p.to_string_lossy().to_uppercase());
    assert_eq!(canonical_key(&p), canonical_key(&upper));
}

// ---------- tabs ----------

#[test]
fn tabs_insert_remove_move_cycle() {
    let mut t: Tabs<u32> = Tabs::new();
    assert!(t.is_empty());
    t.push(1);
    t.push(2);
    t.push(3);
    assert_eq!(t.active(), 2);
    t.set_active(0);
    t.move_tab(0, 2);
    assert_eq!(t.as_slice(), &[2, 3, 1]);
    assert_eq!(t.active(), 2);
    t.move_tab(1, 0);
    assert_eq!(t.as_slice(), &[3, 2, 1]);
    assert_eq!(t.active(), 2);
    t.set_active(1);
    t.move_tab(2, 0);
    assert_eq!(t.active(), 2);
    t.move_tab(0, 2);
    assert_eq!(t.active(), 1);
    assert_eq!(t.cycle(true), 2);
    assert_eq!(t.cycle(false), 0);
    t.set_active(1);
    assert_eq!(t.remove(1), 2);
    assert_eq!(t.active(), 1);
    t.remove(1);
    assert_eq!(t.active(), 0);
    t.insert(9, Some(0));
    assert_eq!(t.current(), &9);
    *t.current_mut() = 10;
    assert_eq!(t.position(|x| *x == 10), Some(0));
    t.move_tab(5, 0);
    t.set_active(99);
    assert_eq!(t.active(), 0);
    t.remove(0);
    t.remove(0);
    assert_eq!(t.len(), 0);
}

#[test]
fn closed_history_is_bounded() {
    let mut h = ClosedHistory::new(2);
    for i in 0..3 {
        let ev = h.push(ClosedTab { meta: meta(i, None), content: None });
        if i == 2 {
            assert_eq!(ev.len(), 1);
            assert_eq!(ev[0].meta.doc_id, 0);
        }
    }
    assert_eq!(h.len(), 2);
    assert_eq!(h.metas().len(), 2);
    assert_eq!(h.pop().unwrap().meta.doc_id, 2);
    assert_eq!(h.clear().len(), 1);
    assert!(h.is_empty());
}

#[test]
fn lazy_restore_notices_changes_made_while_closed() {
    let dir = TempDir::new("lazy-stamp");
    let p = dir.join("f.txt");
    std::fs::write(&p, "changed on disk").unwrap();
    let mut m = meta(10, Some(p.to_str().unwrap()));
    m.dirty = false;
    m.selections = Vec::new();
    m.stamp = Some(lightpad::storage::FileStamp { size: 1, mtime: 1 });
    let mut d = Document::from_meta_lazy(m, Encoding::Utf8, LineEnding::CrLf);
    d.finish_restore(None).unwrap();
    assert_eq!(d.editor.text(), "changed on disk");
    // The old stamp is kept, so the next disk check reports the change.
    assert_eq!(d.disk_notified, DiskState::Same);
}

#[test]
fn canonical_key_of_an_overlong_path_falls_back_to_the_text() {
    let long = format!(r"C:\{}\File.TXT", "d".repeat(1100));
    assert_eq!(canonical_key(std::path::Path::new(&long)), long.to_lowercase());
}

#[test]
fn recovery_store_rare_paths() {
    let dir = TempDir::new("rec-rare");
    let mut s = RecoveryStore::open(dir.path()).unwrap();
    s.write_snapshot(4, &Rope::from_str("base")).unwrap();
    // Journal records are forced to disk at most once per interval.
    std::thread::sleep(lightpad::recovery::SYNC_INTERVAL + std::time::Duration::from_millis(50));
    s.append(4, &[JournalOp { pos: 4, del: 0, text: "1".into() }]).unwrap();
    assert!(!s.has_unsynced());
    s.append(4, &[JournalOp { pos: 5, del: 0, text: "2".into() }]).unwrap();
    assert!(s.has_unsynced());
    s.sync();
    // A damaged checksum in the first record stops replay before it.
    let j = dir.join("d4.g1.jrnl");
    let mut bytes = std::fs::read(&j).unwrap();
    bytes[12 + 8] ^= 0xFF;
    std::fs::write(&j, &bytes).unwrap();
    assert_eq!(s.load(4).unwrap().to_string(), "base");
    // Without a journal the snapshot alone loads.
    s.close_all();
    std::fs::remove_file(&j).unwrap();
    assert_eq!(s.load(4).unwrap().to_string(), "base");
    // A snapshot with the wrong header is ignored.
    std::fs::write(dir.join("d4.g1.base"), [b'x'; 40]).unwrap();
    assert!(s.load(4).is_none());
    // Removing a document that was never stored does nothing.
    s.remove(99);
    assert_eq!(s.list_docs(), vec![4]);
    // A snapshot that cannot be written is an error (its temporary file is blocked).
    std::fs::create_dir(dir.path().join(format!(".d5.g1.base.{}.lt-tmp", std::process::id()))).unwrap();
    assert!(s.write_snapshot(5, &Rope::from_str("x")).is_err());
}

#[test]
fn typing_right_after_saving_marks_the_document_modified() {
    let d = TempDir::new("save-then-type");
    let p = d.join("a.txt");
    std::fs::write(&p, "").unwrap();
    let mut doc = Document::open(1, &p, None, LineEnding::Lf).unwrap();
    doc.editor.insert("a");
    doc.save_to(&p).unwrap();
    assert!(!doc.is_dirty());
    // Typed within the time that merges keystrokes into one undo step.
    doc.editor.insert("b");
    assert!(doc.is_dirty());
    // Undo goes back to the saved text, which is not modified.
    doc.editor.undo();
    assert!(!doc.is_dirty());
    assert_eq!(doc.editor.text(), "a");
}
