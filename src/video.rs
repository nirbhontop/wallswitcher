//! Video wallpapers through Media Foundation's synchronous Source Reader.
//!
//! The reader decodes, colour-converts and scales to RGB32 in one stage (the
//! Video Processor MFT). Frames land in a DIB that one child window per
//! monitor blits into, parented under the shell's icon view exactly like the
//! static transition panes. Playback runs on its own thread with its own
//! hidden top-level window for session and display power notifications.

#![allow(
    non_snake_case,
    non_upper_case_globals,
    clippy::upper_case_acronyms,
    dead_code
)]

use crate::config::{Settings, VideoFit};
use crate::wallpaper;
use crate::win32::{self, *};
use anyhow::{anyhow, bail, Context, Result};
use std::collections::hash_map::DefaultHasher;
use std::ffi::c_void;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Once;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Media Foundation bindings (hand-rolled, vtable order straight from the SDK).
// ---------------------------------------------------------------------------

#[repr(C)]
struct IMFAttributesVtbl {
    qi: usize,
    addref: usize,
    release: usize,
    m3: usize,
    m4: usize,
    m5: usize,
    m6: usize,
    get_uint32: unsafe extern "system" fn(*mut IMFAttributes, *const GUID, *mut u32) -> i32,
    get_uint64: unsafe extern "system" fn(*mut IMFAttributes, *const GUID, *mut u64) -> i32,
    m9: usize,
    m10: usize,
    m11: usize,
    m12: usize,
    m13: usize,
    m14: usize,
    m15: usize,
    m16: usize,
    m17: usize,
    m18: usize,
    m19: usize,
    m20: usize,
    set_uint32: unsafe extern "system" fn(*mut IMFAttributes, *const GUID, u32) -> i32,
    set_uint64: unsafe extern "system" fn(*mut IMFAttributes, *const GUID, u64) -> i32,
    m23: usize,
    set_guid: unsafe extern "system" fn(*mut IMFAttributes, *const GUID, *const GUID) -> i32,
    m25: usize,
}

#[repr(C)]
struct IMFAttributes {
    vtbl: *const IMFAttributesVtbl,
}

#[repr(C)]
struct IMFSourceReaderVtbl {
    qi: usize,
    addref: usize,
    release: usize,
    get_stream_selection: usize,
    set_stream_selection: unsafe extern "system" fn(*mut IMFSourceReader, u32, i32) -> i32,
    get_native_media_type:
        unsafe extern "system" fn(*mut IMFSourceReader, u32, u32, *mut *mut IMFAttributes) -> i32,
    get_current_media_type:
        unsafe extern "system" fn(*mut IMFSourceReader, u32, *mut *mut IMFAttributes) -> i32,
    set_current_media_type:
        unsafe extern "system" fn(*mut IMFSourceReader, u32, *mut u32, *mut IMFAttributes) -> i32,
    set_current_position:
        unsafe extern "system" fn(*mut IMFSourceReader, *const GUID, *const PropVariant) -> i32,
    read_sample: unsafe extern "system" fn(
        *mut IMFSourceReader,
        u32,
        u32,
        *mut u32,
        *mut u32,
        *mut i64,
        *mut *mut IMFSample,
    ) -> i32,
    flush: unsafe extern "system" fn(*mut IMFSourceReader, u32) -> i32,
}

#[repr(C)]
struct IMFSourceReader {
    vtbl: *const IMFSourceReaderVtbl,
}

#[repr(C)]
struct IMFSampleVtbl {
    qi: usize,
    addref: usize,
    release: usize,
    /// Slots 3..=39 (attributes, sample flags/time/duration, buffer count).
    rest: [usize; 37],
    get_buffer_by_index:
        unsafe extern "system" fn(*mut IMFSample, u32, *mut *mut IMFMediaBuffer) -> i32,
}

#[repr(C)]
struct IMFSample {
    vtbl: *const IMFSampleVtbl,
}

#[repr(C)]
struct IMFMediaBufferVtbl {
    qi: unsafe extern "system" fn(*mut IMFMediaBuffer, *const GUID, *mut *mut c_void) -> i32,
    addref: usize,
    release: usize,
    lock: unsafe extern "system" fn(*mut IMFMediaBuffer, *mut *mut u8, *mut u32, *mut u32) -> i32,
    unlock: unsafe extern "system" fn(*mut IMFMediaBuffer) -> i32,
}

#[repr(C)]
struct IMFMediaBuffer {
    vtbl: *const IMFMediaBufferVtbl,
}

#[repr(C)]
struct IMF2DBufferVtbl {
    qi: usize,
    addref: usize,
    release: usize,
    lock2d: unsafe extern "system" fn(*mut IMF2DBuffer, *mut *mut u8, *mut i32) -> i32,
    unlock2d: unsafe extern "system" fn(*mut IMF2DBuffer) -> i32,
}

#[repr(C)]
struct IMF2DBuffer {
    vtbl: *const IMF2DBufferVtbl,
}

