//! Settings window: a small custom-drawn panel for video playback, gallery
//! motion, rotation and pause behaviour. Every change is merged into
//! settings.json immediately and the daemon is told to reload.

use crate::config::{Ctx, Settings, VideoFit};
use crate::win32::*;
use anyhow::{anyhow, Result};
use std::ffi::c_void;
use std::mem::zeroed;
use std::sync::Once;

const CLASS: &str = "wallo_settings";
const TITLE: &str = "wallo settings";

const C_FULL: u32 = 1;
const C_MAX: u32 = 2;
const C_BATT: u32 = 3;
const C_FIT0: u32 = 4;
const C_FIT1: u32 = 5;
const C_FIT2: u32 = 6;
const C_SPEED: u32 = 7;
const C_TRANS: u32 = 8;
const C_IMINUS: u32 = 9;
const C_IPLUS: u32 = 10;
const C_SHUFFLE: u32 = 11;
const C_RECURSIVE: u32 = 12;
const C_RESET: u32 = 13;
const C_DONE: u32 = 14;

const INTERVALS: [u64; 11] = [0, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200];
const SPEED_MIN: f32 = 0.25;
const SPEED_MAX: f32 = 2.0;
const TRANS_MIN: f32 = 100.0;
const TRANS_MAX: f32 = 3000.0;

static REGISTER: Once = Once::new();

const COL_BG: u32 = rgb(18, 18, 21);
const COL_CARD: u32 = rgb(26, 26, 31);
const COL_CARD_BORDER: u32 = rgb(38, 38, 45);
const COL_TEXT: u32 = rgb(240, 240, 243);
const COL_MUTED: u32 = rgb(142, 142, 154);
const COL_ACCENT: u32 = rgb(238, 238, 242);
const COL_ACCENT_HOVER: u32 = rgb(255, 255, 255);
const COL_TRACK: u32 = rgb(44, 44, 52);
const COL_TRACK_HOVER: u32 = rgb(60, 60, 70);
const COL_CHIP: u32 = rgb(35, 35, 42);
const COL_CHIP_HOVER: u32 = rgb(48, 48, 58);
const COL_DARK: u32 = rgb(18, 18, 21);

struct Fonts {
    title: HFONT,
    small: HFONT,
    section: HFONT,
    label: HFONT,
    control: HFONT,
    button: HFONT,
}

impl Fonts {
    unsafe fn new(scale: f32) -> Fonts {
        let px = |v: f32| (v * scale).round().max(9.0) as i32;
        Fonts {
            title: make_font("Segoe UI Semibold", px(24.0), FW_SEMIBOLD),
            small: make_font("Segoe UI", px(12.5), FW_NORMAL),
            section: make_font("Segoe UI Semibold", px(11.5), FW_SEMIBOLD),
            label: make_font("Segoe UI", px(14.5), FW_NORMAL),
            control: make_font("Segoe UI Semibold", px(13.0), FW_SEMIBOLD),
            button: make_font("Segoe UI Semibold", px(13.5), FW_SEMIBOLD),
        }
    }

    unsafe fn delete(&self) {
        for f in [
            self.title,
            self.small,
            self.section,
            self.label,
            self.control,
            self.button,
        ] {
            if f != 0 {
                DeleteObject(f);
            }
        }
    }
}

unsafe fn make_font(face: &str, height: i32, weight: i32) -> HFONT {
    let f = wide(face);
    CreateFontW(
        -height.max(8),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        0,
        0,
        CLEARTYPE_QUALITY,
        0,
        f.as_ptr(),
    )
}

