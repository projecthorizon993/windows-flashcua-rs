//! Lightweight Windows FlashCUA MCP server v0.2.0
//! (stdio JSON-RPC 2.0, native UpdateLayeredWindow `.ani` cursor overlay,
//! Win32 GDI live capture, and frosted-glass HTML/CSS chat dialog).

mod ani;
mod capture;
mod config;
mod dialog;
mod handoff;
mod overlay;
mod ril;
mod ui;
mod win_input;

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{Value, json};

use crate::capture::ScreenCapturer;
use crate::config::{Config, config_path, load as load_cfg};
use crate::overlay::OverlayHandle;
use crate::ril::{Step, parse_chain, validate_chain};

struct AppState {
    cfg: Config,
    cfg_mtime: Option<std::time::SystemTime>,
    overlay: OverlayHandle,
    capturer: ScreenCapturer,
    history: Vec<(String, String)>,
    exec_calls: u64,
    actions_executed: u64,
    frames_sent: u64,
    est_tokens: u64,
    last_exec_ms: Option<f64>,
    last_image_size: [u32; 2],
}

impl AppState {
    fn new() -> Self {
        let cp = config_path();
        let cfg = load_cfg(&cp);
        let cfg_mtime = std::fs::metadata(&cp).and_then(|m| m.modified()).ok();
        let initial_cursor =
            (!cfg.cursor_path.trim().is_empty()).then(|| PathBuf::from(&cfg.cursor_path));
        let overlay = OverlayHandle::spawn(initial_cursor, cfg.cursor_size);
        Self {
            cfg,
            cfg_mtime,
            overlay,
            capturer: ScreenCapturer::new(),
            history: Vec::new(),
            exec_calls: 0,
            actions_executed: 0,
            frames_sent: 0,
            est_tokens: 12_000, // baseline prompt + tool schema estimate
            last_exec_ms: None,
            last_image_size: [1280, 720],
        }
    }

    fn record_frame(&mut self, img_w: u32, img_h: u32) {
        self.frames_sent += 1;
        // Rough vision token estimate proportional to image area (~850 for 1280x720)
        let pixels = u64::from(img_w) * u64::from(img_h);
        let est = (pixels / 1080).clamp(256, 1600);
        self.est_tokens = self.est_tokens.saturating_add(est);
    }

    fn compact_recommended(&self) -> bool {
        self.est_tokens >= self.cfg.handoff_threshold_tokens
    }

    fn reload_cfg(&mut self) {
        let cp = config_path();
        let mtime = std::fs::metadata(&cp).and_then(|m| m.modified()).ok();
        if mtime.is_none() || mtime == self.cfg_mtime {
            return;
        }
        self.cfg_mtime = mtime;
        let next = load_cfg(&cp);
        if next.cursor_path != self.cfg.cursor_path || next.cursor_size != self.cfg.cursor_size {
            let p = (!next.cursor_path.trim().is_empty()).then(|| PathBuf::from(&next.cursor_path));
            self.overlay.set_cursor(p, next.cursor_size);
        }
        self.cfg = next;
    }

    fn frame_path() -> PathBuf {
        PathBuf::from("frames").join("latest.jpg")
    }

    fn map_coord(&self, x: f64, y: f64, space: &str) -> (i32, i32) {
        let (pw, ph) = win_input::physical_size();
        match space {
            "physical" => (x.round() as i32, y.round() as i32),
            "norm1000" => (
                ((x.clamp(0.0, 999.0) * f64::from(pw)) / 1000.0).round() as i32,
                ((y.clamp(0.0, 999.0) * f64::from(ph)) / 1000.0).round() as i32,
            ),
            _ => {
                let [iw, ih] = self.last_image_size;
                let sx = f64::from(pw) / f64::from(iw.max(1));
                let sy = f64::from(ph) / f64::from(ih.max(1));
                ((x * sx).round() as i32, (y * sy).round() as i32)
            }
        }
    }

