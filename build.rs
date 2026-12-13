// Writes the Windows resources (manifest, icon, version) as a .res file without rc.exe.

#[path = "build/icon.rs"]
mod icon;

use std::env;
use std::fs;
use std::path::PathBuf;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;
const LANG_EN_US: u16 = 0x0409;

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity type="win32" name="Lightpad.Lightpad" version="VERSION_QUAD" processorArchitecture="amd64"/>
  <description>Lightpad</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
      <heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>
"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build/icon.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let mut parts: Vec<u16> = version.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    parts.resize(4, 0);
    let quad = format!("{}.{}.{}.{}", parts[0], parts[1], parts[2], parts[3]);

    let mut res = Vec::new();
    // Empty leading entry marks a 32-bit .res file.
    res.extend_from_slice(&[0, 0, 0, 0, 0x20, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]);
    res.extend_from_slice(&[0u8; 16]);

    add_resource(&mut res, RT_MANIFEST, 1, MANIFEST.replace("VERSION_QUAD", &quad).as_bytes());

    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    for (i, &size) in sizes.iter().enumerate() {
        let rgba = icon::icon_rgba(size);
        let data = if size >= 256 { icon::png_encode(size, size, &rgba) } else { dib_icon(size, &rgba) };
        let id = (i + 1) as u16;
        add_resource(&mut res, RT_ICON, id, &data);
        group.push(if size >= 256 { 0 } else { size as u8 });
        group.push(if size >= 256 { 0 } else { size as u8 });
        group.push(0);
        group.push(0);
        group.extend_from_slice(&1u16.to_le_bytes());
        group.extend_from_slice(&32u16.to_le_bytes());
        group.extend_from_slice(&(data.len() as u32).to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
    }
    add_resource(&mut res, RT_GROUP_ICON, 1, &group);
    add_resource(&mut res, RT_VERSION, 1, &version_resource(&parts, &version));

    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("lightpad.res");
    fs::write(&out, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

fn add_resource(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    let header_size: u32 = 32;
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&header_size.to_le_bytes());
    res.extend_from_slice(&0xFFFFu16.to_le_bytes());
    res.extend_from_slice(&kind.to_le_bytes());
    res.extend_from_slice(&0xFFFFu16.to_le_bytes());
    res.extend_from_slice(&id.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // data version
    let flags: u16 = if kind == RT_ICON || kind == RT_GROUP_ICON { 0x1010 } else { 0x0030 };
    res.extend_from_slice(&flags.to_le_bytes());
    res.extend_from_slice(&LANG_EN_US.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // version
    res.extend_from_slice(&0u32.to_le_bytes()); // characteristics
    res.extend_from_slice(data);
    pad4(res);
}

fn dib_icon(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    let mask_stride = size.div_ceil(32) * 4;
    v.extend_from_slice(&40u32.to_le_bytes());
    v.extend_from_slice(&(size as i32).to_le_bytes());
    v.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&32u16.to_le_bytes());
    v.extend_from_slice(&0u32.to_le_bytes());
    v.extend_from_slice(&(size * size * 4 + mask_stride * size).to_le_bytes());
    v.extend_from_slice(&[0u8; 16]);
    for row in (0..size).rev() {
        for col in 0..size {
            let i = ((row * size + col) * 4) as usize;
            v.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    for row in (0..size).rev() {
        let mut bits = vec![0u8; mask_stride as usize];
        for col in 0..size {
            let i = ((row * size + col) * 4) as usize;
            if rgba[i + 3] == 0 {
                bits[(col / 8) as usize] |= 0x80 >> (col % 8);
            }
        }
        v.extend_from_slice(&bits);
    }
    v
}

fn utf16z(s: &str) -> Vec<u8> {
    let mut v = Vec::new();
    for u in s.encode_utf16().chain(Some(0)) {
        v.extend_from_slice(&u.to_le_bytes());
    }
    v
}

/// One VS_VERSIONINFO node: wLength, wValueLength, wType, key, padding, value, padding, children.
fn node(key: &str, value: &[u8], value_len: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0, 0];
    v.extend_from_slice(&value_len.to_le_bytes());
    v.extend_from_slice(&(text as u16).to_le_bytes());
    v.extend_from_slice(&utf16z(key));
    pad4(&mut v);
    v.extend_from_slice(value);
    for c in children {
        pad4(&mut v);
        v.extend_from_slice(c);
    }
    let len = v.len() as u16;
    v[0..2].copy_from_slice(&len.to_le_bytes());
    v
}

fn string_node(key: &str, value: &str) -> Vec<u8> {
    let data = utf16z(value);
    node(key, &data, (data.len() / 2) as u16, true, &[])
}

fn version_resource(p: &[u16], version: &str) -> Vec<u8> {
    let ms = ((p[0] as u32) << 16) | p[1] as u32;
    let ls = ((p[2] as u32) << 16) | p[3] as u32;
    let mut ffi = Vec::new();
    for x in [0xFEEF_04BDu32, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        ffi.extend_from_slice(&x.to_le_bytes());
    }
    let strings = vec![
        string_node("CompanyName", "Simplest Soft"),
        string_node("FileDescription", "Lightpad"),
        string_node("FileVersion", version),
        string_node("InternalName", "lightpad"),
        string_node("LegalCopyright", "Copyright (c) Simplest Soft. GNU AGPL v3."),
        string_node("OriginalFilename", "lightpad.exe"),
        string_node("ProductName", "Lightpad"),
        string_node("ProductVersion", version),
    ];
    let table = node("040904B0", &[], 0, true, &strings);
    let sfi = node("StringFileInfo", &[], 0, true, &[table]);
    let mut trans = Vec::new();
    trans.extend_from_slice(&0x0409u16.to_le_bytes());
    trans.extend_from_slice(&1200u16.to_le_bytes());
    let var = node("Translation", &trans, 4, false, &[]);
    let vfi = node("VarFileInfo", &[], 0, true, &[var]);
    node("VS_VERSION_INFO", &ffi, ffi.len() as u16, false, &[sfi, vfi])
}
