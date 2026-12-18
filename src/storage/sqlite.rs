//! A minimal SQLite binding loaded at run time from Windows' built-in `winsqlite3.dll`.
//! Nothing is bundled; if the DLL cannot be loaded, callers fall back gracefully.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::sync::OnceLock;

type Db = *mut c_void;
type Stmt = *mut c_void;

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_OPEN_READWRITE: c_int = 0x2;
const SQLITE_OPEN_CREATE: c_int = 0x4;
const SQLITE_OPEN_FULLMUTEX: c_int = 0x10000;
const SQLITE_NULL: c_int = 5;
/// SQLITE_TRANSIENT: SQLite makes its own copy of bound data.
const TRANSIENT: isize = -1;

#[allow(clippy::type_complexity)]
struct Api {
    open_v2: unsafe extern "C" fn(*const c_char, *mut Db, c_int, *const c_char) -> c_int,
    close: unsafe extern "C" fn(Db) -> c_int,
    exec: unsafe extern "C" fn(Db, *const c_char, *const c_void, *mut c_void, *mut *mut c_char) -> c_int,
    prepare_v2: unsafe extern "C" fn(Db, *const c_char, c_int, *mut Stmt, *mut *const c_char) -> c_int,
    step: unsafe extern "C" fn(Stmt) -> c_int,
    finalize: unsafe extern "C" fn(Stmt) -> c_int,
    bind_int64: unsafe extern "C" fn(Stmt, c_int, i64) -> c_int,
    bind_text: unsafe extern "C" fn(Stmt, c_int, *const c_char, c_int, isize) -> c_int,
    bind_blob: unsafe extern "C" fn(Stmt, c_int, *const c_void, c_int, isize) -> c_int,
    bind_null: unsafe extern "C" fn(Stmt, c_int) -> c_int,
    column_int64: unsafe extern "C" fn(Stmt, c_int) -> i64,
    column_text: unsafe extern "C" fn(Stmt, c_int) -> *const u8,
    column_blob: unsafe extern "C" fn(Stmt, c_int) -> *const c_void,
    column_bytes: unsafe extern "C" fn(Stmt, c_int) -> c_int,
    column_type: unsafe extern "C" fn(Stmt, c_int) -> c_int,
    column_count: unsafe extern "C" fn(Stmt) -> c_int,
    errmsg: unsafe extern "C" fn(Db) -> *const c_char,
    busy_timeout: unsafe extern "C" fn(Db, c_int) -> c_int,
    free: unsafe extern "C" fn(*mut c_void),
}

unsafe impl Send for Api {}
unsafe impl Sync for Api {}

static API: OnceLock<Option<Api>> = OnceLock::new();

#[cfg(windows)]
// Each transmute's target is the type of the `Api` field it initializes.
#[allow(clippy::missing_transmute_annotations)]
fn load() -> Option<Api> {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows::core::{PCSTR, w};
    if std::env::var_os("LIGHTPAD_NO_SQLITE").is_some() {
        return None;
    }
    unsafe {
        let lib = LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        macro_rules! f {
            ($name:literal) => {{
                let p = GetProcAddress(lib, PCSTR(concat!($name, "\0").as_ptr()))?;
                std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(p)
            }};
        }
        Some(Api {
            open_v2: f!("sqlite3_open_v2"),
            close: f!("sqlite3_close"),
            exec: f!("sqlite3_exec"),
            prepare_v2: f!("sqlite3_prepare_v2"),
            step: f!("sqlite3_step"),
            finalize: f!("sqlite3_finalize"),
            bind_int64: f!("sqlite3_bind_int64"),
            bind_text: f!("sqlite3_bind_text"),
            bind_blob: f!("sqlite3_bind_blob"),
            bind_null: f!("sqlite3_bind_null"),
            column_int64: f!("sqlite3_column_int64"),
            column_text: f!("sqlite3_column_text"),
            column_blob: f!("sqlite3_column_blob"),
            column_bytes: f!("sqlite3_column_bytes"),
            column_type: f!("sqlite3_column_type"),
            column_count: f!("sqlite3_column_count"),
            errmsg: f!("sqlite3_errmsg"),
            busy_timeout: f!("sqlite3_busy_timeout"),
            free: f!("sqlite3_free"),
        })
    }
}

#[cfg(not(windows))]
fn load() -> Option<Api> {
    None
}

fn api() -> Result<&'static Api> {
    API.get_or_init(load).as_ref().ok_or_else(|| Error("winsqlite3.dll is not available".into()))
}

