# BDS Studio — Native Desktop

BDS Studio is the unified native desktop application for the BDS ecosystem. The goal is one Windows application containing three integrated workspaces:

- **BDS Converter** — source inspection, BDS profile selection, encoding and integrity verification.
- **BDS Player** — BDS and supported audio playback, library, queue, metadata and artwork.
- **BDS Video** — video container handling, playback, and synchronized audio/video.

The workspaces share one application shell and common services, while their codec and playback engines remain modular and independently testable. Users should not need to download three separate applications.

## Current native scope
- Native Rust/egui desktop shell.
- Unified navigation for Overview, BDS Converter, BDS Player, BDS Video and Settings.
- Initial audio-output policy preview:
  - Verified hardware volume path: preserve source sample rate and sample values for bit-perfect output.
  - Software volume path: compatibility mode, digital attenuation and DAC-maximum-rate output policy; explicitly not bit-perfect.
- Unit tests for the output policy.

## Important limitations
The unified workspace is currently an application-shell foundation, not a finished converter/player/video product. Native file selection, conversion jobs, BDS decode-to-device playback, Windows WASAPI backend, actual DAC capability detection, video demux/decode, and synchronized playback still need integration. The UI's hardware-volume capability control is a development preview, not real device detection. Do not claim bit-perfect output until the backend and captured-output verification prove it.

## Build
```powershell
cargo test -p bds-video-native
cargo run -p bds-video-native
cargo build --release -p bds-video-native
```

## Product direction
- First distribution: one portable Windows package containing the complete BDS Studio application and required runtime files.
- Later distribution: one Windows installer.
- No separate Converter, Player, and Video downloads.
