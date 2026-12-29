use crate::resize;
use crate::transition::{self, Outcome};
use crate::win32;
use anyhow::{Context, Result};
use image::DynamicImage;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Compose (if needed) and set the wallpaper. The new frame opens as a circle
/// over the wallpaper only (under the desktop icons) and the real switch
/// happens once it is fully covered. Where the circle cannot be hosted, the
/// desktop flips in a single `SystemParametersInfoW` call with the shell's
/// own crossfade switched off.
pub fn apply(path: &Path, ms: u32) -> Result<()> {
    let rect = win32::virtual_screen();
    let bmp_path = load_frame(path, rect)?;

    let ok = match transition::play(&bmp_path, rect, ms) {
        Outcome::Applied(ok) => ok,
        Outcome::Skipped => {
            let _no_fade = win32::NoShellFade::new();
            win32::set_wallpaper(&bmp_path)
        }
    };
    if !ok {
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

/// Video-aware prewarm check used by the gallery: a video is baked when its
/// first-frame canvas exists.
pub fn cached_any(path: &Path, fit: crate::config::VideoFit) -> bool {
    if crate::library::is_video(path) {
        crate::video::first_frame_cached(path, win32::virtual_screen(), fit)
    } else {
        frame_cached(path)
    }
}

/// Video-aware prewarm: decode the first frame into the frame cache.
pub fn prepare_any(path: &Path, fit: crate::config::VideoFit) -> Result<()> {
    if crate::library::is_video(path) {
        let _ = crate::video::first_frame_bmp(path, win32::virtual_screen(), fit)?;
        Ok(())
    } else {
        prepare(path)
    }
}

/// Decode (or reuse the cached) virtual-screen frame of a static image.
pub(crate) fn prepare_frame(path: &Path, rect: win32::Rect) -> Result<PathBuf> {
    load_frame(path, rect)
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
    let bgra = compose(img, rect);
    write_bmp(&bgra, rect.w.max(1) as u32, rect.h.max(1) as u32, &bmp)
        .with_context(|| format!("cannot write {}", bmp.display()))?;
    Ok(bmp)
}

/// Cover-fill each monitor into one top-down BGRA canvas of the virtual
/// screen. The decoded image is dropped before returning; the only other
/// buffer is the canvas itself.
fn compose(img: DynamicImage, rect: win32::Rect) -> Vec<u8> {
    let vw = rect.w.max(1) as usize;
    let vh = rect.h.max(1) as usize;
    let (src, sw, sh, ch) = resize::packed(img);
    let stride = vw * 4;
    let mut canvas = vec![0u8; stride * vh];
    // Gaps between monitors of different sizes: a dark neutral.
    for px in canvas.as_chunks_mut::<4>().0 {
        *px = [16, 10, 10, 255];
    }

    let mut tiles = win32::monitors();
    if tiles.is_empty() {
        tiles.push(rect);
    }
    for m in tiles {
        let x = (m.x - rect.x).clamp(0, vw as i32) as usize;
        let y = (m.y - rect.y).clamp(0, vh as i32) as usize;
        let w = (m.w.max(0) as usize).min(vw - x);
        let h = (m.h.max(0) as usize).min(vh - y);
        if w == 0 || h == 0 {
            continue;
        }
        let dst = &mut canvas[y * stride + x * 4..];
        resize::cover_into(&src, sw, sh, ch, w, h, dst, stride, resize::Order::Bgra);
    }
    canvas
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

/// Stream the canvas out bottom-up behind a 54-byte header, through a small
/// buffered writer instead of a second full-size copy.
pub(crate) fn write_bmp(bgra: &[u8], w: u32, h: u32, path: &Path) -> std::io::Result<()> {
    use std::io::Write;
    let stride = w as usize * 4;
    let data_len = (stride * h as usize) as u32;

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

    let tmp = path.with_extension("tmp");
    {
        let mut out = std::io::BufWriter::with_capacity(1 << 18, std::fs::File::create(&tmp)?);
        out.write_all(&header)?;
        for row in bgra.chunks_exact(stride).rev() {
            out.write_all(row)?;
        }
        out.flush()?;
    }
    let _ = std::fs::remove_file(path);
    std::fs::rename(&tmp, path)
}
