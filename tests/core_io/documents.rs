//! Documents and tabs: open, save, lazy restore, canonical keys, tab order and closed history.

use super::*;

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