#[repr(C)]
struct IUnknownVtbl {
    qi: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    addref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

/// PROPVARIANT carrying VT_I8 (100 ns units); 24 bytes on x64.
#[repr(C, align(8))]
struct PropVariant {
    vt: u16,
    reserved: [u16; 3],
    value: i64,
    pad: i64,
}

impl PropVariant {
    fn time(units: i64) -> PropVariant {
        PropVariant {
            vt: 20, // VT_I8
            reserved: [0; 3],
            value: units,
            pad: 0,
        }
    }
}

const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> GUID {
    GUID {
        data1: d1,
        data2: d2,
        data3: d3,
        data4: d4,
    }
}

const IID_IMF2DBUFFER: GUID = guid(
    0x7DC9_D5F9,
    0x9ED9,
    0x44ec,
    [0x9B, 0xBF, 0x06, 0x00, 0xBB, 0x58, 0x9F, 0xBB],
);
const GUID_NULL: GUID = guid(0, 0, 0, [0; 8]);
const MF_MT_MAJOR_TYPE: GUID = guid(
    0x48eb_a18e,
    0xf8c9,
    0x4687,
    [0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f],
);
const MF_MT_SUBTYPE: GUID = guid(
    0xf7e3_4c9a,
    0x42e8,
    0x4714,
    [0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5],
);
const MF_MT_FRAME_SIZE: GUID = guid(
    0x1652_c33d,
    0xd6b2,
    0x4012,
    [0xb8, 0x34, 0x72, 0x03, 0x08, 0x49, 0xa3, 0x7d],
);
const MFMediaType_Video: GUID = guid(
    0x7364_6976,
    0x0000,
    0x0010,
    [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71],
);
/// D3DFMT_X8R8G8B8 (22): 32-bit BGRA in memory.
const MFVideoFormat_RGB32: GUID = guid(
    22,
    0x0000,
    0x0010,
    [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71],
);
/// FourCC 'NV12': 8-bit luma plane followed by interleaved 4:2:0 chroma.
const MFVideoFormat_NV12: GUID = guid(
    0x3231_564E,
    0x0000,
    0x0010,
    [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71],
);
const MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING: GUID = guid(
    0xfb39_4f3d,
    0xccf1,
    0x42ee,
    [0xbb, 0xb3, 0xf9, 0xb8, 0x45, 0xd5, 0x68, 0x1d],
);
const GUID_CONSOLE_DISPLAY_STATE: GUID = guid(
    0x6fe6_9556,
    0x704a,
    0x47a0,
    [0x8c, 0xad, 0xc2, 0x4f, 0x28, 0x4b, 0x8d, 0x91],
);

const FIRST_VIDEO_STREAM: u32 = 0xFFFF_FFFC;
const ALL_STREAMS: u32 = 0xFFFF_FFFE;
const FLAG_ERROR: u32 = 0x1;
const FLAG_ENDOFSTREAM: u32 = 0x2;
const MF_VERSION: u32 = 0x0002_0070;
const COINIT_MULTITHREADED: u32 = 0x0;

#[link(name = "mfplat")]
extern "system" {
    fn MFStartup(version: u32, flags: u32) -> i32;
    fn MFCreateMediaType(out: *mut *mut IMFAttributes) -> i32;
    fn MFCreateAttributes(out: *mut *mut IMFAttributes, initial: u32) -> i32;
}

#[link(name = "mfreadwrite")]
extern "system" {
    fn MFCreateSourceReaderFromURL(
        url: *const u16,
        attrs: *mut IMFAttributes,
        out: *mut *mut IMFSourceReader,
    ) -> i32;
}

static MF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Initialise Media Foundation once per process. Returns false when the
/// platform is unavailable (N editions without the media feature pack).
pub fn ensure_mf() -> bool {
    *MF.get_or_init(|| unsafe { MFStartup(MF_VERSION, 0) >= 0 })
}

/// True when the file extension is a video container the player accepts.
pub fn is_video(path: &Path) -> bool {
    crate::library::is_video(path)
}

/// Per-thread COM init for threads that touch Media Foundation.
struct ComGuard(bool);

impl ComGuard {
    fn new() -> ComGuard {
        let hr = unsafe { CoInitializeEx(null_mut(), COINIT_MULTITHREADED) };
        ComGuard(hr >= 0)
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

unsafe fn release(ptr: *mut c_void) {
    if !ptr.is_null() {
        let vtbl = *(ptr as *const *const IUnknownVtbl);
        ((*vtbl).release)(ptr);
    }
}

unsafe fn attr_get_u64(attrs: *mut IMFAttributes, key: &GUID) -> Option<u64> {
    let vt = &*(*attrs).vtbl;
    let mut v = 0u64;
    ((vt.get_uint64)(attrs, key, &mut v) >= 0).then_some(v)
}

unsafe fn attr_set_guid(attrs: *mut IMFAttributes, key: &GUID, val: &GUID) -> bool {
    let vt = &*(*attrs).vtbl;
    (vt.set_guid)(attrs, key, val) >= 0
}

unsafe fn attr_set_u64(attrs: *mut IMFAttributes, key: &GUID, val: u64) -> bool {
    let vt = &*(*attrs).vtbl;
    (vt.set_uint64)(attrs, key, val) >= 0
}

// ---------------------------------------------------------------------------
// Decoder
// ---------------------------------------------------------------------------

enum Read {
    Frame,
    End,
    Skip,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PixelFormat {
    /// 8-bit luma plane followed by interleaved 4:2:0 chroma.
    Nv12,
    /// Packed 32-bit BGRA.
    Rgb32,
}

struct Decoder {
    reader: *mut IMFSourceReader,
    src_w: u32,
    src_h: u32,
    fmt: PixelFormat,
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { release(self.reader as *mut c_void) }
    }
}

impl Decoder {
    /// Open a file and negotiate native-resolution output: NV12 when the
    /// decoder offers it, packed RGB32 otherwise.
    unsafe fn open(path: &Path) -> Result<Decoder> {
        let mut attrs: *mut IMFAttributes = null_mut();
        let hr = MFCreateAttributes(&mut attrs, 2);
        if hr < 0 || attrs.is_null() {
            bail!("MFCreateAttributes failed ({hr:#x})");
        }
        let vt = &*(*attrs).vtbl;
        let _ = (vt.set_uint32)(attrs, &MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
        let url = win32::path_wide(path);
        let mut reader: *mut IMFSourceReader = null_mut();
        let hr = MFCreateSourceReaderFromURL(url.as_ptr(), attrs, &mut reader);
        release(attrs as *mut c_void);
        if hr < 0 || reader.is_null() {
            bail!("the video could not be opened (0x{:08X})", hr as u32);
        }
        let mut dec = Decoder {
            reader,
            src_w: 0,
            src_h: 0,
            fmt: PixelFormat::Nv12,
        };
        dec.configure()?;
        Ok(dec)
    }

    unsafe fn configure(&mut self) -> Result<()> {
        let vt = &*(*self.reader).vtbl;
        let _ = (vt.set_stream_selection)(self.reader, ALL_STREAMS, 0);
        if (vt.set_stream_selection)(self.reader, FIRST_VIDEO_STREAM, 1) < 0 {
            bail!("the file has no video stream");
        }
        let mut native: *mut IMFAttributes = null_mut();
        let hr = (vt.get_native_media_type)(self.reader, FIRST_VIDEO_STREAM, 0, &mut native);
        if hr < 0 || native.is_null() {
            bail!("the video format could not be read (0x{:08X})", hr as u32);
        }
        let fs = attr_get_u64(native, &MF_MT_FRAME_SIZE);
        release(native as *mut c_void);
        let fs = fs.ok_or_else(|| anyhow!("the video has no frame size"))?;
        self.src_w = (fs >> 32) as u32;
        self.src_h = (fs & 0xFFFF_FFFF) as u32;
        if self.src_w == 0 || self.src_h == 0 || self.src_w > 8192 || self.src_h > 8192 {
            bail!("the video has an unsupported frame size");
        }
        if self.try_format(&MFVideoFormat_NV12) {
            self.fmt = PixelFormat::Nv12;
        } else if self.try_format(&MFVideoFormat_RGB32) {
            self.fmt = PixelFormat::Rgb32;
        } else {
            bail!("the video format is not supported");
        }
        self.rewind()?;
        Ok(())
    }

    unsafe fn try_format(&self, subtype: &GUID) -> bool {
        let vt = &*(*self.reader).vtbl;
        let mut mt: *mut IMFAttributes = null_mut();
        if MFCreateMediaType(&mut mt) < 0 || mt.is_null() {
            return false;
        }
        let mvt = &*(*mt).vtbl;
        let _ = (mvt.set_guid)(mt, &MF_MT_MAJOR_TYPE, &MFMediaType_Video);
        let _ = (mvt.set_guid)(mt, &MF_MT_SUBTYPE, subtype);
        let _ = (mvt.set_uint64)(
            mt,
            &MF_MT_FRAME_SIZE,
            ((self.src_w as u64) << 32) | self.src_h as u64,
        );
        let hr = (vt.set_current_media_type)(self.reader, FIRST_VIDEO_STREAM, null_mut(), mt);
        release(mt as *mut c_void);
        hr >= 0
    }

    unsafe fn rewind(&self) -> Result<()> {
        let vt = &*(*self.reader).vtbl;
        let pv = PropVariant::time(0);
        let hr = (vt.set_current_position)(self.reader, &GUID_NULL, &pv);
        if hr < 0 {
            bail!("the video could not be rewound (0x{:08X})", hr as u32);
        }
        let _ = (vt.flush)(self.reader, FIRST_VIDEO_STREAM);
        Ok(())
    }

    /// Read the next decoded frame, holding its buffer lock while `copy`
    /// receives the first plane's pointer and stride.
    unsafe fn read_into(&self, mut copy: impl FnMut(i64, *const u8, i32)) -> Result<Read> {
        let vt = &*(*self.reader).vtbl;
        let mut actual = 0u32;
        let mut flags = 0u32;
        let mut ts = 0i64;
        let mut sample: *mut IMFSample = null_mut();
        let hr = (vt.read_sample)(
            self.reader,
            FIRST_VIDEO_STREAM,
            0,
            &mut actual,
            &mut flags,
            &mut ts,
            &mut sample,
        );
        if hr < 0 {
            bail!("video decode failed (0x{:08X})", hr as u32);
        }
        if flags & FLAG_ERROR != 0 {
            release(sample as *mut c_void);
            bail!("the video stream reported an error");
        }
        if sample.is_null() {
            return Ok(if flags & FLAG_ENDOFSTREAM != 0 {
                Read::End
            } else {
                Read::Skip
            });
        }
        let svt = &*(*sample).vtbl;
        let mut buf: *mut IMFMediaBuffer = null_mut();
        let hr = (svt.get_buffer_by_index)(sample, 0, &mut buf);
        if hr < 0 || buf.is_null() {
            release(sample as *mut c_void);
            return Ok(Read::Skip);
        }
        let mut b2: *mut c_void = null_mut();
        let hr = ((*(*buf).vtbl).qi)(buf, &IID_IMF2DBUFFER, &mut b2);
        if hr >= 0 && !b2.is_null() {
            let b2 = b2 as *mut IMF2DBuffer;
            let bvt = &*(*b2).vtbl;
            let mut scan: *mut u8 = null_mut();
            let mut pitch: i32 = 0;
            if (bvt.lock2d)(b2, &mut scan, &mut pitch) >= 0 && !scan.is_null() {
                copy(ts, scan as *const u8, pitch);
                let _ = (bvt.unlock2d)(b2);
            }
            release(b2 as *mut c_void);
        } else {
            let bvt = &*(*buf).vtbl;
            let mut p: *mut u8 = null_mut();
            let mut max_len = 0u32;
            let mut cur_len = 0u32;
            if (bvt.lock)(buf, &mut p, &mut max_len, &mut cur_len) >= 0 && !p.is_null() {
                copy(ts, p as *const u8, (self.src_w * 4) as i32);
                let _ = (bvt.unlock)(buf);
            }
        }
        release(buf as *mut c_void);
        release(sample as *mut c_void);
        Ok(Read::Frame)
    }
}

/// Convert one NV12 frame to top-down BGRA rows (BT.709 limited range).
unsafe fn nv12_to_bgra(
    y_base: *const u8,
    pitch: i32,
    w: usize,
    h: usize,
    dst: *mut u8,
    dst_stride: usize,
) {
    let y_addr = y_base as usize;
    let uv_addr = y_base.offset(pitch as isize * h as isize) as usize;
    let pitch = pitch as isize;
    let dst_addr = dst as usize;
    // One thread per frame is plenty: a 720p frame converts in ~1.5 ms and
    // avoids waking the rayon pool (and its idle spin) every frame.
    for row in 0..h {
        let y_row = (y_addr as *const u8).offset(row as isize * pitch);
        let uv_row = (uv_addr as *const u8).offset((row / 2) as isize * pitch);
        let out = (dst_addr as *mut u8).add(row * dst_stride);
        let mut x = 0usize;
        while x < w {
            let u = *uv_row.add(x) as i32 - 128;
            let v = *uv_row.add(x + 1) as i32 - 128;
            // BT.709 limited-range coefficients matching the GPU video
            // processor, so the static reveal frame has the same colours.
            let cr = 459 * v + 128;
            let cg = -55 * u - 136 * v + 128;
            let cb = 541 * u + 128;
            let y0 = (*y_row.add(x) as i32 - 16) * 298;
            let o = out.add(x * 4);
            *o = ((y0 + cb) >> 8).clamp(0, 255) as u8;
            *o.add(1) = ((y0 + cg) >> 8).clamp(0, 255) as u8;
            *o.add(2) = ((y0 + cr) >> 8).clamp(0, 255) as u8;
            *o.add(3) = 255;
            if x + 1 < w {
                let y1 = (*y_row.add(x + 1) as i32 - 16) * 298;
                let o = out.add((x + 1) * 4);
                *o = ((y1 + cb) >> 8).clamp(0, 255) as u8;
                *o.add(1) = ((y1 + cg) >> 8).clamp(0, 255) as u8;
                *o.add(2) = ((y1 + cr) >> 8).clamp(0, 255) as u8;
                *o.add(3) = 255;
            }
            x += 2;
        }
    }
}

/// Copy packed BGRA rows (either stride direction) into a top-down buffer.
unsafe fn copy_bgra_rows(
    base: *const u8,
    pitch: i32,
    w: usize,
    h: usize,
    dst: *mut u8,
    dst_stride: usize,
) {
    let src_addr = base as usize;
    let dst_addr = dst as usize;
    let pitch = pitch as isize;
    let row_bytes = w * 4;
    for row in 0..h {
        let s = (src_addr as *const u8).offset(row as isize * pitch);
        let d = (dst_addr as *mut u8).add(row * dst_stride);
        std::ptr::copy_nonoverlapping(s, d, row_bytes);
    }
}

/// Convert a locked native frame into the top-down output buffer, scaling
/// only when the output frame differs from the source size.
#[allow(clippy::too_many_arguments)]
unsafe fn render_frame(
    dec: &Decoder,
    base: *const u8,
    pitch: i32,
    native: &mut Vec<u8>,
    dst: *mut u8,
    dst_stride: usize,
    out_w: usize,
    out_h: usize,
) {
    let sw = dec.src_w as usize;
    let sh = dec.src_h as usize;
    if sw == out_w && sh == out_h {
        match dec.fmt {
            PixelFormat::Nv12 => nv12_to_bgra(base, pitch, sw, sh, dst, dst_stride),
            PixelFormat::Rgb32 => copy_bgra_rows(base, pitch, sw, sh, dst, dst_stride),
        }
        return;
    }
    if native.len() != sw * sh * 4 {
        native.resize(sw * sh * 4, 0);
    }
    let nat = native.as_mut_ptr();
    match dec.fmt {
        PixelFormat::Nv12 => nv12_to_bgra(base, pitch, sw, sh, nat, sw * 4),
        PixelFormat::Rgb32 => copy_bgra_rows(base, pitch, sw, sh, nat, sw * 4),
    }
    let src = &native[..sw * sh * 4];
    let dst_slice = std::slice::from_raw_parts_mut(dst, dst_stride * out_h);
    crate::resize::stretch_into(
        src,
        sw,
        sh,
        4,
        out_w,
        out_h,
        dst_slice,
        dst_stride,
        crate::resize::Order::BgraFromBgra,
    );
}

/// Decode the first frame at native resolution and return it as tightly
/// packed BGRA.
pub fn first_frame_rgb(path: &Path) -> Result<(Vec<u8>, u32, u32)> {
    if !ensure_mf() {
        bail!("Media Foundation is not available on this system");
    }
    let _com = ComGuard::new();
    unsafe {
        let dec = Decoder::open(path).with_context(|| format!("cannot read {}", path.display()))?;
        let (w, h) = (dec.src_w as usize, dec.src_h as usize);
        let mut pixels = vec![0u8; w * h * 4];
        for _ in 0..256 {
            let mut got = false;
            let res = dec.read_into(|_ts, base, pitch| {
                match dec.fmt {
                    PixelFormat::Nv12 => {
                        nv12_to_bgra(base, pitch, w, h, pixels.as_mut_ptr(), w * 4)
                    }
                    PixelFormat::Rgb32 => {
                        copy_bgra_rows(base, pitch, w, h, pixels.as_mut_ptr(), w * 4)
                    }
                }
                got = true;
            })?;
            match res {
                Read::Frame => {
                    if got {
                        return Ok((pixels, w as u32, h as u32));
                    }
                }
                Read::End => bail!("the video has no frames"),
                Read::Skip => {}
            }
            if got {
                return Ok((pixels, w as u32, h as u32));
            }
        }
        bail!("the first video frame could not be read")
    }
}

/// Cache file for the first-frame canvas of a video wallpaper.
fn first_frame_cache(path: &Path, rect: Rect, fit: VideoFit) -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("wallo").join("frames");
    std::fs::create_dir_all(&dir).ok()?;
    let meta = std::fs::metadata(path).ok();
    let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut hasher = DefaultHasher::new();
    // "VIDE" generation tag; bump when the first-frame colour pipeline changes.
    0x5649_4446u32.hash(&mut hasher);
    path.to_string_lossy().to_lowercase().hash(&mut hasher);
    len.hash(&mut hasher);
    mtime.hash(&mut hasher);
    rect.x.hash(&mut hasher);
    rect.y.hash(&mut hasher);
    rect.w.hash(&mut hasher);
    rect.h.hash(&mut hasher);
    (fit as u8).hash(&mut hasher);
    Some(dir.join(format!("{:016x}.bmp", hasher.finish())))
}

fn bmp_len(rect: Rect) -> u64 {
    54 + rect.w.max(0) as u64 * rect.h.max(0) as u64 * 4
}

pub fn first_frame_cached(path: &Path, rect: Rect, fit: VideoFit) -> bool {
    first_frame_cache(path, rect, fit)
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| m.len() == bmp_len(rect))
        .unwrap_or(false)
}

/// Compose the first frame into a virtual-screen BMP matching what the video
/// player will draw, caching it next to the static frames.
pub fn first_frame_bmp(path: &Path, rect: Rect, fit: VideoFit) -> Result<PathBuf> {
    let bmp = first_frame_cache(path, rect, fit)
        .ok_or_else(|| anyhow!("cannot resolve the wallpaper cache folder"))?;
    if std::fs::metadata(&bmp)
        .map(|m| m.len() == bmp_len(rect))
        .unwrap_or(false)
    {
        return Ok(bmp);
    }
    let (src, sw, sh) = first_frame_rgb(path)?;
    let (sw, sh) = (sw as usize, sh as usize);
    let vw = rect.w.max(1) as usize;
    let vh = rect.h.max(1) as usize;
    let stride = vw * 4;
    let mut canvas = vec![0u8; stride * vh];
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
        match fit {
            VideoFit::Cover => {
                crate::resize::cover_into(
                    &src,
                    sw,
                    sh,
                    4,
                    w,
                    h,
                    dst,
                    stride,
                    crate::resize::Order::BgraFromBgra,
                );
            }
            VideoFit::Contain => {
                for row in 0..h {
                    let base = row * stride;
                    for px in dst[base..base + w * 4].as_chunks_mut::<4>().0 {
                        *px = [0, 0, 0, 255];
                    }
                }
                crate::resize::contain_into(
                    &src,
                    sw,
                    sh,
                    4,
                    w,
                    h,
                    dst,
                    stride,
                    crate::resize::Order::BgraFromBgra,
                );
            }
            VideoFit::Stretch => {
                crate::resize::stretch_into(
                    &src,
                    sw,
                    sh,
                    4,
                    w,
                    h,
                    dst,
                    stride,
                    crate::resize::Order::BgraFromBgra,
                );
            }
        }
    }
    wallpaper::write_bmp(&canvas, vw as u32, vh as u32, &bmp)?;
    Ok(bmp)
}

// ---------------------------------------------------------------------------
// Engine
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct VideoConfig {
    pub fit: VideoFit,
    pub speed: f32,
    pub pause_on_fullscreen: bool,
    pub pause_on_maximized: bool,
    pub pause_on_battery: bool,
}

impl VideoConfig {
    pub fn from_settings(s: &Settings) -> VideoConfig {
        VideoConfig {
            fit: s.video_fit,
            speed: s.video_speed.clamp(0.1, 4.0),
            pause_on_fullscreen: s.pause_on_fullscreen,
            pause_on_maximized: s.pause_on_maximized,
            pause_on_battery: s.pause_on_battery,
        }
    }
}

pub enum EngineEvent {
    /// First frame is on screen.
    Ready,
    /// The player could not start or hit a fatal decode error.
    Failed(String),
}

enum Cmd {
    Reconfigure(VideoConfig),
    Stop,
    /// Show hidden panes, slotting them directly under the given sibling
    /// (the transition pane, so they stay above any fresh wallpaper WorkerW).
    Reveal(HWND, mpsc::SyncSender<()>),
}

pub struct VideoEngine {
    tx: Sender<Cmd>,
    join: Option<std::thread::JoinHandle<()>>,
    pub cfg: VideoConfig,
}

impl VideoEngine {
    /// Start playback. `insert_below` places the panes directly under a
    /// specific window (the transition's lowest pane); pass 0 to slot them
    /// under the desktop icon view.
    pub fn start(
        path: PathBuf,
        rect: Rect,
        cfg: VideoConfig,
        insert_below: HWND,
    ) -> Result<(VideoEngine, Receiver<EngineEvent>)> {
        Self::spawn(path, rect, cfg, insert_below, false)
    }

