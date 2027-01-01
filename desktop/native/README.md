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

## Volume behavior
- Bit-perfect mode locks digital gain at 0 dB because any digital attenuation or mute changes sample values.
- Compatibility mode exposes software volume from -60 dB to 0 dB plus mute. This is intentionally not labelled bit-perfect.
- A future Windows device backend may expose a genuine DAC/driver hardware-volume control where supported; it must be verified as hardware/device volume and must not silently fall back to digital gain while claiming bit-perfect.
- The current UI is a policy/UI foundation only; the slider is not connected to a playback stream until the native audio backend is integrated.
