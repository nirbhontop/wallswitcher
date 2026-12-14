//! Embeds the window icon and version metadata into the exe on MSVC builds.
//!
//! `rc.exe` ships with the Windows SDK; when it is missing the build still
//! succeeds and the tray falls back to the icon bytes compiled into `tray.rs`.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/wallo.rc");
    println!("cargo:rerun-if-changed=assets/wallo.ico");
    println!("cargo:rerun-if-changed=build.rs");

    println!("cargo:rerun-if-changed=assets/wallo.manifest");

    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    // Windows 8+ compatibility manifest: layered *child* windows (the
    // wallpaper transition panes) are refused for exes that do not declare it.
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest"))
        .join("assets/wallo.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        manifest.display()
    );
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe not found; exe icon skipped");
        return;
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("wallo.res");
    let assets =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest")).join("assets");
    let status = Command::new(rc)
        .current_dir(&assets)
        .arg("/nologo")
        .arg("/fo")
        .arg(&out)
        .arg("wallo.rc")
        .status();
    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg={}", out.display());
        }
        _ => println!("cargo:warning=rc.exe failed; exe icon skipped"),
    }
}

fn find_rc() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("WALLO_RC") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let roots = [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ];
    let mut candidates: Vec<(Vec<u32>, PathBuf)> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let version: Vec<u32> = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .split('.')
                .filter_map(|p| p.parse().ok())
                .collect();
            let exe = dir.join("x64").join("rc.exe");
            if exe.is_file() {
                candidates.push((version, exe));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    candidates.pop().map(|(_, path)| path)
}