    /// Start with the panes hidden; the caller shows them with [`Self::reveal`]
    /// once the transition has closed over the desktop. Lets the player open
    /// and decode while the reveal is still animating.
    pub fn start_deferred(
        path: PathBuf,
        rect: Rect,
        cfg: VideoConfig,
        insert_below: HWND,
    ) -> Result<(VideoEngine, Receiver<EngineEvent>)> {
        Self::spawn(path, rect, cfg, insert_below, true)
    }

    fn spawn(
        path: PathBuf,
        rect: Rect,
        cfg: VideoConfig,
        insert_below: HWND,
        hidden_start: bool,
    ) -> Result<(VideoEngine, Receiver<EngineEvent>)> {
        if !ensure_mf() {
            bail!("Media Foundation is not available on this system");
        }
        let (tx, rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let thread_cfg = cfg.clone();
        let join = std::thread::Builder::new()
            .name("wallo-video".into())
            .spawn(move || {
                engine_thread(
                    path,
                    rect,
                    thread_cfg,
                    insert_below,
                    rx,
                    ev_tx,
                    hidden_start,
                )
            })
            .context("cannot start the video thread")?;
        Ok((
            VideoEngine {
                tx,
                join: Some(join),
                cfg,
            },
            ev_rx,
        ))
    }

    pub fn update(&mut self, cfg: VideoConfig) {
        self.cfg = cfg.clone();
        let _ = self.tx.send(Cmd::Reconfigure(cfg));
    }

    /// Show panes that were started with [`Self::start_deferred`], placing
    /// them directly under `insert_below` (the transition pane) so they stay
    /// above any wallpaper WorkerW the shell created during the switch. Waits
    /// for the player thread to acknowledge so the caller can drop the
    /// transition panes the moment the video is underneath them.
    pub fn reveal(&self, insert_below: HWND) {
        if self.join.as_ref().is_some_and(|j| j.is_finished()) {
            return;
        }
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        if self.tx.send(Cmd::Reveal(insert_below, ack_tx)).is_err() {
            return;
        }
        let _ = ack_rx.recv_timeout(Duration::from_millis(800));
    }

    pub fn stop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for VideoEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

const HOST_CLASS: &str = "wallo_video_host";
const PANE_CLASS: &str = "wallo_video_pane";
static HOST_REGISTER: Once = Once::new();
static PANE_REGISTER: Once = Once::new();

#[derive(Default)]
struct HostState {
    locked: bool,
    display_off: bool,
    rebuild: bool,
}

struct Host {
    hwnd: HWND,
    state: *mut HostState,
    power: isize,
    registered: bool,
}

unsafe extern "system" fn host_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HostState;
    if !ptr.is_null() {
        match msg {
            WM_WTSSESSION_CHANGE => {
                if wp == WTS_SESSION_LOCK {
                    (*ptr).locked = true;
                } else if wp == WTS_SESSION_UNLOCK {
                    (*ptr).locked = false;
                }
                return 0;
            }
            WM_POWERBROADCAST => {
                if wp as u32 == PBT_POWERSETTINGCHANGE && lp != 0 {
                    let ps = &*(lp as *const POWERBROADCAST_SETTING);
                    if ps.PowerSetting == GUID_CONSOLE_DISPLAY_STATE && ps.DataLength >= 1 {
                        (*ptr).display_off = ps.Data[0] == 0;
                    }
                }
                return 1;
            }
            WM_DISPLAYCHANGE => {
                (*ptr).rebuild = true;
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe fn create_host() -> Result<Host> {
    HOST_REGISTER.call_once(|| {
        register_class(HOST_CLASS, host_wndproc);
    });
    let class = wide(HOST_CLASS);
    let state = Box::into_raw(Box::new(HostState::default()));
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class.as_ptr(),
        std::ptr::null(),
        WS_POPUP,
        0,
        0,
        0,
        0,
        0,
        0,
        hinstance(),
        std::ptr::null_mut(),
    );
    if hwnd == 0 {
        drop(Box::from_raw(state));
        bail!("the video host window failed ({})", GetLastError());
    }
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
    let registered = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) != 0;
    let power = RegisterPowerSettingNotification(
        hwnd,
        &GUID_CONSOLE_DISPLAY_STATE,
        DEVICE_NOTIFY_WINDOW_HANDLE,
    );
    Ok(Host {
        hwnd,
        state,
        power,
        registered,
    })
}

unsafe fn destroy_host(host: Host) {
    if host.registered {
        WTSUnRegisterSessionNotification(host.hwnd);
    }
    if host.power != 0 {
        UnregisterPowerSettingNotification(host.power);
    }
    SetWindowLongPtrW(host.hwnd, GWLP_USERDATA, 0);
    DestroyWindow(host.hwnd);
    drop(Box::from_raw(host.state));
}

struct PaintInfo {
    /// First pixel (top-left) of the current native-size BGRA frame.
    bits: *const u8,
    fw: i32,
    fh: i32,
    mw: i32,
    mh: i32,
    fit: VideoFit,
}

fn pane_paint(fit: VideoFit, fw: i32, fh: i32, m: Rect, bits: *const u8) -> PaintInfo {
    PaintInfo {
        bits,
        fw,
        fh,
        mw: m.w.max(1),
        mh: m.h.max(1),
        fit,
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn stretch_frame(
    hdc: HDC,
    dx: i32,
    dy: i32,
    dw: i32,
    dh: i32,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    info: &PaintInfo,
    bmi: &BITMAPINFO,
) {
    StretchDIBits(
        hdc,
        dx,
        dy,
        dw,
        dh,
        sx,
        sy,
        sw,
        sh,
        info.bits as *const c_void,
        bmi,
        0, // DIB_RGB_COLORS
        SRCCOPY,
    );
}

unsafe fn paint_pane(hdc: HDC, info: &PaintInfo) {
    let (fw, fh, mw, mh) = (info.fw, info.fh, info.mw, info.mh);
    if fw <= 0 || fh <= 0 || mw <= 0 || mh <= 0 || info.bits.is_null() {
        return;
    }
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = fw;
    bmi.bmiHeader.biHeight = -fh;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = 0; // BI_RGB: BGRX bytes from the frame buffer
    let _ = SetStretchBltMode(hdc, 3 /* COLORONCOLOR */);
    match info.fit {
        VideoFit::Cover => {
            // Crop the source to the monitor's aspect ratio, then fill.
            let (sx, sy, sw, sh) = if fw * mh >= mw * fh {
                let sw = ((fh as i64 * mw as i64 + (mh as i64) / 2) / mh as i64).clamp(1, fw as i64)
                    as i32;
                ((fw - sw) / 2, 0, sw, fh)
            } else {
                let sh = ((fw as i64 * mh as i64 + (mw as i64) / 2) / mw as i64).clamp(1, fh as i64)
                    as i32;
                (0, (fh - sh) / 2, fw, sh)
            };
            stretch_frame(hdc, 0, 0, mw, mh, sx, sy, sw, sh, info, &bmi);
        }
        VideoFit::Contain => {
            let scale = (mw as f64 / fw as f64).min(mh as f64 / fh as f64);
            let dw = ((fw as f64 * scale).round() as i32).clamp(1, mw);
            let dh = ((fh as f64 * scale).round() as i32).clamp(1, mh);
            let dx = (mw - dw) / 2;
            let dy = (mh - dh) / 2;
            let brush = CreateSolidBrush(0);
            let rc = RECT {
                left: 0,
                top: 0,
                right: mw,
                bottom: mh,
            };
            FillRect(hdc, &rc, brush);
            DeleteObject(brush);
            stretch_frame(hdc, dx, dy, dw, dh, 0, 0, fw, fh, info, &bmi);
        }
        VideoFit::Stretch => {
            stretch_frame(hdc, 0, 0, mw, mh, 0, 0, fw, fh, info, &bmi);
        }
    }
}

unsafe extern "system" fn pane_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PaintInfo;
            if !ptr.is_null() {
                paint_pane(dc, &*ptr);
            }
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

struct PaneWin {
    hwnd: HWND,
    info: Box<PaintInfo>,
}

unsafe fn build_panes(
    insert_ref: HWND,
    fw: i32,
    fh: i32,
    fit: VideoFit,
    front_bits: *const u8,
    visible: bool,
) -> Result<(Vec<PaneWin>, HWND)> {
    let Some((parent, below)) = crate::transition::find_host() else {
        bail!("the desktop host window was not found");
    };
    let insert = if insert_ref != 0 && IsWindow(insert_ref) != 0 {
        insert_ref
    } else {
        below
    };
    let mut mons = win32::monitors();
    if mons.is_empty() {
        mons.push(virtual_screen());
    }
    PANE_REGISTER.call_once(|| {
        register_class(PANE_CLASS, pane_wndproc);
    });
    let class = wide(PANE_CLASS);
    let mut panes: Vec<PaneWin> = Vec::with_capacity(mons.len());
    for m in mons {
        let mut pt = POINT { x: m.x, y: m.y };
        MapWindowPoints(0, parent, &mut pt, 1);
        // Layered like the transition panes: on the 24H2 desktop the shell's
        // wallpaper surface covers plain GDI children of Progman.
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            class.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS,
            pt.x,
            pt.y,
            m.w.max(1),
            m.h.max(1),
            parent,
            0,
            hinstance(),
            std::ptr::null_mut(),
        );
        if hwnd == 0 {
            destroy_panes(&mut panes);
            bail!("the video pane window failed ({})", GetLastError());
        }
        let info = Box::new(pane_paint(fit, fw, fh, m, front_bits));
        let ptr = (&*info) as *const PaintInfo as isize;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
        SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
        let show = if visible { SWP_SHOWWINDOW } else { 0 };
        SetWindowPos(
            hwnd,
            insert,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | show,
        );
        panes.push(PaneWin { hwnd, info });
    }
    Ok((panes, below))
}

unsafe fn destroy_panes(panes: &mut Vec<PaneWin>) {
    for p in panes.drain(..) {
        SetWindowLongPtrW(p.hwnd, GWLP_USERDATA, 0);
        DestroyWindow(p.hwnd);
        drop(p.info);
    }
}

fn out_dims(fit: VideoFit, sw: u32, sh: u32, mons: &[Rect]) -> (u32, u32) {
    let swf = sw.max(1) as f64;
    let shf = sh.max(1) as f64;
    match fit {
        VideoFit::Cover => {
            let scale = mons
                .iter()
                .map(|m| (m.w as f64 / swf).max(m.h as f64 / shf))
                .fold(0.0_f64, f64::max)
                .max(0.01);
            (
                ((swf * scale).round() as u32).max(2),
                ((shf * scale).round() as u32).max(2),
            )
        }
        VideoFit::Contain => {
            let scale = mons
                .iter()
                .map(|m| (m.w as f64 / swf).min(m.h as f64 / shf))
                .fold(f64::INFINITY, f64::min);
            let scale = if scale.is_finite() {
                scale.max(0.01)
            } else {
                1.0
            };
            (
                ((swf * scale).round() as u32).max(2),
                ((shf * scale).round() as u32).max(2),
            )
        }
        VideoFit::Stretch => {
            let mut w = 2;
            let mut h = 2;
            for m in mons {
                w = w.max(m.w);
                h = h.max(m.h);
            }
            (w as u32, h as u32)
        }
    }
}

/// Pumps only the player's own windows (host + panes). The panes are children
/// of the shell's Progman window, so this thread shares Explorer's input
/// queue; peeking the whole queue here would swallow Explorer's messages such
/// as Alt+Tab.
unsafe fn pump_thread_messages(host_hwnd: HWND, player: &Player) {
    win32::pump_window(host_hwnd);
    player.pump_messages();
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize])
}

fn is_shell_or_own(hwnd: HWND) -> bool {
    matches!(
        class_name(hwnd).as_str(),
        "Progman"
            | "WorkerW"
            | "SHELLDLL_DefView"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "XamlExplorerHostIslandWindow"
            | "MultitaskingViewFrame"
            | "ForegroundStaging"
            | "Windows.UI.Core.CoreWindow"
            | "#32768"
            | "wallo_picker"
            | "wallo_settings"
            | "wallo_video_host"
            | "wallo_daemon"
            | "wallo_transition"
    )
}

/// True when the window is a desktop overlay/tool window rather than an app.
fn is_overlay_style(hwnd: HWND) -> bool {
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    (ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)) != 0
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            4,
        )
    };
    hr >= 0 && cloaked != 0
}