#[derive(Clone, Copy, Default)]
struct LR {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

const fn lr(x: i32, y: i32, w: i32, h: i32) -> LR {
    LR { x, y, w, h }
}

fn sr(l: LR, s: f32) -> RECT {
    let x = |v: i32| (v as f32 * s).round() as i32;
    RECT {
        left: x(l.x),
        top: x(l.y),
        right: x(l.x + l.w),
        bottom: x(l.y + l.h),
    }
}

struct Layout {
    client_w: i32,
    client_h: i32,
    title: RECT,
    subtitle: RECT,
    sec1: RECT,
    sec2: RECT,
    card1: RECT,
    card2: RECT,
    fit_label: RECT,
    fit_opts: [RECT; 3],
    speed_label: RECT,
    speed_track: RECT,
    speed_value: RECT,
    row_full: RECT,
    row_max: RECT,
    row_batt: RECT,
    full_label: RECT,
    full_sub: RECT,
    max_label: RECT,
    max_sub: RECT,
    batt_label: RECT,
    batt_sub: RECT,
    toggle_full: RECT,
    toggle_max: RECT,
    toggle_batt: RECT,
    trans_label: RECT,
    trans_track: RECT,
    trans_value: RECT,
    interval_label: RECT,
    step_minus: RECT,
    step_value: RECT,
    step_plus: RECT,
    row_shuffle: RECT,
    shuffle_label: RECT,
    toggle_shuffle: RECT,
    row_recursive: RECT,
    recursive_label: RECT,
    toggle_recursive: RECT,
    btn_reset: RECT,
    btn_done: RECT,
}

const LOGICAL_W: i32 = 680;
const LOGICAL_H: i32 = 776;

fn layout(s: f32) -> Layout {
    let card1 = lr(30, 114, 620, 298);
    let card2 = lr(30, 460, 620, 224);
    let seg_x = card1.x + card1.w - 20 - 270;
    let seg_y = 122 + (52 - 34) / 2;
    let opt_y = seg_y + 4;
    let toggle_x = card1.x + card1.w - 20 - 44;
    let track_w = 270;
    let value_x = toggle_x;
    let track_x = value_x - 14 - track_w;

    let fits = [
        lr(seg_x + 4, opt_y, 86, 26),
        lr(seg_x + 4 + 86 + 2, opt_y, 86, 26),
        lr(seg_x + 4 + (86 + 2) * 2, opt_y, 86, 26),
    ];
    let step_x = card2.x + card2.w - 20 - 192;

    Layout {
        client_w: (LOGICAL_W as f32 * s).round() as i32,
        client_h: (LOGICAL_H as f32 * s).round() as i32,
        title: sr(lr(30, 24, 400, 32), s),
        subtitle: sr(lr(30, 56, 520, 18), s),
        sec1: sr(lr(32, 90, 300, 14), s),
        sec2: sr(lr(32, 436, 300, 14), s),
        card1: sr(card1, s),
        card2: sr(card2, s),
        fit_label: sr(lr(52, 122, 240, 52), s),
        fit_opts: [sr(fits[0], s), sr(fits[1], s), sr(fits[2], s)],
        speed_label: sr(lr(52, 174, 240, 56), s),
        speed_track: sr(lr(track_x, 174 + (56 - 6) / 2, track_w, 6), s),
        speed_value: sr(lr(value_x, 174, 56, 56), s),
        row_full: sr(lr(30, 230, 620, 58), s),
        row_max: sr(lr(30, 288, 620, 58), s),
        row_batt: sr(lr(30, 346, 620, 58), s),
        full_label: sr(lr(52, 240, 380, 20), s),
        full_sub: sr(lr(52, 261, 470, 16), s),
        max_label: sr(lr(52, 298, 380, 20), s),
        max_sub: sr(lr(52, 319, 470, 16), s),
        batt_label: sr(lr(52, 356, 380, 20), s),
        batt_sub: sr(lr(52, 377, 470, 16), s),
        toggle_full: sr(lr(toggle_x, 230 + 17, 44, 24), s),
        toggle_max: sr(lr(toggle_x, 288 + 17, 44, 24), s),
        toggle_batt: sr(lr(toggle_x, 346 + 17, 44, 24), s),
        trans_label: sr(lr(52, 468, 240, 56), s),
        trans_track: sr(lr(track_x, 468 + (56 - 6) / 2, track_w, 6), s),
        trans_value: sr(lr(value_x, 468, 56, 56), s),
        interval_label: sr(lr(52, 524, 260, 52), s),
        step_minus: sr(lr(step_x, 535, 30, 30), s),
        step_value: sr(lr(step_x + 38, 524, 116, 52), s),
        step_plus: sr(lr(step_x + 162, 535, 30, 30), s),
        row_shuffle: sr(lr(30, 576, 620, 50), s),
        shuffle_label: sr(lr(52, 576, 300, 50), s),
        toggle_shuffle: sr(lr(toggle_x, 576 + 13, 44, 24), s),
        row_recursive: sr(lr(30, 626, 620, 50), s),
        recursive_label: sr(lr(52, 626, 300, 50), s),
        toggle_recursive: sr(lr(toggle_x, 626 + 13, 44, 24), s),
        btn_reset: sr(lr(30, 710, 160, 40), s),
        btn_done: sr(lr(540, 710, 110, 40), s),
    }
}

struct Ui {
    ctx: Ctx,
    settings: Settings,
    fonts: Fonts,
    scale: f32,
    layout: Layout,
    hover: u32,
    drag: Option<u32>,
    tracking: bool,
    mem_dc: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    client_w: i32,
    client_h: i32,
}

impl Ui {
    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round().max(1.0) as i32
    }
}

