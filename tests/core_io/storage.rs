//! Storage: CRC, data folder, atomic writes, file stamps and SQLite.

use super::*;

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
