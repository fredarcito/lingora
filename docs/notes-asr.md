# Local transcription in Take notes

On Apple Silicon, run `scripts/install-notes-asr.sh` from the checkout before the first session. A fresh installation needs uv, internet access and about 3 GiB of disk space. The script checks model files against the SHA-256 manifest and provisions a Python 3.12 environment under `~/Library/Application Support/lingora/notes-asr`. Re-run it to repair missing weights. The model and environment are separate from the app bundle.

The native build enables Cohere Transcribe 2 (2B, MLX 8-bit) for both meeting sources and in-person notes. Other platforms retain their existing listeners. Call translation and its optional saved captions are separate. Automatic language recognition is performed on each audio segment. There is no post-meeting transcription pass.

The main window starts a shared worker on demand. The worker receives 16 kHz mono float32 samples over stdin and returns word times over stdout. The MLX cache limit is 256 MiB, separate from model weights and active allocations. The worker runs offline without inherited API keys. On failure, restart the note after checking the installation. There is no fallback recognizer. On stop the recorder drains outstanding segments, releases the worker, then opens the saved note. Summary settings are independent.

## Verification

Run `pnpm test` and `npx vite build`. From src-tauri run `cargo check` and `cargo test --lib`. To exercise the installed worker, supply a spoken 16 kHz mono PCM16 WAV containing “pajarita”:

```sh
LINGORA_TEST_WAV=/path/to/sample.wav DYLD_LIBRARY_PATH="$PWD/sherpa-libs" cargo test --lib notes_asr::tests::real_notes_worker -- --ignored
```
