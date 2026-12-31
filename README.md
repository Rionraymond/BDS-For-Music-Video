# BDS for Music Video

BDS for Music Video combines high-quality BDS audio with video presentation in a single media workflow.

## Project status

Early architecture and specification stage. No production muxer, demuxer, player, or codec integration is claimed yet.

## Core decisions

- Native container: **.vbds** (working extension).
- Native container signature: **VBDS**.
- MP4 remains a supported interchange and compatibility target.
- Existing BDS Music .bds / BDS1 files remain unchanged and backward-compatible.
- Main audio track: BDS4, BDS8, or BDS16, subject to the BDS Audio Engine's qualification status.
- Compatibility audio: AAC-LC, with 64 kbps as the initial default; 48 and 96 kbps are selectable profiles.
- Both audio tracks must be encoded independently from the original source, never by transcoding the lossy compatibility track into BDS.
- Audio and video share a timestamp-based presentation timeline.

## Design priorities

1. Reliable audio/video synchronization during normal playback, seeking, and long sessions.
2. Preserve BDS audio quality; performance optimization must not silently reduce audio fidelity.
3. Efficient asynchronous demuxing, decoding, buffering, and I/O.
4. Explicit track selection and clear compatibility behavior.
5. Testable container format with corruption detection and versioning.

## Planned architecture

    core/           timeline, master clock, scheduler, synchronization, buffering
    audio/          BDS integration and AAC-LC compatibility path
    video/          video codec adapters and hardware-acceleration interface
    containers/     VBDS native container and MP4 backend
    player/         playback orchestration and track selection
    converter/      import, transcode, mux, and export workflows
    tests/          format, sync, seeking, corruption, performance, long-run tests
    benchmarks/     repeatable performance and sync measurements
    docs/           format and architecture specifications

## Initial acceptance targets

- A/V drift target: within ±20 ms during defined qualification tests.
- Timestamp ordering: monotonic within each track.
- Seeking: audio and video resume from the same presentation position.
- Long-run playback: no progressive synchronization drift over a 2-hour test.
- No audio underruns in the defined normal-load test profile.

These are targets, not achieved results. See docs/VBDS_FORMAT.md, docs/AV_SYNC_DESIGN.md, and PROGRESS.md.

## Development platform

Initial delivery target: Windows local web application served through localhost. Android support is deferred.

## License

This repository is licensed under GPL-3.0. See LICENSE.
