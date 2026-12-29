use rayon::prelude::*;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

pub const RADIUS: f32 = 0.0;
/// Transparent apron baked around each card so the shadow can move and scale
/// with it. 36 px covers the 26 px blur plus the 10 px drop.
pub const SPRITE_MARGIN: f32 = 36.0;
const SHADOW: f32 = 26.0;
const SHADOW_DROP: f32 = 10.0;
const SHADOW_ALPHA: f32 = 0.34;

/// A card baked to its final look — square corners, drop shadow, straight
/// alpha. Scaling this sprite is the whole per-frame cost; no per-pixel
/// distance fields run while the gallery moves.
pub struct Sprite {
    pub w: u32,
    pub h: u32,
    pub pixels: Vec<u8>,
}

pub struct Thumb {
    pub path: PathBuf,
    pub sprite: Sprite,
}

pub fn build(paths: &[PathBuf], tw: u32, th: u32) -> Vec<Thumb> {
    let sprite_len = (tw as usize + (2 * SPRITE_MARGIN as u32) as usize)
        * (th as usize + (2 * SPRITE_MARGIN as u32) as usize)
        * 4;
    let keep: HashSet<PathBuf> = paths.iter().filter_map(|p| cache_file(p, tw, th)).collect();
    prune_cache(sprite_len, &keep);
    // Cached sprites are cheap to read, but a cold card holds a full decoded
    // image; two at a time keeps a fresh 4K library well under 100 MB.
    let decode_all = || {
        paths
            .par_iter()
            .filter_map(|path| decode(path, tw, th).ok())
            .collect()
    };
    match rayon::ThreadPoolBuilder::new().num_threads(2).build() {
        Ok(pool) => pool.install(decode_all),
        Err(_) => decode_all(),
    }
}

