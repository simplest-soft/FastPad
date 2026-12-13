//! Renders the MSIX logos from the icon artwork at their exact sizes:
//! `cargo run --example gen_msix_assets -- <output folder>` (default: target\msix-assets).

#[path = "../build/icon.rs"]
mod icon;

fn main() {
    let out = std::env::args().nth(1).map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("msix-assets"));
    std::fs::create_dir_all(&out).unwrap();
    // (file, size): Square44x44Logo, StoreLogo (50), Square150x150Logo, plus target sizes for the taskbar.
    let assets: [(&str, u32); 7] = [
        ("Square44x44Logo.png", 44),
        ("Square44x44Logo.targetsize-16.png", 16),
        ("Square44x44Logo.targetsize-32.png", 32),
        ("Square44x44Logo.targetsize-48.png", 48),
        ("Square44x44Logo.targetsize-256.png", 256),
        ("StoreLogo.png", 50),
        ("Square150x150Logo.png", 150),
    ];
    for (name, size) in assets {
        let png = icon::png_encode(size, size, &icon::icon_rgba(size));
        std::fs::write(out.join(name), png).unwrap();
    }
    // Unplated variants: the same artwork without the taskbar plate.
    for size in [16u32, 32, 48, 256] {
        let png = icon::png_encode(size, size, &icon::icon_rgba(size));
        std::fs::write(out.join(format!("Square44x44Logo.targetsize-{size}_altform-unplated.png")), png).unwrap();
    }
    println!("written {}", out.display());
}
