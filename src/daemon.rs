use crate::win32::*;
use crate::{config::Ctx, library, wallpaper};
use anyhow::{anyhow, Result};
use std::mem::zeroed;
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct DState {
    ctx: Ctx,
    busy: bool,
}

pub fn run(ctx: Ctx, open_gallery: bool) -> Result<()> {
    unsafe {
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

        let win_ok = RegisterHotKey(hwnd, 1, MOD_WIN | MOD_SHIFT, KEY_W) != 0;
        let ctrl_ok = RegisterHotKey(hwnd, 3, MOD_CONTROL | MOD_ALT, KEY_G) != 0;
        if !win_ok && !ctrl_ok {
            spawn_picker(&ctx);
            DestroyWindow(hwnd);
            return Ok(());
        }

        let state = Box::into_raw(Box::new(DState { ctx, busy: false }));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);

        let interval = (*state).ctx.settings.interval;
        if interval > 0 {
            SetTimer(hwnd, 2, (interval.min(86_400) * 1000) as u32, 0);
        }

        if open_gallery {
            spawn_picker(&(*state).ctx);
        }

        eprintln!(
            "wallo daemon: ctrl+alt+g or win+shift+w toggles the gallery{}",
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

        UnregisterHotKey(hwnd, 1);
        UnregisterHotKey(hwnd, 3);
        KillTimer(hwnd, 2);
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DState;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        DestroyWindow(hwnd);
        if !ptr.is_null() {
            drop(Box::from_raw(ptr));
        }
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
        match wallpaper::apply(&path) {
            Ok(()) => {
                st.ctx.settings.last = path.to_string_lossy().into_owned();
                st.ctx.save();
            }
            Err(e) => eprintln!("wallo: {e}"),
        }
    }
    st.busy = false;
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DState;
            if !ptr.is_null() && (wp == 1 || wp == 3) {
                toggle_picker(&*ptr);
            }
            0
        }
        WM_TIMER => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DState;
            if !ptr.is_null() && wp == 2 {
                rotate(&mut *ptr);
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