/// Drop card cache files from older formats, other card sizes, or previous
/// bake generations so the folder only ever holds the current set.
fn prune_cache(expected_len: usize, keep: &HashSet<PathBuf>) {
    let base = match std::env::var_os("LOCALAPPDATA") {
        Some(v) => PathBuf::from(v),
        None => return,
    };
    let dir = base.join("wallo").join("cards");
    let entries = match std::fs::read_dir(&dir) {
        Ok(rd) => rd,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext == "rgba" || ext == "tmp" {
            let _ = std::fs::remove_file(&path);
        } else if ext == "sprite" {
            let stale = !keep.contains(&path)
                || entry
                    .metadata()
                    .map(|m| m.len() as usize != expected_len)
                    .unwrap_or(true);
            if stale {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

fn decode(path: &Path, tw: u32, th: u32) -> anyhow::Result<Thumb> {
    let key = cache_file(path, tw, th);
    let sw = tw + (2.0 * SPRITE_MARGIN) as u32;
    let sh = th + (2.0 * SPRITE_MARGIN) as u32;
    let len = sw as usize * sh as usize * 4;

    if let Some(file) = &key {
        if let Ok(data) = std::fs::read(file) {
            if data.len() == len {
                return Ok(Thumb {
                    path: path.to_path_buf(),
                    sprite: Sprite {
                        w: sw,
                        h: sh,
                        pixels: data,
                    },
                });
            }
        }
    }

    let video = crate::video::is_video(path);
    let (src, w, h, ch, order) = if video {
        let (pixels, vw, vh) = crate::video::first_frame_rgb(path)?;
        (
            pixels,
            vw as usize,
            vh as usize,
            4,
            crate::resize::Order::RgbaFromBgra,
        )
    } else {
        let (src, w, h, ch) = crate::resize::packed(image::open(path)?);
        (src, w, h, ch, crate::resize::Order::Rgba)
    };
    let mut pixels = vec![0u8; tw as usize * th as usize * 4];
    crate::resize::cover_into(
        &src,
        w,
        h,
        ch,
        tw as usize,
        th as usize,
        &mut pixels,
        tw as usize * 4,
        order,
    );
    drop(src);
    if video {
        draw_play_badge(&mut pixels, tw, th);
    }
    let sprite = bake(&pixels, tw, th);

    if let Some(file) = key {
        let tmp = file.with_extension("tmp");
        if std::fs::write(&tmp, &sprite.pixels).is_ok() {
            let _ = std::fs::remove_file(&file);
            let _ = std::fs::rename(&tmp, &file);
        }
    }

    Ok(Thumb {
        path: path.to_path_buf(),
        sprite,
    })
}

/// Bake card body and shadow once. Output is premultiplied RGBA, matching the
/// layered-window compositor: body colour folded with coverage and shadow
/// alpha, so drawing is a single add over the destination.
fn bake(src: &[u8], cw: u32, ch: u32) -> Sprite {
    let m = SPRITE_MARGIN;
    let sw = cw + (2.0 * m) as u32;
    let sh = ch + (2.0 * m) as u32;
    let mut out = vec![0u8; sw as usize * sh as usize * 4];
    let cwf = cw as f32;
    let chf = ch as f32;

    for y in 0..sh {
        for x in 0..sw {
            let cx = x as f32 + 0.5 - m;
            let cy = y as f32 + 0.5 - m;

            let sd = sd_round(cx, cy, 0.0, SHADOW_DROP, cwf, chf, RADIUS);
            let sa = if sd > 0.0 {
                let t = (1.0 - sd / SHADOW).clamp(0.0, 1.0);
                t * t * SHADOW_ALPHA
            } else {
                0.0
            };

            let dd = sd_round(cx, cy, 0.0, 0.0, cwf, chf, RADIUS);
            let cov = (0.5 - dd).clamp(0.0, 1.0);
            if cov <= 0.0 && sa <= 0.0 {
                continue;
            }

            let (r, g, b, a) = if cov > 0.0 {
                sample_raw(src, cw as usize, ch as usize, cx, cy)
            } else {
                (0.0, 0.0, 0.0, 0.0)
            };
            let ba = cov * (a / 255.0);
            let oa = ba + sa * (1.0 - ba);
            if oa <= 0.0 {
                continue;
            }

            let i = (y as usize * sw as usize + x as usize) * 4;
            out[i] = (r * ba).clamp(0.0, 255.0) as u8;
            out[i + 1] = (g * ba).clamp(0.0, 255.0) as u8;
            out[i + 2] = (b * ba).clamp(0.0, 255.0) as u8;
            out[i + 3] = (oa * 255.0).clamp(0.0, 255.0) as u8;
        }
    }

    Sprite {
        w: sw,
        h: sh,
        pixels: out,
    }
}

#[inline(always)]
fn sd_round(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let hx = w * 0.5 - r;
    let hy = h * 0.5 - r;
    let qx = (px - cx).abs() - hx;
    let qy = (py - cy).abs() - hy;
    if qx > 0.0 && qy > 0.0 {
        (qx * qx + qy * qy).sqrt() - r
    } else {
        qx.max(qy) - r
    }
}

/// Stamp a small play glyph on video cards before the sprite is baked.
fn draw_play_badge(px: &mut [u8], w: u32, h: u32) {
    let hf = h as f32;
    let r = (hf * 0.055).clamp(16.0, 28.0);
    let m = 22.0;
    let cx = m + r;
    let cy = hf - m - r;
    // Play triangle: top-left, bottom-left, right tip.
    let ax = cx - r * 0.26;
    let ay0 = cy - r * 0.42;
    let ay1 = cy + r * 0.42;
    let bx = cx + r * 0.38;
    let x0 = (cx - r - 1.0).floor().max(0.0) as usize;
    let x1 = ((cx + r + 1.0).ceil() as usize).min(w as usize);
    let y0 = (cy - r - 1.0).floor().max(0.0) as usize;
    let y1 = ((cy + r + 1.0).ceil() as usize).min(h as usize);

    let _ = w;
    let ab = (ay1 - ay0).max(0.001);
    let bc = ((bx - ax).powi(2) + (ay1 - cy).powi(2)).sqrt().max(0.001);
    let ca = ((bx - ax).powi(2) + (cy - ay0).powi(2)).sqrt().max(0.001);

    let blend = |px: &mut [u8], i: usize, r: f32, g: f32, b: f32, a: f32| {
        if a <= 0.0 {
            return;
        }
        let ia = 1.0 - a;
        px[i] = (r * a + px[i] as f32 * ia).clamp(0.0, 255.0) as u8;
        px[i + 1] = (g * a + px[i + 1] as f32 * ia).clamp(0.0, 255.0) as u8;
        px[i + 2] = (b * a + px[i + 2] as f32 * ia).clamp(0.0, 255.0) as u8;
        px[i + 3] = (255.0 * a + px[i + 3] as f32 * ia).clamp(0.0, 255.0) as u8;
    };

    for y in y0..y1 {
        let fy = y as f32 + 0.5;
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let cov = (r - d + 0.5).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let i = (y * w as usize + x) * 4;
            blend(px, i, 0.0, 0.0, 0.0, 0.55 * cov);

            // Signed distances to the triangle edges, negative inside.
            let e_ab = -(ay1 - ay0) * (fx - ax);
            let e_bc = (bx - ax) * (fy - ay1) - (cy - ay1) * (fx - ax);
            let e_ca = (ax - bx) * (fy - cy) - (ay0 - cy) * (fx - bx);
            let t_cov = (0.5 - (e_ab / ab).max(e_bc / bc).max(e_ca / ca)).clamp(0.0, 1.0);
            if t_cov > 0.0 {
                blend(px, i, 255.0, 255.0, 255.0, t_cov);
            }
        }
    }
}

fn sample_raw(src: &[u8], w: usize, h: usize, x: f32, y: f32) -> (f32, f32, f32, f32) {
    let fu = x.clamp(0.0, w as f32 - 0.001) - 0.5;
    let fv = y.clamp(0.0, h as f32 - 0.001) - 0.5;
    let x0 = fu.floor().max(0.0) as usize;
    let y0 = fv.floor().max(0.0) as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = (fu - x0 as f32).clamp(0.0, 1.0);
    let ty = (fv - y0 as f32).clamp(0.0, 1.0);
    let p = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        (
            src[i] as f32,
            src[i + 1] as f32,
            src[i + 2] as f32,
            src[i + 3] as f32,
        )
    };
    let (r00, g00, b00, a00) = p(x0, y0);
    let (r10, g10, b10, a10) = p(x1, y0);
    let (r01, g01, b01, a01) = p(x0, y1);
    let (r11, g11, b11, a11) = p(x1, y1);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    (
        lerp(lerp(r00, r10, tx), lerp(r01, r11, tx), ty),
        lerp(lerp(g00, g10, tx), lerp(g01, g11, tx), ty),
        lerp(lerp(b00, b10, tx), lerp(b01, b11, tx), ty),
        lerp(lerp(a00, a10, tx), lerp(a01, a11, tx), ty),
    )
}

fn cache_file(path: &Path, tw: u32, th: u32) -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("wallo").join("cards");
    std::fs::create_dir_all(&dir).ok()?;

    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut hasher = DefaultHasher::new();
    4u8.hash(&mut hasher);
    path.to_string_lossy().to_lowercase().hash(&mut hasher);
    meta.len().hash(&mut hasher);
    mtime.hash(&mut hasher);
    tw.hash(&mut hasher);
    th.hash(&mut hasher);
    SPRITE_MARGIN.to_bits().hash(&mut hasher);
    Some(dir.join(format!("{:016x}.sprite", hasher.finish())))
}
