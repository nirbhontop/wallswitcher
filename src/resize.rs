//! Low-memory resampler.
//!
//! `image::imageops::resize` builds a full-width `f32` RGBA intermediate: for a
//! 4K source that is ~70 MB on top of the decoded image. This resampler does a
//! separable triangle filter (same look as `FilterType::Triangle`) through a
//! `u8` intermediate that only spans the source rows the crop actually uses,
//! and writes straight into the caller's buffer.

use rayon::prelude::*;

/// Source and destination channel order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// RGBA in, RGBA out, alpha kept.
    Rgba,
    /// RGBA in, BGRA out, alpha kept.
    Bgra,
    /// BGRA in, RGBA out, alpha forced opaque.
    RgbaFromBgra,
    /// BGRA in, BGRA out, alpha forced opaque.
    BgraFromBgra,
}

/// Per-output-pixel filter taps along one axis.
struct Taps {
    start: Vec<usize>,
    count: Vec<usize>,
    /// `width` weights per output pixel, normalised, zero-padded.
    weights: Vec<f32>,
    width: usize,
}

impl Taps {
    /// `scale` is dst/src; `offset` is the crop offset in scaled pixels.
    fn new(src_len: usize, dst_len: usize, scale: f32, offset: f32) -> Taps {
        let radius = (1.0 / scale).max(1.0);
        let width = (radius * 2.0).ceil() as usize + 2;
        let mut start = Vec::with_capacity(dst_len);
        let mut count = Vec::with_capacity(dst_len);
        let mut weights = vec![0f32; dst_len * width];
        let last = src_len.saturating_sub(1) as f32;
        for i in 0..dst_len {
            let centre = (i as f32 + offset + 0.5) / scale - 0.5;
            let lo = (centre - radius).ceil().clamp(0.0, last) as usize;
            let hi = (centre + radius).floor().clamp(0.0, last) as usize;
            let n = (hi + 1 - lo).min(width);
            let row = &mut weights[i * width..i * width + n];
            let mut sum = 0.0;
            for (k, w) in row.iter_mut().enumerate() {
                *w = (1.0 - ((lo + k) as f32 - centre).abs() / radius).max(0.0);
                sum += *w;
            }
            if sum > 0.0 {
                row.iter_mut().for_each(|w| *w /= sum);
            } else {
                row[0] = 1.0;
            }
            start.push(lo);
            count.push(n);
        }
        Taps {
            start,
            count,
            weights,
            width,
        }
    }

    #[inline]
    fn get(&self, i: usize) -> (usize, &[f32]) {
        let w = &self.weights[i * self.width..i * self.width + self.count[i]];
        (self.start[i], w)
    }
}

