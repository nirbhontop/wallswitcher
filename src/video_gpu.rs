//! Hardware video playback through Media Foundation DXVA and D3D11's video
//! processor, presented on per-monitor DirectComposition swap chains.
//!
//! Decoding happens on the GPU into NV12 textures; the video processor scales
//! and converts them straight into BGRA swap-chain back buffers, so frames
//! never touch system memory. Pane windows use `WS_EX_NOREDIRECTIONBITMAP`,
//! avoiding an extra DWM redirection bitmap per monitor.

#![allow(
    non_snake_case,
    non_upper_case_globals,
    clippy::upper_case_acronyms,
    dead_code
)]

use crate::config::VideoFit;
use crate::win32::{
    self, hinstance, wide, BeginPaint, CreateWindowExW, DefWindowProcW, DestroyWindow, EndPaint,
    IsWindow, MapWindowPoints, ShowWindow, GWL_STYLE, HTTRANSPARENT, HWND, MA_NOACTIVATE,
    PAINTSTRUCT, POINT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_SHOWNOACTIVATE, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_PAINT, WS_CHILD,
    WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use anyhow::{anyhow, bail, Context, Result};
use std::ffi::c_void;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::Once;
use windows::core::{Interface, GUID as WinGuid, PCWSTR};
use windows::Win32::Foundation::{HMODULE, HWND as WHWND, RECT as WRECT, TRUE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11RenderTargetView, ID3D11Texture2D,
    ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
    ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_ALPHA_FILL_MODE_OPAQUE, D3D11_VIDEO_PROCESSOR_COLOR_SPACE,
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIDevice, IDXGIFactory2, IDXGISwapChain1, DXGI_PRESENT,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Media::MediaFoundation::{
    IMFDXGIBuffer, IMFDXGIDeviceManager, IMFMediaType, MFCreateAttributes,
    MFCreateDXGIDeviceManager, MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video,
    MFVideoFormat_NV12, MF_LOW_LATENCY, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
    MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READERF_ERROR, MF_SOURCE_READER_D3D_MANAGER, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Variant::VT_I8;

const GPU_PANE_CLASS: &str = "wallo_video_gpu";
const ALL_STREAMS: u32 = 0xFFFF_FFFE;
static GPU_PANE_REGISTER: Once = Once::new();

/// Result of reading one sample from the hardware reader.
pub enum GpuRead {
    Frame,
    End,
    Skip,
}

struct PendingFrame {
    /// Keeps the decoder's output surface alive until the next read.
    _sample: windows::Win32::Media::MediaFoundation::IMFSample,
    texture: ID3D11Texture2D,
    subresource: u32,
}

struct GpuPane {
    hwnd: HWND,
    swap: IDXGISwapChain1,
    _visual: IDCompositionVisual,
    _target: IDCompositionTarget,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    clear: bool,
}

impl Drop for GpuPane {
    fn drop(&mut self) {
        let hwnd = self.hwnd;
        self.hwnd = 0;
        if hwnd != 0 {
            unsafe {
                DestroyWindow(hwnd);
            }
        }
    }
}

/// One hardware player: D3D11 device, DXVA reader and a swap chain per monitor.
pub struct GpuVideo {
    // Drop order matters: decoder surfaces and composition visuals go before
    // the DXGI device manager and the D3D11 device they were created from.
    pending: Option<PendingFrame>,
    panes: Vec<GpuPane>,
    reader: windows::Win32::Media::MediaFoundation::IMFSourceReader,
    dcomp: IDCompositionDevice,
    manager: IMFDXGIDeviceManager,
    video_context: ID3D11VideoContext,
    video_device: ID3D11VideoDevice,
    context: ID3D11DeviceContext,
    device: ID3D11Device,
    width: u32,
    height: u32,
    stream: u32,
    shown: bool,
    /// Sibling the panes sit directly under (the icon view, or 0 for top of
    /// the host's children). Used to lift them back above any wallpaper
    /// WorkerW the shell slots in during a switch.
    below: HWND,
}

unsafe extern "system" fn gpu_pane_wndproc(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn create_device() -> Result<(
    ID3D11Device,
    ID3D11DeviceContext,
    ID3D11VideoDevice,
    ID3D11VideoContext,
    IMFDXGIDeviceManager,
)> {
    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
        .context("Direct3D 11 device creation failed")?;
    }
    let device = device.ok_or_else(|| anyhow!("Direct3D 11 device unavailable"))?;
    let context = context.ok_or_else(|| anyhow!("Direct3D 11 context unavailable"))?;
    if let Ok(mt) = device.cast::<ID3D10Multithread>() {
        unsafe {
            let _ = mt.SetMultithreadProtected(true);
        }
    }
    let video_device: ID3D11VideoDevice = device.cast().context("video device unavailable")?;
    let video_context: ID3D11VideoContext = context.cast().context("video context unavailable")?;
    let mut token = 0u32;
    let mut manager: Option<IMFDXGIDeviceManager> = None;
    unsafe {
        MFCreateDXGIDeviceManager(&mut token, &mut manager)
            .context("video device manager creation failed")?;
        let manager = manager.ok_or_else(|| anyhow!("video device manager unavailable"))?;
        manager
            .ResetDevice(&device, token)
            .context("video device manager reset failed")?;
        Ok((device, context, video_device, video_context, manager))
    }
}

fn open_reader(
    path: &Path,
    manager: &IMFDXGIDeviceManager,
) -> Result<(
    windows::Win32::Media::MediaFoundation::IMFSourceReader,
    u32,
    u32,
    DXGI_RATIONAL,
)> {
    let url = win32::path_wide(path);
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 4).context("reader attributes failed")?;
        let attrs = attrs.ok_or_else(|| anyhow!("reader attributes unavailable"))?;
        attrs
            .SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, manager)
            .context("hardware decode binding failed")?;
        let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
        let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
        let reader = MFCreateSourceReaderFromURL(PCWSTR::from_raw(url.as_ptr()), &attrs)
            .context("the video could not be opened")?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let _ = reader.SetStreamSelection(ALL_STREAMS, false);
        reader
            .SetStreamSelection(stream, true)
            .context("the file has no video stream")?;
        let mt: IMFMediaType = MFCreateMediaType().context("video media type failed")?;
        mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .context("video media type failed")?;
        mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
            .context("video media type failed")?;
        reader
            .SetCurrentMediaType(stream, None, &mt)
            .context("hardware video format unavailable")?;
        let cur = reader
            .GetCurrentMediaType(stream)
            .context("video format query failed")?;
        let size = cur
            .GetUINT64(&MF_MT_FRAME_SIZE)
            .context("video frame size unavailable")?;
        let width = (size >> 32) as u32;
        let height = (size & 0xFFFF_FFFF) as u32;
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            bail!("unsupported video frame size {width}x{height}");
        }
        let fps = cur
            .GetUINT64(&MF_MT_FRAME_RATE)
            .ok()
            .map(|p| DXGI_RATIONAL {
                Numerator: (p >> 32) as u32,
                Denominator: (p & 0xFFFF_FFFF) as u32,
            })
            .filter(|r| r.Numerator > 0 && r.Denominator > 0)
            .unwrap_or(DXGI_RATIONAL {
                Numerator: 30,
                Denominator: 1,
            });
        Ok((reader, width, height, fps))
    }
}

