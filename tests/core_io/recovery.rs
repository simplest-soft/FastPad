//! Recovery: snapshots, journals, torn and corrupt data, random replays.

use super::*;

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
