use crate::win32::{self, *};
use crate::{config::Ctx, library, thumb};
use anyhow::{bail, Result};
use rand::Rng;
use rayon::prelude::*;
use std::mem::zeroed;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::Once;

const DIM_FLOOR: f32 = 0.35;
const CARD_GAP: f32 = 18.0;
const MAX_D: i64 = 12;

static REGISTER: Once = Once::new();

struct State {
    ctx: Ctx,
    items: Vec<thumb::Thumb>,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    card_w: i32,
    card_h: i32,
    offset: f32,
    target: f32,
    vel: f32,
    last_tick: u64,
    fade: f32,
    closing: bool,
    quit: bool,
    pending: Option<usize>,
    /// Set by any user input so the next frame goes out immediately instead of
    /// waiting for the 60 fps pacing gate.
    pulse: bool,
    /// Set when input changed the strip without starting a spring, so one fresh
    /// frame goes out even though nothing is animating.
    dirty: bool,
    warm_tx: Sender<PathBuf>,
    last_warm: i64,
    mem_dc: HDC,
    dib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u8,
}

pub fn run(ctx: Ctx) -> Result<()> {
    win32::boost_priority();
    let folder = ctx.folder();
    let files = library::scan(&folder, ctx.settings.recursive);
    if files.is_empty() {
        bail!("no images found in {}", folder.display());
    }

    let work = win32::work_area();
    let mut card_h = ((work.h as f32 * 0.60).clamp(320.0, 700.0).round() as i32) & !1;
    let mut win_h = card_h + 160;
    if win_h > work.h - 40 {
        win_h = ((work.h - 40).max(320)) & !1;
        card_h = (win_h - 160).max(160) & !1;
    }
    let card_w = (((card_h as f32) * 0.24).round() as i32) & !1;
    let win_w = (work.w - 32).max(420);
    let win_x = work.x + (work.w - win_w) / 2;
    let win_y = work.y + (work.h - win_h) / 2;

    let items = thumb::build(&files, card_w as u32, card_h as u32);
    if items.is_empty() {
        bail!("no decodable images in {}", folder.display());
    }

    let sel = items
        .iter()
        .position(|t| path_matches(&t.path, &ctx.settings.last))
        .unwrap_or(0);

    // One background warmer: bakes the full-screen frame of whatever card is
    // centred, so applying it later never waits on a decode.
    let (warm_tx, warm_rx) = mpsc::channel::<PathBuf>();
    let warm_fit = ctx.settings.video_fit;
    if !crate::wallpaper::cached_any(&items[sel].path, warm_fit) {
        let _ = warm_tx.send(items[sel].path.clone());
    }
    std::thread::spawn(move || {
        win32::lower_thread_priority();
        // Baking a full-screen frame is a background nicety. Pin it to a single
        // worker so browsing never pulls in the whole rayon pool, and let the
        // most recent card win a fast scroll instead of baking every pass.
        let pool = match rayon::ThreadPoolBuilder::new().num_threads(1).build() {
            Ok(pool) => pool,
            Err(_) => return,
        };
        while let Ok(mut path) = warm_rx.recv() {
            std::thread::sleep(std::time::Duration::from_millis(250));
            while let Ok(next) = warm_rx.try_recv() {
                path = next;
            }
            if crate::wallpaper::cached_any(&path, warm_fit) {
                continue;
            }
            let _ = pool.install(|| {
                win32::lower_thread_priority();
                crate::wallpaper::prepare_any(&path, warm_fit)
            });
        }
    });

    unsafe {
        let screen = GetDC(0);
        let (dib, bits) = make_dib_empty(screen, win_w, win_h)
            .ok_or_else(|| anyhow::anyhow!("gallery buffer failed"))?;
        let mem_dc = CreateCompatibleDC(screen);
        let old_bmp = SelectObject(mem_dc, dib);
        ReleaseDC(0, screen);

        REGISTER.call_once(|| {
            register_class("wallo_picker", wndproc);
        });

        let class = wide("wallo_picker");
        let title = wide("wallo");
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
        let hwnd = CreateWindowExW(
            ex,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            win_x,
            win_y,
            win_w,
            win_h,
            0,
            0,
            hinstance(),
            std::ptr::null_mut(),
        );
        if hwnd == 0 {
            SelectObject(mem_dc, old_bmp);
            DeleteObject(dib);
            DeleteDC(mem_dc);
            bail!("gallery window failed ({})", GetLastError());
        }

        let state_ptr = Box::into_raw(Box::new(State {
            ctx,
            items,
            win_x,
            win_y,
            win_w,
            win_h,
            card_w,
            card_h,
            offset: sel as f32,
            target: sel as f32,
            vel: 0.0,
            last_tick: win32::now_us(),
            fade: 0.0,
            closing: false,
            quit: false,
            pending: None,
            pulse: false,
            dirty: false,
            warm_tx,
            last_warm: sel as i64,
            mem_dc,
            dib,
            old_bmp,
            bits,
        }));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

        render(&*state_ptr);
        present(hwnd, &*state_ptr);

        ShowWindow(hwnd, SW_SHOW);
        force_foreground(hwnd);
        for _ in 0..3 {
            Sleep(6);
            force_foreground(hwnd);
        }

        let mut msg: MSG = zeroed();
        let mut quit = false;
        let mut timer_on = false;
        let mut idle = false;
        // Same 60 fps ceiling as the rest of the gallery: motion only needs
        // display rate, not whatever the scheduler can squeeze out.
        const FRAME_US: u64 = 16_667;
        let mut next_frame: u64 = 0;
        while !quit {
            if idle {
                // Fully settled: block on the queue. Zero wakes per second until
                // the user touches the keyboard or mouse.
                let r = GetMessageW(&mut msg, 0, 0, 0);
                if r <= 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                if (*state_ptr).quit {
                    break;
                }
            } else {
                while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT {
                        quit = true;
                        break;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    if (*state_ptr).quit {
                        quit = true;
                        break;
                    }
                }
                if quit {
                    break;
                }

                if (*state_ptr).pulse {
                    (*state_ptr).pulse = false;
                    next_frame = 0;
                }
                let now = win32::now_us();
                if now < next_frame {
                    Sleep(1);
                    continue;
                }
                next_frame = now + FRAME_US;
            }

            let active = tick(hwnd, &mut *state_ptr);
            if (*state_ptr).quit {
                break;
            }
            if active {
                idle = false;
                if !timer_on {
                    win32::time_period_begin();
                    timer_on = true;
                }
                Sleep(1);
            } else {
                idle = true;
                if timer_on {
                    win32::time_period_end();
                    timer_on = false;
                }
            }
        }
        if timer_on {
            win32::time_period_end();
        }

        DestroyWindow(hwnd);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);

        let state = *Box::from_raw(state_ptr);
        let pending_path = state.pending.map(|i| state.items[i].path.clone());
        SelectObject(state.mem_dc, state.old_bmp);
        DeleteObject(state.dib);
        DeleteDC(state.mem_dc);
        drop(state.items);

        let mut ctx = state.ctx;
        if let Some(path) = pending_path {
            crate::apply_path(&mut ctx, &path)?;
        }
    }
    Ok(())
}

