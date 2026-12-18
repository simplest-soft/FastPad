//! The "Edit with Lightpad" Explorer command: argument quoting, command lines, the class
//! factory and DLL exports, and Invoke with real and virtual shell items.

use lightpad_shell::*;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::core::*;

/// The DLL counts live objects and locks in process-wide counters: tests that create COM
/// objects or lock the server run one at a time.
static COM: Mutex<()> = Mutex::new(());

fn com_lock() -> std::sync::MutexGuard<'static, ()> {
    COM.lock().unwrap_or_else(|e| e.into_inner())
}

fn factory() -> IClassFactory {
    let mut f: Option<IClassFactory> = None;
    let hr = unsafe { DllGetClassObject(&CLSID_EDIT_WITH_LIGHTPAD, &IClassFactory::IID, &mut f as *mut _ as *mut *mut c_void) };
    assert_eq!(hr, S_OK);
    f.unwrap()
}

fn command() -> IExplorerCommand {
    unsafe { factory().CreateInstance::<Option<&IUnknown>, IExplorerCommand>(None) }.unwrap()
}

/// A temporary folder by its long path (the shell gives long paths, while %TEMP% can be a short
/// 8.3 one such as C:\Users\RUNNER~1 on CI runners).
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lightpad-shell-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let long = std::fs::canonicalize(&dir).unwrap();
    PathBuf::from(long.to_string_lossy().strip_prefix(r"\\?\").unwrap_or(&long.to_string_lossy()).to_string())
}

/// A shell item array of these ID lists (freed afterwards).
fn item_array(pidls: &[*mut Common::ITEMIDLIST]) -> IShellItemArray {
    unsafe {
        let list: Vec<*const Common::ITEMIDLIST> = pidls.iter().map(|p| *p as *const _).collect();
        let arr = SHCreateShellItemArrayFromIDLists(&list).unwrap();
        for p in pidls {
            CoTaskMemFree(Some(*p as *const c_void));
        }
        arr
    }
}

fn pidl_of(path: &Path) -> *mut Common::ITEMIDLIST {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).unwrap();
        SHGetIDListFromObject(&item).unwrap()
    }
}