pub fn run(ctx: Ctx) -> Result<()> {
    unsafe {
        let class_w = wide(CLASS);
        let title_w = wide(TITLE);
        let existing = FindWindowW(class_w.as_ptr(), title_w.as_ptr());
        if existing != 0 {
            force_foreground(existing);
            return Ok(());
        }
        REGISTER.call_once(|| {
            register_class(CLASS, wndproc);
        });

        let dpi = GetDpiForSystem().max(96) as f32 / 96.0;
        let work = work_area();
        let mut scale = dpi
            .min((work.w as f32 - 60.0) / LOGICAL_W as f32)
            .min((work.h as f32 - 60.0) / LOGICAL_H as f32);
        if !scale.is_finite() {
            scale = 1.0;
        }
        scale = scale.clamp(0.55, 2.0);
        let lay = layout(scale);
        let cw = lay.client_w;
        let ch = lay.client_h;

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: cw,
            bottom: ch,
        };
        AdjustWindowRectEx(&mut rc, style, 0, 0);
        let ww = rc.right - rc.left;
        let wh = rc.bottom - rc.top;
        let wx = work.x + (work.w - ww) / 2;
        let wy = work.y + (work.h - wh).max(0) / 2;
        let hwnd = CreateWindowExW(
            0,
            class_w.as_ptr(),
            title_w.as_ptr(),
            style,
            wx,
            wy,
            ww,
            wh,
            0,
            0,
            hinstance(),
            std::ptr::null_mut(),
        );
        if hwnd == 0 {
            return Err(anyhow!("settings window failed ({})", GetLastError()));
        }
        let dark: i32 = 1;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const c_void,
            4,
        );
        let corner: i32 = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const i32 as *const c_void,
            4,
        );

        let screen_dc = GetDC(0);
        let (bmp, _bits) =
            make_dib_empty(screen_dc, cw, ch).ok_or_else(|| anyhow!("settings buffer failed"))?;
        let mem_dc = CreateCompatibleDC(screen_dc);
        let old_bmp = SelectObject(mem_dc, bmp);
        ReleaseDC(0, screen_dc);

        let fonts = Fonts::new(scale);
        let state = Box::into_raw(Box::new(Ui {
            settings: ctx.settings.clone(),
            ctx,
            fonts,
            scale,
            layout: lay,
            hover: 0,
            drag: None,
            tracking: false,
            mem_dc,
            bmp,
            old_bmp,
            client_w: cw,
            client_h: ch,
        }));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);

        ShowWindow(hwnd, SW_SHOW);
        force_foreground(hwnd);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let ui = Box::from_raw(state);
        SelectObject(ui.mem_dc, ui.old_bmp);
        DeleteObject(ui.bmp);
        DeleteDC(ui.mem_dc);
        ui.fonts.delete();
        drop(ui);
    }
    Ok(())
}

fn format_speed(v: f32) -> String {
    format!("{:.2}x", v)
}

fn format_ms(ms: u32) -> String {
    format!("{ms} ms")
}

