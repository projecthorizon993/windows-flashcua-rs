//! Native Win32 `UpdateLayeredWindow` per-pixel alpha cursor overlay.
//!
//! Uses a tiny 128×128 premultiplied BGRA popup window (~64 KB buffer instead of
//! a fullscreen canvas) with:
//!   WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
//!
//! Zero focus stealing, 100% click-through, smooth 60 FPS glide animation,
//! expanding click ripples, and native 20 FPS RIFF/ACON `.ani` playback.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::thread;

use crate::ani::{self, AnimatedCursor};

pub enum OverlayCmd {
    Glide { x: i32, y: i32, duration_ms: u32 },
    Ripple { x: i32, y: i32, right: bool },
    SetCursor { path: Option<PathBuf>, size: u32 },
    Hide,
}

#[derive(Clone)]
pub struct OverlayHandle {
    tx: Option<Sender<OverlayCmd>>,
}

impl OverlayHandle {
    #[must_use]
    pub fn spawn(initial_cursor: Option<PathBuf>, cursor_size: u32) -> Self {
        let (tx, rx) = mpsc::channel();
        #[cfg(windows)]
        {
            thread::Builder::new()
                .name("flashcua-overlay".into())
                .spawn(move || imp::run_overlay(rx, initial_cursor, cursor_size))
                .ok();
            Self { tx: Some(tx) }
        }
        #[cfg(not(windows))]
        {
            let _ = (rx, initial_cursor, cursor_size);
            Self { tx: None }
        }
    }

    pub fn glide_to(&self, x: i32, y: i32, duration_ms: u32) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::Glide { x, y, duration_ms });
        }
    }

    pub fn ripple(&self, x: i32, y: i32, right: bool) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::Ripple { x, y, right });
        }
    }

    pub fn set_cursor(&self, path: Option<PathBuf>, size: u32) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::SetCursor { path, size });
        }
    }

    pub fn hide(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(OverlayCmd::Hide);
        }
    }
}

fn load_cursor_asset(path: Option<&Path>, target_size: u32) -> Option<AnimatedCursor> {
    let mut p = path?.to_path_buf();
    if !p.exists() {
        return None;
    }
    if p.is_dir() {
        for cand in [
            "01 Normal Select.ani",
            "normal.ani",
            "normal.cur",
            "pointer.cur",
            "cursor.png",
        ] {
            let c = p.join(cand);
            if c.exists() {
                p = c;
                break;
            }
        }
    }
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "ani" {
        return ani::load_ani(&p, target_size)
            .ok()
            .filter(|a| !a.frames.is_empty());
    }
    if matches!(ext.as_str(), "cur" | "ico") {
        let raw = std::fs::read(&p).ok()?;
        let (mut img, hx, hy) = ani::extract_cur_image(&raw, target_size)?;
        if img.width().max(img.height()) != target_size {
            img = img.resize(
                target_size,
                target_size,
                image::imageops::FilterType::Lanczos3,
            );
        }
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        return Some(AnimatedCursor {
            frames: vec![ani::CursorFrame {
                rgba: rgba.into_raw(),
                width,
                height,
                duration_ms: 1000,
            }],
            hotspot_x: hx,
            hotspot_y: hy,
        });
    }
    let mut img = image::open(&p).ok()?;
    if img.width().max(img.height()) != target_size {
        img = img.resize(
            target_size,
            target_size,
            image::imageops::FilterType::Lanczos3,
        );
    }
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(AnimatedCursor {
        frames: vec![ani::CursorFrame {
            rgba: rgba.into_raw(),
            width,
            height,
            duration_ms: 1000,
        }],
        hotspot_x: 0,
        hotspot_y: 0,
    })
}

/// Premultiply & blit an RGBA frame into the 128×128 BGRA canvas at `(ox, oy)`.
#[cfg_attr(not(windows), expect(dead_code, reason = "called only on Windows"))]
fn blit_rgba(
    dst: &mut [u8],
    canvas: usize,
    src: &[u8],
    sw: usize,
    sh: usize,
    ox: usize,
    oy: usize,
) {
    for y in 0..sh {
        let dy = oy + y;
        if dy >= canvas {
            break;
        }
        for x in 0..sw {
            let dx = ox + x;
            if dx >= canvas {
                break;
            }
            let si = (y * sw + x) * 4;
            let a = u16::from(src[si + 3]);
            if a == 0 {
                continue;
            }
            let di = (dy * canvas + dx) * 4;
            let sr = (u16::from(src[si]) * a / 255) as u8;
            let sg = (u16::from(src[si + 1]) * a / 255) as u8;
            let sb = (u16::from(src[si + 2]) * a / 255) as u8;
            let inv = 255 - a;
            dst[di] = sb.saturating_add((u16::from(dst[di]) * inv / 255) as u8);
            dst[di + 1] = sg.saturating_add((u16::from(dst[di + 1]) * inv / 255) as u8);
            dst[di + 2] = sr.saturating_add((u16::from(dst[di + 2]) * inv / 255) as u8);
            dst[di + 3] = (a as u8).saturating_add((u16::from(dst[di + 3]) * inv / 255) as u8);
        }
    }
}

