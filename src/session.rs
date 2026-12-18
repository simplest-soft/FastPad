//! Session persistence: tab metadata in SQLite (winsqlite3), document contents in the recovery
//! store, written by a background thread fed through a channel.

use crate::editor::{JournalOp, Selection};
use crate::encoding::{Encoding, LineEnding};
use crate::recovery::RecoveryStore;
use crate::storage::sqlite::{Connection, Value};
use crate::storage::{FileStamp, atomic_write};
use ropey::Rope;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

/// Everything needed to restore one tab.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabMeta {
    pub doc_id: u64,
    pub path: Option<String>,
    /// Number of an untitled tab ("Untitled 3").
    pub untitled: u32,
    pub encoding: Option<Encoding>,
    pub line_ending: Option<LineEnding>,
    /// The content differs from the file (or the tab is untitled and not empty).
    pub dirty: bool,
    /// The recovery store holds this tab's content.
    pub has_recovery: bool,
    pub stamp: Option<FileStamp>,
    pub selections: Vec<Selection>,
    pub primary: usize,
    pub scroll_line: f64,
    pub scroll_x: f32,
    pub word_wrap: Option<bool>,
    pub language: Option<String>,
    pub preview: bool,
    /// The tab's own indentation (spaces, size), when chosen.
    pub indent: Option<(bool, usize)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub maximized: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionData {
    pub tabs: Vec<TabMeta>,
    pub active: usize,
    pub window: Option<WindowPlacement>,
    pub closed: Vec<TabMeta>,
    pub next_doc_id: u64,
}

/// What was found on startup.
#[derive(Clone, Debug, Default)]
pub struct LoadedSession {
    pub data: SessionData,
    /// The previous run did not exit cleanly.
    pub crashed: bool,
    /// The database was unreadable and has been rebuilt.
    pub rebuilt: bool,
    /// Documents found in the recovery store that no tab referenced.
    pub orphans: Vec<u64>,
}

