# BDS Video Native

This crate is the first native Rust/egui desktop shell. It is deliberately separate from the previous Tauri/WebView prototype.

## Current scope
- Native egui window and native rendering.
- Initial bit-perfect policy gate: matching source/output sample rate and channel layout, unity gain, DSP disabled, and sample conversion disabled.
- Unit tests for the policy gate.

## Important limitation
This is **not yet a bit-perfect playback implementation**. The BDS decoder, integer PCM transport, Windows WASAPI exclusive-mode output, media demux/decode, and captured-output verification still need integration. The UI must not claim bit-perfect output until those layers are connected and tested.

## Build
```powershell
cargo test -p bds-video-native
cargo run -p bds-video-native
cargo build --release -p bds-video-native
```
