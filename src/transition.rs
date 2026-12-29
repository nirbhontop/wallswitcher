//! Wallpaper-only switch animations.
//!
//! The new frame is shown in one layered child window per monitor, slotted
//! into the shell's desktop window *underneath* the icon view. Icons, the
//! taskbar and every app window stay on top; only the wallpaper animates.
//!
//! The animation is a circle: a small disc of the new wallpaper opens in the
//! centre of each monitor and grows until it covers the old one.
//!
//! Cost model: each pane's pixels are read straight from the cached frame into
//! one DIB and painted once. Every animation frame afterwards only hands the
//! pane a new elliptic clip region, so DWM re-clips a surface it already has
//! and nothing is repainted. The DIBs live only for the duration of the switch. Frames are paced by
//! `DwmFlush` (vsync), so there is no busy loop and no 1 ms timer period.
//!
//! Once the circle covers everything the real wallpaper is set underneath,
//! the shell repaints out of sight, and the panes are removed.
//!
//! On Windows 11 24H2+ the shell applies a new wallpaper by creating a fresh
//! WorkerW directly under the icon view (above the panes) and fading it in
//! over the old one, regardless of the animation setting. The panes are put
//! back on top of any such window for the whole swap and stay up until the
//! old WorkerW is gone, so that fade plays entirely out of sight.

use crate::win32::{self, *};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::Once;

pub const DEFAULT_MS: u32 = 700;
pub const MIN_MS: u32 = 100;
pub const MAX_MS: u32 = 3000;

/// How long the opaque panes stay up after the wallpaper call returns, while
/// the shell repaints underneath, when there is no old WorkerW to watch.
const SETTLE_MS: u64 = 1000;
/// With an old WorkerW to watch: the longest wait for the shell's fade to
/// retire it, and the margin kept after it is gone.
const FADE_CAP_MS: u64 = 4000;
const FADE_MARGIN_MS: u64 = 150;
/// Poll period while guarding the panes' z-order during the swap.
const GUARD_MS: u32 = 2;
/// The circle opens at this fraction of the monitor's shorter side.
const START_RADIUS: f32 = 0.035;
const BMP_HEADER: u64 = 54;

pub enum Outcome {
    /// No animation host (no shell, unsupported layout): set it directly.
    Skipped,
    /// Animated; carries whether `SystemParametersInfoW` accepted the frame.
    Applied(bool),
}

struct Pane {
    hwnd: HWND,
    w: i32,
    h: i32,
    /// Memory DC holding this monitor's slice; WM_PAINT blits from it.
    mem_dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    shown: std::cell::Cell<bool>,
}

static REGISTER: Once = Once::new();
const CLASS: &str = "wallo_transition";

/// The running circle animation: the desktop host, the panes that carry the
/// reveal, and the message queue they share while they are on screen.
pub struct Stage {
    parent: HWND,
    below: HWND,
    panes: Vec<Pane>,
    quit: Option<WPARAM>,
}

impl Stage {
    /// WindowHandle the next pane should be slotted under so it stays beneath
    /// the reveal (or under the icon view when there is no reveal).
    pub fn below_pane(&self) -> HWND {
        self.panes.first().map(|p| p.hwnd).unwrap_or(self.below)
    }

    pub fn pump(&mut self) {
        unsafe { pump_panes(&self.panes, &mut self.quit) }
    }

    /// Keep the panes above the shell while waiting for `done` to turn true.
    /// Returns false when `timeout_ms` elapsed first.
    pub fn wait_until(&mut self, timeout_ms: u64, mut done: impl FnMut() -> bool) -> bool {
        let start = win32::now_ms();
        loop {
            if done() {
                return true;
            }
            if win32::now_ms().saturating_sub(start) >= timeout_ms {
                return done();
            }
            unsafe {
                MsgWaitForMultipleObjects(0, std::ptr::null(), 0, GUARD_MS, QS_ALLINPUT);
                pump_panes(&self.panes, &mut self.quit);
                keep_on_top(&self.panes, self.below);
            }
        }
    }

