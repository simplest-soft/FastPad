//! Storage helpers: data folder resolution, checksums and atomic file writes.

pub mod sqlite;

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const DATA_DIR_ENV: &str = "LIGHTPAD_DATA_DIR";
pub const APP_FOLDER: &str = "Lightpad";

/// How the data folder was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataDirSource {
    Environment,
    Portable,
    AppData,
}

/// Resolves the data folder: `LIGHTPAD_DATA_DIR`, then portable mode (`<exe dir>\data` when a
/// `portable` marker file or a `data` folder exists next to the exe), then `%APPDATA%\Lightpad`.
pub fn resolve_data_dir(env: Option<OsString>, exe_dir: Option<&Path>, appdata: Option<OsString>) -> (PathBuf, DataDirSource) {
    if let Some(e) = env.filter(|e| !e.is_empty()) {
        return (PathBuf::from(e), DataDirSource::Environment);
    }
    if let Some(dir) = exe_dir
        && (dir.join("portable").is_file() || dir.join("data").is_dir())
    {
        return (dir.join("data"), DataDirSource::Portable);
    }
    let base = appdata.map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    (base.join(APP_FOLDER), DataDirSource::AppData)
}

/// Resolves the data folder for the current process.
pub fn data_dir() -> (PathBuf, DataDirSource) {
    let exe = std::env::current_exe().ok();
    let exe_dir = exe.as_ref().and_then(|p| p.parent());
    resolve_data_dir(std::env::var_os(DATA_DIR_ENV), exe_dir, std::env::var_os("APPDATA"))
}

static CRC_TABLE: [[u32; 256]; 8] = make_crc_tables();

const fn make_crc_tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut i = 0;
    while i < 256 {
        let mut s = 1;
        while s < 8 {
            let prev = t[s - 1][i];
            t[s][i] = (prev >> 8) ^ t[0][(prev & 0xFF) as usize];
            s += 1;
        }
        i += 1;
    }
    t
}

/// Incremental CRC-32 (IEEE), slice-by-8.
#[derive(Clone, Copy)]
pub struct Crc32(u32);

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32 {
    pub fn new() -> Self {
        Crc32(0xFFFF_FFFF)
    }
    pub fn update(&mut self, mut data: &[u8]) {
        let t = &CRC_TABLE;
        let mut c = self.0;
        while data.len() >= 8 {
            let lo = c ^ u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
            c = t[7][(lo & 0xFF) as usize]
                ^ t[6][((lo >> 8) & 0xFF) as usize]
                ^ t[5][((lo >> 16) & 0xFF) as usize]
                ^ t[4][(lo >> 24) as usize]
                ^ t[3][data[4] as usize]
                ^ t[2][data[5] as usize]
                ^ t[1][data[6] as usize]
                ^ t[0][data[7] as usize];
            data = &data[8..];
        }
        for &b in data {
            c = (c >> 8) ^ t[0][((c ^ b as u32) & 0xFF) as usize];
        }
        self.0 = c;
    }
    pub fn finish(self) -> u32 {
        !self.0
    }
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut c = Crc32::new();
    c.update(data);
    c.finish()
}

/// Fault injection for tests: makes the next atomic write fail at a given stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteFault {
    None,
    /// Fail while writing the temporary file (it is removed; the target is untouched).
    WriteTemp,
    /// Fail just before the rename (temporary file removed; target untouched).
    BeforeRename,
}

thread_local! {
    static FAULT: std::cell::Cell<WriteFault> = const { std::cell::Cell::new(WriteFault::None) };
}

/// Arms a one-shot write fault on this thread (tests only).
pub fn inject_write_fault(f: WriteFault) {
    FAULT.with(|c| c.set(f));
}

fn take_fault() -> WriteFault {
    FAULT.with(|c| c.replace(WriteFault::None))
}

fn temp_path_for(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let pid = std::process::id();
    path.with_file_name(format!(".{name}.{pid}.lt-tmp"))
}

/// Writes a file atomically: a temporary file in the same folder is written and flushed to disk,
/// then renamed over the target. File attributes (hidden, system, ...) of an existing target
/// are preserved. A read-only target is refused with `PermissionDenied`.
pub fn atomic_write_with<F>(path: &Path, write: F) -> io::Result<()>
where
    F: FnOnce(&mut dyn Write) -> io::Result<()>,
{
    let attrs = file_attributes(path);
    if let Some(a) = attrs
        && a & ATTR_READONLY != 0
    {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file is read-only"));
    }
    let tmp = temp_path_for(path);
    let fault = take_fault();
    let result = (|| -> io::Result<()> {
        let f = fs::File::create(&tmp)?;
        let mut w = io::BufWriter::with_capacity(1 << 20, f);
        write(&mut w)?;
        if fault == WriteFault::WriteTemp {
            return Err(io::Error::other("injected write failure"));
        }
        w.flush()?;
        // Flushed above, so there is nothing left in the buffer to lose.
        let (f, _) = w.into_parts();
        f.sync_all()?;
        drop(f);
        if fault == WriteFault::BeforeRename {
            return Err(io::Error::other("injected rename failure"));
        }
        if let Some(a) = attrs {
            set_file_attributes(&tmp, a & !ATTR_READONLY);
        }
        replace_file(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub fn atomic_write(path: &Path, data: &[u8]) -> io::Result<()> {
    atomic_write_with(path, |w| w.write_all(data))
}

pub const ATTR_READONLY: u32 = 0x1;
pub const ATTR_HIDDEN: u32 = 0x2;

#[cfg(windows)]
fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

#[cfg(windows)]
pub fn file_attributes(path: &Path) -> Option<u32> {
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
    let w = wide(path);
    let a = unsafe { GetFileAttributesW(windows::core::PCWSTR(w.as_ptr())) };
    if a == INVALID_FILE_ATTRIBUTES { None } else { Some(a) }
}

#[cfg(windows)]
pub fn set_file_attributes(path: &Path, attrs: u32) -> bool {
    use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
    let w = wide(path);
    unsafe { SetFileAttributesW(windows::core::PCWSTR(w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attrs)).is_ok() }
}

#[cfg(windows)]
fn replace_file(tmp: &Path, target: &Path) -> io::Result<()> {
    use windows::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW};
    let a = wide(tmp);
    let b = wide(target);
    unsafe { MoveFileExW(windows::core::PCWSTR(a.as_ptr()), windows::core::PCWSTR(b.as_ptr()), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) }
        .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
}

#[cfg(not(windows))]
pub fn file_attributes(path: &Path) -> Option<u32> {
    fs::metadata(path).ok().map(|m| if m.permissions().readonly() { ATTR_READONLY } else { 0 })
}

#[cfg(not(windows))]
pub fn set_file_attributes(_path: &Path, _attrs: u32) -> bool {
    true
}

#[cfg(not(windows))]
fn replace_file(tmp: &Path, target: &Path) -> io::Result<()> {
    fs::rename(tmp, target)
}

/// Size and modification time, used to detect external changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct FileStamp {
    pub size: u64,
    pub mtime: u64,
}

impl FileStamp {
    pub fn of(path: &Path) -> Option<FileStamp> {
        let m = fs::metadata(path).ok()?;
        let mtime = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos() as u64).unwrap_or(0);
        Some(FileStamp { size: m.len(), mtime })
    }
}

#[cfg(test)]
mod tests {
    /// The tables are built by the compiler; build them again at run time to check them.
    #[test]
    fn crc_tables_match_a_run_time_build() {
        let t = std::hint::black_box(super::make_crc_tables)();
        assert_eq!(t, super::CRC_TABLE);
    }
}