    fn execute_ril(&mut self, ril_text: &str, coord_space: &str, restore_cursor: bool) -> Value {
        let steps = parse_chain(ril_text);
        if steps.is_empty() {
            return json!({ "ok": false, "error": "Empty or unparseable RIL string" });
        }
        if let Err(errors) = validate_chain(&steps) {
            let msgs: Vec<String> = errors.into_iter().map(|e| e.to_string()).collect();
            return json!({ "ok": false, "error": "Invalid RIL chain", "problems": msgs });
        }

        let start = Instant::now();
        let mut trace = Vec::with_capacity(steps.len());
        let mut aborted: Option<String> = None;

        for step in &steps {
            if win_input::is_escape_pressed() {
                aborted = Some("Emergency stop: Escape pressed".into());
                break;
            }
            match step {
                Step::Text(text) => {
                    win_input::type_text(text);
                    trace.push(json!({ "action": "type", "chars": text.chars().count() }));
                }
                Step::Event { name, args, .. } => {
                    let pt = |i: usize| -> Option<(i32, i32)> {
                        let x = args.get(i)?.parse::<f64>().ok()?;
                        let y = args.get(i + 1)?.parse::<f64>().ok()?;
                        Some(self.map_coord(x, y, coord_space))
                    };
                    match name.as_str() {
                        "click" | "right" | "middle" => {
                            if let Some((x, y)) = pt(0) {
                                self.overlay.glide_to(x, y, 120);
                                self.overlay.ripple(x, y, name == "right");
                                win_input::click(x, y, name, restore_cursor);
                                trace.push(json!({ "action": name, "x": x, "y": y }));
                            }
                        }
                        "move" | "point" => {
                            if let Some((x, y)) = pt(0) {
                                self.overlay.glide_to(x, y, 160);
                                if name == "point" {
                                    self.overlay.ripple(x, y, false);
                                } else if !restore_cursor {
                                    win_input::move_to(x, y);
                                }
                                trace.push(json!({ "action": name, "x": x, "y": y, "virtual_only": restore_cursor || name == "point" }));
                            }
                        }
                        "clear" => {
                            self.overlay.hide();
                            trace.push(json!({ "action": "clear" }));
                        }
                        "scroll" => {
                            let amt = args
                                .first()
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(0.0) as i32;
                            let target = (args.len() == 3).then(|| pt(1)).flatten();
                            if let Some((x, y)) = target {
                                self.overlay.glide_to(x, y, 100);
                            }
                            win_input::scroll(amt, target);
                            trace.push(json!({ "action": "scroll", "amount": amt }));
                        }
                        "pause" => {
                            let ms = args
                                .first()
                                .and_then(|s| s.parse::<u64>().ok())
                                .unwrap_or(200)
                                .min(10_000);
                            std::thread::sleep(std::time::Duration::from_millis(ms));
                            trace.push(json!({ "action": "pause", "ms": ms }));
                        }
                        "key" => {
                            let chord: Vec<(u16, bool)> = args
                                .iter()
                                .filter_map(|k| {
                                    key_to_vk(k).map(|vk| {
                                        (vk, matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B))
                                    })
                                })
                                .collect();
                            win_input::press_chord(&chord);
                            trace.push(json!({ "action": "key", "keys": args }));
                        }
                        _ => trace.push(json!({ "action": name, "args": args })),
                    }
                }
                Step::Bad(raw) => {
                    aborted = Some(format!("Bad step: {raw}"));
                    break;
                }
            }
            self.actions_executed += 1;
        }

        let exec_ms = start.elapsed().as_secs_f64() * 1000.0;
        self.exec_calls += 1;
        self.last_exec_ms = Some((exec_ms * 100.0).round() / 100.0);
        let (pw, ph) = win_input::physical_size();