/// Soft anti-aliased ring ripple drawn directly in premultiplied BGRA.
#[cfg_attr(not(windows), expect(dead_code, reason = "called only on Windows"))]
fn draw_ring(
    dst: &mut [u8],
    canvas: usize,
    cx: f32,
    cy: f32,
    radius: f32,
    color: [u8; 3],
    alpha: f32,
) {
    let min_x = (cx - radius - 3.0).max(0.0) as usize;
    let max_x = (cx + radius + 3.0).min((canvas - 1) as f32) as usize;
    let min_y = (cy - radius - 3.0).max(0.0) as usize;
    let max_y = (cy + radius + 3.0).min((canvas - 1) as f32) as usize;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            let edge = (d - radius).abs();
            if edge < 2.2 {
                let cov = (1.0 - edge / 2.2) * alpha;
                let a = (cov * 255.0).clamp(0.0, 255.0) as u16;
                let di = (y * canvas + x) * 4;
                let inv = 255 - a;
                let pb = (u16::from(color[2]) * a / 255) as u8;
                let pg = (u16::from(color[1]) * a / 255) as u8;
                let pr = (u16::from(color[0]) * a / 255) as u8;
                dst[di] = pb.saturating_add((u16::from(dst[di]) * inv / 255) as u8);
                dst[di + 1] = pg.saturating_add((u16::from(dst[di + 1]) * inv / 255) as u8);
                dst[di + 2] = pr.saturating_add((u16::from(dst[di + 2]) * inv / 255) as u8);
                dst[di + 3] = (a as u8).saturating_add((u16::from(dst[di + 3]) * inv / 255) as u8);
            }
        }
    }
}

