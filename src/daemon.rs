use crate::config::Ctx;
use crate::win32::*;
use crate::{library, transition, tray, video, wallpaper};
use anyhow::{anyhow, bail, Result};
use std::ffi::c_void;
use std::mem::zeroed;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WM_TOGGLE: u32 = WM_APP + 2;
/// `COPYDATASTRUCT.dwData` tag for "apply this wallpaper file".
const COPYDATA_APPLY: usize = 0x5741_4C4C;

struct DState {
    ctx: Ctx,
    /// True while a switch (transition + video swap) is in flight.
    busy: bool,
    /// A switch that arrived while busy, handled right after.
    queued: Option<PathBuf>,
    tray: tray::Tray,
    taskbar_created: u32,
    reload_msg: u32,
    video: Option<video::VideoEngine>,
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

fn daemon_window() -> HWND {
    let class = wide("wallo_daemon");
    let title = wide("wallo daemon");
    unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) }
}

pub fn is_running() -> bool {
    daemon_window() != 0
}

/// One daemon per session: the second launch just wakes the first one.
fn claim() -> Claim {
    unsafe {
        let name = wide("Local\\wallo-daemon");
        let handle = CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr());
        if handle != 0 && GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            return Claim::Running(daemon_window());
        }
        Claim::First(Mutex(handle))
    }
}

/// Hand a wallpaper path to the running daemon. Blocks until the switch
/// (including its transition) is done.
pub fn send_apply(path: &Path) -> Result<()> {
    let hwnd = daemon_window();
    if hwnd == 0 {
        bail!("wallo daemon is not running");
    }
    unsafe { send_apply_to(hwnd, path) }
}

unsafe fn send_apply_to(hwnd: HWND, path: &Path) -> Result<()> {
    let bytes = path.to_string_lossy().into_owned().into_bytes();
    if bytes.is_empty() || bytes.len() > 30_000 {
        bail!("invalid wallpaper path");
    }
    let cds = COPYDATASTRUCT {
        dwData: COPYDATA_APPLY,
        cbData: bytes.len() as u32,
        lpData: bytes.as_ptr() as *const c_void,
    };
    let mut result = 0usize;
    let ok = SendMessageTimeoutW(
        hwnd,
        WM_COPYDATA,
        0,
        &cds as *const COPYDATASTRUCT as LPARAM,
        SMTO_NORMAL,
        30_000,
        &mut result,
    );
    if ok == 0 {
        bail!("the wallpaper host did not respond");
    }
    if result != 1 {
        bail!("the wallpaper host could not apply {}", path.display());
    }
    Ok(())
}

/// Launch a detached resident daemon that applies `path` right away. Used
/// when a video is set while no daemon owns the desktop yet.
pub fn spawn_apply(path: &Path) -> Result<()> {
    let exe = std::env::current_exe()?;
    let mut cmd = Command::new(exe);
    cmd.arg("--daemon").arg("--apply").arg(path);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn()?;
    Ok(())
}

/// Open the settings window as its own small process; it writes settings and
/// tells the daemon to reload.
pub fn spawn_settings() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut cmd = Command::new(exe);
    cmd.arg("--settings");
    cmd.creation_flags(CREATE_NO_WINDOW);
    let _ = cmd.spawn();
}

/// Tell the running daemon that settings.json changed.
pub fn notify_reload() {
    let hwnd = daemon_window();
    if hwnd == 0 {
        return;
    }
    unsafe {
        let name = wide("wallo_reload_settings");
        let msg = RegisterWindowMessageW(name.as_ptr());
        if msg != 0 {
            let _ = PostMessageW(hwnd, msg, 0, 0);
        }
    }
}