/// Visible frame of a window (DWM bounds exclude the resize shadow).
unsafe fn window_bounds(hwnd: HWND) -> RECT {
    let mut wr = RECT::default();
    let ok = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut wr as *mut RECT as *mut c_void,
        std::mem::size_of::<RECT>() as u32,
    ) >= 0;
    if !ok || wr.right <= wr.left || wr.bottom <= wr.top {
        let _ = GetWindowRect(hwnd, &mut wr);
    }
    wr
}

fn covers(rect: &RECT, area: &RECT, tolerance: i32) -> bool {
    rect.left <= area.left + tolerance
        && rect.top <= area.top + tolerance
        && rect.right >= area.right - tolerance
        && rect.bottom >= area.bottom - tolerance
}

/// Exclusive D3D/presentation fullscreen reported by the shell.
fn exclusive_fullscreen() -> bool {
    let mut state = 0u32;
    let ok = unsafe { SHQueryUserNotificationState(&mut state) } >= 0;
    ok && (state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE)
}

fn on_battery() -> bool {
    let mut s = SYSTEM_POWER_STATUS::default();
    let ok = unsafe { GetSystemPowerStatus(&mut s) } != 0;
    ok && s.ACLineStatus == 0 && s.BatteryFlag != 128
}

fn blocked(host: &HostState, cfg: &VideoConfig) -> bool {
    if host.locked || host.display_off {
        return true;
    }
    if cfg.pause_on_battery && on_battery() {
        return true;
    }
    if !cfg.pause_on_fullscreen && !cfg.pause_on_maximized {
        return false;
    }
    if cfg.pause_on_fullscreen && exclusive_fullscreen() {
        return true;
    }
    unsafe {
        let fg = GetForegroundWindow();
        if fg == 0 || is_shell_or_own(fg) {
            return false;
        }
        if IsWindowVisible(fg) == 0 || IsIconic(fg) != 0 || is_cloaked(fg) {
            return false;
        }
        if is_overlay_style(fg) {
            return false;
        }
        let wr = window_bounds(fg);
        if wr.right <= wr.left || wr.bottom <= wr.top {
            return false;
        }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if mon == 0 {
            return false;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info) == 0 {
            return false;
        }
        let zoomed = IsZoomed(fg) != 0;
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        let titled = (style & WS_CAPTION) == WS_CAPTION;
        // A titled maximized window whose shadow clips to the monitor edge is
        // still just maximized, not fullscreen.
        if cfg.pause_on_fullscreen && covers(&wr, &info.rcMonitor, 2) && !(zoomed && titled) {
            return true;
        }
        if cfg.pause_on_maximized {
            let tolerance = if zoomed { 12 } else { 4 };
            if covers(&wr, &info.rcWork, tolerance) {
                return true;
            }
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn handle_cmd(
    cmd: Cmd,
    cfg: &mut VideoConfig,
    speed: &mut f32,
    anchor: &mut Option<(i64, u64)>,
    last_shown: Option<i64>,
    stop: &mut bool,
    restart: &mut bool,
    reveal: &mut Option<HWND>,
    reveal_ack: &mut Option<mpsc::SyncSender<()>>,
) {
    match cmd {
        Cmd::Stop => *stop = true,
        Cmd::Reconfigure(new) => {
            if new.fit != cfg.fit {
                *restart = true;
            }
            let ns = new.speed.clamp(0.1, 4.0);
            if (ns - *speed).abs() > 1e-6 {
                *speed = ns;
                if let Some(lp) = last_shown {
                    *anchor = Some((lp, win32::now_us()));
                }
            }
            *cfg = new;
        }
        Cmd::Reveal(insert, ack) => {
            *reveal = Some(insert);
            *reveal_ack = Some(ack);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn drain_cmds(
    cmd_rx: &Receiver<Cmd>,
    cfg: &mut VideoConfig,
    speed: &mut f32,
    anchor: &mut Option<(i64, u64)>,
    last_shown: Option<i64>,
    stop: &mut bool,
    restart: &mut bool,
    reveal: &mut Option<HWND>,
    reveal_ack: &mut Option<mpsc::SyncSender<()>>,
) {
    loop {
        match cmd_rx.try_recv() {
            Ok(cmd) => handle_cmd(
                cmd, cfg, speed, anchor, last_shown, stop, restart, reveal, reveal_ack,
            ),
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => {
                *stop = true;
                break;
            }
        }
    }
}

enum Player {
    Cpu(CpuPlayer),
    Gpu(crate::video_gpu::GpuVideo),
}

struct CpuPlayer {
    decoder: Decoder,
    fw: usize,
    fh: usize,
    native: Vec<u8>,
    scratch: Vec<u8>,
    panes: Vec<PaneWin>,
    below: HWND,
}

impl Drop for CpuPlayer {
    fn drop(&mut self) {
        unsafe {
            destroy_panes(&mut self.panes);
        }
    }
}

enum Step {
    Frame(Option<i64>),
    End,
    Skip,
}

impl Player {
    unsafe fn open_cpu(
        path: &Path,
        mode: VideoFit,
        insert_below: HWND,
        visible: bool,
    ) -> Result<Player> {
        let decoder = Decoder::open(path)?;
        let fw = decoder.src_w as usize;
        let fh = decoder.src_h as usize;
        let native = vec![0u8; fw * fh * 4];
        let (panes, below) = build_panes(
            insert_below,
            fw as i32,
            fh as i32,
            mode,
            native.as_ptr(),
            visible,
        )?;
        Ok(Player::Cpu(CpuPlayer {
            decoder,
            fw,
            fh,
            native,
            scratch: Vec::new(),
            panes,
            below,
        }))
    }

    unsafe fn read(&mut self) -> Result<Step> {
        match self {
            Player::Cpu(c) => {
                let CpuPlayer {
                    decoder,
                    fw,
                    fh,
                    native,
                    scratch,
                    ..
                } = c;
                let mut got_pts: Option<i64> = None;
                let res = decoder.read_into(|ts, base, pitch| {
                    render_frame(
                        decoder,
                        base,
                        pitch,
                        scratch,
                        native.as_mut_ptr(),
                        *fw * 4,
                        *fw,
                        *fh,
                    );
                    got_pts = Some(ts);
                });
                match res? {
                    Read::Frame => Ok(match got_pts {
                        Some(ts) => Step::Frame(Some(ts)),
                        None => Step::Skip,
                    }),
                    Read::End => Ok(Step::End),
                    Read::Skip => Ok(Step::Skip),
                }
            }
            Player::Gpu(g) => {
                let (read, pts) = g.read()?;
                Ok(match read {
                    crate::video_gpu::GpuRead::Frame => Step::Frame(pts),
                    crate::video_gpu::GpuRead::End => Step::End,
                    crate::video_gpu::GpuRead::Skip => Step::Skip,
                })
            }
        }
    }

    unsafe fn present(&mut self) -> Result<()> {
        match self {
            Player::Cpu(c) => {
                let bits = c.native.as_ptr();
                for p in &mut c.panes {
                    p.info.bits = bits;
                }
                for p in &c.panes {
                    let _ = InvalidateRect(p.hwnd, std::ptr::null(), 0);
                    let _ = UpdateWindow(p.hwnd);
                }
                Ok(())
            }
            Player::Gpu(g) => g.present(),
        }
    }

    unsafe fn show(&mut self, insert_after: HWND) {
        match self {
            Player::Cpu(c) => {
                let slot = insert_after != 0 && IsWindow(insert_after) != 0;
                for p in &c.panes {
                    if slot {
                        SetWindowPos(
                            p.hwnd,
                            insert_after,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                    ShowWindow(p.hwnd, SW_SHOWNOACTIVATE);
                    let _ = InvalidateRect(p.hwnd, std::ptr::null(), 0);
                    let _ = UpdateWindow(p.hwnd);
                }
            }
            Player::Gpu(g) => g.show(insert_after),
        }
    }

    unsafe fn pump_messages(&self) {
        match self {
            Player::Cpu(c) => {
                for p in &c.panes {
                    win32::pump_window(p.hwnd);
                }
            }
            Player::Gpu(g) => g.pump_messages(),
        }
    }

    unsafe fn keep_on_top(&self) {
        match self {
            Player::Cpu(c) => {
                for p in &c.panes {
                    if let Some(anchor) = win32::safe_slot_above(p.hwnd, c.below, PANE_CLASS) {
                        SetWindowPos(
                            p.hwnd,
                            anchor,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                }
            }
            Player::Gpu(g) => g.keep_on_top(),
        }
    }

    unsafe fn rewind(&mut self) -> Result<()> {
        match self {
            Player::Cpu(c) => c.decoder.rewind(),
            Player::Gpu(g) => g.rewind(),
        }
    }

    unsafe fn alive(&self) -> bool {
        match self {
            Player::Cpu(c) => !c.panes.is_empty() && c.panes.iter().all(|p| IsWindow(p.hwnd) != 0),
            Player::Gpu(g) => g.alive(),
        }
    }
}

enum PlayExit {
    Stop,
    Restart,
    GpuFallback(String),
    Fatal(String),
}

fn player_exit(player: &Player, err: anyhow::Error) -> PlayExit {
    match player {
        Player::Gpu(_) => PlayExit::GpuFallback(format!("{err:#}")),
        Player::Cpu(_) => PlayExit::Fatal(format!("{err:#}")),
    }
}

fn debug_video() -> bool {
    std::env::var_os("WALLO_DEBUG_VIDEO").is_some()
}

#[allow(clippy::too_many_arguments)]
fn engine_thread(
    path: PathBuf,
    _rect: Rect,
    mut cfg: VideoConfig,
    mut insert_below: HWND,
    cmd_rx: Receiver<Cmd>,
    event_tx: Sender<EngineEvent>,
    hidden_start: bool,
) {
    let _com = ComGuard::new();
    let host = match unsafe { create_host() } {
        Ok(h) => h,
        Err(e) => {
            let _ = event_tx.send(EngineEvent::Failed(format!("{e:#}")));
            return;
        }
    };
    win32::time_period_begin();
    let mut ready_sent = false;
    let mut prefer_gpu = true;
    let mut revealed_once = !hidden_start;

    'outer: loop {
        let mode = cfg.fit;
        let player = if prefer_gpu {
            match crate::video_gpu::GpuVideo::new(&path, mode, insert_below) {
                Ok(g) => {
                    insert_below = 0;
                    Player::Gpu(g)
                }
                Err(e) => {
                    if debug_video() {
                        eprintln!(
                            "wallo: hardware video unavailable ({e:#}); using software decode"
                        );
                    }
                    prefer_gpu = false;
                    match unsafe { Player::open_cpu(&path, mode, insert_below, revealed_once) } {
                        Ok(p) => {
                            insert_below = 0;
                            p
                        }
                        Err(e) => {
                            let _ = event_tx.send(EngineEvent::Failed(format!("{e:#}")));
                            break 'outer;
                        }
                    }
                }
            }
        } else {
            match unsafe { Player::open_cpu(&path, mode, insert_below, revealed_once) } {
                Ok(p) => {
                    insert_below = 0;
                    p
                }
                Err(e) => {
                    let _ = event_tx.send(EngineEvent::Failed(format!("{e:#}")));
                    break 'outer;
                }
            }
        };

        let exit = unsafe {
            let mut player = player;
            let mut speed = cfg.speed.clamp(0.1, 4.0);
            let mut anchor: Option<(i64, u64)> = None;
            let mut last_shown: Option<i64> = None;
            let mut paused_at: Option<u64> = None;
            let mut reanchor = true;
            let mut pending: Option<i64> = None;
            let mut first_presented = false;
            let mut stop = false;
            let mut restart = false;
            let mut reveal: Option<HWND> = revealed_once.then_some(0);
            let mut reveal_ack: Option<mpsc::SyncSender<()>> = None;
            let mut panes_shown = false;

            'play: loop {
                drain_cmds(
                    &cmd_rx,
                    &mut cfg,
                    &mut speed,
                    &mut anchor,
                    last_shown,
                    &mut stop,
                    &mut restart,
                    &mut reveal,
                    &mut reveal_ack,
                );
                if stop {
                    break PlayExit::Stop;
                }
                if restart {
                    break PlayExit::Restart;
                }
                pump_thread_messages(host.hwnd, &player);
                if (*host.state).rebuild || !player.alive() {
                    break PlayExit::Restart;
                }
                if panes_shown {
                    player.keep_on_top();
                }
                if let (Some(insert), true, false) = (reveal, first_presented, panes_shown) {
                    player.show(insert);
                    panes_shown = true;
                    revealed_once = true;
                    if let Some(ack) = reveal_ack.take() {
                        let _ = ack.send(());
                    }
                }

                if pending.is_none() {
                    match player.read() {
                        Ok(Step::Frame(Some(ts))) => {
                            pending = Some(ts);
                            if reanchor {
                                anchor = None;
                                reanchor = false;
                            }
                        }
                        Ok(Step::Frame(None)) | Ok(Step::Skip) => continue 'play,
                        Ok(Step::End) => {
                            if let Err(e) = player.rewind() {
                                break player_exit(&player, e);
                            }
                            reanchor = true;
                            continue 'play;
                        }
                        Err(e) => break player_exit(&player, e),
                    }
                }
                let Some(pts) = pending else {
                    continue 'play;
                };

                // Wait until the frame is due, watching for pause conditions,
                // commands and shell repairs on the way.
                loop {
                    drain_cmds(
                        &cmd_rx,
                        &mut cfg,
                        &mut speed,
                        &mut anchor,
                        last_shown,
                        &mut stop,
                        &mut restart,
                        &mut reveal,
                        &mut reveal_ack,
                    );
                    if stop || restart {
                        break;
                    }
                    pump_thread_messages(host.hwnd, &player);
                    if (*host.state).rebuild || !player.alive() {
                        restart = true;
                        break;
                    }
                    if panes_shown {
                        player.keep_on_top();
                    }
                    if let (Some(insert), true, false) = (reveal, first_presented, panes_shown) {
                        player.show(insert);
                        panes_shown = true;
                        revealed_once = true;
                        if let Some(ack) = reveal_ack.take() {
                            let _ = ack.send(());
                        }
                    }
                    let now = win32::now_us();
                    // The opening frame is always shown before pause rules
                    // apply, so a paused desktop never sits on an empty pane
                    // and startup never stalls waiting for Ready.
                    if first_presented && blocked(&*host.state, &cfg) {
                        if paused_at.is_none() {
                            paused_at = Some(now);
                        }
                        match cmd_rx.recv_timeout(Duration::from_millis(25)) {
                            Ok(cmd) => handle_cmd(
                                cmd,
                                &mut cfg,
                                &mut speed,
                                &mut anchor,
                                last_shown,
                                &mut stop,
                                &mut restart,
                                &mut reveal,
                                &mut reveal_ack,
                            ),
                            Err(RecvTimeoutError::Timeout) => {}
                            Err(RecvTimeoutError::Disconnected) => stop = true,
                        }
                        continue;
                    }
                    if let Some(t) = paused_at.take() {
                        let delta = now.saturating_sub(t);
                        if let Some(a) = anchor.as_mut() {
                            a.1 = a.1.saturating_add(delta);
                        }
                    }
                    if anchor.is_none() {
                        anchor = Some((pts, now));
                    }
                    let (apts, aus) = anchor.unwrap();
                    // Media Foundation timestamps are in 100 ns units.
                    let due = aus
                        .saturating_add(((pts - apts).max(0) as f64 / 10.0 / speed as f64) as u64);
                    if now >= due {
                        break;
                    }
                    let wait = (due - now).min(4_000);
                    match cmd_rx.recv_timeout(Duration::from_micros(wait)) {
                        Ok(cmd) => handle_cmd(
                            cmd,
                            &mut cfg,
                            &mut speed,
                            &mut anchor,
                            last_shown,
                            &mut stop,
                            &mut restart,
                            &mut reveal,
                            &mut reveal_ack,
                        ),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => stop = true,
                    }
                    if stop || restart {
                        break;
                    }
                }
                if stop {
                    break PlayExit::Stop;
                }
                if restart {
                    break PlayExit::Restart;
                }
                if let Err(e) = player.present() {
                    break player_exit(&player, e);
                }
                last_shown = Some(pts);
                pending = None;
                first_presented = true;
                if let (Some(insert), false) = (reveal, panes_shown) {
                    player.show(insert);
                    panes_shown = true;
                    revealed_once = true;
                    if let Some(ack) = reveal_ack.take() {
                        let _ = ack.send(());
                    }
                }
                if !ready_sent {
                    ready_sent = true;
                    let _ = event_tx.send(EngineEvent::Ready);
                }
            }
        };
        match exit {
            PlayExit::Stop => break 'outer,
            PlayExit::Restart => {
                unsafe {
                    if (*host.state).rebuild {
                        (*host.state).rebuild = false;
                    }
                }
                continue 'outer;
            }
            PlayExit::GpuFallback(msg) => {
                if debug_video() {
                    eprintln!(
                        "wallo: hardware video playback stopped ({msg}); using software decode"
                    );
                }
                prefer_gpu = false;
                insert_below = 0;
                continue 'outer;
            }
            // Fatal decode error: the panes are gone, so put the video's first
            // frame on the desktop before reporting the failure.
            PlayExit::Fatal(msg) => {
                if let Ok(bmp) = first_frame_bmp(&path, win32::virtual_screen(), cfg.fit) {
                    let _no_fade = win32::NoShellFade::new();
                    let _ = win32::set_wallpaper(&bmp);
                }
                let _ = event_tx.send(EngineEvent::Failed(msg));
                break 'outer;
            }
        }
    }
    unsafe {
        win32::time_period_end();
        destroy_host(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("docs")
            .join("demo.mp4")
    }

    #[test]
    fn converts_nv12_bt709() {
        let frame = [235u8, 16, 126, 235, 128, 128];
        let mut dst = [0u8; 16];
        unsafe {
            nv12_to_bgra(frame.as_ptr(), 2, 2, 2, dst.as_mut_ptr(), 8);
        }
        assert_eq!(&dst[0..4], &[255, 255, 255, 255]);
        assert_eq!(&dst[4..8], &[0, 0, 0, 255]);
        assert_eq!(&dst[8..12], &[128, 128, 128, 255]);
        assert_eq!(&dst[12..16], &[255, 255, 255, 255]);
    }

    #[test]
    fn decodes_first_frame() {
        let path = demo();
        if !path.is_file() || !ensure_mf() {
            return;
        }
        let (pixels, w, h) = first_frame_rgb(&path).expect("demo.mp4 should decode");
        assert!(w >= 100 && h >= 100, "unexpected frame size {w}x{h}");
        assert_eq!(pixels.len(), (w * h * 4) as usize);
        let bytes = &pixels[..4096];
        assert!(bytes.iter().any(|&b| b != 0), "frame should not be blank");
    }

    #[test]
    fn reads_multiple_frames_and_rewinds() {
        let path = demo();
        if !path.is_file() || !ensure_mf() {
            return;
        }
        let _com = ComGuard::new();
        unsafe {
            let dec = Decoder::open(&path).expect("open");
            let mut frames = 0;
            let mut last = 0i64;
            for _ in 0..240 {
                let mut ts = 0i64;
                match dec.read_into(|t, _, _| ts = t).expect("read") {
                    Read::Frame => {
                        frames += 1;
                        last = ts;
                    }
                    Read::End => break,
                    Read::Skip => {}
                }
            }
            assert!(frames > 10, "expected frames, got {frames}");
            assert!(last > 0, "timestamps should advance");
            dec.rewind().expect("rewind");
            let mut first = None;
            for _ in 0..2000 {
                let mut ts = 0i64;
                match dec.read_into(|t, _, _| ts = t).expect("read after rewind") {
                    Read::Frame => {
                        first = Some(ts);
                        break;
                    }
                    Read::End => break,
                    Read::Skip => {}
                }
            }
            assert!(
                first.is_some_and(|t| t < last),
                "rewind should restart: first={first:?} last={last}"
            );
        }
    }

    #[test]
    fn composes_and_scales_frames() {
        let path = demo();
        if !path.is_file() || !ensure_mf() {
            return;
        }
        let _com = ComGuard::new();
        unsafe {
            let dec = Decoder::open(&path).expect("open");
            let mons = [Rect {
                x: 0,
                y: 0,
                w: 1920,
                h: 1200,
            }];
            let (ow, oh) = out_dims(VideoFit::Cover, dec.src_w, dec.src_h, &mons);
            assert!(ow >= 1920 && oh >= 1200, "cover frame must cover {ow}x{oh}");
            let (ow, oh) = (ow as usize, oh as usize);
            let mut dst = vec![0u8; ow * oh * 4];
            let mut native = Vec::new();
            let mut rendered = false;
            for _ in 0..8 {
                match dec
                    .read_into(|_, base, pitch| {
                        render_frame(
                            &dec,
                            base,
                            pitch,
                            &mut native,
                            dst.as_mut_ptr(),
                            ow * 4,
                            ow,
                            oh,
                        );
                        rendered = true;
                    })
                    .expect("read")
                {
                    Read::Frame => {
                        if rendered {
                            break;
                        }
                    }
                    Read::End => break,
                    Read::Skip => {}
                }
            }
            assert!(rendered);
            assert!(dst.iter().any(|&b| b != 0));
            assert!(dst.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
        }
    }
}
