//! Crash recovery store.
//!
//! Each document has generations. A generation is a checksummed `.base` snapshot plus an
//! append-only `.jrnl` journal of length-prefixed, checksummed edit records. Replay stops at the
//! first torn or corrupt record. The previous generation is kept as a fallback until the next
//! one is complete.

use crate::editor::JournalOp;
use crate::storage::{Crc32, atomic_write_with, crc32};
use ropey::Rope;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const BASE_MAGIC: &[u8; 8] = b"LTSNAP01";
const JRNL_MAGIC: &[u8; 8] = b"LTJRNL01";
/// Journals larger than this (and larger than half the base) trigger a new snapshot.
const MIN_COMPACT_BYTES: u64 = 1 << 20;

struct DocState {
    gen_: u64,
    journal: File,
    journal_bytes: u64,
    base_bytes: u64,
    /// Records written to the OS but not yet forced to the disk.
    unsynced: bool,
}

/// Journal records reach the OS cache immediately, which survives an application crash.
/// Forcing them to the disk (power loss) is throttled to once per this interval.
pub const SYNC_INTERVAL: std::time::Duration = std::time::Duration::from_millis(1000);

pub struct RecoveryStore {
    dir: PathBuf,
    docs: HashMap<u64, DocState>,
    last_sync: std::time::Instant,
}

fn base_name(doc: u64, gen_: u64) -> String {
    format!("d{doc}.g{gen_}.base")
}

fn jrnl_name(doc: u64, gen_: u64) -> String {
    format!("d{doc}.g{gen_}.jrnl")
}

/// Parses "d{doc}.g{gen}.{ext}".
fn parse_name(name: &str) -> Option<(u64, u64, &str)> {
    let rest = name.strip_prefix('d')?;
    let (doc, rest) = rest.split_once(".g")?;
    let (gen_, ext) = rest.split_once('.')?;
    Some((doc.parse().ok()?, gen_.parse().ok()?, ext))
}

impl RecoveryStore {
    pub fn open(dir: &Path) -> io::Result<RecoveryStore> {
        fs::create_dir_all(dir)?;
        Ok(RecoveryStore { dir: dir.to_path_buf(), docs: HashMap::new(), last_sync: std::time::Instant::now() })
    }