/// Source crop, destination rectangle and whether the background must be
/// cleared, for one monitor.
fn fit_rects(fit: VideoFit, fw: u32, fh: u32, mw: u32, mh: u32) -> (WRECT, WRECT, bool) {
    let full_src = WRECT {
        left: 0,
        top: 0,
        right: fw as i32,
        bottom: fh as i32,
    };
    let full_dst = WRECT {
        left: 0,
        top: 0,
        right: mw as i32,
        bottom: mh as i32,
    };
    match fit {
        VideoFit::Cover => {
            let (sx, sy, sw, sh) = if fw as u64 * mh as u64 >= mw as u64 * fh as u64 {
                let sw = ((fh as u64 * mw as u64 + mh as u64 / 2) / mh as u64).clamp(1, fw as u64)
                    as i32;
                ((fw as i32 - sw) / 2, 0, sw, fh as i32)
            } else {
                let sh = ((fw as u64 * mh as u64 + mw as u64 / 2) / mw as u64).clamp(1, fh as u64)
                    as i32;
                (0, (fh as i32 - sh) / 2, fw as i32, sh)
            };
            (
                WRECT {
                    left: sx,
                    top: sy,
                    right: sx + sw,
                    bottom: sy + sh,
                },
                full_dst,
                false,
            )
        }
        VideoFit::Contain => {
            let scale = (mw as f64 / fw as f64).min(mh as f64 / fh as f64);
            let dw = ((fw as f64 * scale).round() as i32).clamp(1, mw as i32);
            let dh = ((fh as f64 * scale).round() as i32).clamp(1, mh as i32);
            let dx = (mw as i32 - dw) / 2;
            let dy = (mh as i32 - dh) / 2;
            (
                full_src,
                WRECT {
                    left: dx,
                    top: dy,
                    right: dx + dw,
                    bottom: dy + dh,
                },
                true,
            )
        }
        VideoFit::Stretch => (full_src, full_dst, false),
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn build_pane(
    device: &ID3D11Device,
    video_device: &ID3D11VideoDevice,
    video_context: &ID3D11VideoContext,
    factory: &IDXGIFactory2,
    dcomp: &IDCompositionDevice,
    parent: HWND,
    insert: HWND,
    m: crate::win32::Rect,
    fw: u32,
    fh: u32,
    fps: DXGI_RATIONAL,
    fit: VideoFit,
) -> Result<GpuPane> {
    GPU_PANE_REGISTER.call_once(|| {
        win32::register_class(GPU_PANE_CLASS, gpu_pane_wndproc);
    });
    let class = wide(GPU_PANE_CLASS);
    let mw = m.w.max(1);
    let mh = m.h.max(1);
    // Create top-level first: a direct WS_CHILD creation under the raised
    // desktop host (which has no redirection bitmap) can fail.
    let hwnd = CreateWindowExW(
        WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        class.as_ptr(),
        std::ptr::null(),
        WS_POPUP | WS_CLIPSIBLINGS | WS_DISABLED,
        m.x,
        m.y,
        mw,
        mh,
        0,
        0,
        hinstance(),
        null_mut(),
    );
    if hwnd == 0 {
        bail!("the video pane window failed");
    }
    let cleanup = |hwnd: HWND| {
        DestroyWindow(hwnd);
    };
    let built = (|| -> Result<GpuPane> {
        win32::SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            (WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS) as isize,
        );
        let mut pt = POINT { x: m.x, y: m.y };
        MapWindowPoints(0, parent, &mut pt, 1);
        win32::SetParent(hwnd, parent);
        let _ = win32::SetWindowPos(
            hwnd,
            insert,
            pt.x,
            pt.y,
            mw,
            mh,
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: mw as u32,
            Height: mh as u32,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };
        let swap = factory
            .CreateSwapChainForComposition(device, &desc, None)
            .context("video swap chain failed")?;
        let unknown: windows::core::IUnknown = swap.cast()?;
        let visual = dcomp.CreateVisual().context("video visual failed")?;
        visual
            .SetContent(&unknown)
            .context("video visual content failed")?;
        let target = dcomp
            .CreateTargetForHwnd(WHWND(hwnd as *mut c_void), true)
            .context("video composition target failed")?;
        target
            .SetRoot(&visual)
            .context("video visual root failed")?;

        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: fps,
            InputWidth: fw,
            InputHeight: fh,
            OutputFrameRate: fps,
            OutputWidth: mw as u32,
            OutputHeight: mh as u32,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        let enumerator = video_device
            .CreateVideoProcessorEnumerator(&content)
            .context("video processor enumerator failed")?;
        let processor = video_device
            .CreateVideoProcessor(&enumerator, 0)
            .context("video processor failed")?;
        // BT.709 limited-range NV12 in, full-range BGRA out.
        let stream_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: (1 << 2) | (1 << 4),
        };
        let output_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: (1 << 2) | (2 << 4),
        };
        video_context.VideoProcessorSetStreamFrameFormat(
            &processor,
            0,
            D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        );
        video_context.VideoProcessorSetStreamColorSpace(&processor, 0, &stream_cs);
        video_context.VideoProcessorSetOutputColorSpace(&processor, &output_cs);
        video_context.VideoProcessorSetOutputAlphaFillMode(
            &processor,
            D3D11_VIDEO_PROCESSOR_ALPHA_FILL_MODE_OPAQUE,
            0,
        );
        let (src, dst, clear) = fit_rects(fit, fw, fh, mw as u32, mh as u32);
        let target_rect = WRECT {
            left: 0,
            top: 0,
            right: mw,
            bottom: mh,
        };
        video_context.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&src));
        video_context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&dst));
        video_context.VideoProcessorSetOutputTargetRect(&processor, true, Some(&target_rect));
        Ok(GpuPane {
            hwnd,
            swap,
            _visual: visual,
            _target: target,
            enumerator,
            processor,
            clear,
        })
    })();
    match built {
        Ok(p) => Ok(p),
        Err(e) => {
            cleanup(hwnd);
            Err(e)
        }
    }
}