    /// Swap the real wallpaper underneath while the panes cover the desktop.
    /// The call runs on a worker so this thread keeps servicing the panes,
    /// whose input queue the shell's thread shares while they are parented to
    /// it. Explorer's own crossfade is suppressed until the panes are gone.
    pub fn set_wallpaper(&mut self, bmp: &Path) -> bool {
        unsafe {
            let _no_fade = win32::NoShellFade::new();
            // The wallpaper WorkerW showing the old image, when it is a
            // sibling of the panes (24H2+ layout). The shell retires it once
            // its fade to the new WorkerW has finished.
            let worker_class = wide("WorkerW");
            let old_bg = if self.below != 0 {
                FindWindowExW(self.parent, 0, worker_class.as_ptr(), std::ptr::null())
            } else {
                0
            };
            let path = bmp.to_path_buf();
            let worker = std::thread::spawn(move || win32::set_wallpaper(&path));
            let handle = worker.as_raw_handle() as isize;
            while !worker.is_finished() {
                MsgWaitForMultipleObjects(1, &handle, 0, GUARD_MS, QS_ALLINPUT);
                pump_panes(&self.panes, &mut self.quit);
                keep_on_top(&self.panes, self.below);
            }
            let ok = worker.join().unwrap_or(false);

            if ok {
                let start = win32::now_ms();
                let mut gone_at: Option<u64> = None;
                loop {
                    let now = win32::now_ms();
                    let done = if old_bg == 0 {
                        now >= start + SETTLE_MS
                    } else {
                        if gone_at.is_none()
                            && (IsWindow(old_bg) == 0 || IsWindowVisible(old_bg) == 0)
                        {
                            gone_at = Some(now);
                        }
                        gone_at.is_some_and(|t| now >= t + FADE_MARGIN_MS)
                            || now >= start + FADE_CAP_MS
                    };
                    if done {
                        break;
                    }
                    MsgWaitForMultipleObjects(0, std::ptr::null(), 0, GUARD_MS, QS_ALLINPUT);
                    pump_panes(&self.panes, &mut self.quit);
                    keep_on_top(&self.panes, self.below);
                }
            }
            ok
        }
    }
}

/// Animate `bmp` (a ready frame from the cache, sized to `screen`) in over the
/// current wallpaper. `on_start` runs right before the first animation frame,
/// so expensive next-wallpaper setup (such as opening the video player) can
/// overlap the reveal. Once the circle covers the desktop, `on_cover` runs with
/// the panes still on top; whatever it leaves underneath is what shows when
/// the circle is removed.
pub fn play_cover<S, F>(bmp: &Path, screen: Rect, ms: u32, on_start: S, on_cover: F) -> Outcome
where
    S: FnOnce(&mut Stage),
    F: FnOnce(&mut Stage) -> bool,
{
    unsafe {
        let Some((parent, below)) = find_host() else {
            return Outcome::Skipped;
        };
        REGISTER.call_once(|| {
            register_class(CLASS, wndproc);
        });

        let mut mons = win32::monitors();
        if mons.is_empty() {
            mons.push(screen);
        }
        let mut panes = Vec::with_capacity(mons.len());
        for m in mons {
            match Pane::create(parent, below, bmp, screen, m) {
                Some(p) => panes.push(p),
                None => {
                    drop(panes);
                    win32::detach_input_queue(parent);
                    return Outcome::Skipped;
                }
            }
        }
        let mut stage = Stage {
            parent,
            below,
            panes,
            quit: None,
        };
        on_start(&mut stage);

        let dur = (ms.clamp(MIN_MS, MAX_MS) as u64) * 1000;
        let start = win32::now_us();
        loop {
            let t = ((win32::now_us() - start) as f32 / dur as f32).min(1.0);
            for p in &stage.panes {
                p.frame(t);
            }
            stage.pump();
            keep_on_top(&stage.panes, stage.below);
            if t >= 1.0 {
                break;
            }
            if DwmFlush() < 0 {
                Sleep(8);
            }
        }

        let ok = on_cover(&mut stage);

        let Stage {
            parent,
            panes,
            mut quit,
            ..
        } = stage;
        drop(panes);
        win32::detach_input_queue(parent);
        pump_panes(&[], &mut quit);
        if let Some(code) = quit {
            PostQuitMessage(code as i32);
        }
        Outcome::Applied(ok)
    }
}