fn format_interval(secs: u64) -> String {
    if secs == 0 {
        return "Off".into();
    }
    if secs < 60 {
        return format!("Every {secs}s");
    }
    if secs.is_multiple_of(3600) {
        return format!("Every {}h", secs / 3600);
    }
    if secs.is_multiple_of(60) {
        return format!("Every {} min", secs / 60);
    }
    format!("Every {}m {}s", secs / 60, secs % 60)
}

fn step_interval(cur: u64, dir: i32) -> u64 {
    if dir > 0 {
        INTERVALS.iter().copied().find(|&p| p > cur).unwrap_or(7200)
    } else {
        INTERVALS
            .iter()
            .rev()
            .copied()
            .find(|&p| p < cur)
            .unwrap_or(0)
    }
}

fn speed_fraction(v: f32) -> f32 {
    ((v - SPEED_MIN) / (SPEED_MAX - SPEED_MIN)).clamp(0.0, 1.0)
}

fn trans_fraction(ms: u32) -> f32 {
    ((ms as f32 - TRANS_MIN) / (TRANS_MAX - TRANS_MIN)).clamp(0.0, 1.0)
}

fn commit(st: &mut Ui) {
    let mut fresh = st.ctx.reload();
    fresh.settings.shuffle = st.settings.shuffle;
    fresh.settings.recursive = st.settings.recursive;
    fresh.settings.interval = st.settings.interval;
    fresh.settings.transition_ms = st.settings.transition_ms;
    fresh.settings.pause_on_fullscreen = st.settings.pause_on_fullscreen;
    fresh.settings.pause_on_maximized = st.settings.pause_on_maximized;
    fresh.settings.pause_on_battery = st.settings.pause_on_battery;
    fresh.settings.video_fit = st.settings.video_fit;
    fresh.settings.video_speed = st.settings.video_speed;
    fresh.save();
    st.ctx.settings = fresh.settings.clone();
    crate::daemon::notify_reload();
}

fn reset_defaults(settings: &mut Settings) {
    let d = Settings::default();
    settings.shuffle = d.shuffle;
    settings.recursive = d.recursive;
    settings.interval = d.interval;
    settings.transition_ms = d.transition_ms;
    settings.pause_on_fullscreen = d.pause_on_fullscreen;
    settings.pause_on_maximized = d.pause_on_maximized;
    settings.pause_on_battery = d.pause_on_battery;
    settings.video_fit = d.video_fit;
    settings.video_speed = d.video_speed;
}

fn click(st: &mut Ui, hwnd: HWND, id: u32) -> bool {
    match id {
        C_FULL => st.settings.pause_on_fullscreen = !st.settings.pause_on_fullscreen,
        C_MAX => st.settings.pause_on_maximized = !st.settings.pause_on_maximized,
        C_BATT => st.settings.pause_on_battery = !st.settings.pause_on_battery,
        C_FIT0 => st.settings.video_fit = VideoFit::Cover,
        C_FIT1 => st.settings.video_fit = VideoFit::Contain,
        C_FIT2 => st.settings.video_fit = VideoFit::Stretch,
        C_SHUFFLE => st.settings.shuffle = !st.settings.shuffle,
        C_RECURSIVE => st.settings.recursive = !st.settings.recursive,
        C_IMINUS => st.settings.interval = step_interval(st.settings.interval, -1),
        C_IPLUS => st.settings.interval = step_interval(st.settings.interval, 1),
        C_RESET => reset_defaults(&mut st.settings),
        C_DONE => {
            unsafe {
                DestroyWindow(hwnd);
            }
            return false;
        }
        _ => return false,
    }
    true
}

fn update_slider(st: &mut Ui, id: u32, x: i32) -> bool {
    let track = if id == C_SPEED {
        st.layout.speed_track
    } else {
        st.layout.trans_track
    };
    let w = (track.right - track.left).max(1) as f32;
    let t = ((x - track.left) as f32 / w).clamp(0.0, 1.0);
    if id == C_SPEED {
        let step = 0.05_f32;
        let v = (((SPEED_MIN + t * (SPEED_MAX - SPEED_MIN)) / step).round() * step)
            .clamp(SPEED_MIN, SPEED_MAX);
        if (v - st.settings.video_speed).abs() > 1e-4 {
            st.settings.video_speed = v;
            return true;
        }
    } else {
        let step = 50.0_f32;
        let v = (((TRANS_MIN + t * (TRANS_MAX - TRANS_MIN)) / step).round() * step)
            .clamp(TRANS_MIN, TRANS_MAX) as u32;
        if v != st.settings.transition_ms {
            st.settings.transition_ms = v;
            return true;
        }
    }
    false
}