fn path_matches(path: &Path, last: &str) -> bool {
    !last.is_empty() && path.to_string_lossy().eq_ignore_ascii_case(last)
}

/// Card size at `d` slots from the centre. One shared curve keeps drawing,
/// hit-testing, and spacing in lockstep.
#[inline]
fn scale_at(d: f32) -> f32 {
    1.0 / (1.0 + 0.14 * d.abs())
}

/// Distance from the screen centre to the centre of the card shifted by `d`
/// slots. Anchors are cumulative so the visible space between card edges is
/// the same CARD_GAP at every slot; fractional `d` glides between anchors.
fn lane_x(d: f32, card_w: f32) -> f32 {
    let ad = d.abs();
    let m = ad.floor().min(MAX_D as f32) as usize;
    let f = ad - m as f32;
    let mut half_prev = card_w * 0.5;
    let mut center = 0.0f32;
    let mut a = 0.0f32;
    let mut b = 0.0f32;
    for i in 0..=m {
        if i == m {
            a = center;
        }
        let half_next = card_w * scale_at(i as f32 + 1.0) * 0.5;
        center += half_prev + CARD_GAP + half_next;
        if i == m {
            b = center;
        }
        half_prev = half_next;
    }
    let rel = a + (b - a) * f;
    if d < 0.0 {
        -rel
    } else {
        rel
    }
}

