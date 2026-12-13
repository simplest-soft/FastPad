//! Loads the built DLL like COM does and checks its exports and class object.

use std::ffi::c_void;
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Shell::*;
use windows::core::*;

fn dll_path() -> PathBuf {
    // Integration tests run from target\<profile>\build\...: use the manifest folder instead.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    let dll = root.join("target").join(profile).join("lightpad_shell.dll");
    if !dll.exists() {
        // `cargo test` builds the rlib only; build the cdylib once.
        let mut cmd = std::process::Command::new(env!("CARGO"));
        cmd.current_dir(&root).args(["build", "-p", "lightpad_shell"]);
        if profile == "release" {
            cmd.arg("--release");
        }
        assert!(cmd.status().expect("run cargo build").success(), "building the DLL failed");
    }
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