fn hit_test(st: &Ui, x: i32, y: i32) -> u32 {
    let l = &st.layout;
    let inside = |r: &RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    if inside(&l.btn_done) {
        return C_DONE;
    }
    if inside(&l.btn_reset) {
        return C_RESET;
    }
    for (i, r) in l.fit_opts.iter().enumerate() {
        if inside(r) {
            return C_FIT0 + i as u32;
        }
    }
    if inside(&l.step_minus) {
        return C_IMINUS;
    }
    if inside(&l.step_plus) {
        return C_IPLUS;
    }
    let pad = st.px(14.0);
    let wide_hit = |r: &RECT| RECT {
        left: r.left - pad,
        right: r.right + pad,
        top: r.top - pad,
        bottom: r.bottom + pad,
    };
    if inside(&wide_hit(&l.speed_track)) {
        return C_SPEED;
    }
    if inside(&wide_hit(&l.trans_track)) {
        return C_TRANS;
    }
    if inside(&l.row_full) {
        return C_FULL;
    }
    if inside(&l.row_max) {
        return C_MAX;
    }
    if inside(&l.row_batt) {
        return C_BATT;
    }
    if inside(&l.row_shuffle) {
        return C_SHUFFLE;
    }
    if inside(&l.row_recursive) {
        return C_RECURSIVE;
    }
    0
}

// ---------------------------------------------------------------------------
// Painting
// ---------------------------------------------------------------------------

unsafe fn fill_rect(dc: HDC, rc: &RECT, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(dc, rc, b);
    DeleteObject(b);
}

unsafe fn fill_round(dc: HDC, rc: &RECT, radius: i32, fill: u32, border: Option<(u32, i32)>) {
    let b = CreateSolidBrush(fill);
    let old_b = SelectObject(dc, b);
    if let Some((bc, bw)) = border {
        let pen = CreatePen(PS_SOLID, bw, bc);
        let old_p = SelectObject(dc, pen);
        RoundRect(
            dc,
            rc.left,
            rc.top,
            rc.right,
            rc.bottom,
            radius * 2,
            radius * 2,
        );
        SelectObject(dc, old_p);
        DeleteObject(pen);
    } else {
        let pen = GetStockObject(NULL_PEN);
        let old_p = SelectObject(dc, pen);
        RoundRect(
            dc,
            rc.left,
            rc.top,
            rc.right,
            rc.bottom,
            radius * 2,
            radius * 2,
        );
        SelectObject(dc, old_p);
    }
    SelectObject(dc, old_b);
    DeleteObject(b);
}

unsafe fn fill_circle(dc: HDC, cx: i32, cy: i32, r: i32, color: u32) {
    let b = CreateSolidBrush(color);
    let old_b = SelectObject(dc, b);
    let pen = GetStockObject(NULL_PEN);
    let old_p = SelectObject(dc, pen);
    Ellipse(dc, cx - r, cy - r, cx + r, cy + r);
    SelectObject(dc, old_p);
    SelectObject(dc, old_b);
    DeleteObject(b);
}

unsafe fn text(dc: HDC, s: &str, rc: RECT, flags: u32, color: u32, font: HFONT) {
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, color);
    let w = wide(s);
    let mut r = rc;
    DrawTextW(dc, w.as_ptr(), -1, &mut r, flags | DT_NOPREFIX);
    SelectObject(dc, old);
}

struct PaintCtx<'a> {
    dc: HDC,
    st: &'a Ui,
}

impl<'a> PaintCtx<'a> {
    fn px(&self, v: f32) -> i32 {
        self.st.px(v)
    }