struct CardSprite<'a> {
    item: &'a thumb::Thumb,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: f32,
    lut: [u8; 256],
}

unsafe fn render(st: &State) {
    let len = (st.win_w * st.win_h * 4) as usize;
    let buf = std::slice::from_raw_parts_mut(st.bits, len);
    let stride = st.win_w as usize * 4;
    let win_h = st.win_h;

    if st.items.is_empty() {
        buf.fill(0);
        return;
    }

    let basef = st.offset;
    let basei = basef.round() as i64;
    let n = st.items.len() as i64;
    let card_w = st.card_w as f32;
    let card_h = st.card_h as f32;
    // Cover flow on an even rail: the centre card is full size, each step away
    // shrinks by the same curve, and the space between card edges stays CARD_GAP
    // at every slot so the row never bunches or spreads.
    let cy = st.win_h as f32 * 0.5;
    // While the carousel is in motion the finest detail is not resolvable;
    // nearest taps cost less than four-texel bilinear. The settle frame snaps
    // to whole pixels and samples bilinear, so the centred card lands crisp.
    let fast = st.vel.abs() > 0.01 || (st.target - st.offset).abs() > 0.01;

    let mut sprites: Vec<CardSprite> = Vec::with_capacity((MAX_D * 2 + 1) as usize);
    {
        let mut push = |k: i64| {
            let idx = k.rem_euclid(n) as usize;
            let d = k as f32 - basef;
            let s = scale_at(d);
            let cw = card_w * s;
            let ch = card_h * s;
            let mut x = st.win_w as f32 * 0.5 + lane_x(d, card_w) - cw * 0.5;
            let mut y = cy - ch * 0.5;
            if !fast {
                x = x.round();
                y = y.round();
            }
            if x + cw < -thumb::SPRITE_MARGIN || x > st.win_w as f32 + thumb::SPRITE_MARGIN {
                return;
            }
            let falloff = 1.0 / (1.0 + 0.18 * d.abs());
            let bright = DIM_FLOOR + (1.0 - DIM_FLOOR) * falloff;
            sprites.push(CardSprite {
                item: &st.items[idx],
                x,
                y,
                w: cw,
                h: ch,
                s,
                lut: bright_lut(bright),
            });
        };
        for m in (1..=MAX_D).rev() {
            push(basei - m);
            push(basei + m);
        }
        push(basei);
    }

    buf.fill(0);
    buf.par_chunks_mut(stride).enumerate().for_each(|(y, row)| {
        if y >= win_h as usize {
            return;
        }
        let row_y = y as i32;
        for sp in &sprites {
            draw_body_sprite_row(row, row_y, sp, fast);
        }
    });
}

#[inline]
fn bright_lut(bright: f32) -> [u8; 256] {
    let mut lut = [0u8; 256];
    for (i, v) in lut.iter_mut().enumerate() {
        *v = (i as f32 * bright).clamp(0.0, 255.0) as u8;
    }
    lut
}

#[inline(always)]
fn mul255(v: u32) -> u32 {
    (v + 1 + (v >> 8)) >> 8
}

/// Blend between four texels with 8-bit weights; avoids float<->byte
/// conversions in the inner loop.
#[inline(always)]
fn lerp_ch(a: u8, b: u8, c: u8, d: u8, tx: u32, ty: u32) -> u32 {
    let top = a as u32 * (256 - tx) + b as u32 * tx;
    let bot = c as u32 * (256 - tx) + d as u32 * tx;
    (top * (256 - ty) + bot * ty) >> 16
}

