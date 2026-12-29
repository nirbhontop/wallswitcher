use rand::seq::SliceRandom;
use rand::thread_rng;
use std::fs;
use std::path::{Path, PathBuf};

pub const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "bmp", "webp", "gif"];
pub const VIDEO_EXTS: &[&str] = &[
    "mp4", "m4v", "mov", "webm", "mkv", "avi", "wmv", "mpg", "mpeg",
];

pub fn scan(folder: &Path, recursive: bool) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if folder.is_dir() {
        walk(folder, recursive, &mut files);
    }
    files.sort_by(|a, b| {
        let an = a
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let bn = b
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        an.cmp(&bn)
    });
    files
}

fn walk(dir: &Path, recursive: bool, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(ft) if ft.is_dir() => {
                if recursive {
                    walk(&path, true, out);
                }
            }
            Ok(ft) if ft.is_file() && is_supported(&path) => {
                out.push(path);
            }
            _ => {}
        }
    }
}

fn ext_lower(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
}

pub fn is_video(path: &Path) -> bool {
    ext_lower(path)
        .map(|e| VIDEO_EXTS.contains(&e.as_str()))
        .unwrap_or(false)
}

fn is_supported(path: &Path) -> bool {
    ext_lower(path)
        .map(|e| IMAGE_EXTS.contains(&e.as_str()) || VIDEO_EXTS.contains(&e.as_str()))
        .unwrap_or(false)
}

pub fn random_any(files: &[PathBuf]) -> Option<PathBuf> {
    if files.is_empty() {
        return None;
    }
    files.choose(&mut thread_rng()).cloned()
}

pub fn random_excluding(files: &[PathBuf], last: &str) -> Option<PathBuf> {
    if files.is_empty() {
        return None;
    }
    if files.len() == 1 {
        return Some(files[0].clone());
    }
    let last_path = Path::new(last);
    let mut rng = thread_rng();
    for _ in 0..32 {
        let p = files.choose(&mut rng)?;
        if p.as_path() != last_path {
            return Some(p.clone());
        }
    }
    Some(files[0].clone())
}

pub fn next_after(files: &[PathBuf], last: &str, shuffle: bool) -> Option<PathBuf> {
    if files.is_empty() {
        return None;
    }
    if shuffle {
        return random_excluding(files, last);
    }
    let last_path = Path::new(last);
    let index = files.iter().position(|p| p.as_path() == last_path);
    let next = match index {
        Some(i) => (i + 1) % files.len(),
        None => 0,
    };
    Some(files[next].clone())
}
