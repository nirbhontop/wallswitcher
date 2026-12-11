use crate::win32;
use anyhow::{Context, Result};
use image::imageops::FilterType;
use image::{DynamicImage, Rgb, RgbImage};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Compose (if needed) and set the wallpaper. The desktop flips in a single
/// `SystemParametersInfoW` call: no overlay and no transition.
pub fn apply(path: &Path) -> Result<()> {
    let rect = win32::virtual_screen();
    let bmp_path = load_frame(path, rect)?;

    if !win32::set_wallpaper(&bmp_path) {
        anyhow::bail!("SystemParametersInfoW refused the wallpaper");
    }
    // Hand transient decode pages back to the OS instead of keeping them warm
    // in a process that will sit idle until the next switch.
    win32::trim_working_set();
    Ok(())
}

/// Build and cache the full-screen frame without touching the desktop.
/// Used by the gallery to prewarm the card the user is about to apply.
pub fn prepare(path: &Path) -> Result<()> {
    let rect = win32::virtual_screen();
    let _ = load_frame(path, rect)?;
    Ok(())
}

/// True when the ready-to-set frame for this image and screen already exists.
/// Lets the gallery skip pointless decode work for already-baked wallpapers.
pub fn frame_cached(path: &Path) -> bool {
    let rect = win32::virtual_screen();
    frame_path(path, rect)
        .map(|p| frame_ready(&p, rect))
        .unwrap_or(false)
}

/// The frame name hashes source path, mtime, length, and screen rect, so a file
/// of the expected size is current — no need to read the pixels back.
fn frame_ready(bmp: &Path, rect: win32::Rect) -> bool {
    std::fs::metadata(bmp)
        .map(|m| m.len() == frame_len(rect))
        .unwrap_or(false)
}

fn frame_len(rect: win32::Rect) -> u64 {
    54 + (rect.w.max(0) as u64) * (rect.h.max(0) as u64) * 4
}

fn load_frame(path: &Path, rect: win32::Rect) -> Result<PathBuf> {
    let bmp = frame_path(path, rect)?;
    if frame_ready(&bmp, rect) {
        return Ok(bmp);
    }

    let img = image::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let bgra = compose(img);
    write_bmp(&bgra, rect.w.max(1) as u32, rect.h.max(1) as u32, &bmp)
        .with_context(|| format!("cannot write {}", bmp.display()))?;
    Ok(bmp)
}

pub fn compose(img: DynamicImage) -> Vec<u8> {
    let rect = win32::virtual_screen();
    let vw = rect.w.max(1) as u32;
    let vh = rect.h.max(1) as u32;
    let src = img.into_rgb8();
    let mut canvas = RgbImage::from_pixel(vw, vh, Rgb([10, 10, 16]));

    let mons = win32::monitors();
    if mons.is_empty() {
        let tile = cover_fill(&src, vw, vh);
        image::imageops::overlay(&mut canvas, &tile, 0, 0);
    } else {
        for m in mons {
            let w = m.w.max(1) as u32;
            let h = m.h.max(1) as u32;
            let tile = cover_fill(&src, w, h);
            image::imageops::overlay(
                &mut canvas,
                &tile,
                (m.x - rect.x) as i64,
                (m.y - rect.y) as i64,
            );
        }
    }

    let mut bgra = Vec::with_capacity((vw as usize) * (vh as usize) * 4);
    for px in canvas.pixels() {
        bgra.push(px[2]);
        bgra.push(px[1]);
        bgra.push(px[0]);
        bgra.push(255);
    }

    bgra
}

fn cover_fill(src: &RgbImage, tw: u32, th: u32) -> RgbImage {
    let sw = src.width().max(1);
    let sh = src.height().max(1);
    let scale = (tw as f64 / sw as f64).max(th as f64 / sh as f64);
    let nw = ((sw as f64 * scale).ceil() as u32).max(tw);
    let nh = ((sh as f64 * scale).ceil() as u32).max(th);
    let resized = image::imageops::resize(src, nw, nh, FilterType::Triangle);
    let ox = ((nw - tw) / 2).min(nw - tw);
    let oy = ((nh - th) / 2).min(nh - th);
    image::imageops::crop_imm(&resized, ox, oy, tw, th).to_image()
}

fn frame_path(path: &Path, rect: win32::Rect) -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("wallo").join("frames");
    std::fs::create_dir_all(&dir)?;

    let meta = std::fs::metadata(path).ok();
    let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut hasher = DefaultHasher::new();
    path.to_string_lossy().to_lowercase().hash(&mut hasher);
    len.hash(&mut hasher);
    mtime.hash(&mut hasher);
    rect.x.hash(&mut hasher);
    rect.y.hash(&mut hasher);
    rect.w.hash(&mut hasher);
    rect.h.hash(&mut hasher);
    Ok(dir.join(format!("{:016x}.bmp", hasher.finish())))
}

fn write_bmp(bgra: &[u8], w: u32, h: u32, path: &Path) -> std::io::Result<()> {
    let stride = w as usize * 4;
    let data_len = (stride * h as usize) as u32;
    let mut out = Vec::with_capacity(54 + data_len as usize);

    let mut header = [0u8; 54];
    header[0] = b'B';
    header[1] = b'M';
    header[2..6].copy_from_slice(&(54u32 + data_len).to_le_bytes());
    header[10..14].copy_from_slice(&54u32.to_le_bytes());
    header[14..18].copy_from_slice(&40u32.to_le_bytes());
    header[18..22].copy_from_slice(&w.to_le_bytes());
    header[22..26].copy_from_slice(&h.to_le_bytes());
    header[26..28].copy_from_slice(&1u16.to_le_bytes());
    header[28..30].copy_from_slice(&32u16.to_le_bytes());
    header[34..38].copy_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&header);

    for y in (0..h as usize).rev() {
        out.extend_from_slice(&bgra[y * stride..(y + 1) * stride]);
    }

    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, &out)?;
    let _ = std::fs::remove_file(path);
    std::fs::rename(&tmp, path)
}
