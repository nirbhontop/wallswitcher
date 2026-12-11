use rand::seq::SliceRandom;
use rand::thread_rng;
use std::fs;
use std::path::{Path, PathBuf};

pub const EXTS: &[&str] = &["jpg", "jpeg", "png", "bmp", "webp", "gif"];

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
            Ok(ft) if ft.is_file() && is_image(&path) => {
                out.push(path);
            }
            _ => {}
        }
    }
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| EXTS.contains(&e.to_ascii_lowercase().as_str()))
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
