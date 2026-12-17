# Lingora

Live voice translator and note taker for macOS and Windows, **processed on your
computer by default**. Windows is a test version for now (see [Windows](#windows)).
Lingora listens to what plays on the computer (a video, a class, a call) or to
the microphone, transcribes it, translates it and shows it as captions or speaks
it with a synthetic voice. It can also take notes of a class or a meeting in the
language being spoken, tell the speakers apart and save everything in Notes.

Listening, translation, voice, speaker detection and note summaries all run
locally by default. Users can opt into summaries with their own AI key.
An optional Mac setting also streams selected audio to Gemini, with the
user's own key and after separate consent. See [live translation](docs/plan-traduccion-nube.md)
for setup, costs and test coverage.

## What it does

| Mode | What it is for |
|---|---|
| **Translate audio** | Translates what you hear: a video, a class, a podcast. Captions in the app or floating over any window (also in full screen), with an optional translated voice. |
| **Take notes** | Transcribes without translating, with speakers and a summary. Listens to the computer audio, the microphone, or both in an **online meeting** (the others from the computer, you from the microphone as "Me"). |
| **Translate call** | Both ways: what you hear and what you say. Your translated voice reaches the call through **Lingora Mic**, the app's own virtual microphone. Locked while it is being finished (see `VITE_CALL_MODE`). |

Also:

- **Several voices:** in Translate audio, the voice can be set to *Several* so
  each person in the video speaks with their own voice. Needs the speakers
  add-on and a language with Lingora voices. See
  [docs/plan-varias-voces.md](docs/plan-varias-voces.md).
- **Your voice:** in a call, the other person can hear your translation in
  **your own voice**, cloned from a short reading recorded in *Settings →
  Speak*. English only for now. See [docs/plan-tu-voz.md](docs/plan-tu-voz.md).
- **Light voice:** on computers where the natural voice can't keep up (Intel
  Macs, older PCs), a faster voice is recommended; it also speaks 9 languages
  the natural voice doesn't. See
  [docs/plan-voz-ligera.md](docs/plan-voz-ligera.md).
- **Echo cancellation:** in a meeting on speakers, the microphone's echo of the
  meeting and of Lingora's voice is removed before it is translated. See
  [docs/aislamiento-audio.md](docs/aislamiento-audio.md), section 7.
- **Notes:** every session can be saved as a note (pause and resume while
  recording). Search, filters by date, rename speakers or merge two that are the
  same person, export to Markdown or text, and copy for an AI chat.
- **Summaries:** pick a template per note (General, Team meeting, 1:1, Client
  call, Interview, Class or lecture, Executive) and get the summary plus a
  **mind map** that can be saved as an image. See
  [docs/plan-plantillas-resumen.md](docs/plan-plantillas-resumen.md).
- **37 languages** to translate between. Listening works for the European
  languages (en, es, fr, it, pt, de, nl, pl, cs, ru, uk) and Chinese, Cantonese,
  Japanese and Korean; the rest are target languages only. See
  [docs/plan-idiomas.md](docs/plan-idiomas.md).
- **Interface** in Spanish and English; any other language is generated on the
  computer with the translation model. See [docs/i18n.md](docs/i18n.md).
- **First launch:** a welcome screen downloads the models. Afterwards,
  *Settings → Diagnostics and downloads* checks the setup and fixes what it can,
  and *Settings → Disk space* lists and deletes what was downloaded.

## How it works

```
Computer audio ──► process tap, Lingora excluded            Microphone
  (Core Audio on macOS, WASAPI process loopback on Windows)
                            │                                     │
                            └──────────────┬──────────────────────┘
                                           ▼
              Live listening every 0.5 s: captions in progress and sentence cuts
                                           │ 16 kHz WAV per sentence
                                           ▼
              Transcription (European languages, or the CJK model) ─► speaker print
                                           │ text
                                           ▼
              Translation (llama.cpp inside the app), streamed sentence by sentence
                                           │
                                           ▼
              Voice (sherpa-onnx): Supertonic 3, Piper (light), Pocket TTS
              (your voice), or a system voice
                                           │
                                           ▼
              Played on the chosen output (Lingora Mic in a call), sped up a
              little if it falls behind
```

Models live in `~/Library/Application Support/lingora/models/` (macOS) or
`%LOCALAPPDATA%\lingora\models` (Windows) and are released from memory after
3 minutes idle.

| Model | Used for | Download |
|---|---|---|
| Parakeet v3 int8 (sherpa-onnx) | Listening, European languages | ~490 MB, required |
| Index-Translate-2B Q4_K_M (llama.cpp) | Translation and generated interface languages | ~1.3 GB, required |
| SenseVoice Small int8 | Listening, Chinese/Cantonese/Japanese/Korean | ~165 MB |
| Supertonic 3 int8 | Voice in 18 languages (the rest use a macOS system voice; none yet on Windows) | ~145 MB |
| Piper voices | Light voice; one download per voice (Supertonic's languages plus 9 more) | ~63 MB each |
| Cohere Transcribe 2B (MLX 8-bit) | [Offline note transcription](docs/notes-asr.md) on Apple Silicon, optional during setup | ~2.8 GB with runtime |
| 3D-Speaker ERes2Net | Telling speakers apart (notes and several voices) | ~40 MB |
| Pocket TTS int8 | Your voice (English) | ~98 MB, optional |
| Qwen3.5-4B Q4_K_M (llama.cpp) | Local note summaries; downloaded the first time a summary is asked for | ~2.7 GB, optional |

### Why each decision

- **Core Audio process tap instead of BlackHole** (macOS 14.2+): a global tap
  that excludes Lingora (`system_audio.rs`). No driver, and the translated voice
  doesn't loop back in. The first time, macOS asks for "Screen & System Audio
  Recording" permission. Windows has the same idea (WASAPI process loopback,
  Windows 10 2004+), with no permission prompt.
- **Lingora Mic, our own virtual microphone** (`driver/LingoraMic.c`): macOS
  doesn't allow creating a microphone without a driver, so the app carries one
  and installs it from Settings (macOS asks for the admin password once). It
  replaces BlackHole for calls.
- **Echo cancellation with WebRTC's AEC3** (`sonora` crate, pure Rust): on
  speakers, the microphone hears the meeting and Lingora's voice. A text filter
  was ruled out because it adds delay; AEC works in 10 ms blocks. On by
  default unless headphones are connected.
- **Local mode**: free, no quotas, works
  offline, and the audio never leaves the machine. It costs about 2–2.5 GB of
  RAM with the models loaded.
- **Parakeet listening every half second**: ~0.25 s per pass on an M1 Pro, so the
  audio is cut between two words as soon as a sentence ends instead of waiting
  for a pause.
- **SenseVoice for Chinese, Cantonese, Japanese and Korean**: Parakeet doesn't
  understand them. The 2024-07-17 version adds punctuation; the 2025-09-09 one
  doesn't and fails on Japanese.
- **Index-Translate-2B for translation**: ~0.24 s per sentence on an M1 Pro,
  natural and faithful, and it follows the glossary of colloquialisms. Weaker in
  the Indic languages, Khmer and Burmese (not a target market for now).
- **Supertonic 3 for the voice**: covers 18 of the app's languages and reads
  plain text. It runs at 5 steps (~0.14 s per second of speech on an M1 Pro), or 8 with the
  lane's "higher-quality voice" switch (~0.21 s). See
  [docs/plan-voz-supertonic.md](docs/plan-voz-supertonic.md).
- **Piper for the light voice**: ~3.5× faster than Supertonic on x86 without
  VNNI (0.09× real time with 2 threads), where Supertonic fell behind. It
  uses the app's own espeak-ng for phonemes. Only voices with commercial-friendly
  licences are offered.
- **Pocket TTS for your voice**: clones a voice from a short reference through
  the same sherpa-onnx library (no new dependency). It brings identity, not
  speed (~0.19 s per second of speech, like Supertonic). A fixed seed makes the
  same text always sound the same.
- **Qwen3.5-4B for local summaries**: the best of the models compared on the
  Mac (see [docs/plan-autonomia.md](docs/plan-autonomia.md)). On computers with less
  than 8 GB of RAM, summarizing with the user's own AI key is recommended.
- **Speakers**: each sentence's voice print is grouped live, and the whole
  conversation is reviewed when it ends. Tuned on a real 55-minute interview
  (94 % right) and synthetic voices (100 %).

## Getting started

On macOS. Requirements to build: Rust (stable), pnpm, `cmake` and the Xcode command line
tools (llama.cpp and espeak-ng are built into the app).

```bash
pnpm install                 # frontend and Tauri CLI
scripts/build-espeak.sh      # builds espeak-ng to bundle it in the app (once)
scripts/build-mic.sh         # builds the virtual microphone, after changing driver/
pnpm tauri dev               # start the app
```

`tauri dev` and `tauri build` fetch the sherpa-onnx libraries on their own
(`scripts/fetch-sherpa.sh`).

Then follow the welcome screen: it downloads the models and asks for the audio
permission. Whoever uses the built app installs nothing else;
`scripts/check-standalone.sh` checks that the `.app` doesn't depend on anything
external.

The project uses **JavaScript/JSX without TypeScript** (types in JSDoc) and
**pnpm**. pnpm 12 blocks install scripts by default; the only package that needs
them (`esbuild`) is approved in `pnpm-workspace.yaml`.

The Windows installer is not built on the Mac: see [Windows](#windows).

### Checks

```bash
npx vite build               # frontend
pnpm test                    # JS tests (vitest)
cd src-tauri && cargo check && cargo test
```

## Configuration

Everything works without configuration. Optional variables, in `.env` at the
root (it is in `.gitignore`) or in the environment:

| Variable | What for |
|---|---|
| `GROQ_API_KEY` | Development only: the old cloud listening and translation in `pipeline.rs`. |
| `LINGORA_SUMMARY_KEY` | Development only: the AI key for summaries when the Keychain has none for the chosen service. Release builds only read the Keychain. |
| `VITE_LIVE_GEMINI` | The Gemini lane selector is shown by default on Mac, in development and release builds; `false` at build time hides it. |
| `LINGORA_LIVE_GEMINI_KEY` or `GEMINI_API_KEY` | Development fallback only, after the shared Gemini keychain entry. Debug builds also read `GEMINI_API_KEY` from the checkout's `.env` (or the file in `LINGORA_LIVE_ENV_FILE`, e.g. from a worktree). Never put a key in a Vite variable. |
| `VITE_CALL_MODE` | `true` unlocks "Translate call". Read when the interface is built. |
| `LINGORA_LIGHT_VOICE` | `1` or `0` forces the light-voice recommendation on or off, to test it. |
| `LINGORA_ESPEAK_BIN` | Use another espeak-ng binary instead of the bundled one. |
| `LINGORA_LISTENER_MODEL_DIR`, `LINGORA_SENSE_VOICE_MODEL_DIR`, `LINGORA_TRANSLATOR_MODEL`, `LINGORA_TTS_MODEL_DIR`, `LINGORA_SPEAKER_MODEL` | Use a model from another path instead of the downloaded one. |

## Windows

A test version for friends and family: an unsigned NSIS `.exe` (SmartScreen
warns; *More info → Run anyway*). It is built in GitHub Actions
(`.github/workflows/windows-check.yml`, on a push to the `windows-build` branch
or run by hand). The Windows code lives behind `#[cfg(windows)]`, so the Mac app
doesn't change. Plan and progress: [docs/plan-windows.md](docs/plan-windows.md).

Same as on the Mac: listening, translation, Lingora voices, speakers, notes and
summaries. What changes:

- **Computer audio** through WASAPI process loopback (Windows 10 2004+). It
  still needs more testing with real audio.
- **Translation on the CPU**, slower on laptops. GPU translation (`--features
  vulkan`) is being tested in a separate Actions job.
- **No system voices yet**: only the languages with Lingora voices (natural
  or light) are spoken. Older laptops get the light voice recommended.
- Device names come from the WebView; headphones and Bluetooth aren't detected
  yet.
- Some interface texts still say "Mac".
- The app writes its log to the desktop (`Lingora-registro.txt`): ask testers
  for it.

## Project structure

```
src/
  App/              Shell and the Translate screen (types in App/types.js)
  pages/            Screens: Notes, NoteTaking, Settings, Welcome, FloatingCaptions
  components/       Pieces of a screen; shared/ has the basic ones (catalog in docs/componentes.md)
  hooks/            Own React hooks (devices, languages, meeting notes, several voices…)
  utils/            Non-UI code: api (bridge to Rust), audio, notes, prefs, lanes, mindMap…
  i18n/             Interface texts (es/, en/)
driver/             Lingora Mic, the virtual microphone (Core Audio HAL plug-in)
src-tauri/src/
  lib.rs            Tauri commands
  pipeline.rs       Per-direction pipeline, with timings per stage
  system_audio.rs   Computer audio: Core Audio tap (macOS), WASAPI loopback (Windows)
  audio.rs, route.rs  Devices and what is connected (headphones, Bluetooth)
  listener.rs       Local listening (Parakeet, SenseVoice)
  translator.rs     Local translation (llama.cpp, on its own thread)
  tts.rs, system_voice.rs  Voice (Supertonic) and macOS system voices
  piper.rs, phonemizer.rs  Light voice (Piper) and its phonemes (espeak-ng)
  own_voice.rs      Your voice: the recording and the cloned voice (Pocket TTS)
  echo_cancel.rs    Microphone with echo cancellation (WebRTC AEC3)
  virtual_mic.rs    Installs Lingora Mic
  speakers.rs       Voice prints to tell people apart
  notes.rs          Notes on disk, export, summary templates and mind map
  summarizer.rs     Local note summaries (llama.cpp, loaded per summary)
  live_cloud.rs     Native Gemini audio sessions, with protocol and PCM in live_cloud/
  summary_cloud.rs  Summaries with the user's own AI key (optional)
  groq.rs           Groq client (old cloud paths, development only)
  models.rs, doctor.rs  Model downloads and diagnostics
  captions_window.rs  Floating captions window
  config.rs         Languages (LANGS) and settings
  log_file.rs       Log file (on the desktop on Windows)
  perf.rs           Machine info and CPU use for the log; low-end detection
```

## Status and next steps

- **Works:** Translate audio (with several voices), Take notes (also online
  meetings), Notes with speakers, summary templates and mind map, floating
  captions, 37 languages, local summaries, light voice, everything inside the
  app with no Homebrew.
- **In progress:** Translate call (Lingora Mic worked in a real call; echo
  cancellation and your voice are built but untested in real calls), notes of
  your own and bookmarks in Take notes, custom summary templates, a home screen
  and light mode ([docs/plan-inicio.md](docs/plan-inicio.md)).
- **Untested on real hardware:** the light voice on a low-end computer.
- **Test version:** Windows (see [Windows](#windows)).
- **Pending:** Apple signing and notarization; Windows signing (Microsoft Store
  or a certificate).

Known audio problems on macOS, with causes and fixes:
[docs/problemas-conocidos.md](docs/problemas-conocidos.md).

## Known limitations

- Only the 15 languages listed above can be listened to; the rest can only be
  translated into.
- The voice takes ~0.14× the audio duration; short sentences keep up best.
- Several voices needs one of the 18 languages with Lingora voices.
- Your voice only speaks English for now, and clones less faithfully from a
  recording in Chinese, Japanese or similar languages.
- Computer audio needs macOS 14.2+ or Windows 10 2004+.