/// Animate `bmp` in over the current wallpaper and make it the wallpaper.
pub fn play(bmp: &Path, screen: Rect, ms: u32) -> Outcome {
    play_cover(bmp, screen, ms, |_| {}, |stage| stage.set_wallpaper(bmp))
}

impl Pane {
    /// One layered child per monitor, holding that monitor's slice of the
    /// frame. Returns `None` when the shell refuses a layered child (needs the
    /// Windows 8+ manifest) or the frame cannot be read.
    unsafe fn create(parent: HWND, below: HWND, bmp: &Path, screen: Rect, m: Rect) -> Option<Pane> {
        let screen_dc = GetDC(0);
        let mem_dc = CreateCompatibleDC(screen_dc);
        let dib = make_dib_bottom_up(screen_dc, m.w, m.h);
        ReleaseDC(0, screen_dc);
        let Some((dib, bits)) = dib else {
            DeleteDC(mem_dc);
            return None;
        };
        let old = SelectObject(mem_dc, dib);
        let mut pt = POINT { x: m.x, y: m.y };
        MapWindowPoints(0, parent, &mut pt, 1);
        let mut pane = Pane {
            hwnd: 0,
            w: m.w,
            h: m.h,
            mem_dc,
            dib,
            old,
            shown: std::cell::Cell::new(false),
        };
        let len = (m.w as usize) * (m.h as usize) * 4;
        if read_slice(bmp, screen, m, std::slice::from_raw_parts_mut(bits, len)).is_err() {
            pane.release();
            return None;
        }

        let class = wide(CLASS);
        pane.hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            class.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS,
            pt.x,
            pt.y,
            m.w,
            m.h,
            parent,
            0,
            hinstance(),
            std::ptr::null_mut(),
        );
        if pane.hwnd == 0 {
            pane.release();
            return None;
        }
        SetWindowLongPtrW(pane.hwnd, GWLP_USERDATA, mem_dc);
        // Invisible until the first frame; the shell's compositor owns the
        // blend from here, so later frames are just an opacity value.
        SetLayeredWindowAttributes(pane.hwnd, 0, 0, LWA_ALPHA);
        SetWindowPos(
            pane.hwnd,
            below,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        UpdateWindow(pane.hwnd);
        Some(pane)
    }

    unsafe fn release(&mut self) {
        if self.hwnd != 0 {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
            self.hwnd = 0;
        }
        if self.mem_dc != 0 {
            SelectObject(self.mem_dc, self.old);
            DeleteObject(self.dib);
            DeleteDC(self.mem_dc);
            self.mem_dc = 0;
        }
    }

