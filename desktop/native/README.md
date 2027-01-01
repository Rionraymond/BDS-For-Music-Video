# BDS Studio — Native Desktop

BDS Studio is the unified native desktop application for the BDS ecosystem. The goal is one Windows application containing three integrated workspaces:

- **BDS Converter** — source inspection, BDS profile selection, encoding and integrity verification.
- **BDS Player** — BDS and supported audio playback, library, queue, metadata and artwork.
- **BDS Video** — video container handling, playback, and synchronized audio/video.

The workspaces share one application shell and common services, while their codec and playback engines remain modular and independently testable. Users should not need to download three separate applications.

## Current native scope
- Native Rust/egui desktop shell.
- Unified navigation for Overview, BDS Converter, BDS Player, BDS Video and Settings.
- BDS Converter has bounded-memory stereo WAV → BDS1 conversion for integer PCM 16/24/32-bit and IEEE float32 WAV, plus stereo integer FLAC 16/24/32-bit. FLAC is decoded in bounded blocks to a temporary PCM WAV, then passed to the shared streaming encoder. Vorbis comments and the original filename are retained in BDS source metadata. Native FLAC PICTURE blocks are scanned with a 32 MiB metadata-window limit and supported artwork is stored in the interoperable root album_art field (base64); unsupported image MIME types and artwork over 10 MiB are omitted. The BDS core enforces the 16 MiB serialized metadata limit. Selectable BDS4/BDS8/BDS16 profiles and 16/24-bit output are available. Multichannel audio, DSF/DSD and real-music quality qualification remain outstanding.
- BDS Player has shared-mode CPAL output for BDS files with background streaming decode, bounded buffering, transport controls and software gain/mute. It reads embedded BDS1 album_art metadata, decodes PNG/JPEG/WebP/GIF artwork (downscaled to 640×640) and displays it in the Player. Plain and LRC-style embedded lyrics text are displayed in a scrollable panel. Output is limited to a supported F32/I16/U16 format at the exact source sample rate.
- Audio-output policy controls are a development preview only. No hardware-volume API or DAC capability detection is connected. CPAL playback always uses the shared-mode compatibility backend; the UI must not be interpreted as a verified bit-perfect route.
- Unit tests cover the policy model, not the physical output path.

## Native audio-device discovery and playback
- The Settings and Player output-policy sections enumerate output devices through CPAL. The default output device is marked, and reported channel count, sample-rate range and sample format are displayed.
- Device enumeration is refreshed on application startup and can be refreshed manually.
- Playback opens the default device in shared mode, selects a supported F32/I16/U16 output format at the exact BDS source rate, and uses a background streaming decoder with a bounded 10-second PCM queue and approximately 250 ms startup pre-buffer.
- Play, Pause/Resume, Stop, software gain and mute are connected. The callback currently uses a mutex-protected queue.
- There is no device selector, resampler, seek, queue/playlist, gapless playback, WASAPI exclusive mode, hardware-volume control or captured-output verification. Playback has not yet been qualified on physical Windows devices.

## Important limitations
The unified workspace is currently an application-shell foundation, not a finished converter/player/video product. Conversion queueing, broader source-format support (including DSF/DSD and multichannel audio), artwork extraction, device selection, Windows WASAPI exclusive mode, actual DAC capability detection, video demux/decode, and synchronized playback still need integration. The UI's hardware-volume capability control is a development preview, not real device detection. Do not claim bit-perfect output until the backend and captured-output verification prove it.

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
- The older Tauri MP4 workbench remains a compile-tested reference only; its workflow no longer publishes a separate BDS Video portable artifact. The unified BDS Studio native package is the only intended desktop distribution.


## Typography and custom fonts
- Settings includes a typography selector, a default-font option, a list of previously imported fonts and a custom font import action.
- Windows `.ttf` and `.otf` files are copied into `%APPDATA%/BDS Studio/fonts`; the selected font path is persisted in `%APPDATA%/BDS Studio/font-selection.txt`.
- The selected font is applied to the egui proportional and monospace families, while the normal font fallback definitions remain available for missing glyphs.
- The user-provided `zh-cn.ttf` was inspected: its internal family is `SDK_SC_Web`, style `Heavy`, full name `SDK_SC_Web Heavy`, with 33,553 mapped glyphs. It is intended to become a bundled BDS Studio built-in font. The current import feature lets the user load it locally; the binary still needs to be added to the repository and packaged before it can be selected as a built-in font on a clean installation.


## Native BDS audio playback — first shared-mode implementation
- The BDS Player has Play, Pause/Resume and Stop controls for a selected `.bds` file.
- Playback uses the BDS streaming decoder on a background producer thread and a bounded 10-second PCM queue; the output callback consumes queued stereo frames. A roughly 250 ms pre-buffer is used before starting the device stream.
- CPAL opens the default output device in shared mode and selects a supported F32, I16 or U16 format with at least two channels at the exact source sample rate. Unsupported rates/formats fail explicitly instead of silently resampling.
- Software gain and mute are applied in the output callback. This changes samples and is compatibility playback, not bit-perfect output.
- Tests cover bounded queue policy, gain application, and pause-without-consuming-queued-frames. CI compilation does not establish physical speaker output or long-duration stability.
- Limitations: no resampler, device selector, seek, playlist/queue, gapless playback, WASAPI exclusive mode, or hardware-volume control. The callback currently uses a mutex-protected queue and requires real-device stress/latency testing before production qualification.
- A successful Windows CI build only proves compilation. Speaker output and long-duration playback must still be tested on physical Windows hardware.