/// Crisp anti-aliased fallback pointer when no `.ani`/`.cur`/`.png` is set.
#[cfg_attr(not(windows), expect(dead_code, reason = "called only on Windows"))]
fn draw_fallback_pointer(dst: &mut [u8], canvas: usize, ox: usize, oy: usize) {
    // Simple tapered triangle arrow with cyan rim & dark core
    for y in 0..28usize {
        let max_x = ((y as f32) * 0.72).ceil() as usize;
        for x in 0..=max_x {
            let dy = oy + y;
            let dx = ox + x;
            if dx >= canvas || dy >= canvas {
                continue;
            }
            if y > 18 && x > (y - 10) {
                continue;
            }
            let border = x <= 1 || y <= 1 || x + 2 >= max_x;
            let (r, g, b, a) = if border {
                (34u8, 211u8, 238u8, 255u8)
            } else {
                (11u8, 15u8, 25u8, 240u8)
            };
            let di = (dy * canvas + dx) * 4;
            let af = u16::from(a);
            dst[di] = (u16::from(b) * af / 255) as u8;
            dst[di + 1] = (u16::from(g) * af / 255) as u8;
            dst[di + 2] = (u16::from(r) * af / 255) as u8;
            dst[di + 3] = a;
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::sync::mpsc::Receiver;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
        ReleaseDC, SelectObject,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, HWND_TOPMOST, MSG, PM_REMOVE,
        PeekMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow, TranslateMessage,
        ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::w;

    use super::{OverlayCmd, blit_rgba, draw_fallback_pointer, draw_ring, load_cursor_asset};

    const CANVAS: usize = 128;
    const CENTER: i32 = (CANVAS / 2) as i32;

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    pub fn run_overlay(
        rx: Receiver<OverlayCmd>,
        initial_cursor: Option<std::path::PathBuf>,
        cursor_size: u32,
    ) {
        // SAFETY: Dedicated Win32 overlay thread owning its window & DIB section.
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class_name = w!("FlashCuaLayeredCursor");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let ex = WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE;
            let Ok(hwnd) = CreateWindowExW(
                ex,
                class_name,
                w!("FlashCuaCursor"),
                WS_POPUP,
                0,
                0,
                CANVAS as i32,
                CANVAS as i32,
                None,
                None,
                Some(hinst.into()),
                None,
            ) else {
                return;
            };

            let hdc_screen = GetDC(None);
            let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: CANVAS as i32,
                    biHeight: -(CANVAS as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
            let Ok(hbmp) =
                CreateDIBSection(Some(hdc_mem), &bi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
            else {
                let _ = DeleteDC(hdc_mem);
                ReleaseDC(None, hdc_screen);
                return;
            };
            let _old_obj = SelectObject(hdc_mem, hbmp.into());
            let pixels = std::slice::from_raw_parts_mut(bits_ptr.cast::<u8>(), CANVAS * CANVAS * 4);

            let mut cursor = load_cursor_asset(initial_cursor.as_deref(), cursor_size);
            let mut frame_idx = 0usize;
            let mut next_frame = Instant::now();
            let mut visible = false;
            let (mut cx, mut cy) = (640.0f32, 360.0f32);
            let (mut sx, mut sy) = (cx, cy);
            let (mut tx, mut ty) = (cx, cy);
            let mut anim_start = Instant::now();
            let mut anim_dur = Duration::from_millis(160);
            let mut ripple: Option<(Instant, bool)> = None;

            let mut msg = MSG::default();
            loop {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        OverlayCmd::Glide { x, y, duration_ms } => {
                            sx = cx;
                            sy = cy;
                            tx = x as f32;
                            ty = y as f32;
                            anim_start = Instant::now();
                            anim_dur = Duration::from_millis(u64::from(duration_ms.max(10)));
                            if !visible {
                                visible = true;
                                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            }
                        }
                        OverlayCmd::Ripple { x, y, right } => {
                            tx = x as f32;
                            ty = y as f32;
                            cx = tx;
                            cy = ty;
                            ripple = Some((Instant::now(), right));
                            if !visible {
                                visible = true;
                                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            }
                        }
                        OverlayCmd::SetCursor { path, size } => {
                            cursor = load_cursor_asset(path.as_deref(), size);
                            frame_idx = 0;
                            next_frame = Instant::now();
                        }
                        OverlayCmd::Hide => {
                            visible = false;
                            let _ = ShowWindow(hwnd, SW_HIDE);
                        }
                    }
                }

                if visible {
                    let now = Instant::now();
                    let t = (now.duration_since(anim_start).as_secs_f32() / anim_dur.as_secs_f32())
                        .clamp(0.0, 1.0);
                    let ease = 1.0 - (1.0 - t).powi(3);
                    cx = sx + (tx - sx) * ease;
                    cy = sy + (ty - sy) * ease;

                    pixels.fill(0);

                    if let Some((r_start, is_right)) = ripple {
                        let p = now.duration_since(r_start).as_secs_f32() / 0.36;
                        if p < 1.0 {
                            let rad = 6.0 + p * 34.0;
                            let color = if is_right {
                                [251, 113, 133]
                            } else {
                                [34, 211, 238]
                            };
                            draw_ring(
                                pixels,
                                CANVAS,
                                CENTER as f32,
                                CENTER as f32,
                                rad,
                                color,
                                1.0 - p,
                            );
                        } else {
                            ripple = None;
                        }
                    }

                    if let Some(anim) = &cursor {
                        if anim.frames.len() > 1 && now >= next_frame {
                            frame_idx = (frame_idx + 1) % anim.frames.len();
                            next_frame = now
                                + Duration::from_millis(u64::from(
                                    anim.frames[frame_idx].duration_ms,
                                ));
                        }
                        let f = &anim.frames[frame_idx];
                        let ox = (CENTER - i32::from(anim.hotspot_x)).max(0) as usize;
                        let oy = (CENTER - i32::from(anim.hotspot_y)).max(0) as usize;
                        blit_rgba(
                            pixels,
                            CANVAS,
                            &f.rgba,
                            f.width as usize,
                            f.height as usize,
                            ox,
                            oy,
                        );
                    } else {
                        draw_fallback_pointer(pixels, CANVAS, CENTER as usize, CENTER as usize);
                    }

                    let pt_dst = POINT {
                        x: cx.round() as i32 - CENTER,
                        y: cy.round() as i32 - CENTER,
                    };
                    let sz = SIZE {
                        cx: CANVAS as i32,
                        cy: CANVAS as i32,
                    };
                    let pt_src = POINT { x: 0, y: 0 };
                    let blend = BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: 255,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                    };
                    let _ = UpdateLayeredWindow(
                        hwnd,
                        Some(hdc_screen),
                        Some(&pt_dst),
                        Some(&sz),
                        Some(hdc_mem),
                        Some(&pt_src),
                        COLORREF(0),
                        Some(&blend),
                        ULW_ALPHA,
                    );
                    let _ = HWND_TOPMOST;
                }

                std::thread::sleep(Duration::from_millis(16));
            }

            // Unreachable cleanup kept for clarity
            #[allow(unreachable_code)]
            {
                SelectObject(hdc_mem, _old_obj);
                let _ = DeleteObject(hbmp.into());
                let _ = DeleteDC(hdc_mem);
                ReleaseDC(None, hdc_screen);
            }
        }
    }
}
