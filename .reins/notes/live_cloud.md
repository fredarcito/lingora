---
paths: ["src-tauri/src/live_cloud.rs", "src-tauri/src/live_cloud/**"]
---
# live_cloud

## Purpose
Optional live translation with Gemini, one session per lane (Listen or Speak), Mac only. It sends Google only the audio of the lane the user switched to the cloud, with the user's own key. The local translation (`pipeline.rs`) is untouched. Plan: `docs/plan-traduccion-nube.md`.

## Map
- Public API: `src-tauri/src/live_cloud.rs` (the submodules are private `mod`s)
- Files: 5. Most imported: `src-tauri/src/live_cloud/wire.rs`, `src-tauri/src/live_cloud/pcm.rs`, `src-tauri/src/live_cloud/recovery_tests.rs`, `src-tauri/src/live_cloud/recovery.rs`, `src-tauri/src/live_cloud/usage.rs`
- Used by: src-tauri/src (5)
- Depends on: src-tauri/src (5)
- `live_cloud.rs`: Tauri commands `live_start`, `live_stop`, `live_volume`, `live_key_status`; `Sessions` (one control per direction); capture, run loop and output.
- `wire.rs`: the Gemini Live Translate protocol (connect, audio frames, end, reading messages).
- `pcm.rs`: streaming windowed-sinc resampler for the capture.
- `recovery.rs`: per-lane retries (`DELAYS` 1 to 30 s), heartbeat and speech watchdog.
- `usage.rs`: counts the PCM sent, for the cost estimate in the UI.
- `recovery_tests.rs`: tests over a loopback WebSocket, with no Google key or devices.

## How it works
- The UI calls `live_start` with the lane's options and a channel for events. It is refused unless on macOS, from the main window and with `consent: true`. A second session in the same direction gets `"busy"`.
- `run` opens the capture (system audio for Listen, the mic through `echo_cancel` for Speak), resamples it with `pcm`, sends it over `wire`, and plays the translated voice on a `LiveOutput` mixed with the original (`audio/mix.rs`). With `speak` it also feeds the virtual mic `Lingora Mic`.
- On drops, `recovery` reconnects and the UI gets `reconnecting` events. `live_volume` updates gain and mix live; the run always ends with an `end` event carrying the error, if any.
- Key: the keychain entry shared with the Gemini summary; debug builds also read `LINGORA_LIVE_GEMINI_KEY` / `GEMINI_API_KEY` from the environment or the root `.env` (`development_key`).

## Decisions
- 2026-12-16 Cloud is opt-in per lane, with its own consent per audio source, separate from the summary's (CLAUDE.md §3).
- 2026-12-17 On by default on Mac, release builds included; `VITE_LIVE_GEMINI=false` hides it (commit "Enable Gemini live translation by default on Mac").
- 2026-12-17 Sessions recover on their own instead of ending at the first drop (commit "Recover Gemini live sessions…").

## Traps
- Never send raw errors, URLs or secrets to logs or IPC: errors are short `&'static str` codes (`wire.rs` header, `development_key`).
- The mic stays muted until the session is ready, and the virtual mic is fed on the capture worker, so a network stall can't replay old speech.
- While Core Audio stops delivering blocks (a paused player), only 100 ms are sent every 30 s: Gemini bills silence as input audio.
- `usage` counts at the transport boundary, independently of playback and retries, and must be flushed before the lane's `end` event.
- A loud room can resemble speech: only one speculative restart is allowed until Gemini actually translates something (`recovery.rs`).
- `echoTargetLanguage=false`: speech already in the target language may produce a transcript but no audio; that is not a failure.