        json!({
            "ok": aborted.is_none(),
            "aborted": aborted,
            "exec_ms": self.last_exec_ms,
            "physical_size": [pw, ph],
            "steps": trace,
        })
    }

    fn tools_list() -> Value {
        json!({
            "tools": [
                { "name": "cua_observe", "description": "Capture the live Windows screen as a JPEG image + metadata.", "inputSchema": { "type": "object", "properties": { "max_width": { "type": "integer", "default": 1280 }, "quality": { "type": "integer", "default": 72 } } } },
                { "name": "cua_exec", "description": "Validate and execute a FlashCUA RIL chain with animated .ani cursor overlay & Win32 SendInput.", "inputSchema": { "type": "object", "properties": { "ril": { "type": "string" }, "coord_space": { "type": "string", "default": "image" }, "restore_cursor": { "type": "boolean", "default": true }, "capture_after": { "type": "boolean", "default": false } }, "required": ["ril"] } },
                { "name": "cua_ask_next", "description": "Open the frosted-glass animated chat dialog and wait for the user's reply.", "inputSchema": { "type": "object", "properties": { "message": { "type": "string", "default": "Ready! What next?" }, "timeout_s": { "type": "integer", "default": 180 } } } },
                { "name": "cua_windows", "description": "List visible top-level Windows windows and optionally focus one.", "inputSchema": { "type": "object", "properties": { "limit": { "type": "integer", "default": 30 }, "focus": { "type": "string", "default": "" } } } },
                { "name": "cua_cursor", "description": "Set custom .ani/.cur/.png cursor path on the live layered overlay.", "inputSchema": { "type": "object", "properties": { "path": { "type": "string", "default": "" }, "size": { "type": "integer", "default": 44 } } } },
                { "name": "cua_settings", "description": "Launch the frosted-glass Settings Studio window.", "inputSchema": { "type": "object", "properties": {} } },
                { "name": "cua_handoff", "description": "Start a fresh Antigravity conversation with a compact summary when context nears 200k tokens.", "inputSchema": { "type": "object", "properties": { "summary": { "type": "string" }, "title": { "type": "string", "default": "FlashCUA Handoff" }, "model": { "type": "string", "default": "flash" } }, "required": ["summary"] } },
                { "name": "cua_status", "description": "Return screen size, Escape state, cursor config, token estimate, and timing stats.", "inputSchema": { "type": "object", "properties": {} } },
                { "name": "cua_stop", "description": "Hide cursor overlay, clear chat history, and stop active actions.", "inputSchema": { "type": "object", "properties": {} } }
            ]
        })
    }

    fn call_tool(&mut self, name: &str, args: &Value) -> Value {
        match name {
            "cua_observe" => {
                let max_w = args
                    .get("max_width")
                    .and_then(Value::as_u64)
                    .unwrap_or(1280) as u32;
                let qual = args
                    .get("quality")
                    .and_then(Value::as_u64)
                    .unwrap_or(72)
                    .clamp(10, 95) as u8;
                match self.capturer.capture_jpeg(max_w, qual, &Self::frame_path()) {
                    Ok((meta, b64)) => {
                        self.last_image_size = meta.image_size;
                        self.record_frame(meta.image_size[0], meta.image_size[1]);
                        let mut val = serde_json::to_value(&meta).unwrap_or(Value::Null);
                        val["est_tokens"] = json!(self.est_tokens);
                        val["frames_sent"] = json!(self.frames_sent);
                        val["compact_recommended"] = json!(self.compact_recommended());
                        json!({
                            "content": [
                                { "type": "text", "text": val.to_string() },
                                { "type": "image", "data": b64, "mimeType": "image/jpeg" }
                            ]
                        })
                    }
                    Err(e) => {
                        json!({ "content": [{ "type": "text", "text": json!({ "ok": false, "error": e }).to_string() }] })
                    }
                }
            }
            "cua_exec" => {
                self.reload_cfg();
                let ril_str = args.get("ril").and_then(Value::as_str).unwrap_or("");
                let space = args
                    .get("coord_space")
                    .and_then(Value::as_str)
                    .unwrap_or("image");
                let restore = args
                    .get("restore_cursor")
                    .and_then(Value::as_bool)
                    .unwrap_or(self.cfg.restore_cursor);
                let cap_after = args
                    .get("capture_after")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let mut res = self.execute_ril(ril_str, space, restore);
                self.est_tokens = self.est_tokens.saturating_add(100);
                res["est_tokens"] = json!(self.est_tokens);
                res["compact_recommended"] = json!(self.compact_recommended());
                if cap_after
                    && let Ok((meta, b64)) =
                        self.capturer.capture_jpeg(1280, 72, &Self::frame_path())
                {
                    self.last_image_size = meta.image_size;
                    self.record_frame(meta.image_size[0], meta.image_size[1]);
                    res["frame"] = serde_json::to_value(meta).unwrap_or(Value::Null);
                    res["est_tokens"] = json!(self.est_tokens);
                    res["compact_recommended"] = json!(self.compact_recommended());
                    return json!({
                        "content": [
                            { "type": "text", "text": res.to_string() },
                            { "type": "image", "data": b64, "mimeType": "image/jpeg" }
                        ]
                    });
                }
                json!({ "content": [{ "type": "text", "text": res.to_string() }] })
            }
            "cua_ask_next" => {
                self.reload_cfg();
                let msg = args
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Ready! What next?");
                let timeout = args.get("timeout_s").and_then(Value::as_u64).unwrap_or(180);
                let out = dialog::ask_next(msg, &mut self.history, &self.cfg, timeout);
                json!({ "content": [{ "type": "text", "text": out.to_string() }] })
            }
            "cua_windows" => {
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(30) as usize;
                let focus = args.get("focus").and_then(Value::as_str).unwrap_or("");
                let focused = (!focus.trim().is_empty())
                    .then(|| win_input::focus_window(focus))
                    .flatten();
                json!({ "content": [{ "type": "text", "text": json!({ "focused": focused, "windows": win_input::list_windows(limit) }).to_string() }] })
            }
            "cua_cursor" => {
                let path = args
                    .get("path")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let size = args
                    .get("size")
                    .and_then(Value::as_u64)
                    .unwrap_or(u64::from(self.cfg.cursor_size)) as u32;
                self.cfg.cursor_size = size;
                if path.is_empty() {
                    self.cfg.cursor_path.clear();
                    self.overlay.set_cursor(None, size);
                    return json!({ "content": [{ "type": "text", "text": json!({ "ok": true, "cursor_path": "" }).to_string() }] });
                }
                let p = Path::new(path);
                let exists = p.exists();
                if exists {
                    self.cfg.cursor_path = path.to_owned();
                    self.overlay.set_cursor(Some(p.to_path_buf()), size);
                }
                let info = if exists && path.to_ascii_lowercase().ends_with(".ani") {
                    ani::load_ani(p, size)
                        .ok()
                        .map(|a| json!({ "frames": a.frames.len(), "hotspot": [a.hotspot_x, a.hotspot_y] }))
                } else {
                    None
                };
                json!({ "content": [{ "type": "text", "text": json!({ "ok": exists, "cursor_path": self.cfg.cursor_path, "ani": info }).to_string() }] })
            }
            "cua_settings" => {
                dialog::open_settings();
                json!({ "content": [{ "type": "text", "text": json!({ "ok": true, "launched": "settings" }).to_string() }] })
            }
            "cua_handoff" => {
                let summary = args.get("summary").and_then(Value::as_str).unwrap_or("");
                let title = args
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("FlashCUA Handoff");
                let model = args.get("model").and_then(Value::as_str).unwrap_or("flash");
                let res = handoff::create_handoff_conversation(title, summary, model);
                if res.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                    self.est_tokens = 12_000;
                    self.frames_sent = 0;
                    self.history.clear();
                }
                json!({ "content": [{ "type": "text", "text": res.to_string() }] })
            }
            "cua_status" => {
                let (pw, ph) = win_input::physical_size();
                json!({ "content": [{ "type": "text", "text": json!({
                    "backend": "windows-flashcua-rs",
                    "version": env!("CARGO_PKG_VERSION"),
                    "physical_size": [pw, ph],
                    "escape_pressed": win_input::is_escape_pressed(),
                    "cursor_path": self.cfg.cursor_path,
                    "stay_visible": self.cfg.stay_visible,
                    "est_tokens": self.est_tokens,
                    "handoff_threshold_tokens": self.cfg.handoff_threshold_tokens,
                    "compact_recommended": self.compact_recommended(),
                    "stats": {
                        "exec_calls": self.exec_calls,
                        "actions_executed": self.actions_executed,
                        "frames_sent": self.frames_sent,
                        "last_exec_ms": self.last_exec_ms,
                    }
                }).to_string() }] })
            }
            "cua_stop" => {
                self.overlay.hide();
                self.history.clear();
                json!({ "content": [{ "type": "text", "text": json!({ "ok": true, "stopped": true }).to_string() }] })
            }
            other => {
                json!({ "content": [{ "type": "text", "text": json!({ "ok": false, "error": format!("Unknown tool: {other}") }).to_string() }] })
            }
        }
    }
}