/// Whether SQLite can be used on this system.
pub fn available() -> bool {
    api().is_ok()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl From<Error> for String {
    fn from(e: Error) -> String {
        e.0
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct Connection {
    db: Db,
}

unsafe impl Send for Connection {}

/// A value bound to a statement parameter.
pub enum Value<'a> {
    Int(i64),
    Text(&'a str),
    Blob(&'a [u8]),
    Null,
}

/// A value read from a result column.
#[derive(Debug, Clone, PartialEq)]
pub enum Col {
    Int(i64),
    Text(String),
    Blob(Vec<u8>),
    Null,
}

impl Col {
    pub fn as_str(&self) -> &str {
        match self {
            Col::Text(t) => t,
            _ => "",
        }
    }
}

impl Connection {
    pub fn open(path: &Path) -> Result<Connection> {
        let api = api()?;
        let c = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| Error("invalid path".into()))?;
        let mut db: Db = std::ptr::null_mut();
        let rc = unsafe { (api.open_v2)(c.as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX, std::ptr::null()) };
        let conn = Connection { db };
        if rc != SQLITE_OK {
            let msg = conn.errmsg();
            return Err(Error(format!("cannot open database: {msg}")));
        }
        unsafe { (api.busy_timeout)(db, 2000) };
        Ok(conn)
    }

    fn errmsg(&self) -> String {
        let Ok(api) = api() else { return "sqlite unavailable".into() };
        // sqlite3_errmsg(NULL) reports "out of memory" itself.
        unsafe {
            let p = (api.errmsg)(self.db);
            if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
        }
    }

    /// Runs one or more statements without parameters.
    pub fn execute_batch(&self, sql: &str) -> Result<()> {
        let api = api()?;
        let c = CString::new(sql).map_err(|_| Error("invalid SQL".into()))?;
        let mut err: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { (api.exec)(self.db, c.as_ptr(), std::ptr::null(), std::ptr::null_mut(), &mut err) };
        // The connection's error message is the same text; sqlite3_free(NULL) does nothing.
        unsafe { (api.free)(err as *mut c_void) };
        if rc != SQLITE_OK {
            return Err(Error(self.errmsg()));
        }
        Ok(())
    }

    /// Runs a statement with parameters and returns all rows.
    pub fn query(&self, sql: &str, params: &[Value]) -> Result<Vec<Vec<Col>>> {
        let api = api()?;
        let c = CString::new(sql).map_err(|_| Error("invalid SQL".into()))?;
        let mut stmt: Stmt = std::ptr::null_mut();
        let rc = unsafe { (api.prepare_v2)(self.db, c.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) };
        if rc != SQLITE_OK {
            return Err(Error(self.errmsg()));
        }
        let _g = Guard(stmt, api);
        self.bind(api, stmt, params)?;
        let mut rows = Vec::new();
        loop {
            let rc = unsafe { (api.step)(stmt) };
            if rc == SQLITE_DONE {
                break;
            }
            if rc != SQLITE_ROW {
                return Err(Error(self.errmsg()));
            }
            let row = unsafe { read_row(api, stmt) };
            rows.push(row);
        }
        Ok(rows)
    }

    /// Binds the parameters of a prepared statement (`?1`, `?2`, ...).
    fn bind(&self, api: &Api, stmt: Stmt, params: &[Value]) -> Result<()> {
        for (i, p) in params.iter().enumerate() {
            let idx = (i + 1) as c_int;
            let rc = unsafe {
                match p {
                    Value::Int(v) => (api.bind_int64)(stmt, idx, *v),
                    Value::Text(t) => (api.bind_text)(stmt, idx, t.as_ptr() as *const c_char, t.len() as c_int, TRANSIENT),
                    Value::Blob(b) => (api.bind_blob)(stmt, idx, b.as_ptr() as *const c_void, b.len() as c_int, TRANSIENT),
                    Value::Null => (api.bind_null)(stmt, idx),
                }
            };
            if rc != SQLITE_OK {
                return Err(Error(self.errmsg()));
            }
        }
        Ok(())
    }

    pub fn execute(&self, sql: &str, params: &[Value]) -> Result<()> {
        self.query(sql, params).map(|_| ())
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // A connection exists only when the API loaded; sqlite3_close(NULL) does nothing.
        let _ = api().map(|api| unsafe { (api.close)(self.db) });
    }
}

/// Column bytes: SQLite returns a null pointer for empty values.
///
/// # Safety
/// `p` must be null or point to `n` readable bytes that outlive the result.
unsafe fn col_bytes<'a>(p: *const u8, n: c_int) -> &'a [u8] {
    if p.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(p, n as usize) } }
}

/// Finalizes a prepared statement when dropped.
struct Guard(Stmt, &'static Api);

impl Drop for Guard {
    fn drop(&mut self) {
        unsafe { (self.1.finalize)(self.0) };
    }
}

/// The columns of the current row of a statement.
///
/// # Safety
/// `stmt` is a live statement positioned on a row (`sqlite3_step` returned `SQLITE_ROW`).
unsafe fn read_row(api: &Api, stmt: Stmt) -> Vec<Col> {
    let n = unsafe { (api.column_count)(stmt) } as usize;
    let mut row = Vec::with_capacity(n);
    for i in 0..n as c_int {
        let t = unsafe { (api.column_type)(stmt, i) };
        row.push(unsafe {
            match t {
                1 => Col::Int((api.column_int64)(stmt, i)),
                3 => Col::Text(String::from_utf8_lossy(col_bytes((api.column_text)(stmt, i), (api.column_bytes)(stmt, i))).into_owned()),
                4 => Col::Blob(col_bytes((api.column_blob)(stmt, i) as *const u8, (api.column_bytes)(stmt, i)).to_vec()),
                SQLITE_NULL => Col::Null,
                _ => Col::Int((api.column_int64)(stmt, i)),
            }
        });
    }
    row
}
