//! Lightweight Windows FlashCUA MCP server (stdio JSON-RPC 2.0, no tokio runtime).

mod ani;
mod capture;
mod config;
mod ril;
mod ui;
mod win_input;

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::Instant;

use serde_json::{Value, json};

use crate::config::{Config, config_path, load as load_cfg};
use crate::ril::{Step, parse_chain, validate_chain};

struct AppState {
    cfg: Config,
    exec_calls: u64,
    actions_executed: u64,
    last_exec_ms: Option<f64>,
    last_image_size: [u32; 2],
}

impl AppState {
    fn new() -> Self {
        let cfg = load_cfg(&config_path());
        Self {
            cfg,
            exec_calls: 0,
            actions_executed: 0,
            last_exec_ms: None,
            last_image_size: [1280, 720],
        }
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
                                win_input::click(x, y, name, restore_cursor);
                                trace.push(json!({ "action": name, "x": x, "y": y }));
                            }
                        }
                        "move" | "point" => {
                            if let Some((x, y)) = pt(0) {
                                if name == "move" && !restore_cursor {
                                    win_input::move_to(x, y);
                                }
                                trace.push(json!({ "action": name, "x": x, "y": y, "virtual_only": restore_cursor || name == "point" }));
                            }
                        }
                        "scroll" => {
                            let amt = args
                                .first()
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(0.0) as i32;
                            let target = (args.len() == 3).then(|| pt(1)).flatten();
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
                            if let Some(first) = args.first()
                                && let Some(vk) = key_to_vk(first)
                            {
                                win_input::tap_vk(vk, matches!(vk, 0x21..=0x28 | 0x2D | 0x2E));
                            }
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
                { "name": "cua_status", "description": "Return screen size, Escape state, cursor config, and timing stats.", "inputSchema": { "type": "object", "properties": {} } },
                { "name": "cua_windows", "description": "List visible top-level Windows windows and optionally focus one.", "inputSchema": { "type": "object", "properties": { "limit": { "type": "integer", "default": 30 }, "focus": { "type": "string", "default": "" } } } },
                { "name": "cua_exec", "description": "Validate and execute a FlashCUA RIL chain via Win32 SendInput.", "inputSchema": { "type": "object", "properties": { "ril": { "type": "string" }, "coord_space": { "type": "string", "default": "image" }, "restore_cursor": { "type": "boolean", "default": true } }, "required": ["ril"] } },
                { "name": "cua_cursor", "description": "Set custom .ani/.cur/.png cursor path (empty resets to built-in).", "inputSchema": { "type": "object", "properties": { "path": { "type": "string", "default": "" } } } },
                { "name": "cua_settings", "description": "Return embedded frosted-glass Settings UI info & active theme config.", "inputSchema": { "type": "object", "properties": {} } },
                { "name": "cua_stop", "description": "Stop active actions and reset transient overlay state.", "inputSchema": { "type": "object", "properties": {} } }
            ]
        })
    }

    fn call_tool(&mut self, name: &str, args: &Value) -> Value {
        let text = match name {
            "cua_status" => {
                let (pw, ph) = win_input::physical_size();
                json!({
                    "backend": "windows-flashcua-rs",
                    "physical_size": [pw, ph],
                    "escape_pressed": win_input::is_escape_pressed(),
                    "cursor_path": self.cfg.cursor_path,
                    "stay_visible": self.cfg.stay_visible,
                    "stats": {
                        "exec_calls": self.exec_calls,
                        "actions_executed": self.actions_executed,
                        "last_exec_ms": self.last_exec_ms,
                    }
                })
                .to_string()
            }
            "cua_windows" => {
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(30) as usize;
                let focus = args.get("focus").and_then(Value::as_str).unwrap_or("");
                let focused = (!focus.trim().is_empty())
                    .then(|| win_input::focus_window(focus))
                    .flatten();
                json!({ "focused": focused, "windows": win_input::list_windows(limit) }).to_string()
            }
            "cua_exec" => {
                let ril_str = args.get("ril").and_then(Value::as_str).unwrap_or("");
                let space = args
                    .get("coord_space")
                    .and_then(Value::as_str)
                    .unwrap_or("image");
                let restore = args
                    .get("restore_cursor")
                    .and_then(Value::as_bool)
                    .unwrap_or(self.cfg.restore_cursor);
                self.execute_ril(ril_str, space, restore).to_string()
            }
            "cua_cursor" => {
                let path = args
                    .get("path")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if path.is_empty() {
                    self.cfg.cursor_path.clear();
                    json!({ "ok": true, "cursor_path": "" }).to_string()
                } else {
                    let exists = Path::new(path).exists();
                    if exists {
                        self.cfg.cursor_path = path.to_owned();
                    }
                    let info = if exists && path.to_ascii_lowercase().ends_with(".ani") {
                        ani::load_ani(Path::new(path), self.cfg.cursor_size)
                            .ok()
                            .map(|a| json!({ "frames": a.frames.len(), "hotspot": [a.hotspot_x, a.hotspot_y] }))
                    } else {
                        None
                    };
                    json!({ "ok": exists, "cursor_path": self.cfg.cursor_path, "ani": info })
                        .to_string()
                }
            }
            "cua_settings" => json!({
                "ok": true,
                "ui_assets": {
                    "dialog_html_bytes": ui::DIALOG_HTML.len(),
                    "settings_html_bytes": ui::SETTINGS_HTML.len(),
                },
                "config": self.cfg,
            })
            .to_string(),
            "cua_stop" => json!({ "ok": true, "stopped": true }).to_string(),
            other => json!({ "ok": false, "error": format!("Unknown tool: {other}") }).to_string(),
        };

        json!({ "content": [{ "type": "text", "text": text }] })
    }
}

fn key_to_vk(key: &str) -> Option<u16> {
    Some(match key.to_ascii_lowercase().as_str() {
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