#[inline]
fn draw_body_sprite_row(row: &mut [u8], y: i32, sp: &CardSprite, fast: bool) {
    let s = sp.s;
    let m = thumb::SPRITE_MARGIN;
    let spr = &sp.item.sprite;
    let sw = spr.w as usize;
    let sh = spr.h as usize;
    let p = &spr.pixels;

    let rx = sp.x - m * s;
    let ry = sp.y - m * s;
    let rh = (sp.h + 2.0 * m) * s;
    let fy = y as f32 + 0.5;
    if fy < ry || fy > ry + rh {
        return;
    }

    let inv_s = 1.0 / s;
    let fv = ((fy - ry) * inv_s - 0.5).clamp(0.0, sh as f32 - 1.001);
    let ty0 = fv.floor().max(0.0) as usize;

    // Trim the span to the interpolable texture range so the inner loop needs
    // no per-pixel clamping or flooring.
    let px0 = ((rx + 0.5 * s - 0.5).ceil() as i32).max(0);
    let px1 = ((rx + (sw as f32 - 0.5) * s - 0.5).floor() as i32 + 1).min((row.len() / 4) as i32);
    if px1 <= px0 {
        return;
    }

    let u0 = ((px0 as f32 + 0.5 - rx) * inv_s - 0.5).clamp(0.0, sw as f32 - 1.0);
    let mut ufp = (u0 * 65536.0) as i64;
    let step = (inv_s * 65536.0) as i64;

    // Where the baked card is guaranteed fully opaque, skip alpha and blending.
    let rad = thumb::RADIUS * s;
    let straight = fy >= sp.y + rad && fy <= sp.y + sp.h - rad;
    let op0 = (sp.x + rad).ceil() as i32;
    let op1 = (sp.x + sp.w - rad).floor() as i32;

    // Sprites are premultiplied, so an edge tap is one add over the
    // destination: dst = src + dst * (1 - a).
    if fast {
        for px in px0..px1 {
            let tx0 = ((ufp >> 16) as usize).min(sw - 1);
            let i00 = (ty0 * sw + tx0) * 4;
            let idx = (px as usize) * 4;
            let a = p[i00 + 3] as u32;

            if (straight && px >= op0 && px < op1) || a >= 254 {
                row[idx] = sp.lut[p[i00 + 2] as usize];
                row[idx + 1] = sp.lut[p[i00 + 1] as usize];
                row[idx + 2] = sp.lut[p[i00] as usize];
                row[idx + 3] = 255;
            } else if a > 0 {
                let ia = 255 - a;
                row[idx] =
                    (sp.lut[p[i00 + 2] as usize] as u32 + mul255(row[idx] as u32 * ia)) as u8;
                row[idx + 1] =
                    (sp.lut[p[i00 + 1] as usize] as u32 + mul255(row[idx + 1] as u32 * ia)) as u8;
                row[idx + 2] =
                    (sp.lut[p[i00] as usize] as u32 + mul255(row[idx + 2] as u32 * ia)) as u8;
                row[idx + 3] = (a + mul255(row[idx + 3] as u32 * ia)) as u8;
            }
            ufp += step;
        }
        return;
    }

    let ty1 = (ty0 + 1).min(sh - 1);
    let ty = ((fv - ty0 as f32).clamp(0.0, 1.0) * 256.0) as u32;

    for px in px0..px1 {
        let tx0 = ((ufp >> 16) as usize).min(sw - 1);
        let tx = ((ufp >> 8) & 0xff) as u32;
        let tx1 = (tx0 + 1).min(sw - 1);
        let i00 = (ty0 * sw + tx0) * 4;
        let i10 = (ty0 * sw + tx1) * 4;
        let i01 = (ty1 * sw + tx0) * 4;
        let i11 = (ty1 * sw + tx1) * 4;
        let idx = (px as usize) * 4;

        let r = lerp_ch(p[i00], p[i10], p[i01], p[i11], tx, ty);
        let g = lerp_ch(p[i00 + 1], p[i10 + 1], p[i01 + 1], p[i11 + 1], tx, ty);
        let b = lerp_ch(p[i00 + 2], p[i10 + 2], p[i01 + 2], p[i11 + 2], tx, ty);

        if straight && px >= op0 && px < op1 {
            row[idx] = sp.lut[b as usize];
            row[idx + 1] = sp.lut[g as usize];
            row[idx + 2] = sp.lut[r as usize];
            row[idx + 3] = 255;
        } else {
            let a = lerp_ch(p[i00 + 3], p[i10 + 3], p[i01 + 3], p[i11 + 3], tx, ty);
            if a >= 254 {
                row[idx] = sp.lut[b as usize];
                row[idx + 1] = sp.lut[g as usize];
                row[idx + 2] = sp.lut[r as usize];
                row[idx + 3] = 255;
            } else if a > 0 {
                let ia = 255 - a;
                row[idx] = (sp.lut[b as usize] as u32 + mul255(row[idx] as u32 * ia)) as u8;
                row[idx + 1] = (sp.lut[g as usize] as u32 + mul255(row[idx + 1] as u32 * ia)) as u8;
                row[idx + 2] = (sp.lut[r as usize] as u32 + mul255(row[idx + 2] as u32 * ia)) as u8;
                row[idx + 3] = (a + mul255(row[idx + 3] as u32 * ia)) as u8;
            }
        }
        ufp += step;
    }
}