#[test]
fn quoting_follows_the_c_runtime_rules() {
    assert_eq!(quote_arg(r"C:\a b\c.txt"), r#""C:\a b\c.txt""#);
    assert_eq!(quote_arg(r"C:\dir\"), r#""C:\dir\\""#);
    assert_eq!(quote_arg(r#"a"b"#), r#""a\"b""#);
    assert_eq!(quote_arg(r#"a\"b"#), r#""a\\\"b""#);
    assert_eq!(quote_arg(""), r#""""#);
}

#[test]
fn long_selections_are_split() {
    let exe = Path::new(r"C:\Program Files\Lightpad\lightpad.exe");
    let paths: Vec<String> = (0..2000).map(|i| format!(r"C:\some\fairly\long\folder\name\file number {i}.txt")).collect();
    let cmds = command_lines(exe, &paths, MAX_COMMAND_LINE);
    assert!(cmds.len() > 1);
    assert!(cmds.iter().all(|c| c.len() <= MAX_COMMAND_LINE && c.starts_with(r#""C:\Program Files\Lightpad\lightpad.exe""#)));
    let total: usize = cmds.iter().map(|c| c.matches("file number").count()).sum();
    assert_eq!(total, 2000);
    assert!(command_lines(exe, &[], MAX_COMMAND_LINE).is_empty());
    assert!(command_lines(exe, &["x".repeat(40_000)], MAX_COMMAND_LINE).is_empty());
}

#[test]
fn class_factory_and_command_metadata() {
    let _g = com_lock();
    let mut p: *mut c_void = std::ptr::null_mut();
    let other = GUID::from_u128(1);
    assert_eq!(unsafe { DllGetClassObject(&other, &IClassFactory::IID, &mut p) }, CLASS_E_CLASSNOTAVAILABLE);
    assert_eq!(unsafe { DllGetClassObject(std::ptr::null(), &IClassFactory::IID, &mut p) }, E_POINTER);
    assert_eq!(unsafe { DllGetClassObject(&CLSID_EDIT_WITH_LIGHTPAD, std::ptr::null(), &mut p) }, E_POINTER);
    assert_eq!(unsafe { DllGetClassObject(&CLSID_EDIT_WITH_LIGHTPAD, &IClassFactory::IID, std::ptr::null_mut()) }, E_POINTER);
    let c = command();
    unsafe {
        let t = c.GetTitle(None).unwrap();
        assert_eq!(t.to_string().unwrap(), TITLE);
        CoTaskMemFree(Some(t.0 as *const c_void));
        let i = c.GetIcon(None).unwrap();
        assert!(i.to_string().unwrap().ends_with("lightpad.exe,0"));
        CoTaskMemFree(Some(i.0 as *const c_void));
        assert_eq!(c.GetState(None, false).unwrap(), ECS_ENABLED.0 as u32);
        assert_eq!(c.GetCanonicalName().unwrap(), CLSID_EDIT_WITH_LIGHTPAD);
        assert_eq!(c.GetFlags().unwrap(), ECF_DEFAULT.0 as u32);
        assert!(c.GetToolTip(None).is_err());
        assert!(c.EnumSubCommands().is_err());
    }
    assert_eq!(DllCanUnloadNow(), S_FALSE);
    drop(c);
    assert_eq!(DllCanUnloadNow(), S_OK);
}

#[test]
fn the_factory_rejects_bad_arguments_and_aggregation() {
    let _g = com_lock();
    let f = factory();
    unsafe {
        let vt = Interface::vtable(&f);
        let mut out: *mut c_void = std::ptr::null_mut();
        assert_eq!((vt.CreateInstance)(Interface::as_raw(&f), std::ptr::null_mut(), std::ptr::null(), &mut out), E_POINTER);
        assert_eq!((vt.CreateInstance)(Interface::as_raw(&f), std::ptr::null_mut(), &IExplorerCommand::IID, std::ptr::null_mut()), E_POINTER);
        // An outer object asks for aggregation, which the command does not support.
        let outer: IUnknown = factory().cast().unwrap();
        let r = f.CreateInstance::<_, IExplorerCommand>(&outer);
        assert_eq!(r.err().map(|e| e.code()), Some(CLASS_E_NOAGGREGATION));
    }
}

#[test]
fn locking_the_server_keeps_it_loaded() {
    let _g = com_lock();
    let f = factory();
    assert_eq!(DllCanUnloadNow(), S_OK);
    unsafe { f.LockServer(true) }.unwrap();
    assert_eq!(DllCanUnloadNow(), S_FALSE);
    unsafe { f.LockServer(false) }.unwrap();
    assert_eq!(DllCanUnloadNow(), S_OK);
}

#[test]
fn invoke_opens_the_selected_files() {
    let _g = com_lock();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let dir = temp_dir("invoke");
    let a = dir.join("a b.txt");
    let b = dir.join("c.txt");
    std::fs::write(&a, "x").unwrap();
    std::fs::write(&b, "y").unwrap();
    let items = item_array(&[pidl_of(&a), pidl_of(&b)]);
    take_launched();
    unsafe { command().Invoke(&items, None) }.unwrap();
    let launched = take_launched();
    assert_eq!(launched.len(), 1);
    assert!(launched[0].contains(&quote_arg(&a.to_string_lossy())), "{}", launched[0]);
    assert!(launched[0].contains(&quote_arg(&b.to_string_lossy())));
    assert!(launched[0].starts_with('"') && launched[0].contains("lightpad.exe\""));
    // Nothing selected: nothing started.
    unsafe { command().Invoke(None, None) }.unwrap();
    assert!(take_launched().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn virtual_items_are_skipped() {
    let _g = com_lock();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let dir = temp_dir("virtual");
    let file = dir.join("real.txt");
    std::fs::write(&file, "x").unwrap();
    // "This PC" has no file-system path.
    let this_pc = unsafe { SHGetKnownFolderIDList(&FOLDERID_ComputerFolder, 0, None) }.unwrap();
    let items = item_array(&[this_pc, pidl_of(&file)]);
    take_launched();
    unsafe { command().Invoke(&items, None) }.unwrap();
    let launched = take_launched();
    assert_eq!(launched.len(), 1);
    assert!(launched[0].contains(&quote_arg(&file.to_string_lossy())), "{}", launched[0]);
    // Only virtual items: nothing to open.
    let this_pc = unsafe { SHGetKnownFolderIDList(&FOLDERID_ComputerFolder, 0, None) }.unwrap();
    unsafe { command().Invoke(&item_array(&[this_pc]), None) }.unwrap();
    assert!(take_launched().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
