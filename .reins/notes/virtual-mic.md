---
paths: ["driver/**","src-tauri/src/virtual_mic.rs"]
---
# virtual-mic

## Purpose
«Lingora Mic»: a virtual audio device that lets calls (Meet, Zoom…) hear the translated voice as a microphone. The C driver is the device itself; `virtual_mic.rs` installs, removes and checks it from the app, with no terminal.

## Map
- Files: 1. Most imported: `src-tauri/src/virtual_mic.rs`
- Used by: src-tauri/src (1)
- Depends on: domain audio (1), src-tauri/src (1)
- `driver/LingoraMic.c`: an AudioServerPlugIn (loaded by `coreaudiod`, not a kernel extension) written on the public `AudioServerPlugIn.h` API. reins does not parse C: its imports are not in the map above.
- `driver/Info.plist`: the bundle; names the factory entry point (`CFPlugInFactories`).
- `scripts/build-mic.sh`: builds the universal bundle (arm64 + x86_64, ad hoc signature) into `src-tauri/resources/LingoraMic.driver`; `--install` / `--uninstall` for this Mac.
- `src-tauri/resources/LingoraMic.driver`: the built driver, committed; it is what the app carries.
- `src-tauri/src/virtual_mic.rs`: Tauri commands `virtual_mic_status`, `virtual_mic_install`, `virtual_mic_uninstall`.

## How it works
- The device has one output stream and one input stream joined by a ring buffer (16384 frames, about 0.34 s), fixed at 48 kHz, stereo, 32-bit float, no volume controls. Lingora plays the translated voice into the output; the call app reads the input.
- Install: the app copies the bundled driver to a temporary folder, then, behind macOS's own password window (`osascript … with administrator privileges`), copies it to `/Library/Audio/Plug-Ins/HAL`, sets `root:wheel` and restarts `coreaudiod`. It then waits up to 5 s for the device to appear.
- Status: `available` (the app carries it, macOS only), `installed` (the binary is in the HAL folder), `active` (macOS lists a device named «Lingora Mic»).

## Decisions
- 2026-11-02 A user-space AudioServerPlugIn written from scratch instead of BlackHole or another external program: the user installs nothing apart from the app (CLAUDE.md §3).
- 2026-11-02 Signed ad hoc by the script; the Developer ID signature comes with the app's (`scripts/build-mic.sh`, `docs/plan-distribucion.md`).

## Traps
- The device name must match in three places: `kDeviceName` in `LingoraMic.c`, `DEVICE_NAME` in `virtual_mic.rs` and `VIRTUAL_MIC` in `src/utils/lanes.js`.
- Changing `LingoraMic.c` does nothing until `scripts/build-mic.sh` rebuilds the bundle in `src-tauri/resources/` and that bundle is committed.
- Installing restarts `coreaudiod`: every app loses sound for a second, so the UI only offers it while nothing is translating.
- The admin shell can't read folders macOS protects (Documents, where the repo lives in development) even as root: that is why it copies from a temporary folder first.
- Closing the password window (`-128`) is not an error: the status comes back unchanged.
- `installed` checks the binary, not the folder: a failed copy can leave an empty bundle.
- Only frames that were written and not yet overwritten are played; the rest is silence, so when Lingora stops the call hears nothing instead of the ring looping.
- The device declares itself only as a microphone: macOS must never switch the speakers to it.
- Reading and writing the ring run on the device's single IO thread, one after the other, so the ring has no lock. Keep it that way.