/// Scale a `dw × dh` window of the source into the destination rectangle at
/// `(dx, dy)` inside a `dst_stride`-wide buffer. `scale_x`/`scale_y` are
/// dst/src; `off_x`/`off_y` shift the source sampling window in scaled pixels.
#[allow(clippy::too_many_arguments)]
fn scale_into(
    src: &[u8],
    sw: usize,
    sh: usize,
    ch: usize,
    dw: usize,
    dh: usize,
    scale_x: f32,
    scale_y: f32,
    off_x: f32,
    off_y: f32,
    dst: &mut [u8],
    dst_stride: usize,
    dx: usize,
    dy: usize,
    order: Order,
) {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || ch == 0 {
        return;
    }
    let htaps = Taps::new(sw, dw, scale_x, off_x);
    let vtaps = Taps::new(sh, dh, scale_y, off_y);

    // Horizontal pass, only over the source rows the vertical taps touch.
    let row0 = vtaps.start[0];
    let row1 = (0..dh)
        .map(|i| vtaps.start[i] + vtaps.count[i])
        .max()
        .unwrap_or(sh)
        .min(sh);
    let mid_stride = dw * ch;
    let mut mid = vec![0u8; (row1 - row0) * mid_stride];
    mid.par_chunks_mut(mid_stride)
        .enumerate()
        .for_each(|(r, out)| {
            let line = &src[(row0 + r) * sw * ch..(row0 + r + 1) * sw * ch];
            let mut acc = [0f32; 4];
            for x in 0..dw {
                let (s, w) = htaps.get(x);
                acc[..ch].iter_mut().for_each(|a| *a = 0.0);
                for (k, wk) in w.iter().enumerate() {
                    let p = &line[(s + k) * ch..(s + k) * ch + ch];
                    for c in 0..ch {
                        acc[c] += p[c] as f32 * wk;
                    }
                }
                if ch == 3 {
                    acc[3] = 255.0;
                }
                for c in 0..ch {
                    out[x * ch + c] = (acc[c] + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        });

    // Vertical pass straight into the destination rows.
    dst.par_chunks_mut(dst_stride)
        .skip(dy)
        .take(dh)
        .enumerate()
        .for_each(|(y, out)| {
            let (s, w) = vtaps.get(y);
            for x in 0..dw {
                let mut acc = [0f32; 4];
                for (k, wk) in w.iter().enumerate() {
                    let i = (s + k - row0) * mid_stride + x * ch;
                    for c in 0..ch {
                        acc[c] += mid[i + c] as f32 * wk;
                    }
                }
                if ch == 3 {
                    acc[3] = 255.0;
                }
                let px = |v: f32| (v + 0.5).clamp(0.0, 255.0) as u8;
                let o = &mut out[(dx + x) * 4..(dx + x) * 4 + 4];
                match order {
                    Order::Rgba => {
                        o[0] = px(acc[0]);
                        o[1] = px(acc[1]);
                        o[2] = px(acc[2]);
                        o[3] = px(acc[3]);
                    }
                    Order::Bgra => {
                        o[0] = px(acc[2]);
                        o[1] = px(acc[1]);
                        o[2] = px(acc[0]);
                        o[3] = px(acc[3]);
                    }
                    Order::RgbaFromBgra => {
                        o[0] = px(acc[2]);
                        o[1] = px(acc[1]);
                        o[2] = px(acc[0]);
                        o[3] = 255;
                    }
                    Order::BgraFromBgra => {
                        o[0] = px(acc[0]);
                        o[1] = px(acc[1]);
                        o[2] = px(acc[2]);
                        o[3] = 255;
                    }
                }
            }
        });
}

/// Scale `src` (`ch` = 3 for RGB or 4 for RGBA, tightly packed) to cover
/// `tw`×`th`, centre-crop, and write 4-byte pixels into `dst`, whose rows are
/// `dst_stride` bytes apart.
#[allow(clippy::too_many_arguments)]
pub fn cover_into(
    src: &[u8],
    sw: usize,
    sh: usize,
    ch: usize,
    tw: usize,
    th: usize,
    dst: &mut [u8],
    dst_stride: usize,
    order: Order,
) {
    if sw == 0 || sh == 0 || tw == 0 || th == 0 {
        return;
    }
    let scale = (tw as f32 / sw as f32).max(th as f32 / sh as f32);
    let nw = ((sw as f32 * scale).ceil() as usize).max(tw);
    let nh = ((sh as f32 * scale).ceil() as usize).max(th);
    let ox = ((nw - tw) / 2) as f32;
    let oy = ((nh - th) / 2) as f32;
    scale_into(
        src, sw, sh, ch, tw, th, scale, scale, ox, oy, dst, dst_stride, 0, 0, order,
    );
}

/// Scale `src` to fit inside `tw`×`th` keeping its aspect ratio, centred.
/// The caller is responsible for clearing the surrounding area.
#[allow(clippy::too_many_arguments)]
pub fn contain_into(
    src: &[u8],
    sw: usize,
    sh: usize,
    ch: usize,
    tw: usize,
    th: usize,
    dst: &mut [u8],
    dst_stride: usize,
    order: Order,
) {
    if sw == 0 || sh == 0 || tw == 0 || th == 0 {
        return;
    }
    let scale = (tw as f32 / sw as f32).min(th as f32 / sh as f32);
    let fw = ((sw as f32 * scale).round() as usize).clamp(1, tw);
    let fh = ((sh as f32 * scale).round() as usize).clamp(1, th);
    let dx = (tw - fw) / 2;
    let dy = (th - fh) / 2;
    scale_into(
        src, sw, sh, ch, fw, fh, scale, scale, 0.0, 0.0, dst, dst_stride, dx, dy, order,
    );
}

/// Scale `src` to exactly `tw`×`th`, ignoring the source aspect ratio.
#[allow(clippy::too_many_arguments)]
pub fn stretch_into(
    src: &[u8],
    sw: usize,
    sh: usize,
    ch: usize,
    tw: usize,
    th: usize,
    dst: &mut [u8],
    dst_stride: usize,
    order: Order,
) {
    if sw == 0 || sh == 0 || tw == 0 || th == 0 {
        return;
    }
    let sx = tw as f32 / sw as f32;
    let sy = th as f32 / sh as f32;
    scale_into(
        src, sw, sh, ch, tw, th, sx, sy, 0.0, 0.0, dst, dst_stride, 0, 0, order,
    );
}

/// Decoded pixels in the cheapest layout `cover_into` accepts, without
/// converting an RGB image to RGBA (which would add a third of its size).
pub fn packed(img: image::DynamicImage) -> (Vec<u8>, usize, usize, usize) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    match img {
        image::DynamicImage::ImageRgb8(b) => (b.into_raw(), w, h, 3),
        image::DynamicImage::ImageRgba8(b) => (b.into_raw(), w, h, 4),
        other if other.color().has_alpha() => (other.into_rgba8().into_raw(), w, h, 4),
        other => (other.into_rgb8().into_raw(), w, h, 3),
    }
}