    unsafe fn draw_toggle(&self, rc: &RECT, on: bool, hovered: bool) {
        let h = rc.bottom - rc.top;
        let radius = h / 2;
        let track = if on {
            if hovered {
                COL_ACCENT_HOVER
            } else {
                COL_ACCENT
            }
        } else if hovered {
            COL_TRACK_HOVER
        } else {
            COL_CHIP
        };
        fill_round(self.dc, rc, radius, track, None);
        let margin = self.px(3.0).max(2);
        let kr = (h - margin * 2) / 2;
        let cy = (rc.top + rc.bottom) / 2;
        let kx = if on {
            rc.right - margin - kr
        } else {
            rc.left + margin + kr
        };
        fill_circle(self.dc, kx, cy, kr, if on { COL_DARK } else { COL_MUTED });
    }

    unsafe fn draw_slider(&self, track: &RECT, fraction: f32, active: bool) {
        let cy = (track.top + track.bottom) / 2;
        let half = self.px(3.0).max(2);
        let full = RECT {
            left: track.left,
            top: cy - half,
            right: track.right,
            bottom: cy + half,
        };
        fill_round(self.dc, &full, half, COL_TRACK, None);
        let w = (track.right - track.left).max(1);
        let kx = track.left + (w as f32 * fraction).round() as i32;
        if kx > track.left + 1 {
            let filled = RECT {
                left: track.left,
                top: cy - half,
                right: kx,
                bottom: cy + half,
            };
            fill_round(self.dc, &filled, half, COL_ACCENT, None);
        }
        let kr = self.px(if active { 9.5 } else { 9.0 });
        fill_circle(self.dc, kx, cy, kr, COL_ACCENT);
    }

    unsafe fn row_hover(&self, id: u32) -> bool {
        self.st.hover == id || self.st.drag == Some(id)
    }
}

