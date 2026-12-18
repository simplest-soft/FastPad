//! Lightpad File Explorer context-menu extension.
//!
//! Windows 11 shows only `IExplorerCommand` handlers of packaged apps in its compact context
//! menu. This DLL implements "Edit with Lightpad" for the MSIX package: the manifest registers
//! it as a COM surrogate server (Explorer loads it into `dllhost.exe`). `Invoke` starts
//! `lightpad.exe` from the DLL's folder with the selected files; the editor's single-instance
//! logic merges them into one window.

#![allow(non_snake_case)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::core::*;

/// CLSID of the command. Must match `packaging\msix\AppxManifest.xml`.
pub const CLSID_EDIT_WITH_LIGHTPAD: GUID = GUID::from_u128(0x1977c9db_0c0a_4fa8_b8b0_e7ba98bf3166);

pub const TITLE: &str = "Edit with Lightpad";
pub const EXE_NAME: &str = "lightpad.exe";

/// Longest command line Windows accepts is 32,767 characters; stay below it.
pub const MAX_COMMAND_LINE: usize = 32_000;

static OBJECTS: AtomicIsize = AtomicIsize::new(0);
static LOCKS: AtomicIsize = AtomicIsize::new(0);

// ------------------------------------------------------------------ pure helpers

/// Quotes one argument for the Microsoft C runtime parser: inside quotes, backslashes before a
/// quote (and at the end) are doubled, and quotes are escaped.
pub fn quote_arg(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for c in s.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
                continue;
            }
            _ => {}
        }
        if c != '\\' {
            out.extend(std::iter::repeat_n('\\', backslashes));
            backslashes = 0;
            out.push(c);
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// Command lines that open `paths` with `exe`, split so each stays under `max` characters.
/// A path that alone exceeds the limit is skipped (Windows could not pass it anyway).
pub fn command_lines(exe: &Path, paths: &[String], max: usize) -> Vec<String> {
    let head = quote_arg(&exe.to_string_lossy());
    let mut out = Vec::new();
    let mut cur = head.clone();
    let mut has = false;
    for p in paths {
        let arg = quote_arg(p);
        if head.len() + 1 + arg.len() > max {
            continue;
        }
        if cur.len() + 1 + arg.len() > max {
            out.push(std::mem::replace(&mut cur, head.clone()));
        }
        cur.push(' ');
        cur.push_str(&arg);
        has = true;
    }
    if has {
        out.push(cur);
    }
    out
}

/// The folder of this DLL (the package folder, where lightpad.exe also is).
fn module_dir() -> Option<PathBuf> {
    use windows::Win32::System::LibraryLoader::*;
    let mut h = HMODULE::default();
    unsafe {
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(module_dir as *const u16), &mut h).ok()?;
        let mut buf = vec![0u16; 1024];
        let n = GetModuleFileNameW(Some(h), &mut buf) as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        PathBuf::from(String::from_utf16_lossy(&buf[..n])).parent().map(Path::to_path_buf)
    }
}

pub fn exe_path() -> PathBuf {
    module_dir().unwrap_or_default().join(EXE_NAME)
}

#[cfg(feature = "testkit")]
thread_local! {
    /// Command lines Invoke would have started (tests never start the editor).
    static LAUNCHED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The command lines `Invoke` started since the last call (test builds start nothing).
#[cfg(feature = "testkit")]
pub fn take_launched() -> Vec<String> {
    LAUNCHED.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

fn launch(cmd: &str) -> Result<()> {
    #[cfg(feature = "testkit")]
    {
        LAUNCHED.with(|l| l.borrow_mut().push(cmd.to_string()));
        Ok(())
    }
    #[cfg(not(feature = "testkit"))]
    {
        use windows::Win32::System::Threading::*;
        let mut wide: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
        let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        unsafe {
            CreateProcessW(None, Some(PWSTR(wide.as_mut_ptr())), None, None, false, PROCESS_CREATION_FLAGS(0), None, None, &si, &mut pi)?;
            let _ = CloseHandle(pi.hThread);
            let _ = CloseHandle(pi.hProcess);
        }
        Ok(())
    }
}

fn co_string(s: &str) -> Result<PWSTR> {
    let w: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
    unsafe { SHStrDupW(PCWSTR(w.as_ptr())) }
}

/// File-system paths of the selection (virtual items such as "This PC" are skipped).
fn selected_paths(items: &IShellItemArray) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(n) = items.GetCount() else { return out };
        for i in 0..n {
            let Ok(item) = items.GetItemAt(i) else { continue };
            if let Ok(p) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                if let Ok(s) = p.to_string() {
                    out.push(s);
                }
                CoTaskMemFree(Some(p.0 as *const c_void));
            }
        }
    }
    out
}

// ------------------------------------------------------------------ COM objects

#[implement(IExplorerCommand)]
pub struct EditCommand;

impl EditCommand {
    fn new() -> Self {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        EditCommand
    }
}

impl Drop for EditCommand {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}

impl IExplorerCommand_Impl for EditCommand_Impl {
    fn GetTitle(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        co_string(TITLE)
    }

    fn GetIcon(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        co_string(&format!("{},0", exe_path().display()))
    }

    fn GetToolTip(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLSID_EDIT_WITH_LIGHTPAD)
    }

    fn GetState(&self, _items: Ref<IShellItemArray>, _ok_to_be_slow: BOOL) -> Result<u32> {
        Ok(ECS_ENABLED.0 as u32)
    }

    fn Invoke(&self, items: Ref<IShellItemArray>, _bind: Ref<IBindCtx>) -> Result<()> {
        let Some(items) = items.as_ref() else { return Ok(()) };
        let paths = selected_paths(items);
        for cmd in command_lines(&exe_path(), &paths, MAX_COMMAND_LINE) {
            launch(&cmd)?;
        }
        Ok(())
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

#[implement(IClassFactory)]
pub struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    // The signature is fixed by IClassFactory; both pointers are checked for null first.
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    fn CreateInstance(&self, outer: Ref<IUnknown>, riid: *const GUID, ppv: *mut *mut c_void) -> Result<()> {
        if ppv.is_null() || riid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *ppv = std::ptr::null_mut() };
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let cmd: IExplorerCommand = EditCommand::new().into();
        unsafe { cmd.query(riid, ppv).ok() }
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        LOCKS.fetch_add(if lock.as_bool() { 1 } else { -1 }, Ordering::SeqCst);
        Ok(())
    }
}

// ------------------------------------------------------------------ exports

/// # Safety
/// Called by COM with valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(clsid: *const GUID, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    if clsid.is_null() || riid.is_null() || ppv.is_null() {
        return E_POINTER;
    }
    unsafe {
        *ppv = std::ptr::null_mut();
        if *clsid != CLSID_EDIT_WITH_LIGHTPAD {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let f: IClassFactory = Factory.into();
        f.query(riid, ppv)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJECTS.load(Ordering::SeqCst) == 0 && LOCKS.load(Ordering::SeqCst) <= 0 { S_OK } else { S_FALSE }
}