unsafe fn present(hwnd: HWND, st: &State) {
    let dst = POINT {
        x: st.win_x,
        y: st.win_y,
    };
    let size = SIZE {
        cx: st.win_w,
        cy: st.win_h,
    };
    let src = POINT { x: 0, y: 0 };
    let blend_fn = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER,
        BlendFlags: 0,
        SourceConstantAlpha: (st.fade * 255.0).round() as u8,
        AlphaFormat: AC_SRC_ALPHA,
    };
    UpdateLayeredWindow(
        hwnd, 0, &dst, &size, st.mem_dc, &src, 0, &blend_fn, ULW_ALPHA,
    );
}

fn current_index(st: &State) -> usize {
    let k = st.offset.round() as i64;
    k.rem_euclid(st.items.len() as i64) as usize
}

fn move_cards(st: &mut State, delta: i32) {
    st.target = st.target.round() + delta as f32;
}

/// Any key takes over from the wheel: momentum dies and the strip lands on a
/// whole card immediately, so the keypress acts on a still frame instead of
/// riding out the scroll animation.
fn stop_scroll(st: &mut State) {
    if st.vel != 0.0 || st.offset != st.offset.round() {
        st.vel = 0.0;
        st.offset = st.offset.round();
        st.target = st.offset;
        st.dirty = true;
    }
}

fn jump_to(st: &mut State, idx: usize) {
    let n = st.items.len() as i64;
    let base = st.offset.round() as i64;
    let mut r = (idx as i64 - base).rem_euclid(n);
    if r > n / 2 {
        r -= n;
    }
    st.vel = 0.0;
    st.target = (base + r) as f32;
}

unsafe fn handle_key(hwnd: HWND, vk: u32) {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
    if ptr.is_null() {
        return;
    }
    let st = &mut *ptr;
    if st.closing {
        return;
    }
    st.pulse = true;
    stop_scroll(st);
    match vk {
        VK_LEFT | VK_UP => move_cards(st, -1),
        VK_RIGHT | VK_DOWN => move_cards(st, 1),
        VK_PRIOR => move_cards(st, -5),
        VK_NEXT => move_cards(st, 5),
        VK_HOME => jump_to(st, 0),
        VK_END => jump_to(st, st.items.len().saturating_sub(1)),
        VK_RETURN => {
            st.pending = Some(current_index(st));
            st.closing = true;
        }
        VK_ESCAPE => st.closing = true,
        VK_R => {
            if st.items.len() > 1 {
                let mut rng = rand::thread_rng();
                let current = current_index(st);
                let mut next = current;
                while next == current {
                    next = rng.gen_range(0..st.items.len());
                }
                st.pending = Some(next);
            } else {
                st.pending = Some(0);
            }
            st.closing = true;
        }
        VK_S => crate::daemon::spawn_settings(),
        _ => {}
    }
}

