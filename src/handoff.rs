//! Zero-dependency HTTP client for Antigravity's local `ConversationService/CreateConversation`
//! endpoint, enabling automated fresh-chat handoff when context crosses ~200k tokens.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use serde_json::{Value, json};

/// Start a fresh Antigravity conversation seeded with a compact state summary.
///
/// Reads `ANTIGRAVITY_LS_ADDRESS` and `ANTIGRAVITY_CSRF_TOKEN` (and optional
/// `ANTIGRAVITY_PROJECT_ID`) from the environment. Returns a JSON status object.
pub fn create_handoff_conversation(title: &str, summary: &str, model: &str) -> Value {
    let Ok(addr) = std::env::var("ANTIGRAVITY_LS_ADDRESS") else {
        return json!({
            "ok": false,
            "error": "ANTIGRAVITY_LS_ADDRESS not set — ask user to run /compact or open a new chat."
        });
    };
    let Ok(csrf) = std::env::var("ANTIGRAVITY_CSRF_TOKEN") else {
        return json!({
            "ok": false,
            "error": "ANTIGRAVITY_CSRF_TOKEN not set — ask user to run /compact or open a new chat."
        });
    };

    let prompt_text = format!(
        "Continue the `windows-flashcua` desktop control session on Gemini Helium (Low). \
         Answer ONLY inside the floating `cua_ask_next` dialog with short 1–2 line replies \
         and keep the animated AI cursor alive.\n\n\
         Handoff summary:\n{summary}"
    );

    let mut payload = json!({
        "title": title,
        "model": model,
        "tags": ["windows-flashcua", "handoff"],
        "prompt": [{ "text": prompt_text }]
    });
    if let Ok(project_id) = std::env::var("ANTIGRAVITY_PROJECT_ID")
        && !project_id.trim().is_empty()
    {
        payload["projectId"] = json!(project_id);
    }

    let body = payload.to_string();
    let addr_clean = addr
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://");

    let Ok(mut stream) = TcpStream::connect(addr_clean) else {
        return json!({
            "ok": false,
            "error": format!("Could not connect to Antigravity LS at {addr_clean}")
        });
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let request = format!(
        "POST /product.v1.ConversationService/CreateConversation HTTP/1.1\r\n\
         Host: {addr_clean}\r\n\
         Content-Type: application/json\r\n\
         Connect-Protocol-Version: 1\r\n\
         x-antigravity-csrf-token: {csrf}\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n\
         {body}",
        body.len()
    );

    if let Err(err) = stream.write_all(request.as_bytes()) {
        return json!({ "ok": false, "error": format!("Write failed: {err}") });
    }
    let _ = stream.flush();

    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    let (head, resp_body) = resp.split_once("\r\n\r\n").unwrap_or((resp.as_str(), ""));
    let status_line = head.lines().next().unwrap_or("");
    let ok = status_line.contains(" 200 ");
    let parsed: Value = serde_json::from_str(resp_body).unwrap_or(Value::Null);
    let conv_id = parsed
        .pointer("/conversation/id")
        .or_else(|| parsed.pointer("/conversation/conversationId"))
        .cloned()
        .unwrap_or(Value::Null);

    json!({
        "ok": ok,
        "status": status_line,
        "conversation_id": conv_id,
        "response": if ok { Value::Null } else { json!(resp_body.chars().take(300).collect::<String>()) }
    })
}