const SCHEMA: &str = "
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS tabs(position INTEGER PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS closed(position INTEGER PRIMARY KEY, data TEXT NOT NULL);
";

/// Session storage backend: SQLite when available, a JSON file otherwise.
pub struct SessionDb {
    conn: Option<Connection>,
    json_path: PathBuf,
}

impl SessionDb {
    /// Opens (or creates) the session database in `dir`. A corrupted database is moved aside
    /// and rebuilt; `rebuilt` reports that.
    pub fn open(dir: &Path) -> (SessionDb, bool) {
        let _ = std::fs::create_dir_all(dir);
        let db_path = dir.join("session.db");
        let json_path = dir.join("session.json");
        if !crate::storage::sqlite::available() {
            return (SessionDb { conn: None, json_path }, false);
        }
        let try_open = |p: &Path| -> Result<Connection, String> {
            let c = Connection::open(p)?;
            c.execute_batch(SCHEMA)?;
            // `CREATE TABLE IF NOT EXISTS` keeps tables of another layout (a database written by
            // an older or newer build): saving into them would fail every time.
            for (table, want) in [("meta", ["key", "value"]), ("tabs", ["position", "data"]), ("closed", ["position", "data"])] {
                let cols: Vec<String> = c.query(&format!("PRAGMA table_info({table})"), &[])?.into_iter().filter_map(|r| r.get(1).map(|c| c.as_str().to_string())).collect();
                if cols != want {
                    return Err(format!("unexpected layout of table {table}"));
                }
            }
            c.query("SELECT count(*) FROM tabs", &[])?;
            let check = c.query("PRAGMA quick_check", &[])?;
            let ok = check.first().and_then(|r| r.first()).map(|c| c.as_str()) == Some("ok");
            ok.then_some(c).ok_or(String::from("integrity check failed"))
        };
        match try_open(&db_path) {
            Ok(c) => (SessionDb { conn: Some(c), json_path }, false),
            Err(_) => {
                let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                for suffix in ["", "-wal", "-shm"] {
                    let p = dir.join(format!("session.db{suffix}"));
                    if p.exists() {
                        let _ = std::fs::rename(&p, dir.join(format!("session.db{suffix}.corrupt-{stamp}")));
                        let _ = std::fs::remove_file(&p);
                    }
                }
                let conn = try_open(&db_path).ok();
                (SessionDb { conn, json_path }, true)
            }
        }
    }

    pub fn uses_sqlite(&self) -> bool {
        self.conn.is_some()
    }

    fn get_meta(&self, key: &str) -> Option<String> {
        match &self.conn {
            Some(c) => {
                c.query("SELECT value FROM meta WHERE key=?1", &[Value::Text(key)]).ok()?.into_iter().next().and_then(|r| r.into_iter().next()).map(|c| c.as_str().to_string())
            }
            None => {
                let text = std::fs::read_to_string(self.json_path.with_extension(format!("{key}.flag"))).ok()?;
                Some(text)
            }
        }
    }

    fn set_meta(&self, key: &str, value: &str) -> Result<(), String> {
        match &self.conn {
            Some(c) => Ok(c.execute("INSERT OR REPLACE INTO meta(key, value) VALUES(?1, ?2)", &[Value::Text(key), Value::Text(value)])?),
            None => write_text(&self.json_path.with_extension(format!("{key}.flag")), value),
        }
    }

    /// Marks the app as running (cleared on clean exit). Returns the previous value.
    pub fn set_running(&self, running: bool) -> bool {
        let prev = self.get_meta("running").as_deref() == Some("1");
        let _ = self.set_meta("running", if running { "1" } else { "0" });
        prev
    }

    pub fn load(&self) -> SessionData {
        match &self.conn {
            Some(c) => {
                let read = |table: &str| -> Vec<TabMeta> {
                    c.query(&format!("SELECT data FROM {table} ORDER BY position"), &[])
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|r| r.into_iter().next())
                        .filter_map(|col| serde_json::from_str(col.as_str()).ok())
                        .collect()
                };
                SessionData {
                    tabs: read("tabs"),
                    closed: read("closed"),
                    active: self.get_meta("active").and_then(|s| s.parse().ok()).unwrap_or(0),
                    window: self.get_meta("window").and_then(|s| serde_json::from_str(&s).ok()),
                    next_doc_id: self.get_meta("next_doc_id").and_then(|s| s.parse().ok()).unwrap_or(0),
                }
            }
            None => std::fs::read_to_string(&self.json_path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
        }
    }

    pub fn save(&self, s: &SessionData) -> Result<(), String> {
        match &self.conn {
            Some(c) => {
                c.execute_batch("BEGIN IMMEDIATE")?;
                let r = (|| -> Result<(), String> {
                    c.execute_batch("DELETE FROM tabs; DELETE FROM closed;")?;
                    for (table, list) in [("tabs", &s.tabs), ("closed", &s.closed)] {
                        for (i, t) in list.iter().enumerate() {
                            c.execute(&format!("INSERT INTO {table}(position, data) VALUES(?1, ?2)"), &[Value::Int(i as i64), Value::Text(&to_json(t))])?;
                        }
                    }
                    self.set_meta("active", &s.active.to_string())?;
                    self.set_meta("next_doc_id", &s.next_doc_id.to_string())?;
                    if let Some(w) = &s.window {
                        self.set_meta("window", &to_json(w))?;
                    }
                    Ok(())
                })();
                match r {
                    Ok(()) => Ok(c.execute_batch("COMMIT")?),
                    Err(e) => {
                        let _ = c.execute_batch("ROLLBACK");
                        Err(e)
                    }
                }
            }
            None => write_text(&self.json_path, &serde_json::to_string_pretty(s).unwrap_or_default()),
        }
    }
}

/// The JSON fallback's file writes.
fn write_text(path: &Path, text: &str) -> Result<(), String> {
    atomic_write(path, text.as_bytes()).map_err(|e| e.to_string())
}

/// Serializes session records (plain data: serialization cannot fail).
fn to_json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

/// Loads the session and the list of orphan recovery documents.
pub fn load_session(dir: &Path) -> (SessionDb, LoadedSession) {
    let (db, rebuilt) = SessionDb::open(dir);
    let data = db.load();
    let crashed = db.set_running(true);
    let mut orphans = Vec::new();
    if let Ok(store) = RecoveryStore::open(&dir.join("recovery")) {
        let known: std::collections::HashSet<u64> = data.tabs.iter().chain(data.closed.iter()).map(|t| t.doc_id).collect();
        orphans = store.list_docs().into_iter().filter(|d| !known.contains(d)).collect();
    }
    (db, LoadedSession { data, crashed, rebuilt, orphans })
}

/// Messages for the persistence thread.
pub enum PersistMsg {
    /// Persist the current content of a document: `ops` lead from the last checkpoint to
    /// `rope`. The thread appends them to the journal or writes a new snapshot.
    Checkpoint {
        doc: u64,
        rope: Rope,
        ops: Vec<JournalOp>,
        force_snapshot: bool,
    },
    /// The document no longer needs recovery data.
    Remove {
        doc: u64,
    },
    Session(Box<SessionData>),
    /// Reply once everything queued before has been written.
    Flush(Sender<()>),
    /// Mark a clean exit and stop.
    Shutdown {
        clean: bool,
        done: Sender<()>,
    },
}

/// Results reported back by the persistence thread.
#[derive(Debug, Clone, PartialEq)]
pub enum PersistEvent {
    Error(String),
    Checkpointed { doc: u64, micros: u64 },
}

/// Handle to the background persistence thread.
pub struct Persister {
    tx: Sender<PersistMsg>,
    handle: JoinHandle<()>,
}

impl Persister {
    /// Starts the thread. `notify` is called (on the thread) after each event, for example to
    /// post a window message.
    pub fn start(dir: PathBuf, db: SessionDb, events: Sender<PersistEvent>, notify: Box<dyn Fn() + Send>) -> Persister {
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::Builder::new().name("persist".into()).spawn(move || persist_loop(dir, db, rx, events, notify)).expect("spawn persistence thread");
        Persister { tx, handle }
    }

    pub fn send(&self, msg: PersistMsg) {
        let _ = self.tx.send(msg);
    }

    /// Blocks until everything queued so far is on disk.
    pub fn flush(&self) {
        let (tx, rx) = mpsc::channel();
        // If the thread is gone the message (and `tx`) is dropped and the wait ends at once.
        let _ = self.tx.send(PersistMsg::Flush(tx));
        let _ = rx.recv_timeout(std::time::Duration::from_secs(30));
    }

    /// Stops the thread after writing everything; `clean` clears the running flag.
    pub fn shutdown(self, clean: bool) {
        let (tx, rx) = mpsc::channel();
        let _ = self.tx.send(PersistMsg::Shutdown { clean, done: tx });
        let _ = rx.recv_timeout(std::time::Duration::from_secs(30));
        let _ = self.handle.join();
    }
}

fn persist_loop(dir: PathBuf, db: SessionDb, rx: Receiver<PersistMsg>, events: Sender<PersistEvent>, notify: Box<dyn Fn() + Send>) {
    let report = |ev: PersistEvent| {
        let _ = events.send(ev);
        notify();
    };
    let mut store = match RecoveryStore::open(&dir.join("recovery")) {
        Ok(s) => Some(s),
        Err(e) => {
            report(PersistEvent::Error(format!("Cannot open the recovery folder: {e}")));
            None
        }
    };
    while let Some(msg) = next_message(&rx, &mut store) {
        match msg {
            PersistMsg::Checkpoint { doc, rope, ops, force_snapshot } => {
                if let Some(store) = store.as_mut() {
                    report(checkpoint(store, doc, &rope, &ops, force_snapshot));
                }
            }
            PersistMsg::Remove { doc } => {
                if let Some(s) = store.as_mut() {
                    s.remove(doc);
                }
            }
            PersistMsg::Session(s) => {
                if let Err(e) = db.save(&s) {
                    report(PersistEvent::Error(format!("Cannot save the session: {e}")));
                }
            }
            PersistMsg::Flush(done) => {
                if let Some(s) = store.as_mut() {
                    s.sync();
                }
                let _ = done.send(());
            }
            PersistMsg::Shutdown { clean, done } => {
                if clean {
                    db.set_running(false);
                }
                if let Some(s) = store.as_mut() {
                    s.close_all();
                }
                let _ = done.send(());
                break;
            }
        }
    }
}

/// The next message, or None once the app is gone. With unsynced journal records, wakes up in
/// time to force them to the disk.
fn next_message(rx: &Receiver<PersistMsg>, store: &mut Option<RecoveryStore>) -> Option<PersistMsg> {
    loop {
        let Some(s) = store.as_mut().filter(|s| s.has_unsynced()) else { return rx.recv().ok() };
        match rx.recv_timeout(crate::recovery::SYNC_INTERVAL) {
            Ok(m) => return Some(m),
            Err(mpsc::RecvTimeoutError::Timeout) => s.sync(),
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// Appends the edits to the document's journal, or writes a snapshot (when asked, when the
/// journal is due for one, after more than 1 MiB of edits, or when appending fails).
fn checkpoint(store: &mut RecoveryStore, doc: u64, rope: &Rope, ops: &[JournalOp], force_snapshot: bool) -> PersistEvent {
    let t = std::time::Instant::now();
    let ops_bytes: usize = ops.iter().map(|o| o.text.len()).sum();
    let snapshot = force_snapshot || store.needs_snapshot(doc) || ops_bytes > (1 << 20);
    let r = if snapshot { store.write_snapshot(doc, rope) } else { store.append(doc, ops).or_else(|_| store.write_snapshot(doc, rope)) };
    match r {
        Ok(()) => PersistEvent::Checkpointed { doc, micros: t.elapsed().as_micros() as u64 },
        Err(e) => PersistEvent::Error(format!("Cannot write recovery data: {e}")),
    }
}