impl GpuVideo {
    pub fn new(path: &Path, fit: VideoFit, insert_below: HWND) -> Result<GpuVideo> {
        let (device, context, video_device, video_context, manager) = create_device()?;
        let (reader, width, height, fps) = open_reader(path, &manager)?;
        let Some((parent, below)) = (unsafe { crate::transition::find_host() }) else {
            bail!("the desktop host window was not found");
        };
        let insert = if insert_below != 0 && unsafe { IsWindow(insert_below) } != 0 {
            insert_below
        } else {
            below
        };
        let mut mons = win32::monitors();
        if mons.is_empty() {
            mons.push(win32::virtual_screen());
        }
        let dxgi_device: IDXGIDevice = device.cast().context("DXGI device unavailable")?;
        let dcomp: IDCompositionDevice = unsafe {
            DCompositionCreateDevice(&dxgi_device).context("DirectComposition unavailable")?
        };
        let factory: IDXGIFactory2 =
            unsafe { CreateDXGIFactory1().context("DXGI factory unavailable")? };
        let mut panes = Vec::with_capacity(mons.len());
        for m in mons {
            let pane = unsafe {
                build_pane(
                    &device,
                    &video_device,
                    &video_context,
                    &factory,
                    &dcomp,
                    parent,
                    insert,
                    m,
                    width,
                    height,
                    fps,
                    fit,
                )
            }
            .context("video pane setup failed")?;
            panes.push(pane);
        }
        if panes.is_empty() {
            bail!("no monitors to present on");
        }
        unsafe {
            dcomp.Commit().context("video composition commit failed")?;
        }
        Ok(GpuVideo {
            pending: None,
            panes,
            reader,
            dcomp,
            manager,
            video_context,
            video_device,
            context,
            device,
            width,
            height,
            stream: MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
            shown: false,
            below,
        })
    }