    /// Generations present on disk for every document, sorted.
    fn scan(&self) -> HashMap<u64, Vec<u64>> {
        let mut map: HashMap<u64, Vec<u64>> = HashMap::new();
        // An unreadable folder has no generations.
        for e in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some((doc, gen_, "base")) = parse_name(&name) {
                map.entry(doc).or_default().push(gen_);
            }
        }
        for v in map.values_mut() {
            v.sort_unstable();
            v.dedup();
        }
        map
    }

    /// Ids of every document with a snapshot on disk.
    pub fn list_docs(&self) -> Vec<u64> {
        let mut v: Vec<u64> = self.scan().into_keys().collect();
        v.sort_unstable();
        v
    }

    pub fn has_doc(&self, doc: u64) -> bool {
        self.docs.contains_key(&doc) || self.scan().contains_key(&doc)
    }

    /// Writes a new snapshot generation for `doc`; older generations except the previous one
    /// are removed.
    pub fn write_snapshot(&mut self, doc: u64, rope: &Rope) -> io::Result<()> {
        let latest = self.docs.get(&doc).map(|d| d.gen_).or_else(|| self.scan().get(&doc).and_then(|v| v.last().copied()));
        let gen_ = latest.map_or(1, |g| g + 1);
        let base = self.dir.join(base_name(doc, gen_));
        let len = rope.len_bytes() as u64;
        let mut crc = Crc32::new();
        for c in rope.chunks() {
            crc.update(c.as_bytes());
        }
        let crc = crc.finish();
        atomic_write_with(&base, |w| {
            w.write_all(BASE_MAGIC)?;
            w.write_all(&len.to_le_bytes())?;
            w.write_all(&crc.to_le_bytes())?;
            for c in rope.chunks() {
                w.write_all(c.as_bytes())?;
            }
            Ok(())
        })?;
        let jpath = self.dir.join(jrnl_name(doc, gen_));
        let mut j = OpenOptions::new().create(true).write(true).truncate(true).open(&jpath)?;
        j.write_all(JRNL_MAGIC)?;
        j.write_all(&crc.to_le_bytes())?;
        j.sync_data()?;
        self.docs.insert(doc, DocState { gen_, journal: j, journal_bytes: 12, base_bytes: len, unsynced: false });
        // Keep the previous generation as a fallback; delete anything older.
        let older: Vec<u64> = self.scan().remove(&doc).unwrap_or_default().into_iter().filter(|&g| g + 1 < gen_).collect();
        for g in older {
            let _ = fs::remove_file(self.dir.join(base_name(doc, g)));
            let _ = fs::remove_file(self.dir.join(jrnl_name(doc, g)));
        }
        Ok(())
    }

    /// Appends edit records to the current generation's journal. They are forced to the disk
    /// at most once per [`SYNC_INTERVAL`] (see [`RecoveryStore::sync`]).
    pub fn append(&mut self, doc: u64, ops: &[JournalOp]) -> io::Result<()> {
        let st = self.docs.get_mut(&doc).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no snapshot for document"))?;
        #[cfg(feature = "testkit")]
        if crate::testkit::take_journal_fault() {
            return Err(io::Error::other("injected journal failure"));
        }
        let mut buf = Vec::new();
        for op in ops {
            let mut payload = Vec::with_capacity(16 + op.text.len());
            payload.extend_from_slice(&(op.pos as u64).to_le_bytes());
            payload.extend_from_slice(&(op.del as u64).to_le_bytes());
            payload.extend_from_slice(op.text.as_bytes());
            buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            buf.extend_from_slice(&crc32(&payload).to_le_bytes());
            buf.extend_from_slice(&payload);
        }
        st.journal.write_all(&buf)?;
        st.journal_bytes += buf.len() as u64;
        st.unsynced = true;
        if self.last_sync.elapsed() >= SYNC_INTERVAL {
            self.sync();
        }
        Ok(())
    }

    /// Whether some journal records have not been forced to the disk yet.
    pub fn has_unsynced(&self) -> bool {
        self.docs.values().any(|d| d.unsynced)
    }

    /// Forces every journal written since the last sync to the disk.
    pub fn sync(&mut self) {
        for st in self.docs.values_mut().filter(|d| d.unsynced) {
            let _ = st.journal.sync_data();
            st.unsynced = false;
        }
        self.last_sync = std::time::Instant::now();
    }

    /// True when the journal has grown enough that a fresh snapshot is cheaper to replay.
    pub fn needs_snapshot(&self, doc: u64) -> bool {
        match self.docs.get(&doc) {
            None => true,
            Some(st) => st.journal_bytes > MIN_COMPACT_BYTES.max(st.base_bytes / 2),
        }
    }

    /// Loads a document: the newest generation that has a valid snapshot, with its journal
    /// replayed up to the first torn record.
    pub fn load(&self, doc: u64) -> Option<Rope> {
        let gens = self.scan().remove(&doc)?;
        for &g in gens.iter().rev() {
            if let Some(r) = self.load_gen(doc, g) {
                return Some(r);
            }
        }
        None
    }

    fn load_gen(&self, doc: u64, gen_: u64) -> Option<Rope> {
        let mut f = File::open(self.dir.join(base_name(doc, gen_))).ok()?;
        let mut head = [0u8; 20];
        f.read_exact(&mut head).ok()?;
        if &head[..8] != BASE_MAGIC {
            return None;
        }
        let len = u64::from_le_bytes(head[8..16].try_into().unwrap());
        let crc = u32::from_le_bytes(head[16..20].try_into().unwrap());
        let mut data = Vec::with_capacity(len as usize);
        f.take(len + 1).read_to_end(&mut data).ok()?;
        if data.len() as u64 != len || crc32(&data) != crc {
            return None;
        }
        let text = String::from_utf8(data).ok()?;
        let mut rope = Rope::from_str(&text);
        drop(text);
        if let Ok(j) = fs::read(self.dir.join(jrnl_name(doc, gen_))) {
            replay(&mut rope, &j, crc);
        }
        Some(rope)
    }

    /// Deletes every generation of `doc`.
    pub fn remove(&mut self, doc: u64) {
        self.docs.remove(&doc);
        if let Some(gens) = self.scan().get(&doc) {
            for &g in gens {
                let _ = fs::remove_file(self.dir.join(base_name(doc, g)));
                let _ = fs::remove_file(self.dir.join(jrnl_name(doc, g)));
            }
        }
    }

    /// Closes open journal handles (before deleting the folder, for example).
    pub fn close_all(&mut self) {
        self.sync();
        self.docs.clear();
    }
}

/// Applies the journal records in `j` to `rope`. Stops at the first torn or invalid record.
/// Returns the number of records applied.
pub fn replay(rope: &mut Rope, j: &[u8], base_crc: u32) -> usize {
    if j.len() < 12 || &j[..8] != JRNL_MAGIC || u32::from_le_bytes(j[8..12].try_into().unwrap()) != base_crc {
        return 0;
    }
    let mut p = 12;
    let mut n = 0;
    while p + 8 <= j.len() {
        let len = u32::from_le_bytes(j[p..p + 4].try_into().unwrap()) as usize;
        let crc = u32::from_le_bytes(j[p + 4..p + 8].try_into().unwrap());
        let start = p + 8;
        if len < 16 || start + len > j.len() {
            break;
        }
        let payload = &j[start..start + len];
        if crc32(payload) != crc {
            break;
        }
        let pos = u64::from_le_bytes(payload[..8].try_into().unwrap()) as usize;
        let del = u64::from_le_bytes(payload[8..16].try_into().unwrap()) as usize;
        let Ok(text) = std::str::from_utf8(&payload[16..]) else { break };
        if pos.checked_add(del).is_none_or(|e| e > rope.len_chars()) {
            break;
        }
        if del > 0 {
            rope.remove(pos..pos + del);
        }
        if !text.is_empty() {
            rope.insert(pos, text);
        }
        n += 1;
        p = start + len;
    }
    n
}