    unsafe fn frame(&self, t: f32) {
        // The pane was painted in full at zero opacity; from the first frame
        // on it is opaque and only its clip changes. The window owns each
        // region it is given, and no redraw is requested: DWM just re-clips
        // the surface it already has.
        if t >= 1.0 {
            SetWindowRgn(self.hwnd, 0, 0);
        } else {
            let (wf, hf) = (self.w as f32, self.h as f32);
            let r0 = wf.min(hf) * START_RADIUS;
            let r1 = wf.hypot(hf) / 2.0 + 2.0;
            let r = (r0 + (r1 - r0) * ease_in_out(t)).round() as i32;
            let (cx, cy) = (self.w / 2, self.h / 2);
            SetWindowRgn(
                self.hwnd,
                CreateEllipticRgn(cx - r, cy - r, cx + r, cy + r),
                0,
            );
        }
        if !self.shown.replace(true) {
            SetLayeredWindowAttributes(self.hwnd, 0, 255, LWA_ALPHA);
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        unsafe { self.release() }
    }
}

/// The cache BMP is bottom-up with rows of `screen.w` pixels. A bottom-up DIB
/// of the monitor maps onto a contiguous run of file rows, so a monitor as
/// wide as the virtual screen is one read.
fn read_slice(bmp: &Path, screen: Rect, m: Rect, out: &mut [u8]) -> std::io::Result<()> {
    let mut file = File::open(bmp)?;
    let vw = screen.w as u64;
    let vh = screen.h as i64;
    let mx = (m.x - screen.x) as i64;
    let my = (m.y - screen.y) as i64;
    let first_row = vh - my - m.h as i64;
    if mx < 0 || first_row < 0 || mx + m.w as i64 > screen.w as i64 {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let stride = vw * 4;
    let row = m.w as usize * 4;
    let base = BMP_HEADER + first_row as u64 * stride + mx as u64 * 4;
    if row as u64 == stride {
        file.seek(SeekFrom::Start(base))?;
        return file.read_exact(out);
    }
    for (i, chunk) in out.chunks_exact_mut(row).enumerate() {
        file.seek(SeekFrom::Start(base + i as u64 * stride))?;
        file.read_exact(chunk)?;
    }
    Ok(())
}

/// The window that hosts the wallpaper, plus the sibling the panes must sit
/// directly below (the icon view), or 0 to sit on top of the host's children.
pub(crate) unsafe fn find_host() -> Option<(HWND, HWND)> {
    let progman_class = wide("Progman");
    let progman = FindWindowW(progman_class.as_ptr(), std::ptr::null());
    if progman == 0 {
        return None;
    }
    // Ask the shell to split the wallpaper into its own WorkerW (pre-24H2).
    // Harmless where that layout no longer exists.
    let mut result = 0usize;
    SendMessageTimeoutW(progman, 0x052C, 0, 0, SMTO_NORMAL, 1000, &mut result);

    let defview_class = wide("SHELLDLL_DefView");
    // Windows 11 24H2+: Progman owns both the icon view and the wallpaper
    // WorkerW as children. Slot in right under the icon view.
    let defview = FindWindowExW(progman, 0, defview_class.as_ptr(), std::ptr::null());
    if defview != 0 {
        return Some((progman, defview));
    }

    // Older layout: the icon view lives in a top-level WorkerW and the
    // wallpaper is drawn by the WorkerW right behind it.
    let worker_class = wide("WorkerW");
    let mut found: HWND = 0;
    let mut w = FindWindowExW(0, 0, worker_class.as_ptr(), std::ptr::null());
    while w != 0 {
        if FindWindowExW(w, 0, defview_class.as_ptr(), std::ptr::null()) != 0 {
            found = FindWindowExW(0, w, worker_class.as_ptr(), std::ptr::null());
            break;
        }
        w = FindWindowExW(0, w, worker_class.as_ptr(), std::ptr::null());
    }
    (found != 0).then_some((found, 0))
}

/// Put each pane back directly under the icon view (or on top of the host's
/// children) if the shell has slotted a window in above it.
unsafe fn keep_on_top(panes: &[Pane], below: HWND) {
    for p in panes {
        if GetWindow(p.hwnd, GW_HWNDPREV) != below {
            SetWindowPos(
                p.hwnd,
                below,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

/// Pump only this stage's panes, never the full thread queue: panes are
/// children of the shell's Progman window and share Explorer's input queue, so
/// a broad PeekMessage here would steal Alt+Tab and other shell input.
unsafe fn pump_panes(panes: &[Pane], quit: &mut Option<WPARAM>) {
    for p in panes {
        win32::pump_window(p.hwnd);
    }
    let mut msg = MSG::default();
    while PeekMessageW(&mut msg, 0, WM_QUIT, WM_QUIT, PM_REMOVE) != 0 {
        *quit = Some(msg.wParam);
    }
}

fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        let u = -2.0 * t + 2.0;
        1.0 - u * u * u / 2.0
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let src = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            if src != 0 {
                let r = ps.rcPaint;
                BitBlt(
                    dc,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    src,
                    r.left,
                    r.top,
                    SRCCOPY,
                );
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