unsafe fn card_rect(st: &State, k: i64, basef: f32) -> (f32, f32, f32, f32) {
    let d = k as f32 - basef;
    let s = scale_at(d);
    let cw = st.card_w as f32 * s;
    let ch = st.card_h as f32 * s;
    let x = st.win_w as f32 * 0.5 + lane_x(d, st.card_w as f32) - cw * 0.5;
    let y = st.win_h as f32 * 0.5 - ch * 0.5;
    (x, y, cw, ch)
}

unsafe fn click(hwnd: HWND, lp: LPARAM) {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
    if ptr.is_null() {
        return;
    }
    let st = &mut *ptr;
    if st.closing {
        return;
    }
    let x = (lp & 0xffff) as u16 as i16 as f32;
    let y = ((lp >> 16) & 0xffff) as u16 as i16 as f32;
    let basef = st.offset;
    let base = basef.round() as i64;
    let hit = |k: i64| -> bool {
        let (left, top, cw, ch) = card_rect(st, k, basef);
        x >= left && x < left + cw && y >= top && y < top + ch
    };
    let mut target = None;
    if hit(base) {
        target = Some(base);
    } else {
        for m in 1..=MAX_D {
            if hit(base + m) {
                target = Some(base + m);
                break;
            }
            if hit(base - m) {
                target = Some(base - m);
                break;
            }
        }
    }
    if let Some(k) = target {
        let idx = k.rem_euclid(st.items.len() as i64) as usize;
        st.pending = Some(idx);
        st.closing = true;
    }
}

unsafe fn tick(hwnd: HWND, st: &mut State) -> bool {
    let now = win32::now_us();
    let dt = ((now.saturating_sub(st.last_tick)) as f32 / 1_000_000.0).clamp(0.0002, 0.05);
    st.last_tick = now;

    let mut active = false;
    if st.closing {
        active = true;
        st.fade -= dt * 10.0;
        if st.fade <= 0.0 {
            st.fade = 0.0;
            st.quit = true;
        }
    } else if st.fade < 1.0 {
        active = true;
        st.fade = (st.fade + dt * 9.0).min(1.0);
    }

    if !st.closing {
        if st.vel.abs() > 0.05 {
            active = true;
            st.offset += st.vel * dt;
            st.vel *= (-dt * 6.5).exp();
            if st.vel.abs() < 0.06 {
                st.vel = 0.0;
                st.target = st.offset.round();
            }
        } else {
            let diff = st.target - st.offset;
            if diff.abs() > 0.002 {
                active = true;
                st.offset += diff * (1.0 - (-dt * 24.0).exp());
            } else if diff != 0.0 {
                st.offset = st.target;
                active = true;
            }
        }
    }

    if !active && st.dirty && !st.closing {
        st.dirty = false;
        active = true;
    }

    let total = st.items.len() as f32;
    if total > 0.0 && (st.offset.abs() > total * 1000.0 || st.target.abs() > total * 1000.0) {
        let shift = (st.offset / total).round() * total;
        st.offset -= shift;
        st.target -= shift;
    }

    if active || st.quit {
        render(st);
        present(hwnd, st);
    }

    if !active && !st.closing && st.fade >= 1.0 {
        let idx = current_index(st) as i64;
        if idx != st.last_warm {
            st.last_warm = idx;
            let path = &st.items[idx as usize].path;
            // Only bake frames that do not exist yet; cached wallpapers cost
            // nothing to apply, so scrolling must not trigger decode bursts.
            if !crate::wallpaper::cached_any(path, st.ctx.settings.video_fit) {
                let _ = st.warm_tx.send(path.clone());
            }
        }
    }
    active
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            0
        }
        WM_KEYDOWN => {
            handle_key(hwnd, wp as u32);
            0
        }
        WM_MOUSEWHEEL => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
            if !ptr.is_null() {
                let st = &mut *ptr;
                if !st.closing {
                    st.pulse = true;
                    let delta = (((wp >> 16) & 0xffff) as u16 as i16) as f32;
                    st.target = st.offset;
                    st.vel = (st.vel + delta / 120.0 * 2.4).clamp(-9.0, 9.0);
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            click(hwnd, lp);
            0
        }
        WM_CLOSE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
            if !ptr.is_null() {
                (*ptr).closing = true;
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