unsafe fn paint(st: &Ui) {
    let dc = st.mem_dc;
    let l = &st.layout;
    let p = PaintCtx { dc, st };
    let s = st.settings.clone();

    let whole = RECT {
        left: 0,
        top: 0,
        right: st.client_w,
        bottom: st.client_h,
    };
    fill_rect(dc, &whole, COL_BG);

    let single_v = DT_LEFT | DT_VCENTER | DT_SINGLELINE;
    let single_c = DT_CENTER | DT_VCENTER | DT_SINGLELINE;
    let single_r = DT_RIGHT | DT_VCENTER | DT_SINGLELINE;

    text(dc, "Settings", l.title, single_v, COL_TEXT, st.fonts.title);
    text(
        dc,
        "Changes are saved and applied immediately.",
        l.subtitle,
        single_v,
        COL_MUTED,
        st.fonts.small,
    );

    let card_r = st.px(14.0);
    let card_border = Some((COL_CARD_BORDER, 1));
    text(
        dc,
        "VIDEO WALLPAPER",
        l.sec1,
        single_v,
        COL_MUTED,
        st.fonts.section,
    );
    fill_round(dc, &l.card1, card_r, COL_CARD, card_border);
    text(
        dc,
        "GALLERY & SWITCHING",
        l.sec2,
        single_v,
        COL_MUTED,
        st.fonts.section,
    );
    fill_round(dc, &l.card2, card_r, COL_CARD, card_border);

    // --- Fit segmented control -------------------------------------------
    text(
        dc,
        "Fit mode",
        l.fit_label,
        single_v,
        COL_TEXT,
        st.fonts.label,
    );
    let seg_bg = RECT {
        left: l.fit_opts[0].left - st.px(4.0),
        top: l.fit_opts[0].top - st.px(4.0),
        right: l.fit_opts[2].right + st.px(4.0),
        bottom: l.fit_opts[0].bottom + st.px(4.0),
    };
    fill_round(dc, &seg_bg, st.px(10.0), COL_CHIP, None);
    let names = ["Cover", "Contain", "Stretch"];
    for (i, opt) in l.fit_opts.iter().enumerate() {
        let selected = match s.video_fit {
            VideoFit::Cover => i == 0,
            VideoFit::Contain => i == 1,
            VideoFit::Stretch => i == 2,
        };
        let hovered = p.row_hover(C_FIT0 + i as u32);
        if selected {
            fill_round(dc, opt, st.px(8.0), COL_ACCENT, None);
            text(dc, names[i], *opt, single_c, COL_DARK, st.fonts.control);
        } else {
            if hovered {
                fill_round(dc, opt, st.px(8.0), COL_CHIP_HOVER, None);
            }
            text(
                dc,
                names[i],
                *opt,
                single_c,
                if hovered { COL_TEXT } else { COL_MUTED },
                st.fonts.label,
            );
        }
    }

    // --- Playback speed ---------------------------------------------------
    text(
        dc,
        "Playback speed",
        l.speed_label,
        single_v,
        COL_TEXT,
        st.fonts.label,
    );
    p.draw_slider(
        &l.speed_track,
        speed_fraction(s.video_speed),
        p.row_hover(C_SPEED),
    );
    text(
        dc,
        &format_speed(s.video_speed),
        l.speed_value,
        single_r,
        COL_TEXT,
        st.fonts.control,
    );

    // --- Pause toggles ----------------------------------------------------
    let rows = [
        (
            l.row_full,
            l.full_label,
            l.full_sub,
            l.toggle_full,
            "Pause on fullscreen",
            "Freezes while a game or fullscreen video covers the screen",
            s.pause_on_fullscreen,
            C_FULL,
        ),
        (
            l.row_max,
            l.max_label,
            l.max_sub,
            l.toggle_max,
            "Pause on maximized window",
            "Resumes when you show the desktop or shrink the window",
            s.pause_on_maximized,
            C_MAX,
        ),
        (
            l.row_batt,
            l.batt_label,
            l.batt_sub,
            l.toggle_batt,
            "Pause on battery",
            "Saves power while the laptop is unplugged",
            s.pause_on_battery,
            C_BATT,
        ),
    ];
    for (row, label, sub, toggle, title, hint, on, id) in rows {
        let hovered = p.row_hover(id);
        if hovered {
            let hl = RECT {
                left: l.card1.left + st.px(8.0),
                top: row.top + st.px(3.0),
                right: l.card1.right - st.px(8.0),
                bottom: row.bottom - st.px(3.0),
            };
            fill_round(dc, &hl, st.px(10.0), rgb(31, 31, 37), None);
        }
        text(dc, title, label, single_v, COL_TEXT, st.fonts.label);
        text(dc, hint, sub, single_v, COL_MUTED, st.fonts.small);
        p.draw_toggle(&toggle, on, hovered);
    }

    // --- Circle transition ------------------------------------------------
    text(
        dc,
        "Circle transition",
        l.trans_label,
        single_v,
        COL_TEXT,
        st.fonts.label,
    );
    p.draw_slider(
        &l.trans_track,
        trans_fraction(s.transition_ms),
        p.row_hover(C_TRANS),
    );
    text(
        dc,
        &format_ms(s.transition_ms),
        l.trans_value,
        single_r,
        COL_TEXT,
        st.fonts.control,
    );

    // --- Auto-rotate ------------------------------------------------------
    text(
        dc,
        "Auto-rotate",
        l.interval_label,
        single_v,
        COL_TEXT,
        st.fonts.label,
    );
    let minus_hover = p.row_hover(C_IMINUS);
    let plus_hover = p.row_hover(C_IPLUS);
    fill_round(
        dc,
        &l.step_minus,
        st.px(8.0),
        if minus_hover {
            COL_CHIP_HOVER
        } else {
            COL_CHIP
        },
        None,
    );
    fill_round(
        dc,
        &l.step_plus,
        st.px(8.0),
        if plus_hover { COL_CHIP_HOVER } else { COL_CHIP },
        None,
    );
    text(
        dc,
        "-",
        l.step_minus,
        single_c,
        if minus_hover { COL_TEXT } else { COL_MUTED },
        st.fonts.control,
    );
    text(
        dc,
        "+",
        l.step_plus,
        single_c,
        if plus_hover { COL_TEXT } else { COL_MUTED },
        st.fonts.control,
    );
    text(
        dc,
        &format_interval(s.interval),
        l.step_value,
        single_c,
        COL_TEXT,
        st.fonts.control,
    );

    // --- Simple toggles ---------------------------------------------------
    let simple = [
        (
            l.row_shuffle,
            l.shuffle_label,
            l.toggle_shuffle,
            "Shuffle order",
            s.shuffle,
            C_SHUFFLE,
        ),
        (
            l.row_recursive,
            l.recursive_label,
            l.toggle_recursive,
            "Include subfolders",
            s.recursive,
            C_RECURSIVE,
        ),
    ];
    for (row, label, toggle, title, on, id) in simple {
        let hovered = p.row_hover(id);
        if hovered {
            let hl = RECT {
                left: l.card2.left + st.px(8.0),
                top: row.top + st.px(3.0),
                right: l.card2.right - st.px(8.0),
                bottom: row.bottom - st.px(3.0),
            };
            fill_round(dc, &hl, st.px(10.0), rgb(31, 31, 37), None);
        }
        text(dc, title, label, single_v, COL_TEXT, st.fonts.label);
        p.draw_toggle(&toggle, on, hovered);
    }

    // --- Footer buttons ---------------------------------------------------
    let reset_hover = p.row_hover(C_RESET);
    fill_round(
        dc,
        &l.btn_reset,
        st.px(10.0),
        if reset_hover {
            COL_CHIP_HOVER
        } else {
            COL_CARD
        },
        Some((
            if reset_hover {
                COL_TRACK_HOVER
            } else {
                COL_CARD_BORDER
            },
            1,
        )),
    );
    text(
        dc,
        "Reset defaults",
        l.btn_reset,
        single_c,
        if reset_hover { COL_TEXT } else { COL_MUTED },
        st.fonts.button,
    );
    let done_hover = p.row_hover(C_DONE);
    fill_round(
        dc,
        &l.btn_done,
        st.px(10.0),
        if done_hover {
            COL_ACCENT_HOVER
        } else {
            COL_ACCENT
        },
        None,
    );
    text(dc, "Done", l.btn_done, single_c, COL_DARK, st.fonts.button);
}

