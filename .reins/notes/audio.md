---
paths: ["src-tauri/src/audio.rs", "src-tauri/src/audio/**"]
---
# audio

## Purpose
`audio/mix.rs` mixes the original sound with the translated voice on the output for the Gemini lanes (Listen and Speak): how loud the original stays, ducking under the voice and normalizing quiet voices. The parent `audio.rs` (Core Audio devices and playback) is protected: see CLAUDE.md.

## Map
- Public API: `src-tauri/src/audio.rs`, `src-tauri/src/audio/mix.rs`
- Files: 1. Most imported: `src-tauri/src/audio/mix.rs`
- Used by: src-tauri/src (3)
- Depends on: nothing outside the module
- `mix.rs`: `Mix` (the user's settings: `original`, `duck`, `normalize`), `Monitor` (a short queue of original frames resampled to the output rate), `Envelope` (per-sample mixing on the output thread).

## How it works
- `live_cloud.rs` asks the lane's `LiveOutput` (in `audio.rs`) for a `Monitor` with the lane's `Mix`.
- The capture side feeds it: `system_audio.rs` calls `feed` with the tap's stereo audio (Listen), and the mic path calls `feed_mic` (Speak, copied to both channels of the virtual mic).
- On the output thread, `audio.rs` pulls frames from the `Monitor` and `Envelope::render` adds them to the translated voice: tracks the voice's 40 ms RMS, lifts quiet speech up to 12 dB when `normalize` is on, drops the original to 5 % while the voice is audible when `duck` is on (with a 220 ms hold between words), and soft-limits peaks above 0.9.
- Slider changes call `Monitor::set`: one atomic store, read once per output buffer.

## Decisions
- 2026-12-16 The original and the translated voice meet on the output clock, downstream of recognition, so the mix never changes what Gemini hears (module header; test `mic_mute_discards_pending_audio_and_preserves_recognition_input`).
- 2026-12-16 Ducking follows the voice that actually leaves the device, not packet arrival or input speech (comment on `Envelope`).

## Traps
- `Mix` is packed into one `u32` (`original` × 100 in the low byte, `duck` bit 8, `normalize` bit 9) so the audio thread reads it without locks. Keep the layout if you add a field.
- `original == 0` clears the queue and resets the phase: muting must discard pending audio, never replay it later.
- The `phase` passed to `feed` / `feed_mic` belongs to the caller and must be kept between chunks: tap and output can run at different rates (44.1 vs 48 kHz).
- The queue holds at most 100 ms; older frames are dropped rather than adding delay.
- The `//!` header of `audio.rs` still describes BlackHole and the multi-output from phase 0; capture now goes through Core Audio taps (`system_audio.rs`). `audio.rs` is protected, so the comment was left as it is.
