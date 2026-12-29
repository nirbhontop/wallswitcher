#![allow(
    non_snake_case,
    non_camel_case_types,
    dead_code,
    clippy::upper_case_acronyms
)]

use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

pub type HWND = isize;
pub type HDC = isize;
pub type HBITMAP = isize;
pub type HGDIOBJ = isize;
pub type HFONT = isize;
pub type HBRUSH = isize;
pub type HRGN = isize;
pub type HMONITOR = isize;
pub type HKEY = isize;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type LRESULT = isize;
pub type WNDPROC = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SIZE {
    pub cx: i32,
    pub cy: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BLENDFUNCTION {
    pub BlendOp: u8,
    pub BlendFlags: u8,
    pub SourceConstantAlpha: u8,
    pub AlphaFormat: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BITMAPINFOHEADER {
    pub biSize: u32,
    pub biWidth: i32,
    pub biHeight: i32,
    pub biPlanes: u16,
    pub biBitCount: u16,
    pub biCompression: u32,
    pub biSizeImage: u32,
    pub biXPelsPerMeter: i32,
    pub biYPelsPerMeter: i32,
    pub biClrUsed: u32,
    pub biClrImportant: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BITMAPINFO {
    pub bmiHeader: BITMAPINFOHEADER,
    pub bmiColors: [u32; 1],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MONITORINFO {
    pub cbSize: u32,
    pub rcMonitor: RECT,
    pub rcWork: RECT,
    pub dwFlags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PAINTSTRUCT {
    pub hdc: HDC,
    pub fErase: i32,
    pub rcPaint: RECT,
    pub fRestore: i32,
    pub fIncUpdate: i32,
    pub rgbReserved: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct WNDCLASSW {
    pub style: u32,
    pub lpfnWndProc: Option<WNDPROC>,
    pub cbClsExtra: i32,
    pub cbWndExtra: i32,
    pub hInstance: isize,
    pub hIcon: isize,
    pub hCursor: isize,
    pub hbrBackground: isize,
    pub lpszMenuName: *const u16,
    pub lpszClassName: *const u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: u32,
    pub wParam: WPARAM,
    pub lParam: LPARAM,
    pub time: u32,
    pub pt: POINT,
    pub lPrivate: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GUID {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct TRACKMOUSEEVENT {
    pub cbSize: u32,
    pub dwFlags: u32,
    pub hwndTrack: HWND,
    pub dwHoverTime: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SYSTEM_POWER_STATUS {
    pub ACLineStatus: u8,
    pub BatteryFlag: u8,
    pub BatteryLifePercent: u8,
    pub SystemStatusFlag: u8,
    pub BatteryLifeTime: u32,
    pub BatteryFullLifeTime: u32,
}

#[repr(C)]
pub struct POWERBROADCAST_SETTING {
    pub PowerSetting: GUID,
    pub DataLength: u32,
    pub Data: [u8; 1],
}

#[repr(C)]
pub struct COPYDATASTRUCT {
    pub dwData: usize,
    pub cbData: u32,
    pub lpData: *const c_void,
}

pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_EX_TOPMOST: u32 = 0x0000_0008;
pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub const WS_EX_LAYERED: u32 = 0x0008_0000;
pub const WS_EX_NOREDIRECTIONBITMAP: u32 = 0x0020_0000;
pub const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
pub const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_DISABLED: u32 = 0x0800_0000;
pub const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
pub const WS_OVERLAPPED: u32 = 0x0000_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;

pub const SWP_NOSIZE: u32 = 0x0001;
pub const SWP_NOMOVE: u32 = 0x0002;
pub const SWP_NOZORDER: u32 = 0x0004;
pub const SWP_NOACTIVATE: u32 = 0x0010;
pub const SWP_SHOWWINDOW: u32 = 0x0040;
pub const SWP_NOOWNERZORDER: u32 = 0x0200;
pub const SWP_FRAMECHANGED: u32 = 0x0020;
pub const GW_HWNDPREV: u32 = 3;
pub const SMTO_NORMAL: u32 = 0x0000;
pub const QS_ALLINPUT: u32 = 0x04FF;
pub const WM_NCHITTEST: u32 = 0x0084;
pub const HTTRANSPARENT: LRESULT = -1;
pub const MA_NOACTIVATE: LRESULT = 3;
pub const LWA_ALPHA: u32 = 0x02;
pub const SRCCOPY: u32 = 0x00CC_0020;
pub const RGN_OR: i32 = 2;
pub const ALTERNATE: i32 = 1;

pub const ULW_ALPHA: u32 = 0x02;
pub const AC_SRC_OVER: u8 = 0x00;
pub const AC_SRC_ALPHA: u8 = 0x01;

pub const GWLP_USERDATA: i32 = -21;
pub const GWL_STYLE: i32 = -16;
pub const GWL_EXSTYLE: i32 = -20;
pub const SW_HIDE: i32 = 0;
pub const SW_SHOWNOACTIVATE: i32 = 4;
pub const SW_SHOW: i32 = 5;

pub const WM_DESTROY: u32 = 0x0002;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_MOUSEACTIVATE: u32 = 0x0021;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_HOTKEY: u32 = 0x0312;
pub const WM_QUIT: u32 = 0x0012;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_CONTEXTMENU: u32 = 0x007B;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_CAPTURECHANGED: u32 = 0x0215;
pub const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_COPYDATA: u32 = 0x004A;
pub const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
pub const WM_POWERBROADCAST: u32 = 0x0218;
pub const WM_DISPLAYCHANGE: u32 = 0x007E;
pub const WM_APP: u32 = 0x8000;
pub const ERROR_ALREADY_EXISTS: u32 = 183;

pub const PBT_POWERSETTINGCHANGE: u32 = 0x8013;
pub const DEVICE_NOTIFY_WINDOW_HANDLE: u32 = 0;
pub const NOTIFY_FOR_THIS_SESSION: u32 = 0;
pub const WTS_SESSION_LOCK: usize = 0x7;
pub const WTS_SESSION_UNLOCK: usize = 0x8;

pub const MONITOR_DEFAULTTONEAREST: u32 = 2;
pub const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
pub const DWMWA_CLOAKED: u32 = 14;
pub const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
pub const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
pub const DWMWCP_ROUND: i32 = 2;

pub const DT_LEFT: u32 = 0x0000;
pub const DT_CENTER: u32 = 0x0001;
pub const DT_RIGHT: u32 = 0x0002;
pub const DT_VCENTER: u32 = 0x0004;
pub const DT_WORDBREAK: u32 = 0x0010;
pub const DT_SINGLELINE: u32 = 0x0020;
pub const DT_NOPREFIX: u32 = 0x0800;
pub const DT_END_ELLIPSIS: u32 = 0x8000;

pub const PS_SOLID: i32 = 0;
pub const NULL_PEN: i32 = 8;
pub const LOGPIXELSX: i32 = 88;
pub const HALFTONE: i32 = 4;
pub const TME_LEAVE: u32 = 2;

pub const PM_REMOVE: u32 = 0x0001;
pub const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
pub const THREAD_PRIORITY_HIGHEST: i32 = 2;
pub const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;

pub const SPI_SETDESKWALLPAPER: u32 = 0x0014;
pub const SPI_GETWORKAREA: u32 = 0x0030;
pub const SPIF_UPDATEINIFILE: u32 = 0x01;
pub const SPIF_SENDCHANGE: u32 = 0x02;
pub const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
pub const SPI_SETCLIENTAREAANIMATION: u32 = 0x1043;

pub const SM_CXSCREEN: i32 = 0;
pub const SM_CYSCREEN: i32 = 1;
pub const SM_XVIRTUALSCREEN: i32 = 76;
pub const SM_YVIRTUALSCREEN: i32 = 77;
pub const SM_CXVIRTUALSCREEN: i32 = 78;
pub const SM_CYVIRTUALSCREEN: i32 = 79;

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const KEY_G: u32 = 0x47;

pub const VK_PRIOR: u32 = 0x21;
pub const VK_NEXT: u32 = 0x22;
pub const VK_END: u32 = 0x23;
pub const VK_HOME: u32 = 0x24;
pub const VK_LEFT: u32 = 0x25;
pub const VK_UP: u32 = 0x26;
pub const VK_RIGHT: u32 = 0x27;
pub const VK_DOWN: u32 = 0x28;
pub const VK_RETURN: u32 = 0x0D;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_R: u32 = 0x52;
pub const VK_F: u32 = 0x46;
pub const VK_S: u32 = 0x53;

pub const DIB_RGB_COLORS: u32 = 0;
pub const TRANSPARENT: i32 = 1;
pub const CLEARTYPE_QUALITY: u32 = 5;
pub const DEFAULT_CHARSET: u32 = 1;
pub const FW_NORMAL: i32 = 400;
pub const FW_SEMIBOLD: i32 = 600;
pub const MB_OK: u32 = 0x0000_0000;
pub const MB_ICONERROR: u32 = 0x0000_0010;
const IDC_ARROW: usize = 32512;
const HKEY_CURRENT_USER: HKEY = 0x8000_0001u32 as i32 as isize;

#[inline]
pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn path_wide(p: &Path) -> Vec<u16> {
    p.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn set_dpi_aware() {
    unsafe {
        if SetProcessDpiAwarenessContext(-4) == 0 {
            let _ = SetProcessDPIAware();
        }
    }
}

pub fn time_period_begin() {
    unsafe {
        let _ = timeBeginPeriod(1);
    }
}

pub fn time_period_end() {
    unsafe {
        let _ = timeEndPeriod(1);
    }
}

/// Pumps messages addressed to one window only. Windows parented across
/// processes share the shell's input queue, so `PeekMessageW(hwnd = 0)` there
/// could pull Explorer-owned messages (Alt+Tab, hotkeys, tray input) into this
/// thread instead of letting the shell handle them.
pub unsafe fn pump_window(hwnd: HWND) {
    use std::mem::zeroed;
    let mut msg: MSG = zeroed();
    while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
        if msg.message == WM_QUIT {
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

/// Class name of a window as a lossy `String` (empty when unavailable).
pub unsafe fn window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize])
}

/// Drops any lingering input-queue attachment to the window's owning thread.
/// Cross-thread `SetParent` children attach queues implicitly; once they are
/// gone, a long-lived message loop must not stay attached to the shell's queue.
pub unsafe fn detach_input_queue(hwnd: HWND) {
    if hwnd == 0 {
        return;
    }
    let current = GetCurrentThreadId();
    let target = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
    if target != 0 && target != current {
        let _ = AttachThreadInput(current, target, 0);
    }
}

/// Checks the wallpaper-layer panes above `pane`. Returns the sibling the pane
/// should be re-slotted directly under when a foreign window (such as a shell
/// wallpaper WorkerW) has been inserted above it. Transition panes and other
/// video panes belong to this layer and are skipped, so the guard never fights
/// a running reveal. Returns `None` while the pane's place is already valid.
pub unsafe fn safe_slot_above(pane: HWND, below: HWND, own_class: &str) -> Option<HWND> {
    if GetWindow(pane, GW_HWNDPREV) == below {
        return None;
    }
    let mut foreign = false;
    let mut anchor = below;
    let mut w = GetWindow(pane, GW_HWNDPREV);
    while w != 0 && w != below {
        let cls = window_class_name(w);
        if cls == "wallo_transition" {
            anchor = w;
            break;
        }
        if cls != own_class {
            foreign = true;
        }
        w = GetWindow(w, GW_HWNDPREV);
    }
    foreign.then_some(anchor)
}

pub fn now_ms() -> u64 {
    unsafe { GetTickCount64() }
}

pub fn now_us() -> u64 {
    use std::sync::OnceLock;
    static FREQ: OnceLock<u64> = OnceLock::new();
    let freq = *FREQ.get_or_init(|| unsafe {
        let mut f: i64 = 0;
        if QueryPerformanceFrequency(&mut f) != 0 && f > 0 {
            f as u64
        } else {
            0
        }
    });
    if freq == 0 {
        return now_ms() * 1000;
    }
    unsafe {
        let mut c: i64 = 0;
        QueryPerformanceCounter(&mut c);
        ((c as u128) * 1_000_000 / freq as u128) as u64
    }
}

/// Ask the scheduler to favour this process/thread (short-lived UI work).
pub fn boost_priority() {
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
}

/// Background warmers stay out of the way of visible work.
pub fn lower_thread_priority() {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

/// Release reused allocator pages back to the OS after a spike.
pub fn trim_working_set() {
    unsafe {
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}

/// Steal keyboard focus even when another app currently owns foreground.
pub fn force_foreground(hwnd: HWND) {
    unsafe {
        let current = GetCurrentThreadId();
        let fg = GetForegroundWindow();
        let fg_thread = if fg != 0 {
            GetWindowThreadProcessId(fg, std::ptr::null_mut())
        } else {
            0
        };
        let target = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
        let attach_fg = fg_thread != 0 && fg_thread != current;
        if attach_fg {
            AttachThreadInput(current, fg_thread, 1);
        }
        let attach_target = target != 0 && target != current && target != fg_thread;
        if attach_target {
            AttachThreadInput(current, target, 1);
        }
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetActiveWindow(hwnd);
        let _ = SetFocus(hwnd);
        if attach_target {
            AttachThreadInput(current, target, 0);
        }
        if attach_fg {
            AttachThreadInput(current, fg_thread, 0);
        }
    }
}

/// Pass the hotkey holder's foreground right to a child process.
pub fn allow_foreground(pid: u32) {
    unsafe {
        let _ = AllowSetForegroundWindow(pid);
    }
}

pub fn message_box(text: &str) {
    let message = wide(text);
    let caption = wide("wallo");
    unsafe {
        MessageBoxW(0, message.as_ptr(), caption.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

pub fn hinstance() -> isize {
    unsafe { GetModuleHandleW(std::ptr::null()) }
}

pub unsafe fn register_class(name: &str, proc: WNDPROC) -> u16 {
    let class = wide(name);
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance(),
        hIcon: 0,
        hCursor: LoadCursorW(0, IDC_ARROW as *const u16),
        hbrBackground: 0,
        lpszMenuName: std::ptr::null(),
        lpszClassName: class.as_ptr(),
    };
    RegisterClassW(&wc)
}

pub fn virtual_screen() -> Rect {
    unsafe {
        let mut x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let mut y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let mut w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let mut h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if w <= 0 || h <= 0 {
            x = 0;
            y = 0;
            w = GetSystemMetrics(SM_CXSCREEN);
            h = GetSystemMetrics(SM_CYSCREEN);
        }
        Rect { x, y, w, h }
    }
}

pub fn work_area() -> Rect {
    unsafe {
        let mut r = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut RECT as *mut c_void, 0);
        if r.right <= r.left || r.bottom <= r.top {
            return virtual_screen();
        }
        Rect {
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        }
    }
}

unsafe extern "system" fn monitor_cb(
    _hmon: HMONITOR,
    _dc: HDC,
    rc: *mut RECT,
    data: LPARAM,
) -> i32 {
    if rc.is_null() {
        return 1;
    }
    let r = &*rc;
    let out = &mut *(data as *mut Vec<Rect>);
    if r.right > r.left && r.bottom > r.top {
        out.push(Rect {
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        });
    }
    1
}

pub fn monitors() -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            0,
            std::ptr::null(),
            Some(monitor_cb),
            &mut out as *mut Vec<Rect> as isize,
        );
    }
    out.sort_by_key(|r| (r.y, r.x));
    out
}

fn bitmap_info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [0],
    }
}

pub unsafe fn make_dib_empty(dc: HDC, w: i32, h: i32) -> Option<(HBITMAP, *mut u8)> {
    let info = bitmap_info(w, h);
    let mut bits: *mut c_void = null_mut();
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
    if bmp == 0 || bits.is_null() {
        return None;
    }
    Some((bmp, bits as *mut u8))
}

/// Bottom-up 32-bpp DIB: its row order matches a BMP file on disk.
pub unsafe fn make_dib_bottom_up(dc: HDC, w: i32, h: i32) -> Option<(HBITMAP, *mut u8)> {
    let mut info = bitmap_info(w, h);
    info.bmiHeader.biHeight = h;
    let mut bits: *mut c_void = null_mut();
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
    if bmp == 0 || bits.is_null() {
        return None;
    }
    Some((bmp, bits as *mut u8))
}

pub fn set_wallpaper(path: &Path) -> bool {
    unsafe {
        set_wallpaper_style();
        let w = path_wide(path);
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            w.as_ptr() as *mut c_void,
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        ) != 0
    }
}

/// Turns off the shell's own wallpaper crossfade while alive. Explorer only
/// fades a wallpaper change when "animate controls and elements inside
/// windows" is on; the setting is flipped for this session only (never
/// written to the registry) and put back on drop.
pub struct NoShellFade {
    was_on: bool,
}

impl NoShellFade {
    pub fn new() -> NoShellFade {
        unsafe {
            let mut on: i32 = 0;
            let ok = SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                &mut on as *mut i32 as *mut c_void,
                0,
            ) != 0;
            let was_on = ok && on != 0;
            if was_on {
                SystemParametersInfoW(SPI_SETCLIENTAREAANIMATION, 0, std::ptr::null_mut(), 0);
            }
            NoShellFade { was_on }
        }
    }
}

impl Drop for NoShellFade {
    fn drop(&mut self) {
        if self.was_on {
            unsafe {
                // This action takes the BOOL itself in pvParam.
                let on = std::ptr::without_provenance_mut::<c_void>(1);
                SystemParametersInfoW(SPI_SETCLIENTAREAANIMATION, 0, on, 0);
            }
        }
    }
}

unsafe fn set_wallpaper_style() {
    let sub = wide("Control Panel\\Desktop");
    let mut key: HKEY = 0;
    if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, 0x0002, &mut key) != 0 {
        return;
    }
    let name_style = wide("WallpaperStyle");
    let name_tile = wide("TileWallpaper");
    let style: Vec<u16> = "10\0".encode_utf16().collect();
    let tile: Vec<u16> = "0\0".encode_utf16().collect();
    let _ = RegSetValueExW(
        key,
        name_style.as_ptr(),
        0,
        1,
        style.as_ptr() as *const u8,
        (style.len() * 2) as u32,
    );
    let _ = RegSetValueExW(
        key,
        name_tile.as_ptr(),
        0,
        1,
        tile.as_ptr() as *const u8,
        (tile.len() * 2) as u32,
    );
    RegCloseKey(key);
}

#[link(name = "user32")]
extern "system" {
    pub fn SystemParametersInfoW(
        uAction: u32,
        uParam: u32,
        pvParam: *mut c_void,
        fWinIni: u32,
    ) -> i32;
    pub fn RegisterClassW(wc: *const WNDCLASSW) -> u16;
    pub fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: HWND,
        menu: isize,
        inst: isize,
        param: *mut c_void,
    ) -> HWND;
    pub fn DefWindowProcW(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT;
    pub fn DestroyWindow(hwnd: HWND) -> i32;
    pub fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    pub fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    pub fn TranslateMessage(msg: *const MSG) -> i32;
    pub fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    pub fn PostQuitMessage(code: i32);
    pub fn SetTimer(hwnd: HWND, id: usize, ms: u32, cb: usize) -> usize;
    pub fn KillTimer(hwnd: HWND, id: usize) -> i32;
    pub fn UpdateLayeredWindow(
        hwnd: HWND,
        dst: HDC,
        pos: *const POINT,
        size: *const SIZE,
        src: HDC,
        src_pos: *const POINT,
        key: u32,
        blend: *const BLENDFUNCTION,
        flags: u32,
    ) -> i32;
    pub fn GetDC(hwnd: HWND) -> HDC;
    pub fn ReleaseDC(hwnd: HWND, dc: HDC) -> i32;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn EnumDisplayMonitors(
        dc: HDC,
        clip: *const RECT,
        cb: Option<unsafe extern "system" fn(HMONITOR, HDC, *mut RECT, LPARAM) -> i32>,
        data: LPARAM,
    ) -> i32;
    pub fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
    pub fn SetProcessDPIAware() -> i32;
    pub fn RegisterHotKey(hwnd: HWND, id: i32, mods: u32, vk: u32) -> i32;
    pub fn UnregisterHotKey(hwnd: HWND, id: i32) -> i32;
    pub fn SetForegroundWindow(hwnd: HWND) -> i32;
    pub fn SetFocus(hwnd: HWND) -> HWND;
    pub fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: i32) -> i32;
    pub fn SetWindowLongPtrW(hwnd: HWND, index: i32, value: isize) -> isize;
    pub fn GetWindowLongPtrW(hwnd: HWND, index: i32) -> isize;
    pub fn GetModuleHandleW(name: *const u16) -> isize;
    pub fn CreateRoundRectRgn(l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> HRGN;
    pub fn SetWindowRgn(hwnd: HWND, rgn: HRGN, redraw: i32) -> i32;
    pub fn LoadCursorW(inst: isize, name: *const u16) -> isize;
    pub fn BeginPaint(hwnd: HWND, ps: *mut PAINTSTRUCT) -> HDC;
    pub fn EndPaint(hwnd: HWND, ps: *const PAINTSTRUCT) -> i32;
    pub fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, flags: u32) -> i32;
    pub fn FindWindowW(class: *const u16, title: *const u16) -> HWND;
    pub fn PostMessageW(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> i32;
    pub fn PeekMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32, remove: u32) -> i32;
    pub fn GetForegroundWindow() -> HWND;
    pub fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32;
    pub fn AttachThreadInput(attach: u32, to: u32, join: i32) -> i32;
    pub fn BringWindowToTop(hwnd: HWND) -> i32;
    pub fn SetActiveWindow(hwnd: HWND) -> HWND;
    pub fn AllowSetForegroundWindow(pid: u32) -> i32;
    pub fn RegisterWindowMessageW(name: *const u16) -> u32;
    pub fn FindWindowExW(parent: HWND, after: HWND, class: *const u16, title: *const u16) -> HWND;
    pub fn GetWindow(hwnd: HWND, cmd: u32) -> HWND;
    pub fn IsWindow(hwnd: HWND) -> i32;
    pub fn IsWindowVisible(hwnd: HWND) -> i32;
    pub fn SendMessageTimeoutW(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> LRESULT;
    pub fn MapWindowPoints(from: HWND, to: HWND, pts: *mut POINT, count: u32) -> i32;
    pub fn SetParent(child: HWND, parent: HWND) -> HWND;
    pub fn SetWindowPos(
        hwnd: HWND,
        after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> i32;
    pub fn MsgWaitForMultipleObjects(
        count: u32,
        handles: *const isize,
        wait_all: i32,
        ms: u32,
        wake: u32,
    ) -> u32;
    pub fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> i32;
    pub fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> i32;
    pub fn AdjustWindowRectEx(rect: *mut RECT, style: u32, menu: i32, ex: u32) -> i32;
    pub fn IsZoomed(hwnd: HWND) -> i32;
    pub fn IsIconic(hwnd: HWND) -> i32;
    pub fn GetClassNameW(hwnd: HWND, buf: *mut u16, max: i32) -> i32;
    pub fn MonitorFromWindow(hwnd: HWND, flags: u32) -> HMONITOR;
    pub fn GetMonitorInfoW(hmon: HMONITOR, info: *mut MONITORINFO) -> i32;
    pub fn SetCapture(hwnd: HWND) -> HWND;
    pub fn ReleaseCapture() -> i32;
    pub fn TrackMouseEvent(ev: *mut TRACKMOUSEEVENT) -> i32;
    pub fn GetDpiForSystem() -> u32;
    pub fn GetDpiForWindow(hwnd: HWND) -> u32;
    pub fn RegisterPowerSettingNotification(
        recipient: isize,
        guid: *const GUID,
        flags: u32,
    ) -> isize;
    pub fn UnregisterPowerSettingNotification(handle: isize) -> i32;
    pub fn SetWindowTextW(hwnd: HWND, text: *const u16) -> i32;
}

#[link(name = "user32")]
extern "system" {
    pub fn SetLayeredWindowAttributes(hwnd: HWND, key: u32, alpha: u8, flags: u32) -> i32;
    pub fn UpdateWindow(hwnd: HWND) -> i32;
}

#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmFlush() -> i32;
    pub fn DwmSetWindowAttribute(hwnd: HWND, attr: u32, val: *const c_void, len: u32) -> i32;
    pub fn DwmGetWindowAttribute(hwnd: HWND, attr: u32, val: *mut c_void, len: u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(dc: HDC) -> HDC;
    pub fn CreateCompatibleBitmap(dc: HDC, w: i32, h: i32) -> HBITMAP;
    pub fn CreateDIBSection(
        dc: HDC,
        info: *const BITMAPINFO,
        usage: u32,
        bits: *mut *mut c_void,
        section: isize,
        offset: u32,
    ) -> HBITMAP;
    pub fn SelectObject(dc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    pub fn DeleteObject(obj: HGDIOBJ) -> i32;
    pub fn DeleteDC(dc: HDC) -> i32;
    pub fn CreateSolidBrush(color: u32) -> HBRUSH;
    pub fn FillRect(dc: HDC, rect: *const RECT, brush: HBRUSH) -> i32;
    pub fn FrameRect(dc: HDC, rect: *const RECT, brush: HBRUSH) -> i32;
    pub fn CreateFontW(
        h: i32,
        w: i32,
        esc: i32,
        orient: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out_prec: u32,
        clip_prec: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> HFONT;
    pub fn SetBkMode(dc: HDC, mode: i32) -> i32;
    pub fn SetTextColor(dc: HDC, color: u32) -> u32;
    pub fn TextOutW(dc: HDC, x: i32, y: i32, text: *const u16, len: i32) -> i32;
    pub fn GetStockObject(obj: i32) -> HGDIOBJ;
    pub fn CreateRectRgn(l: i32, t: i32, r: i32, b: i32) -> HRGN;
    pub fn CreateEllipticRgn(l: i32, t: i32, r: i32, b: i32) -> HRGN;
    pub fn CreatePolygonRgn(pts: *const POINT, count: i32, mode: i32) -> HRGN;
    pub fn CombineRgn(dst: HRGN, a: HRGN, b: HRGN, mode: i32) -> i32;
    pub fn BitBlt(
        dst: HDC,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: HDC,
        sx: i32,
        sy: i32,
        rop: u32,
    ) -> i32;
    pub fn StretchBlt(
        dst: HDC,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: HDC,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        rop: u32,
    ) -> i32;
    pub fn SetStretchBltMode(dc: HDC, mode: i32) -> i32;
    pub fn StretchDIBits(
        dc: HDC,
        x_dst: i32,
        y_dst: i32,
        w_dst: i32,
        h_dst: i32,
        x_src: i32,
        y_src: i32,
        w_src: i32,
        h_src: i32,
        bits: *const c_void,
        info: *const BITMAPINFO,
        usage: u32,
        rop: u32,
    ) -> i32;
    pub fn DrawTextW(dc: HDC, text: *const u16, len: i32, rect: *mut RECT, format: u32) -> i32;
    pub fn SetBkColor(dc: HDC, color: u32) -> u32;
    pub fn CreatePen(style: i32, width: i32, color: u32) -> isize;
    pub fn RoundRect(dc: HDC, l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> i32;
    pub fn Ellipse(dc: HDC, l: i32, t: i32, r: i32, b: i32) -> i32;
    pub fn GetDeviceCaps(dc: HDC, index: i32) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegOpenKeyExW(
        key: HKEY,
        subkey: *const u16,
        options: u32,
        sam: u32,
        out: *mut HKEY,
    ) -> i32;
    pub fn RegSetValueExW(
        key: HKEY,
        name: *const u16,
        reserved: u32,
        ty: u32,
        data: *const u8,
        len: u32,
    ) -> i32;
    pub fn RegCloseKey(key: HKEY) -> i32;
}

#[link(name = "winmm")]
extern "system" {
    pub fn timeBeginPeriod(period: u32) -> u32;
    pub fn timeEndPeriod(period: u32) -> u32;
}

#[link(name = "psapi")]
extern "system" {
    pub fn EmptyWorkingSet(process: isize) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetTickCount64() -> u64;
    pub fn GetLastError() -> u32;
    pub fn Sleep(ms: u32);
    pub fn GetCurrentThreadId() -> u32;
    pub fn GetCurrentThread() -> isize;
    pub fn GetCurrentProcess() -> isize;
    pub fn SetPriorityClass(process: isize, class: u32) -> i32;
    pub fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    pub fn QueryPerformanceCounter(out: *mut i64) -> i32;
    pub fn QueryPerformanceFrequency(out: *mut i64) -> i32;
    pub fn CreateMutexW(attrs: *mut c_void, owner: i32, name: *const u16) -> isize;
    pub fn CloseHandle(handle: isize) -> i32;
    pub fn GetSystemPowerStatus(status: *mut SYSTEM_POWER_STATUS) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub fn SHQueryUserNotificationState(state: *mut u32) -> i32;
}

pub const QUNS_RUNNING_D3D_FULL_SCREEN: u32 = 3;
pub const QUNS_PRESENTATION_MODE: u32 = 4;

#[link(name = "wtsapi32")]
extern "system" {
    pub fn WTSRegisterSessionNotification(hwnd: HWND, flags: u32) -> i32;
    pub fn WTSUnRegisterSessionNotification(hwnd: HWND) -> i32;
}

#[link(name = "ole32")]
extern "system" {
    pub fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
    pub fn CoUninitialize();
}
