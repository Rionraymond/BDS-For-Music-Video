# BDS Studio

BDS Studio is the unified desktop application for the BDS ecosystem. The product direction is one Windows application with three integrated workspaces:

- **BDS Converter** — convert supported audio sources into BDS and inspect conversion integrity.
- **BDS Player** — play BDS and supported audio formats with metadata and artwork.
- **BDS Video** — play supported video containers and the planned VBDS format with synchronized audio.

Users will download one application, not three separate programs. The first distribution target is a portable Windows package; an installer can follow after the portable build and playback workflows are qualified.

## Architecture

- Native desktop shell: Rust + egui under `desktop/native`.
- BDS audio engine: separate Rust crate under `audio/bds/rust`, retaining the existing .bds / BDS1 container.
- A/V synchronization primitives: `core/av-sync`.
- Video container direction: .vbds with VBDS signature (draft byte-level specification).
- MP4 remains an interchange and compatibility target.
- Main audio profiles: BDS4, BDS8 and BDS16, subject to individual qualification.
- Compatibility audio track: AAC-LC, encoded independently from the original audio source.

## Audio output policy

- Verified hardware volume path: preserve source sample rate and sample values for bit-perfect output.
- Software volume path: compatibility mode with digital attenuation and DAC-maximum-rate output policy; this is not bit-perfect.
- Actual DAC capability detection, hardware-volume routing, resampling and Windows playback backend are still to be implemented and verified.

## Synchronization design

Audio output is intended to be the master clock during normal playback. Video frames are scheduled from rational PTS timestamps against that clock. Demux, audio decode, video decode and presentation should run as separate bounded stages with backpressure. Late-frame recovery is video-side only; audio samples must not be dropped or altered to conceal video scheduling problems.

Initial acceptance targets (not yet measured): A/V offset within ±20 ms, seek recovery within 500 ms, and no progressive drift over a 2-hour playback test.

## Current status

The native BDS Studio application shell now has Overview, Converter, Player, Video and Settings workspaces. These are integration foundations, not finished media functions. Native file selection, conversion actions, audio playback, video demux/decode, device detection and end-to-end A/V synchronization remain under development.

BDS16 remains experimental until real-music quality qualification is complete. Bit-perfect output must not be claimed until native device output and captured-output verification pass.

See:
- [Audio foundation](audio/bds/README.md)
- [VBDS format requirements](docs/VBDS_FORMAT.md)
- [A/V synchronization design](docs/AV_SYNC_DESIGN.md)
- [Progress tracker](PROGRESS.md)