pub fn run(ctx: Ctx, open_gallery: bool, initial_apply: Option<PathBuf>) -> Result<()> {
    unsafe {
        let _mutex = match claim() {
            Claim::Running(hwnd) => {
                if let Some(path) = initial_apply {
                    let abs = std::path::absolute(&path).unwrap_or(path);
                    if hwnd == 0 {
                        return Err(anyhow!("wallo daemon is not responding"));
                    }
                    return send_apply_to(hwnd, &abs);
                }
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
        let reload = wide("wallo_reload_settings");
        let state = Box::into_raw(Box::new(DState {
            ctx,
            busy: false,
            queued: None,
            tray: tray::Tray::install(hwnd),
            taskbar_created: RegisterWindowMessageW(taskbar.as_ptr()),
            reload_msg: RegisterWindowMessageW(reload.as_ptr()),
            video: None,
        }));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);

        let interval = (*state).ctx.settings.interval;
        if interval > 0 {
            SetTimer(hwnd, 2, (interval.min(86_400) * 1000) as u32, 0);
        }

        if let Some(path) = initial_apply {
            let abs = std::path::absolute(&path).unwrap_or(path);
            if let Err(e) = apply_on_daemon(&mut *state, abs) {
                eprintln!("wallo: {e:#}");
            }
        } else {
            // Reboot / daemon restart: bring the last video wallpaper back.
            resume_video(&mut *state);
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
            // Leaving a video wallpaper: put its first frame on the desktop
            // while the video pane still covers everything, then tear the
            // player down so the static frame is already underneath.
            let poster_guard = if (*ptr).video.is_some() {
                let last = PathBuf::from(&(*ptr).ctx.settings.last);
                let guard = NoShellFade::new();
                if library::is_video(&last) {
                    if let Ok(bmp) = video::first_frame_bmp(
                        &last,
                        virtual_screen(),
                        (*ptr).ctx.settings.video_fit,
                    ) {
                        let _ = set_wallpaper(&bmp);
                    }
                }
                Some(guard)
            } else {
                None
            };
            drop(Box::from_raw(ptr));
            drop(poster_guard);
        }
        DestroyWindow(hwnd);
    }
    Ok(())
}

fn resume_video(st: &mut DState) {
    let last = PathBuf::from(&st.ctx.settings.last);
    if !library::is_video(&last) || !last.is_file() {
        return;
    }
    let rect = virtual_screen();
    let cfg = video::VideoConfig::from_settings(&st.ctx.settings);
    match video::VideoEngine::start(last, rect, cfg, 0) {
        Ok((engine, _events)) => st.video = Some(engine),
        Err(e) => eprintln!("wallo: video resume failed: {e:#}"),
    }
}

fn apply_on_daemon(st: &mut DState, path: PathBuf) -> Result<()> {
    if st.busy {
        st.queued = Some(path);
        return Ok(());
    }
    st.busy = true;
    let res = do_apply(st, &path);
    st.busy = false;
    if let Some(next) = st.queued.take() {
        if let Err(e) = apply_on_daemon(st, next) {
            eprintln!("wallo: {e:#}");
        }
    }
    res
}

fn do_apply(st: &mut DState, path: &Path) -> Result<()> {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if !abs.is_file() {
        bail!("file not found: {}", abs.display());
    }
    if library::is_video(&abs) {
        apply_video(st, &abs)
    } else {
        apply_image(st, &abs)
    }
}

fn apply_image(st: &mut DState, abs: &Path) -> Result<()> {
    let rect = virtual_screen();
    let bmp = wallpaper::prepare_frame(abs, rect)?;
    let ms = st.ctx.transition_ms();
    let had_video = st.video.is_some();
    let outcome = if had_video {
        transition::play_cover(
            &bmp,
            rect,
            ms,
            |_| {},
            |stage| {
                // The old video keeps playing under the growing circle; once the
                // circle covers everything it can be torn down before the swap.
                st.video = None;
                stage.set_wallpaper(&bmp)
            },
        )
    } else {
        transition::play(&bmp, rect, ms)
    };
    let ok = match outcome {
        transition::Outcome::Applied(ok) => ok,
        transition::Outcome::Skipped => {
            st.video = None;
            let _no_fade = NoShellFade::new();
            set_wallpaper(&bmp)
        }
    };
    if !ok {
        bail!("SystemParametersInfoW refused the wallpaper");
    }
    st.ctx.settings.last = abs.to_string_lossy().into_owned();
    st.ctx.save();
    trim_working_set();
    Ok(())
}

fn apply_video(st: &mut DState, abs: &Path) -> Result<()> {
    let rect = virtual_screen();
    let fit = st.ctx.settings.video_fit;
    let cfg = video::VideoConfig::from_settings(&st.ctx.settings);
    // Decode the reveal frame up front: a file the player cannot open must
    // leave the current wallpaper untouched.
    let bmp = video::first_frame_bmp(abs, rect, fit)?;
    let ms = st.ctx.transition_ms();
    struct PendingVideo {
        engine: Option<video::VideoEngine>,
        events: Option<std::sync::mpsc::Receiver<video::EngineEvent>>,
        failure: Option<String>,
    }
    let pending = std::cell::RefCell::new(PendingVideo {
        engine: None,
        events: None,
        failure: None,
    });
    let outcome = transition::play_cover(
        &bmp,
        rect,
        ms,
        |stage| {
            // Open the player hidden as the circle starts growing, so decoding
            // and GPU setup finish while the reveal is still animating.
            let mut p = pending.borrow_mut();
            match video::VideoEngine::start_deferred(
                abs.to_path_buf(),
                rect,
                cfg.clone(),
                stage.below_pane(),
            ) {
                Ok((engine, rx)) => {
                    p.engine = Some(engine);
                    p.events = Some(rx);
                }
                Err(e) => p.failure = Some(format!("{e:#}")),
            }
        },
        |stage| {
            st.video = None;
            // No wallpaper write here: applying the static frame would make
            // the shell slot a fresh WorkerW above the playing pane and flash
            // the first frame. The pane covers the old wallpaper; the poster
            // is written only when the video stops (quit / fallback).
            let mut p = pending.borrow_mut();
            let verdict = {
                let Some(rx) = p.events.as_ref() else {
                    return false;
                };
                let mut verdict: Option<Result<(), String>> = None;
                stage.wait_until(10_000, || match rx.try_recv() {
                    Ok(video::EngineEvent::Ready) => {
                        verdict = Some(Ok(()));
                        true
                    }
                    Ok(video::EngineEvent::Failed(e)) => {
                        verdict = Some(Err(e));
                        true
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        verdict = Some(Err("the video player stopped".into()));
                        true
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => false,
                });
                verdict
            };
            match verdict {
                Some(Ok(())) => {
                    if let Some(engine) = p.engine.as_ref() {
                        engine.reveal(stage.below_pane());
                    }
                    true
                }
                Some(Err(e)) => {
                    p.failure = Some(e);
                    p.engine = None;
                    p.events = None;
                    false
                }
                // Still buffering after ten seconds: let the reveal complete
                // and the video appear as soon as its first frame lands.
                None => {
                    if let Some(engine) = p.engine.as_ref() {
                        engine.reveal(stage.below_pane());
                    }
                    true
                }
            }
        },
    );
    let mut pending = pending.into_inner();
    match outcome {
        transition::Outcome::Applied(_) => {
            if let Some(engine) = pending.engine.take() {
                st.video = Some(engine);
            } else if let Some(e) = pending.failure.take() {
                bail!("{e}");
            } else {
                bail!("the video wallpaper could not be started");
            }
        }
        transition::Outcome::Skipped => {
            st.video = None;
            let (engine, events) =
                video::VideoEngine::start(abs.to_path_buf(), rect, cfg.clone(), 0)?;
            let mut verdict: Option<Result<(), String>> = None;
            let deadline = now_ms() + 10_000;
            while verdict.is_none() && now_ms() < deadline {
                match events.try_recv() {
                    Ok(video::EngineEvent::Ready) => verdict = Some(Ok(())),
                    Ok(video::EngineEvent::Failed(e)) => verdict = Some(Err(e)),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        verdict = Some(Err("the video player stopped".into()))
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => unsafe { Sleep(5) },
                }
            }
            match verdict {
                Some(Err(e)) => bail!("{e}"),
                _ => st.video = Some(engine),
            }
        }
    }
    st.ctx.settings.last = abs.to_string_lossy().into_owned();
    st.ctx.save();
    Ok(())
}

fn reload(st: &mut DState, hwnd: HWND) {
    let fresh = st.ctx.reload();
    st.ctx.settings = fresh.settings;
    unsafe {
        KillTimer(hwnd, 2);
        let interval = st.ctx.settings.interval;
        if interval > 0 {
            SetTimer(hwnd, 2, (interval.min(86_400) * 1000) as u32, 0);
        }
    }
    let cfg = video::VideoConfig::from_settings(&st.ctx.settings);
    if let Some(v) = st.video.as_mut() {
        v.update(cfg);
    }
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
    let files = library::scan(&st.ctx.folder(), st.ctx.settings.recursive);
    if let Some(path) = library::next_after(&files, &st.ctx.settings.last, st.ctx.settings.shuffle)
    {
        if let Err(e) = apply_on_daemon(st, path) {
            eprintln!("wallo: {e:#}");
        }
    }
}

unsafe fn on_tray(hwnd: HWND, st: &mut DState, event: u32) {
    match event {
        WM_RBUTTONUP | WM_CONTEXTMENU => {
            let folder = st.ctx.folder();
            match tray::menu(hwnd) {
                tray::MENU_GALLERY => toggle_picker(st),
                tray::MENU_NEXT => rotate(st),
                tray::MENU_SETTINGS => spawn_settings(),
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
    if !ptr.is_null() && msg == (*ptr).reload_msg && msg != 0 {
        reload(&mut *ptr, hwnd);
        return 0;
    }
    match msg {
        WM_COPYDATA => {
            if ptr.is_null() || lp == 0 {
                return 0;
            }
            let cds = &*(lp as *const COPYDATASTRUCT);
            if cds.dwData != COPYDATA_APPLY
                || cds.lpData.is_null()
                || cds.cbData == 0
                || cds.cbData > 32_768
            {
                return 0;
            }
            let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
            let Ok(text) = std::str::from_utf8(bytes) else {
                return 0;
            };
            match apply_on_daemon(&mut *ptr, PathBuf::from(text)) {
                Ok(()) => 1,
                Err(e) => {
                    eprintln!("wallo: {e:#}");
                    0
                }
            }
        }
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
