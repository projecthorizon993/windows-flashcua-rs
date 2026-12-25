# windows-flashcua-rs

Lightweight, dependency-minimal **Rust** port of FlashCUA desktop control for **Windows + Antigravity**, featuring a native per-pixel alpha `.ani` cursor overlay, Win32 `SendInput` RIL execution, live screen capture, a frosted-glass animated chat dialog, a Settings Studio UI, and **automated ~200k-token fresh-chat handoff**.

## Install

### Option A: Windows Installer (recommended)
Download **`FlashCUA-Setup-x64.exe`** from the latest [GitHub Release](https://github.com/projecthorizon993/windows-flashcua-rs/releases) or [Actions artifact](https://github.com/projecthorizon993/windows-flashcua-rs/actions), and run it. It:
1. Installs `windows-flashcua-rs.exe` to `%LOCALAPPDATA%\FlashCUA`
2. Installs the low-token `windows-flashcua` skill into `%USERPROFILE%\.agents\skills\windows-flashcua\SKILL.md`
3. Registers `windows-flashcua` inside Antigravity's `mcp_config.json` without overwriting existing servers

### Option B: Portable Zip + PowerShell
Extract `windows-flashcua-rs-portable-x64.zip` and run:
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1
```
To uninstall cleanly:
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\uninstall.ps1
```

Restart Antigravity once after installing.

## Key Features

- **Ultra-light single binary:** `opt-level = "z"`, `lto = true`, `strip = true`, no `tokio`, no Python runtime.
- **Native layered `.ani` cursor overlay (`src/overlay.rs`):** 128×128 premultiplied BGRA `UpdateLayeredWindow` popup with true per-pixel alpha, 20 FPS animated RIFF/ACON `.ani` playback, click ripples, and zero focus stealing.
- **Full RIL + keyboard parity (`src/ril.rs`, `src/win_input.rs`):** Unicode typing (`type!"..."`), multi-key chords (`key!ctrl,a`, `key!win,r`, `key!ctrl,l`, `a`–`z`, `0`–`9`, `f1`–`f19`), cursor bounce-back, window list/focus, and hardware **`Escape`** kill switch.
- **Low-memory screen capture (`src/capture.rs`):** Win32 GDI BitBlt + JPEG encoding + tiny downsampled diff thumbnail (~43 KB instead of cloning the full 6.2 MB frame).
- **Frosted-glass chat dialog & Settings Studio (`ui/dialog.html`, `ui/settings.html`):** served on localhost in frameless Microsoft Edge `--app=` mode (0 MB extra binary bloat), word-by-word typewriter AI messages, pinned composer, presets, and live `config.json` theme reload.
- **Automated ~200k fresh-chat handoff (`src/handoff.rs`):** tracks `est_tokens` + `frames_sent`, flags `"compact_recommended": true` at `200_000` tokens (configurable), and exposes `cua_handoff(summary)` using Antigravity's local `ConversationService/CreateConversation` endpoint.

## MCP Tools

| Tool | Purpose |
| :--- | :--- |
| `cua_observe` | Capture live Windows screen as JPEG + metadata + token estimate |
| `cua_exec` | Validate & execute a FlashCUA RIL chain (`«click!640,360>type!"hi">key!return»`) |
| `cua_ask_next` | Open the frosted-glass animated chat dialog & wait for user reply |
| `cua_windows` | List or focus visible top-level windows |
| `cua_cursor` | Load a custom `.ani`/`.cur`/`.png` cursor path onto the live overlay |
| `cua_settings` | Launch the frosted-glass Settings Studio |
| `cua_handoff` | Start a fresh Antigravity chat with a compact handoff summary |
| `cua_status` | Screen size, Escape state, active cursor, token estimate, and stats |
| `cua_stop` | Hide overlay, clear chat history, and stop active actions |

## License

Apache License, Version 2.0.
