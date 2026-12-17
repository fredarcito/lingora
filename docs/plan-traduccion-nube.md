# Live translation with Gemini

**Implemented on Mac (development and release builds) · 2026-12-15 · based on main (e003f25).**
Real Gemini synthetic speech tests passed. A real call is still pending.

## Try it

The option is on by default on Mac, in `pnpm tauri dev` and in release
builds (the DMG); `VITE_LIVE_GEMINI=false` at build time hides it. Call
mode needs `VITE_CALL_MODE=true` in `.env` when building. The live backend
checks for macOS, the main window and consent. In a release build the key
only comes from the keychain: each tester enters their own Gemini key in
the lane's settings.

In Translate call select Listen only, Both or Speak only. Open a lane's
settings and choose local or Gemini. In Both, either card’s Play button
starts both lanes together. Stop affects only its own card. Pressing Play
again starts just the missing lane. The floating captions control remains
Listen-only. Narrowing the selection
stops the removed lanes. Expanding it does not turn on new inputs until
you start them. For Speak, install Lingora Mic in Settings and select it
in the call app. With Listen only, keep using the physical mic in the call.
Use headphones for the first test.

Choose the audio source carefully. The system tap includes other apps,
not just the meeting. The first launch defaults to local processing. Later launches restore each lane’s selection without starting capture. Take notes remains
local even when translation lanes use Gemini. Summary consent and audio
consent are independent.

## Implementation choices