    pub fn read(&mut self) -> Result<(GpuRead, Option<i64>)> {
        let mut flags = 0u32;
        let mut ts = 0i64;
        let mut sample = None;
        unsafe {
            self.reader
                .ReadSample(
                    self.stream,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut ts),
                    Some(&mut sample),
                )
                .context("video decode failed")?;
        }
        if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            bail!("the video stream reported an error");
        }
        let Some(sample) = sample else {
            let end = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
            return Ok((if end { GpuRead::End } else { GpuRead::Skip }, None));
        };
        let buffer = unsafe { sample.GetBufferByIndex(0) }.context("video frame buffer missing")?;
        let dxgi = buffer
            .cast::<IMFDXGIBuffer>()
            .context("video surface is not on the GPU")?;
        let mut raw: *mut c_void = null_mut();
        unsafe { dxgi.GetResource(&ID3D11Texture2D::IID, &mut raw) }
            .context("video surface query failed")?;
        if raw.is_null() {
            bail!("video surface unavailable");
        }
        let texture = unsafe { ID3D11Texture2D::from_raw(raw) };
        let subresource = unsafe { dxgi.GetSubresourceIndex() }.unwrap_or(0);
        self.pending = Some(PendingFrame {
            _sample: sample,
            texture,
            subresource,
        });
        Ok((GpuRead::Frame, Some(ts)))
    }

    pub fn present(&mut self) -> Result<()> {
        let Some(frame) = self.pending.take() else {
            bail!("no video frame to present");
        };
        for pane in &self.panes {
            self.present_pane(pane, &frame)?;
        }
        Ok(())
    }

    /// Makes the panes visible. Until this is called frames are still decoded
    /// and composed into the swap chains, just not shown on the desktop.
    /// `insert_after` (when valid) re-slots them directly under that sibling,
    /// which lifts them above any wallpaper WorkerW the shell created during
    /// the switch; 0 leaves their current z-order alone.
    pub fn show(&mut self, insert_after: HWND) {
        if self.shown {
            return;
        }
        self.shown = true;
        let slot = insert_after != 0 && unsafe { IsWindow(insert_after) } != 0;
        for pane in &self.panes {
            unsafe {
                if slot {
                    win32::SetWindowPos(
                        pane.hwnd,
                        insert_after,
                        0,
                        0,
                        0,
                        0,
                        win32::SWP_NOMOVE | win32::SWP_NOSIZE | win32::SWP_NOACTIVATE,
                    );
                }
                let _ = ShowWindow(pane.hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }

    fn present_pane(&self, pane: &GpuPane, frame: &PendingFrame) -> Result<()> {
        unsafe {
            let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV {
                        MipSlice: 0,
                        ArraySlice: frame.subresource,
                    },
                },
            };
            let mut input: Option<ID3D11VideoProcessorInputView> = None;
            self.video_device
                .CreateVideoProcessorInputView(
                    &frame.texture,
                    &pane.enumerator,
                    &in_desc,
                    Some(&mut input),
                )
                .context("video input view failed")?;
            let input = input.ok_or_else(|| anyhow!("video input view unavailable"))?;
            let back: ID3D11Texture2D = pane
                .swap
                .GetBuffer(0)
                .context("video back buffer unavailable")?;
            if pane.clear {
                let mut rtv: Option<ID3D11RenderTargetView> = None;
                self.device
                    .CreateRenderTargetView(&back, None, Some(&mut rtv))
                    .context("video clear view failed")?;
                if let Some(rtv) = &rtv {
                    self.context
                        .ClearRenderTargetView(rtv, &[0.0, 0.0, 0.0, 1.0]);
                }
            }
            let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                },
            };
            let mut output: Option<ID3D11VideoProcessorOutputView> = None;
            self.video_device
                .CreateVideoProcessorOutputView(
                    &back,
                    &pane.enumerator,
                    &out_desc,
                    Some(&mut output),
                )
                .context("video output view failed")?;
            let output = output.ok_or_else(|| anyhow!("video output view unavailable"))?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: TRUE,
                OutputIndex: 0,
                InputFrameOrField: 0,
                ..Default::default()
            };
            stream.pInputSurface = std::mem::ManuallyDrop::new(Some(input));
            let blt = self.video_context.VideoProcessorBlt(
                &pane.processor,
                &output,
                0,
                std::slice::from_ref(&stream),
            );
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            blt.context("video processor blit failed")?;
            pane.swap
                .Present(0, DXGI_PRESENT(0))
                .ok()
                .context("video present failed")?;
        }
        Ok(())
    }

    /// Keeps the visible panes above any wallpaper WorkerW the shell slots in,
    /// without disturbing the transition reveal panes that belong above them.
    pub fn keep_on_top(&self) {
        if !self.shown {
            return;
        }
        for pane in &self.panes {
            unsafe {
                if let Some(anchor) = win32::safe_slot_above(pane.hwnd, self.below, GPU_PANE_CLASS)
                {
                    win32::SetWindowPos(
                        pane.hwnd,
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
    }

    pub fn rewind(&mut self) -> Result<()> {
        self.pending = None;
        unsafe {
            let zero = WinGuid::zeroed();
            let mut pv: PROPVARIANT = std::mem::zeroed();
            let inner = &mut *pv.Anonymous.Anonymous;
            inner.vt = VT_I8;
            inner.Anonymous.hVal = 0;
            self.reader
                .SetCurrentPosition(&zero, &pv)
                .context("the video could not be rewound")?;
            let _ = self.reader.Flush(self.stream);
        }
        Ok(())
    }

    /// Pumps messages for this player's panes without touching the shared
    /// shell input queue.
    pub fn pump_messages(&self) {
        for pane in &self.panes {
            unsafe {
                win32::pump_window(pane.hwnd);
            }
        }
    }

    pub fn alive(&self) -> bool {
        !self.panes.is_empty() && self.panes.iter().all(|p| unsafe { IsWindow(p.hwnd) != 0 })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}
