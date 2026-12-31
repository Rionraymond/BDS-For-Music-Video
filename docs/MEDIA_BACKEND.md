# MP4 Media Backend Decision

## Selected browser-side candidate: Mediabunny

Mediabunny is selected for the first MP4 metadata/demux/mux integration prototype. It supports MP4 reading and writing, packet/sample access, multiple standard video/audio/subtitle tracks, and WebCodecs-backed encode/decode where the browser supports the relevant codec. It reads media lazily and exposes per-track timestamps and codec metadata.

References:
- https://mediabunny.dev/guide/introduction
- https://mediabunny.dev/guide/reading-media-files
- https://mediabunny.dev/guide/packets-and-samples
- https://mediabunny.dev/guide/media-sinks
- https://mediabunny.dev/guide/writing-media-files
- https://mediabunny.dev/guide/supported-formats-and-codecs

## Important BDS limitation

Mediabunny's custom encoder/decoder registration is limited to codecs already recognized by its codec registry; it does not provide a general mechanism to introduce a new MP4 codec identifier for BDS. Therefore, do not model BDS as a normal MP4 audio codec through Mediabunny.

Prototype boundary:
- Mediabunny handles standard MP4 video and AAC-LC compatibility tracks.
- BDS remains the high-quality audio engine and must be encoded independently from the original source.
- For MP4, investigate a private ISO-BMFF UUID extension to carry the BDS payload and timing metadata while ordinary players continue to use AAC-LC. This requires compatibility tests with external MP4 players and must not be described as a standard BDS audio track.
- VBDS remains the native container where BDS is a first-class timed audio track.

## Runtime policy

WebCodecs codec support is browser/device-dependent. Probe actual encode/decode capability at runtime and keep the player able to report unsupported codecs clearly. Do not promise H.264, HEVC, or AV1 encode/decode on every browser or device.

## Current implementation

The MP4 workbench uses Mediabunny for file-level and track metadata inspection and can now decode a bounded five-second sample window to report actual frame PTS cadence. The HTML video element remains the playback preview path. This is an initial decoder/timestamp diagnostic, not yet the production demux-to-queue adapter. Custom BDS MP4 extension, muxing, and VBDS playback are not yet implemented.
