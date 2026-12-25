//! Minimal Win32 input & window management (`SendInput`, DPI awareness, Escape kill switch).

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS,
        KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS,
        MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
        MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_ESCAPE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect,
        GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible, SM_CXSCREEN,
        SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    use windows::core::BOOL;

    use serde::Serialize;

    #[derive(Debug, Clone, Serialize)]
    pub struct WindowInfo {
        pub hwnd: isize,
        pub title: String,
        pub active: bool,
        pub rect: [i32; 4],
    }

    pub fn enable_dpi_awareness() {
        // SAFETY: Setting process DPI awareness once at startup has no aliasing hazards.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }

    #[must_use]
    pub fn is_escape_pressed() -> bool {
        // SAFETY: Querying hardware Escape key state is safe on any thread.
        unsafe { (GetAsyncKeyState(i32::from(VK_ESCAPE.0)) as u16 & 0x8000) != 0 }
    }

    #[must_use]
    pub fn physical_size() -> (i32, i32) {
        // SAFETY: Querying primary monitor dimensions.
        unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
    }

    #[must_use]
    pub fn cursor_pos() -> (i32, i32) {
        let mut pt = POINT::default();
        // SAFETY: Valid stack pointer to POINT.
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        (pt.x, pt.y)
    }

    fn to_abs(x: i32, y: i32) -> (i32, i32) {
        // SAFETY: Reading virtual desktop bounds.
        let (vx, vy, vw, vh) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
                GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
            )
        };
        let ax =
            (((i64::from(x - vx) * 65535) / i64::from((vw - 1).max(1))).clamp(0, 65535)) as i32;
        let ay =
            (((i64::from(y - vy) * 65535) / i64::from((vh - 1).max(1))).clamp(0, 65535)) as i32;
        (ax, ay)
    }

    fn mouse_input(flags: MOUSE_EVENT_FLAGS, x: Option<(i32, i32)>, data: u32) -> INPUT {
        let (dx, dy, final_flags) = if let Some((px, py)) = x {
            let (ax, ay) = to_abs(px, py);
            (
                ax,
                ay,
                flags | MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
            )
        } else {
            (0, 0, flags)
        };
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data,
                    dwFlags: final_flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn send(inputs: &[INPUT]) {
        if inputs.is_empty() {
            return;
        }
        // SAFETY: Slice pointer and size match `INPUT` layout.
        unsafe {
            let _ = SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }

    pub fn move_to(x: i32, y: i32) {
        send(&[mouse_input(MOUSEEVENTF_MOVE, Some((x, y)), 0)]);
    }

    pub fn click(x: i32, y: i32, button: &str, restore: bool) {
        let saved = restore.then(cursor_pos);
        let (down, up) = match button {
            "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        };
        send(&[
            mouse_input(MOUSEEVENTF_MOVE, Some((x, y)), 0),
            mouse_input(down, None, 0),
            mouse_input(up, None, 0),
        ]);
        if let Some((sx, sy)) = saved {
            move_to(sx, sy);
        }
    }

    pub fn scroll(amount: i32, x: Option<(i32, i32)>) {
        if let Some((px, py)) = x {
            move_to(px, py);
        }
        let delta = (amount.saturating_mul(120)) as u32;
        send(&[mouse_input(MOUSEEVENTF_WHEEL, None, delta)]);
    }

    pub fn type_text(text: &str) {
        let mut batch = Vec::with_capacity(text.len() * 2);
        for unit in text.encode_utf16() {
            batch.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
            batch.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
        send(&batch);
    }

    #[expect(dead_code, reason = "convenience helper for single-key taps")]
    pub fn tap_vk(vk: u16, extended: bool) {
        press_chord(&[(vk, extended)]);
    }

    pub fn press_chord(keys: &[(u16, bool)]) {
        if keys.is_empty() {
            return;
        }
        let mut batch = Vec::with_capacity(keys.len() * 2);
        for &(vk, extended) in keys {
            let mut flags = KEYBD_EVENT_FLAGS(0);
            if extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            batch.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(vk),
                        wScan: 0,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
        for &(vk, extended) in keys.iter().rev() {
            let mut flags = KEYEVENTF_KEYUP;
            if extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            batch.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(vk),
                        wScan: 0,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
        send(&batch);
    }

    pub fn list_windows(limit: usize) -> Vec<WindowInfo> {
        struct Ctx {
            active: isize,
            limit: usize,
            out: Vec<WindowInfo>,
        }
        unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
            // SAFETY: Pointer originates from stack `Ctx` in `list_windows`.
            let ctx = unsafe { &mut *(lparam.0 as *mut Ctx) };
            if ctx.out.len() >= ctx.limit {
                return BOOL(0);
            }
            // SAFETY: Querying visible top-level window metadata.
            unsafe {
                if !IsWindowVisible(hwnd).as_bool() {
                    return BOOL(1);
                }
                let len = GetWindowTextLengthW(hwnd);
                if len <= 0 {
                    return BOOL(1);
                }
                let mut buf = vec![0u16; (len + 1) as usize];
                let got = GetWindowTextW(hwnd, &mut buf);
                if got <= 0 {
                    return BOOL(1);
                }
                let title = String::from_utf16_lossy(&buf[..got as usize]);
                let mut rect = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rect);
                if rect.right <= rect.left || rect.bottom <= rect.top {
                    return BOOL(1);
                }
                ctx.out.push(WindowInfo {
                    hwnd: hwnd.0 as isize,
                    title,
                    active: hwnd.0 as isize == ctx.active,
                    rect: [rect.left, rect.top, rect.right, rect.bottom],
                });
            }
            BOOL(1)
        }

        // SAFETY: Valid stack context during synchronous EnumWindows call.
        let mut ctx = Ctx {
            active: unsafe { GetForegroundWindow().0 as isize },
            limit,
            out: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(Some(callback), LPARAM(&mut ctx as *mut Ctx as isize));
        }
        ctx.out
    }

    pub fn focus_window(query: &str) -> Option<WindowInfo> {
        let q = query.trim().to_ascii_lowercase();
        let target = list_windows(100)
            .into_iter()
            .find(|w| w.title.to_ascii_lowercase().contains(&q) || w.hwnd.to_string() == q)?;
        let hwnd = HWND(target.hwnd as *mut _);
        // SAFETY: Restoring and focusing a valid enumerated HWND.
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
        Some(target)
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(not(windows))]
#[derive(Debug, Clone, serde::Serialize)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub active: bool,
    pub rect: [i32; 4],
}

#[cfg(not(windows))]
pub fn enable_dpi_awareness() {}
#[cfg(not(windows))]
#[must_use]
pub fn is_escape_pressed() -> bool {
    false
}
#[cfg(not(windows))]
#[must_use]
pub fn physical_size() -> (i32, i32) {
    (1920, 1080)
}
#[cfg(not(windows))]
pub fn move_to(_x: i32, _y: i32) {}
#[cfg(not(windows))]
pub fn click(_x: i32, _y: i32, _button: &str, _restore: bool) {}
#[cfg(not(windows))]
pub fn scroll(_amount: i32, _x: Option<(i32, i32)>) {}
#[cfg(not(windows))]
pub fn type_text(_text: &str) {}
#[cfg(not(windows))]
pub fn tap_vk(_vk: u16, _extended: bool) {}
#[cfg(not(windows))]
pub fn press_chord(_keys: &[(u16, bool)]) {}
#[cfg(not(windows))]
#[must_use]
pub fn list_windows(_limit: usize) -> Vec<WindowInfo> {
    Vec::new()
}
#[cfg(not(windows))]
#[must_use]
pub fn focus_window(_query: &str) -> Option<WindowInfo> {
    None
}
