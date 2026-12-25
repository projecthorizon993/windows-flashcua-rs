//! Ephemeral localhost HTTP bridge launching the frosted-glass HTML/CSS
//! dialog (`ui/dialog.html`) and Settings Studio (`ui/settings.html`) in
//! frameless Microsoft Edge `--app=` mode (zero extra binary bloat).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::config::{Config, config_path, load as load_cfg, save as save_cfg};
use crate::ui;

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, String)> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = vec![0u8; 64 * 1024];
    let n = stream.read(&mut buf).ok()?;
    if n == 0 {
        return None;
    }
    let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
    let mut parts = raw.split("\r\n\r\n");
    let head = parts.next()?;
    let body = parts.next().unwrap_or("").to_owned();
    let mut first = head.lines().next()?.split_whitespace();
    let method = first.next()?.to_owned();
    let path = first.next()?.to_owned();
    Some((method, path, body))
}

fn send_http(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn find_edge() -> Option<String> {
    let candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ];
    for c in candidates {
        if Path::new(c).exists() {
            return Some(c.to_owned());
        }
    }
    None
}

fn launch_app_window(url: &str, width: u32, height: u32, profile_tag: &str) {
    let profile = std::env::temp_dir().join(format!("flashcua-rs-{profile_tag}"));
    if let Some(edge) = find_edge() {
        let _ = Command::new(edge)
            .arg(format!("--app={url}"))
            .arg(format!("--window-size={width},{height}"))
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg("--no-first-run")
            .arg("--disable-extensions")
            .spawn();
    } else {
        let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    }
}

fn inject_dialog_html(cfg: &Config, history: &[(String, String)]) -> String {
    let init_json = serde_json::to_string(&json!({
        "config": cfg,
        "history": history,
    }))
    .unwrap_or_else(|_| "{}".to_owned());
    let script = format!("<script>window.__FLASHCUA_INIT__ = {init_json};</script>");
    ui::DIALOG_HTML.replace("</head>", &format!("{script}</head>"))
}

/// Show the frosted-glass chat dialog and wait until the user replies, clicks Done, or times out.
pub fn ask_next(
    message: &str,
    history: &mut Vec<(String, String)>,
    cfg: &Config,
    timeout_s: u64,
) -> Value {
    if !message.is_empty() {
        history.push(("ai".to_owned(), message.to_owned()));
        if history.len() > 20 {
            let drop_n = history.len() - 20;
            history.drain(0..drop_n);
        }
    }

    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        return json!({ "ok": false, "action": "error", "text": "", "error": "bind failed" });
    };
    let _ = listener.set_nonblocking(true);
    let Ok(addr) = listener.local_addr() else {
        return json!({ "ok": false, "action": "error", "text": "" });
    };

    let url = format!("http://127.0.0.1:{}/", addr.port());
    let page = inject_dialog_html(cfg, history);
    launch_app_window(&url, cfg.dialog_width, cfg.dialog_height, "dialog");

    let deadline = Instant::now() + Duration::from_secs(timeout_s.max(5));
    while Instant::now() < deadline {
        match listener.accept() {
            Ok((mut stream, _)) => {
                if let Some((method, path, body)) = read_http_request(&mut stream) {
                    if method == "GET" && path == "/" {
                        send_http(&mut stream, "200 OK", "text/html; charset=utf-8", &page);
                    } else if method == "POST" && path == "/api/reply" {
                        let val: Value = serde_json::from_str(&body).unwrap_or_else(|_| json!({}));
                        let action = val.get("action").and_then(Value::as_str).unwrap_or("done");
                        let text = val.get("text").and_then(Value::as_str).unwrap_or("").trim();
                        send_http(&mut stream, "200 OK", "application/json", "{\"ok\":true}");
                        if action == "reply" && !text.is_empty() {
                            history.push(("user".to_owned(), text.to_owned()));
                            return json!({ "ok": true, "action": "reply", "text": text });
                        }
                        if action == "settings" {
                            open_settings();
                            continue;
                        }
                        return json!({ "ok": true, "action": "done", "text": "" });
                    } else {
                        send_http(&mut stream, "404 Not Found", "text/plain", "not found");
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => break,
        }
    }

    json!({ "ok": false, "action": "timeout", "text": "" })
}

/// Launch the modern frosted-glass Settings Studio in a background thread.
pub fn open_settings() {
    std::thread::spawn(|| {
        let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
            return;
        };
        let _ = listener.set_nonblocking(true);
        let Ok(addr) = listener.local_addr() else {
            return;
        };
        let url = format!("http://127.0.0.1:{}/", addr.port());
        launch_app_window(&url, 840, 620, "settings");

        let deadline = Instant::now() + Duration::from_secs(600);
        while Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    if let Some((method, path, body)) = read_http_request(&mut stream) {
                        if method == "GET" && path == "/" {
                            let cfg = load_cfg(&config_path());
                            let init = serde_json::to_string(&cfg).unwrap_or_else(|_| "{}".into());
                            let html = ui::SETTINGS_HTML.replace(
                                "</head>",
                                &format!(
                                    "<script>window.__FLASHCUA_CFG__ = {init};</script></head>"
                                ),
                            );
                            send_http(&mut stream, "200 OK", "text/html; charset=utf-8", &html);
                        } else if method == "POST" && path == "/api/save" {
                            if let Ok(new_cfg) = serde_json::from_str::<Config>(&body) {
                                let _ = save_cfg(&config_path(), &new_cfg);
                            }
                            send_http(&mut stream, "200 OK", "application/json", "{\"ok\":true}");
                        } else {
                            send_http(&mut stream, "404 Not Found", "text/plain", "not found");
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(40));
                }
                Err(_) => break,
            }
        }
    });
}
