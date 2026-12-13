//! Loads the built DLL like COM does and checks its exports and class object.

use std::ffi::c_void;
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Shell::*;
use windows::core::*;

fn dll_path() -> PathBuf {
    // `cargo test` builds the rlib only; build the cdylib with the same profile and let cargo say
    // where it put it. Never guess `<root>\target\<profile>`: CARGO_TARGET_DIR may point elsewhere
    // (scripts\coverage.ps1 uses target\coverage, and the child cargo inherits it). Building every
    // time (a no-op when up to date) also means the test never loads a stale DLL.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut cmd = std::process::Command::new(env!("CARGO"));
    cmd.current_dir(&root).args(["build", "-p", "lightpad_shell", "--message-format=json"]);
    if !cfg!(debug_assertions) {
        cmd.arg("--release");
    }
    // Under scripts\coverage.ps1, `-C link-dead-code` keeps an import for every function the
    // windows crate declares, some of which Windows does not have (SHGlobalCounterIncrement,
    // CoRevokeDeviceCatalog...): LoadLibrary then fails with 0x8007007F. The DLL is not one of
    // the coverage objects (the rlib tests measure its code), so build a plain one, in its own
    // folder so the coverage build is not rebuilt every time.
    if std::env::var("RUSTFLAGS").is_ok_and(|f| f.contains("link-dead-code")) {
        let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| root.join("target"));
        cmd.env_remove("RUSTFLAGS").env_remove("LLVM_PROFILE_FILE").env("CARGO_TARGET_DIR", target.join("dll-test"));
    }
    cmd.stderr(std::process::Stdio::inherit());
    let out = cmd.output().expect("run cargo build");
    assert!(out.status.success(), "building the DLL failed");
    // A compiler-artifact message lists the output files as JSON strings (backslashes doubled).
    let json = String::from_utf8_lossy(&out.stdout);
    let end = json.rfind("lightpad_shell.dll\"").expect("cargo reported no lightpad_shell.dll") + "lightpad_shell.dll".len();
    let start = json[..end].rfind('"').unwrap() + 1;
    let dll = PathBuf::from(json[start..end].replace(r"\\", r"\"));
    assert!(dll.exists(), "{} was not built", dll.display());
    dll
}

type GetClassObject = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
type CanUnloadNow = unsafe extern "system" fn() -> HRESULT;

#[test]
fn dll_exports_a_working_class_object() {
    let path = dll_path();
    let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let h = LoadLibraryW(PCWSTR(wide.as_ptr())).expect("load lightpad_shell.dll");
        let get: GetClassObject = std::mem::transmute(GetProcAddress(h, s!("DllGetClassObject")).expect("DllGetClassObject export"));
        let can: CanUnloadNow = std::mem::transmute(GetProcAddress(h, s!("DllCanUnloadNow")).expect("DllCanUnloadNow export"));
        let mut f: Option<IClassFactory> = None;
        let clsid = lightpad_shell::CLSID_EDIT_WITH_LIGHTPAD;
        assert_eq!(get(&clsid, &IClassFactory::IID, &mut f as *mut _ as *mut *mut c_void), S_OK);
        let cmd: IExplorerCommand = f.as_ref().unwrap().CreateInstance::<Option<&IUnknown>, IExplorerCommand>(None).unwrap();
        let title = cmd.GetTitle(None).unwrap();
        assert_eq!(title.to_string().unwrap(), "Edit with Lightpad");
        CoTaskMemFree(Some(title.0 as *const c_void));
        // The icon points at lightpad.exe next to the DLL.
        let icon = cmd.GetIcon(None).unwrap();
        let icon_s = icon.to_string().unwrap();
        CoTaskMemFree(Some(icon.0 as *const c_void));
        let dir = std::fs::canonicalize(path.parent().unwrap()).unwrap();
        let dir = dir.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
        assert_eq!(icon_s.to_lowercase(), format!(r"{dir}\lightpad.exe,0"), "{icon_s}");
        assert_eq!(can(), S_FALSE);
        drop(cmd);
        drop(f);
        assert_eq!(can(), S_OK);
        let _ = FreeLibrary(h);
    }
}
