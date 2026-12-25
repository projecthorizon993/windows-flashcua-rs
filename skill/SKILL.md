---
name: windows-flashcua
description: Drive the live Windows desktop visually with the `windows-flashcua` MCP server (native layered `.ani` cursor overlay, FlashCUA RIL chains, live capture, animated frosted-glass dialog `cua_ask_next`, Settings Studio, and 200k fresh-chat handoff via `cua_handoff`).
---

# windows-flashcua (Low-Token Live Desktop Control)

## Startup & Quota Rules

1. **Use Gemini Helium (`Low`).** Ask the user once if the session isn't already on **Gemini Helium → Low**. Pass `Model: "Gemini Helium (Low)"` for any subagent.
2. **Handoff at ~200k tokens.** When tool output returns `"compact_recommended": true` (default threshold `200000` in `config.json`), call `cua_handoff(summary="<concise current state, active window, last step, next goal>")` to spin up a fresh chat automatically—or ask the user to run `/compact` if `ANTIGRAVITY_LS_ADDRESS` is unavailable.

## Core Rules

1. **Dialog-only short replies.** During continuous control, emit no prose in main chat—respond only inside `cua_ask_next(message=...)` in **1–2 short lines (≤ ~160 chars)**.
2. **Batch RIL chains & skip extra screenshots.** Pack actions into one `cua_exec(ril=...)` call with `capture_after=false` on intermediate steps.
3. **Visual-first & keep cursor alive.** Use `cua_exec` visibly; never send `clear!` between orders in a loop.
4. **Verify target before typing.** Check `active_window` before `type!"..."`. Clear browser URL bars first (`key!ctrl,l>key!ctrl,a>key!backspace`).
5. **Stop cleanly.** On `stop` or `"action": "done"`, call `cua_stop()`. Hardware kill switch: **`Escape`**.

## Tools

- `cua_observe(max_width=1280, quality=72)`
- `cua_exec(ril, coord_space="image", restore_cursor=true, capture_after=false)`
- `cua_ask_next(message, timeout_s=180)`
- `cua_windows(limit=30, focus="")`
- `cua_cursor(path="", size=44)`
- `cua_settings()`
- `cua_handoff(summary, title="FlashCUA Handoff", model="flash")`
- `cua_status()`
- `cua_stop()`

## RIL Cheat Sheet

- Click / right / middle: `«click!640,360»`, `«right!500,400»`
- Type Unicode: `«type!"Hello\\n"»`
- Keys & chords: `«key!return»`, `«key!ctrl,a»`, `«key!win,r»`, `«key!ctrl,l»`
- Scroll (negative = down): `«scroll!-5,640,360»`
- Pause (ms): `«pause!300»`
- Virtual AI cursor only: `«move!x,y»`, `«point!x,y»`, `«clear!»`
