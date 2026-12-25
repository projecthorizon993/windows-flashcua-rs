# windows-flashcua-rs

Lightweight, dependency-minimal **Rust** port of `windows-flashcua-mcp` with a redesigned **frosted-glass HTML/CSS chat dialog & Settings Studio UI**.

- **Tiny single binary:** no `tokio`, no Python runtime, `opt-level = "z"`, `lto = true`, `strip = true`.
- **FlashCUA RIL parser (`src/ril.rs`):** streaming/chain parser adapted from [`Pranjal2041/FlashCUA`](https://github.com/Pranjal2041/FlashCUA) (Apache-2.0), with full pre-execution validation and unit tests.
- **Native `.ani` & `.cur` loader (`src/ani.rs`):** parses RIFF/ACON animated cursors and embedded PNG-in-CUR frames with hotspot preservation.
- **Minimal Win32 input (`src/win_input.rs`):** per-monitor DPI awareness, `SendInput`, Unicode typing, cursor bounce-back, window listing/focus, and hardware `Escape` kill switch.
- **Redesigned UI (`ui/dialog.html`, `ui/settings.html`):** frosted-glass floating chat dialog with word-by-word typewriter animation, pinned composer (never clipped), preset pills, and live theme customization—embedded right into the binary via `include_str!`.
- **GitHub Actions CI (`.github/workflows/build.yml`):** runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and builds & uploads `windows-flashcua-rs.exe` as an artifact on `windows-latest`.

## MCP Tools

| Tool | Purpose |
| :--- | :--- |
| `cua_status` | Screen size, Escape state, active cursor path, and execution stats |
| `cua_windows` | List or focus visible top-level windows |
| `cua_exec` | Validate & run a FlashCUA RIL chain (`«click!640,360>type!"hi">key!return»`) |
| `cua_cursor` | Load a custom `.ani`/`.cur`/`.png` cursor path |
| `cua_settings` | Return active config & embedded UI metadata |
| `cua_stop` | Stop active actions and reset transient state |

## Preview the Redesigned UI

Open either file directly in your browser (no build needed):
- `ui/dialog.html` — floating frosted-glass chat dialog preview
- `ui/settings.html` — FlashCUA Studio theme & cursor customizer

## Build (CI or Local)

Push to GitHub to build automatically in Actions (`.github/workflows/build.yml`), or locally:

```powershell
cargo test
cargo build --release
```

## License

Apache License, Version 2.0.