fn key_to_vk(key: &str) -> Option<u16> {
    let lower = key.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix('f')
        && let Ok(n) = rest.parse::<u16>()
        && (1..=19).contains(&n)
    {
        return Some(0x6F + n);
    }
    if lower.len() == 1 {
        let b = lower.as_bytes()[0];
        if b.is_ascii_lowercase() {
            return Some(u16::from(b - 32)); // 'a'..'z' -> 'A'..'Z' VK
        }
        if b.is_ascii_digit() {
            return Some(u16::from(b)); // '0'..'9' VK
        }
    }
    Some(match lower.as_str() {
        "return" | "enter" | "kp_enter" => 0x0D,
        "tab" => 0x09,
        "space" => 0x20,
        "backspace" => 0x08,
        "delete" | "forwarddelete" => 0x2E,
        "escape" | "esc" => 0x1B,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "home" => 0x24,
        "end" => 0x23,
        "page_up" | "pageup" => 0x21,
        "page_down" | "pagedown" => 0x22,
        "insert" => 0x2D,
        "ctrl" | "control" => 0x11,
        "shift" => 0x10,
        "alt" | "option" => 0x12,
        "win" | "cmd" | "super" | "meta" => 0x5B,
        _ => return None,
    })
}

fn main() -> io::Result<()> {
    win_input::enable_dpi_awareness();
    let mut state = AppState::new();

    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        let result = match method {
            "initialize" => Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "windows-flashcua-rs", "version": env!("CARGO_PKG_VERSION") }
            })),
            "tools/list" => Some(AppState::tools_list()),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").unwrap_or(&Value::Null);
                Some(state.call_tool(name, args))
            }
            "notifications/initialized" | "notifications/cancelled" => None,
            _ => Some(json!({})),
        };

        if let (Some(req_id), Some(res)) = (id, result) {
            let resp = json!({ "jsonrpc": "2.0", "id": req_id, "result": res });
            writeln!(stdout, "{resp}")?;
            stdout.flush()?;
        }
    }

    Ok(())
}