- `tokio-tungstenite` with [rustls and WebPKI roots](https://docs.rs/crate/tokio-tungstenite/latest/features),
  `futures-util` and `base64`. No new JavaScript dependencies.
- Instant voice replication on both lanes. [Google notes](https://aistudio.google.com/docs/live-api/live-translate#choosing-a-voice) that matching may vary after pauses or rapid speaker changes.
- Native streaming output in audio.rs. An independent queue per cloud
  lane makes it possible to interrupt speech without cancelling local jobs.

## What the user sees

- Use the existing Segmented control in LaneCard settings for local or
  Gemini, with a visible Gemini indicator even on the compact card.
  Remember the selected engine per lane. Keep this preference separate from consent. Allow different engines simultaneously.
  Lock engine, devices and target during a session. Keep
  volume and caption display live. Show automatic source detection.
- Before the first transmission, identify Google, the source (all captured
  system sound or the selected microphone), voice behavior, possible charges
  and data use. Remind users to obtain participants' permission. Store
  consent separately from summaries, e.g. `lingora.liveConsent.gemini`
  per source. Require fresh consent for replication after the fixed voice version. Cancel leaves the lane stopped. Floating start
  must pass the same check. Provide a way to revoke permission.
- [Google's pricing](https://aistudio.google.com/docs/pricing#gemini-4-live-translate)
  lists about USD 0.0053 per input minute and 0.0315 per output minute.
  One minute of each is about USD 0.037 **per lane**. Actual usage varies.
  Silence sent as audio is billable. Google lists product improvement use
  on the free tier and no such use on the paid tier. Link current terms
  and pricing. Muting playback does not stop transmission or generation.
- Skip local listener, translator and voice readiness checks for cloud
  lanes only. Use the saved voice switch before local availability filtering
  in resolveLanes. Hide local voice, speed, download and multi-voice controls
  for Gemini. Keep captions-only playback optional in Listen. Explain
  that Speak needs voice for the call. Original changes the displayed
  captions only on Gemini. Select local and turn voice off to transcribe
  without translation.
- Localize via t() and both es/en catalogs. Use shared components, CSS
  Modules and --n-* variables. Name Gemini in the UI, never the model.
  Update privacy claims in the sidebar and About for either or both cloud
  features. Distinguish missing key, rejected key, access/billing, quota,
  offline, lost input/output and interrupted session. Offer retry or an
  explicit switch to local. Never redirect audio automatically.

## Credentials and isolation

Reuse keyring service `com.lingora.app`, account `gemini`, including
status, hint, help, save and clear. Offer key entry without enabling cloud
summaries. Explain that removing or replacing the shared key affects both
features and stop live streams on removal. Listing text models checks a
key but filters out live models, so only successful Live setup confirms
access. Never return the stored key to React.

Never send the generic summary environment key to Google for translation.
Debug builds fall back to `LINGORA_LIVE_GEMINI_KEY` or `GEMINI_API_KEY`.
They then read the checkout's root .env, or the file named in
`LINGORA_LIVE_ENV_FILE` (for a linked worktree, the original checkout's
.env). Only the
GEMINI_API_KEY entry is selected from that file. No key is copied.
Prefer the keychain. No secrets in frontend environment variables,
preferences, logs, visible URLs or error bodies.
Do not log audio or transcripts. Sanitize handshake and close errors.

## Audio and ownership

Today lib.rs sends mono float32 LE over Tauri channels to systemAudioStart
and micStart in utils/api.js. startAutoCapture in utils/audio.js also uses
getUserMedia for ordinary microphones and fallback devices. Its public
output is segmented for local recognition. Local speech goes through
api.playAudio, play_audio and audio::play_blocking to the selected device.
useDevices prefers Lingora Mic for Speak when installed.

**Use the existing Rust callbacks directly.** This avoids waiting for
sentence boundaries and sending samples through the WebView twice.
The local translation pipeline, segmentation, TTS and driver are unchanged.
The shared audio callback applies a gain of one for local jobs.

- Add live_cloud.rs and register start, stop and playback controls in
  lib.rs. Own one cancellable worker per direction, with a separate IPC
  channel per start. Require explicit consent before capture. Listen uses
  system_audio::start, excluding Lingora on Mac. Require a supported
  system tap for the initial Mac version. If BlackHole or another input
  is selected, explain how to select system audio or keep using local.
  Never substitute a microphone for system sound.
- Speak resolves the selected web ID to its paired device name and uses
  echo_cancel::start with gain enabled, including on headphones for the
  first version. Test this difference from local capture. Reject a missing
  selected device or virtual mic as input. Send translated speech only to
  **Lingora Mic**. Check it before starting and stop on loss. The call
  must select it as its microphone. Listen uses a safe physical output,
  excluding Lingora Mic and feedback routes, including the default device.
- Keep callbacks nonblocking. Use bounded queues and a streaming low-pass
  resampler retaining phase and samples across 4096-frame blocks. Clip
  to signed PCM16 LE mono, 16 kHz, 1600 samples per packet. Track input
  levels before any silence padding. A closed capture channel ends the lane.
  A gap in callbacks with an open channel keeps it running. After one
  second, pad with 100 ms of silence to flush pending audio. Repeat this
  small billable packet every 30 seconds until capture resumes or the
  user stops. Normal silent device blocks still stream at their native pace.
- Decode translated 24 kHz mono PCM16 LE in Rust. Send text, meter,
  playback status and errors through a per-run Tauri channel. Keep voice
  in Rust for routing and cancellation. LiveOutput owns a dedicated
  stream using the same Core Audio format handling as local playback.
  Gain is read on the output callback. Abort if playback backs up beyond
  eight seconds. Interrupt and stop clear pending samples on this lane
  only. Muting changes gain and keeps translation active.

## Wire protocol and lifecycle

Follow Google's [Live Translate guide](https://aistudio.google.com/docs/live-api/live-translate)
and [Live message reference](https://aistudio.google.com/api-reference/live).

1. After consent, validate key, target and routes. Open capture and discard
   pre-ready blocks. Connect only to
   `wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent`
   with the encoded key query parameter in Rust. No token service.
2. Send setup with model `models/gemini-4-live-translate`, empty
   inputAudioTranscription and outputAudioTranscription objects, and
   generationConfig containing responseModalities ["AUDIO"] and
   translationConfig with targetLanguageCode and echoTargetLanguage false.
   Speech already in the target language produces no translated voice.
   Omit generationConfig.speechConfig to replicate the current speaker in every session, including renewals.
   Omit systemInstruction and source language. Wait for setupComplete
   with a timeout before sending any audio.
3. Validate targets against LANGS and Google's supported list in the new
   module. Map zh → zh-Hans, zh-hant → zh-Hant, pt → pt-BR and tl → fil.
   Pass other listed matches through in lowercase. Disable yue and bo as
   cloud targets because neither is listed. Preserve local choices.
4. Send base64 in realtimeInput.audio.data with mimeType
   `audio/pcm;rate=16000` about every 100 ms, including silent blocks
   during pauses. Ping alone cannot prevent the 120 s idle close (1008).
   Parse JSON text and binary frames. Process all serverContent fields,
   including modelTurn.parts[].inlineData.data, inputTranscription.text,
   outputTranscription.text and interrupted. Validate formats and bounds.
5. On goAway, use timeLeft (often ~50 s before the 60 min limit) to
   prepare a replacement while the old session still works. Switch once
   at a pause or before the deadline after setupComplete. Route each
   input packet to exactly one socket. End the old stream, drain its
   tail briefly in order, then discard stale events. Bound retries and
   buffers. Report a gap if the replacement fails. Never replay old speech.
6. On stop, cancel startup and renewal, release capture immediately,
   send realtimeInput.audioStreamEnd true if ready, allow a bounded text
   flush, close normally and release queues. Also clean up on errors,
   window destruction and exit. Ignore late events from previous runs.

## Session cost estimate

The counter uses the [standard Gemini 4 Live Translate audio prices](https://aistudio.google.com/docs/pricing#gemini-4-live-translate) checked on 2026-12-17. Each second represents 25 tokens at USD 3.50 per million input tokens or USD 21 per million output tokens. Count successfully sent PCM16 at 16 kHz and returned PCM16 at 24 kHz before playback. Include silence actually sent and output muted by the user. Do not charge elapsed time during a gap. Keep a single estimate for a session across automatic retries and lane changes. The estimate is held in memory. Free tier, credits and server-side billing can differ.

## Automatic recovery

Each active lane owns its capture, output, consent and retry budget. A transport
failure retries after 1, 2, 4, 8, 15 and 30 seconds, in addition to handshake
time. A responsive session lasting 30 seconds replenishes the budget. Stop
cancels backoff or connection immediately. Invalid credentials, access, quota,
protocol and physical device failures require intervention.

On a gap, Speak silences Lingora Mic including the original monitor. Both
directions discard pending output, close the current text fragment once and
keep the note open. A new handshake starts with fresh PCM, the last mixer
settings and the same devices. Speech during the gap is lost. No extra lane
or alternative audio source starts.

After 12 seconds without a reply a WebSocket ping checks the connection.
Another 8 seconds without a response triggers recovery. Independently, a
20-second window with at least 6 seconds of elevated signal or 40 untranslated
source characters can trigger one speculative restart until translation resumes.
The signal heuristic can mistake music for speech. Target-language transcripts
reset the window. A first playback overflow drops stale audio locally. A second
within 30 seconds reports an output problem.

Loopback tests use synthetic samples and local sockets. For a real call,
verify both directions, cut Wi-Fi briefly, adjust volume, then restore Wi-Fi.
Check that no speech from the gap reaches the call, that both lanes resume
and that the note remains open. Repeat with Stop during the outage and verify
that neither lane restarts.

## Frontend and notes

Add useCloudTranslation.js and a small coordinator in App to dispatch
start/stop and select state and meters by lane, including floating controls.
Keep the local runtime for useMeetingNotes. Share existing volume controls.
Keep cloud runs active through final text flush so useNoteRecorder does
not finish early. No implicit cloud selection when local models are absent.

Feed input text into partial/source and translated text into draft/history
using stable IDs and addToHistory. Support original and bilingual views,
including drafts. Do not invent local timing metrics, WAVs or speaker
identities. When saving translation notes, add finalized pairs once through
recorderRef with direction and observed language when available. Check
the note schema for unknown source language and original-only segments.

The generic protocol defines turnComplete. Two real sessions each returned
two input and two output transcript messages, 67 audio parts and no
turnComplete within 18 seconds. Show drafts immediately. Commit after a
pause (650 ms following translated punctuation or 2 s otherwise), a size
bound, an explicit boundary, or stop. Pairing is approximate when input
and output arrive far apart. No claim of speaker identification.

## Verification

- Frontend tests cover scope, mixed engines, password entry, transcript
  merging, key consent, device selection, target eligibility and local defaults.
- Rust tests include an in-memory WebSocket handshake, binary JSON,
  error redaction, target mapping, silence, clipping, resampling across
  device blocks and independent output queues.
- The opt-in `live_synthetic_smoke` test sends a fixed English sentence
  from the bundled espeak-ng to Google with Spanish output. It opens no
  microphone or system tap. From src-tauri with a key configured, run
  `DYLD_LIBRARY_PATH="$PWD/sherpa-libs" cargo test --lib live_synthetic_smoke -- --ignored --nocapture`.
  It uses billable tokens on the paid tier. The second run verified decoding
  each returned audio part and the linked checkout credential fallback.
- Check `npx vite build`, `pnpm test`, `cargo check` and `cargo test --lib`.
  Cargo commands run in src-tauri.
- Still pending on hardware: permission UI, live devices, routing into a
  call, latency, translation quality, speaker feedback, continuous notes,
  long pauses, disconnects and handover beyond the hour. The synthetic
  test does not establish these results.

## Listen mixer (macOS development build)

With voice playback enabled, original audio starts at 20% and translated
audio uses the existing lane gain (default 100%, maximum 200%). Ducking
reduces the original to at most 5% during audible translation. Translation
only preserves the saved original level. Speech leveling and peak limiting
run locally. Captions alone leave native playback untouched. The default
source covers all Mac audio except Lingora. Choose an active app before
starting to restrict both capture and mixing to its audio processes.

## Gemini Speak mixer · 2026-12-16 (macOS development build)

The selected microphone mode feeds both Gemini and the virtual mic mixer.
The local copy uses 50 ms mono blocks at the device rate. It never passes
through the network queue. Listen and Speak store separate mix settings.

- [x] Add separate Speak preferences and reuse LiveMixer with English and
  Spanish labels. Offer original gain from 0–100% (suggested 15%) and
  translated gain from 0–200% (default 100%, keep saved gain). Show when
  the original mic is shared. Keep existing users on translation only
  until they explicitly enable sharing. Toggling back restores saved gain.
- [x] Split the selected microphone signal before encoding. Keep
  Gemini input at full level. Feed a local copy into the Speak mixer and
  send the mix exclusively to Lingora Mic. Keep voice replication and
  speed unchanged. No extra Gemini session or audio upload is needed.
- [x] Enable optional leveling and ducking. Cap the original at 5% during
  audible translation, never raise a quieter setting, and restore smoothly.
  Limit peaks after summing. Apply changes live without reconnecting.
- [ ] Verify silence in translation-only mode between phrases. Clear queued
  audio on stop or failure. Never fall back to a physical output. Check
  interruptions, reconnection, mute and device removal for audio leaks.
- [ ] Test gain bounds, resampling, independent settings, persistence and
  unchanged Gemini input with synthetic audio. Run pnpm test, npx vite
  build, cargo check and Rust library tests.
- [ ] In Meet, use headphones and select Lingora Mic. With a consenting
  listener on a second device, compare translation only, 15%/100% and
  original only. Check overlap, pauses, echo and clipping in Speak only
  and Both. Confirm Listen sliders affect only local playback. Record
  findings before considering a separate speech speed adjustment.

## Gemini Speak microphone comparison · 2026-12-16

Stop Speak before switching microphone processing. Standard keeps WebRTC
echo cancellation, high-pass filtering and adaptive gain. No auto gain
keeps the first two. Natural skips WebRTC and the reference tap, preserves
mono samples in 50 ms blocks and uses the same Gemini PCM encoder. Wear
headphones for Natural. Device and operating system processing can still apply.
The choice is saved independently of Listen and local translation.

To check recognition, select both subtitles, keep the same microphone and
distance, and repeat “pajarita” and “Me puse una pajarita azul” three times
in each mode. Compare the Spanish input captions separately from the English
translation. Test after pauses and during remote speech. Real microphone
accuracy remains unverified.
