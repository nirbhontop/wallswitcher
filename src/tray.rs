//! System tray icon for the resident daemon.
//!
//! Lives in the daemon's hidden message window. Right-click opens a menu,
//! left-click or double-click toggles the gallery, and the icon is re-added
//! after an Explorer restart (TaskbarCreated).

#![allow(
    non_snake_case,
    non_upper_case_globals,
    dead_code,
    clippy::upper_case_acronyms
)]

use crate::win32::*;
use std::mem::zeroed;
use std::path::Path;

const WM_APP: u32 = 0x8000;
pub const WM_TRAY: u32 = WM_APP + 1;

const TRAY_ID: u32 = 1;

pub const MENU_GALLERY: usize = 1;
pub const MENU_NEXT: usize = 2;
pub const MENU_FOLDER: usize = 3;
pub const MENU_QUIT: usize = 4;
pub const MENU_SETTINGS: usize = 5;

const NIM_ADD: u32 = 0;
const NIM_DELETE: u32 = 2;
const NIF_MESSAGE: u32 = 0x01;
const NIF_ICON: u32 = 0x02;
const NIF_TIP: u32 = 0x04;

const MF_STRING: u32 = 0x0000;
const MF_SEPARATOR: u32 = 0x0800;
const TPM_RIGHTBUTTON: u32 = 0x0002;
const TPM_NONOTIFY: u32 = 0x0080;
const TPM_RETURNCMD: u32 = 0x0100;

const IMAGE_ICON: u32 = 1;
const SM_CXSMICON: i32 = 49;
const SW_SHOWNORMAL: i32 = 1;

const ICON_BYTES: &[u8] = include_bytes!("../assets/wallo.ico");

#[repr(C)]
struct NOTIFYICONDATAW {
    cbSize: u32,
    hWnd: HWND,
    uID: u32,
    uFlags: u32,
    uCallbackMessage: u32,
    hIcon: isize,
    szTip: [u16; 128],
    dwState: u32,
    dwStateMask: u32,
    szInfo: [u16; 256],
    uVersion: u32,
    szInfoTitle: [u16; 64],
    dwInfoFlags: u32,
    guidItem: [u8; 16],
    hBalloonIcon: isize,
}

type HMENU = isize;

pub struct Tray {
    hwnd: HWND,
    icon: isize,
    added: bool,
}

impl Tray {
    pub fn install(hwnd: HWND) -> Tray {
        let icon = unsafe { load_icon() };
        let mut tray = Tray {
            hwnd,
            icon,
            added: false,
        };
        tray.add();
        tray
    }

    pub fn add(&mut self) {
        let data = self.data();
        self.added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) != 0 };
    }

    pub fn remove(&mut self) {
        if self.added {
            let data = self.data();
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &data);
            }
            self.added = false;
        }
        if self.icon != 0 {
            unsafe {
                DestroyIcon(self.icon);
            }
            self.icon = 0;
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.hwnd;
        data.uID = TRAY_ID;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = self.icon;
        let tip = "wallo — ctrl+alt+g opens the gallery";
        let tip: Vec<u16> = tip.encode_utf16().take(127).collect();
        data.szTip[..tip.len()].copy_from_slice(&tip);
        data
    }
}

/// Modal context menu at the cursor. Returns the chosen command id, or 0.
pub fn menu(hwnd: HWND) -> usize {
    unsafe {
        let menu = CreatePopupMenu();
        if menu == 0 {
            return 0;
        }
        let gallery = wide("Open gallery");
        let next = wide("Next wallpaper");
        let settings = wide("Settings…");
        let open_folder = wide("Open wallpaper folder");
        let quit = wide("Quit wallo");
        AppendMenuW(menu, MF_STRING, MENU_GALLERY, gallery.as_ptr());
        AppendMenuW(menu, MF_STRING, MENU_NEXT, next.as_ptr());
        AppendMenuW(menu, MF_STRING, MENU_SETTINGS, settings.as_ptr());
        AppendMenuW(menu, MF_STRING, MENU_FOLDER, open_folder.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, MENU_QUIT, quit.as_ptr());
        SetMenuDefaultItem(menu, MENU_GALLERY as u32, 0);

        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        // Without this the menu refuses to close when the user clicks away.
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, 0x0000 /* WM_NULL */, 0, 0);
        cmd.max(0) as usize
    }
}

