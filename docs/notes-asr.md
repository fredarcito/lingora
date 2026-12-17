# Local transcription in Take notes

On Apple Silicon, select **Offline note taking** during first launch. This optional download is selected by default. It can be skipped, then installed from Take notes or Settings → Diagnostics and downloads → Notes. Use **Verify and repair** to recheck the files and test loading the worker. Settings → Disk space removes the weights and runtime together. Saved notes remain available.

Allow about 2.8 GB of downloads and 4 GB of free space for a first installation (around 3.2 GB after cleanup). Lingora installs into `~/Library/Application Support/lingora/notes-asr`. The app embeds the model manifest and locked requirements. It checks SHA-256 for each model file and the uv bootstrap wheel, then provisions a private managed Python 3.12.16 and hash-pinned binary wheels. No system Python or developer tools are needed. Partial model files resume and verified files are reused. The runtime is staged and tested offline before replacement. An active worker holds a read lease against installation and removal. Previous installations made with the developer script are recognized.

Update the wheel hashes in `scripts/notes-asr/requirements.txt` when changing Python, MLX, or the supported macOS deployments. Keep all supported Apple Silicon wheel variants. The developer script is optional.

The native build enables Cohere Transcribe 2 (2B, MLX 8-bit) for both meeting sources and in-person notes. Other platforms retain their existing listeners. Call translation and its optional saved captions are separate. Automatic language recognition is performed on each audio segment. There is no post-meeting transcription pass.

The main window starts a shared worker on demand. The worker receives 16 kHz mono float32 samples over stdin and returns word times over stdout. The MLX cache limit is 256 MiB, separate from model weights and active allocations. The worker runs offline without inherited API keys. On failure, restart the note after checking the installation. There is no fallback recognizer. On stop the recorder drains outstanding segments, releases the worker, then opens the saved note. Summary settings are independent.

## Verification

Run `pnpm test` and `npx vite build`. From src-tauri run `cargo check` and `cargo test --lib`. To exercise the installed worker, supply a spoken 16 kHz mono PCM16 WAV containing “pajarita”:

```sh
LINGORA_TEST_WAV=/path/to/sample.wav DYLD_LIBRARY_PATH="$PWD/sherpa-libs" cargo test --lib notes_asr::tests::real_notes_worker -- --ignored
```