unsafe fn present(hwnd: HWND, st: &Ui) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    BitBlt(dc, 0, 0, st.client_w, st.client_h, st.mem_dc, 0, 0, SRCCOPY);
    EndPaint(hwnd, &ps);
}

unsafe fn invalidate(hwnd: HWND) {
    let _ = InvalidateRect(hwnd, std::ptr::null(), 0);
}

fn mouse_xy(lp: LPARAM) -> (i32, i32) {
    let x = (lp & 0xFFFF) as u16 as i16 as i32;
    let y = ((lp >> 16) & 0xFFFF) as u16 as i16 as i32;
    (x, y)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Ui;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let st = &mut *ptr;
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(st);
            present(hwnd, st);
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = mouse_xy(lp);
            if let Some(id) = st.drag {
                if update_slider(st, id, x) {
                    commit(st);
                }
                invalidate(hwnd);
            } else {
                let hover = hit_test(st, x, y);
                if hover != st.hover {
                    st.hover = hover;
                    invalidate(hwnd);
                }
                if !st.tracking {
                    let mut ev = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut ev) != 0 {
                        st.tracking = true;
                    }
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            st.tracking = false;
            if st.drag.is_none() && st.hover != 0 {
                st.hover = 0;
                invalidate(hwnd);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = mouse_xy(lp);
            let id = hit_test(st, x, y);
            if id == C_SPEED || id == C_TRANS {
                st.drag = Some(id);
                let _ = SetCapture(hwnd);
                if update_slider(st, id, x) {
                    commit(st);
                }
            } else if id != 0 && click(st, hwnd, id) {
                commit(st);
            }
            invalidate(hwnd);
            0
        }
        WM_LBUTTONUP => {
            if st.drag.take().is_some() {
                let _ = ReleaseCapture();
            }
            invalidate(hwnd);
            0
        }
        WM_CAPTURECHANGED => {
            st.drag = None;
            invalidate(hwnd);
            0
        }
        WM_KEYDOWN => {
            if wp as u32 == VK_ESCAPE || wp as u32 == VK_RETURN {
                let _ = DestroyWindow(hwnd);
            }
            0
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