pub fn open_folder(path: &Path) {
    unsafe {
        // Explorer is launched by name on purpose: it ignores a broken
        // "Directory" file association and always opens the folder.
        let op = wide("open");
        let exe = wide("explorer.exe");
        let params = wide(&format!("\"{}\"", path.display()));
        ShellExecuteW(
            0,
            op.as_ptr(),
            exe.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

unsafe fn load_icon() -> isize {
    let size = GetSystemMetrics(SM_CXSMICON).max(16);
    // The exe carries the icon as resource id 1 (see assets/wallo.rc).
    let inst = GetModuleHandleW(std::ptr::null());
    let icon = LoadImageW(
        inst,
        std::ptr::without_provenance::<u16>(1),
        IMAGE_ICON,
        size,
        size,
        0,
    );
    if icon != 0 {
        return icon;
    }
    icon_from_bytes(ICON_BYTES, size)
}

/// Parse the embedded .ico and hand the best-matching frame to the shell.
unsafe fn icon_from_bytes(data: &[u8], want: i32) -> isize {
    if data.len() < 6 {
        return 0;
    }
    let count = u16::from_le_bytes([data[4], data[5]]) as usize;
    let mut best: Option<(usize, usize, usize)> = None; // bytes, offset, width
    for i in 0..count {
        let entry = 6 + i * 16;
        if entry + 16 > data.len() {
            break;
        }
        let width = if data[entry] == 0 {
            256
        } else {
            data[entry] as usize
        };
        let bytes = u32::from_le_bytes([
            data[entry + 8],
            data[entry + 9],
            data[entry + 10],
            data[entry + 11],
        ]) as usize;
        let offset = u32::from_le_bytes([
            data[entry + 12],
            data[entry + 13],
            data[entry + 14],
            data[entry + 15],
        ]) as usize;
        if offset + bytes > data.len() {
            continue;
        }
        let fits = width as i32 >= want;
        let replace = match best {
            None => true,
            Some((_, _, current)) => {
                let current_fits = current as i32 >= want;
                if fits != current_fits {
                    fits
                } else if fits {
                    width < current
                } else {
                    width > current
                }
            }
        };
        if replace {
            best = Some((bytes, offset, width));
        }
    }
    let Some((bytes, offset, width)) = best else {
        return 0;
    };
    let side = width.min(want as usize).max(16) as i32;
    CreateIconFromResourceEx(
        data[offset..].as_ptr(),
        bytes as u32,
        1,
        0x0003_0000,
        side,
        side,
        0,
    )
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(message: u32, data: *const NOTIFYICONDATAW) -> i32;
    fn ShellExecuteW(
        hwnd: HWND,
        op: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
    ) -> isize;
}

#[link(name = "user32")]
extern "system" {
    fn CreatePopupMenu() -> HMENU;
    fn AppendMenuW(menu: HMENU, flags: u32, id: usize, text: *const u16) -> i32;
    fn SetMenuDefaultItem(menu: HMENU, item: u32, pos: u32) -> i32;
    fn TrackPopupMenu(
        menu: HMENU,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: HWND,
        rect: *const RECT,
    ) -> i32;
    fn DestroyMenu(menu: HMENU) -> i32;
    fn GetCursorPos(pt: *mut POINT) -> i32;
    fn LoadImageW(inst: isize, name: *const u16, ty: u32, cx: i32, cy: i32, load: u32) -> isize;
    fn CreateIconFromResourceEx(
        bits: *const u8,
        size: u32,
        icon: i32,
        version: u32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> isize;
    fn DestroyIcon(icon: isize) -> i32;
}
