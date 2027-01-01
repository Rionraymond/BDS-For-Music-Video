# BDS for Music Video

BDS for Music Video combines high-quality BDS audio with video presentation in one workflow.

## Current architecture baseline

- Native container: .vbds, signature VBDS (draft byte-level specification).
- MP4 is a supported target for interchange and compatibility.
- Existing BDS Music .bds / BDS1 remains unchanged.
- BDS Audio Engine source is integrated under audio/bds as a separate Rust crate and browser modules.
- Video timing primitives are introduced under core/av-sync.
- Main audio: BDS4/BDS8/BDS16, subject to each profile's qualification status.
- Compatibility audio: AAC-LC; 64 kbps initial default, with 48 and 96 kbps profiles.
- Both audio tracks must be encoded independently from the original audio source.

## Synchronization design

Audio output is the preferred master clock during normal playback. Video frames
are scheduled from rational PTS timestamps against that clock. Demux, audio
decode, video decode, and presentation are intended to run as separate bounded
stages with backpressure. Late-frame recovery is video-side only; audio samples
must not be dropped or altered to conceal video scheduling problems.

Initial acceptance targets (not yet measured): A/V offset within ±20 ms, seek
recovery within 500 ms, and no progressive drift over a 2-hour playback test.

## Development

Initial target: Windows local web app via localhost. Android support is deferred.

See:
- [Audio foundation](audio/bds/README.md)
- [VBDS format requirements](docs/VBDS_FORMAT.md)
- [A/V synchronization design](docs/AV_SYNC_DESIGN.md)
- [Progress tracker](PROGRESS.md)

The repository is early-stage. Codec integration and playback are not yet claimed
as complete.
