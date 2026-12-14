use crate::win32::*;
use crate::{config::Ctx, library, tray, wallpaper};
use anyhow::{anyhow, Result};
use std::mem::zeroed;
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WM_TOGGLE: u32 = WM_APP + 2;

struct DState {
    ctx: Ctx,
    busy: bool,
    tray: tray::Tray,
    taskbar_created: u32,
}

struct Mutex(isize);

impl Drop for Mutex {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

enum Claim {
    First(Mutex),
    Running(HWND),
}

/// One daemon per session: the second launch just wakes the first one.
fn claim() -> Claim {
    unsafe {
        let name = wide("Local\\wallo-daemon");
        let handle = CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr());
        if handle != 0 && GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            let class = wide("wallo_daemon");
            let title = wide("wallo daemon");
            let hwnd = FindWindowW(class.as_ptr(), title.as_ptr());
            return Claim::Running(hwnd);
        }
        Claim::First(Mutex(handle))
    }
}

pub fn run(ctx: Ctx, open_gallery: bool) -> Result<()> {
    unsafe {
        let _mutex = match claim() {
            Claim::Running(hwnd) => {
                if hwnd != 0 {
                    let _ = PostMessageW(hwnd, WM_TOGGLE, 0, 0);
                }
                return Ok(());
            }
            Claim::First(mutex) => mutex,
        };

        register_class("wallo_daemon", wndproc);
        let class = wide("wallo_daemon");
        let title = wide("wallo daemon");
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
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
            return Err(anyhow!("daemon window failed ({})", GetLastError()));
        }

        let ctrl_ok = RegisterHotKey(hwnd, 3, MOD_CONTROL | MOD_ALT, KEY_G) != 0;
        if !ctrl_ok {
            spawn_picker(&ctx);
            DestroyWindow(hwnd);
            return Ok(());
        }

        let taskbar = wide("TaskbarCreated");
        let state = Box::into_raw(Box::new(DState {
            ctx,
            busy: false,
            tray: tray::Tray::install(hwnd),
            taskbar_created: RegisterWindowMessageW(taskbar.as_ptr()),
        }));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);

        let interval = (*state).ctx.settings.interval;
        if interval > 0 {
            SetTimer(hwnd, 2, (interval.min(86_400) * 1000) as u32, 0);
        }

        if open_gallery {
            spawn_picker(&(*state).ctx);
        }

        eprintln!(
            "wallo daemon: ctrl+alt+g toggles the gallery, tray icon in the notification area{}",
            if interval > 0 {
                format!(", rotating every {interval}s")
            } else {
                String::new()
            }
        );

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        UnregisterHotKey(hwnd, 3);
        KillTimer(hwnd, 2);
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DState;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        if !ptr.is_null() {
            (*ptr).tray.remove();
            drop(Box::from_raw(ptr));
        }
        DestroyWindow(hwnd);
    }
    Ok(())
}

fn spawn_picker(ctx: &Ctx) {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return,
    };
    let mut cmd = Command::new(exe);
    cmd.arg("--gallery");
    cmd.arg("--folder").arg(ctx.folder());
    if ctx.settings.recursive {
        cmd.arg("--recursive");
    }
    let transition = ctx.settings.transition.trim().to_ascii_lowercase();
    if crate::transition::NAMES.contains(&transition.as_str()) {
        cmd.arg("--transition").arg(transition);
    }
    cmd.arg("--transition-ms")
        .arg(ctx.settings.transition_ms.to_string());
    cmd.creation_flags(CREATE_NO_WINDOW);
    match cmd.spawn() {
        Ok(child) => allow_foreground(child.id()),
        Err(e) => eprintln!("wallo: could not open picker: {e}"),
    }
}

fn toggle_picker(st: &DState) {
    let class = wide("wallo_picker");
    let title = wide("wallo");
    let hwnd = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    } else if !st.busy {
        spawn_picker(&st.ctx);
    }
}

fn rotate(st: &mut DState) {
    if st.busy {
        return;
    }
    st.busy = true;
    let files = library::scan(&st.ctx.folder(), st.ctx.settings.recursive);
    if let Some(path) = library::next_after(&files, &st.ctx.settings.last, st.ctx.settings.shuffle)
    {
        let (kind, ms) = st.ctx.transition();
        match wallpaper::apply(&path, kind, ms) {
            Ok(()) => {
                st.ctx.settings.last = path.to_string_lossy().into_owned();
                st.ctx.save();
            }
            Err(e) => eprintln!("wallo: {e}"),
        }
    }
    st.busy = false;
}

unsafe fn on_tray(hwnd: HWND, st: &mut DState, event: u32) {
    match event {
        WM_RBUTTONUP | WM_CONTEXTMENU => {
            let folder = st.ctx.folder();
            match tray::menu(hwnd) {
                tray::MENU_GALLERY => toggle_picker(st),
                tray::MENU_NEXT => rotate(st),
                tray::MENU_FOLDER => tray::open_folder(&folder),
                tray::MENU_QUIT => {
                    DestroyWindow(hwnd);
                }
                _ => {}
            }
        }
        WM_LBUTTONUP | WM_LBUTTONDBLCLK => toggle_picker(st),
        _ => {}
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DState;
    if !ptr.is_null() && msg == (*ptr).taskbar_created && msg != 0 {
        // Explorer restarted; the shell dropped every icon, so re-register.
        (*ptr).tray.add();
        return 0;
    }
    match msg {
        WM_HOTKEY => {
            if !ptr.is_null() && wp == 3 {
                toggle_picker(&*ptr);
            }
            0
        }
        WM_TIMER => {
            if !ptr.is_null() && wp == 2 {
                rotate(&mut *ptr);
            }
            0
        }
        WM_TOGGLE => {
            if !ptr.is_null() {
                toggle_picker(&*ptr);
            }
            0
        }
        tray::WM_TRAY => {
            if !ptr.is_null() {
                on_tray(hwnd, &mut *ptr, (lp as usize & 0xFFFF) as u32);
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
