# BDS Studio — Video and Audio Assembly

## Goal
Add a first-class **Video + Audio** assembly workflow inside the existing BDS Video workspace. Users should be able to select a picture/video source and an audio source, configure synchronization and output, then produce a music video without using a separate editor.

## User workflow
1. Select a source video (MP4/M4V/MOV) or a still image.
2. Select the soundtrack (preferably BDS; also allow FLAC/WAV as source inputs).
3. Preview source duration, video dimensions/frame rate, audio sample rate/channels/duration, and estimated output size.
4. Choose the timeline policy:
   - Match video duration (trim audio or hold/freeze the final visual frame as configured).
   - Match audio duration (trim video or extend a still image).
   - Explicit duration.
5. Set audio offset in milliseconds and optional fade-in/fade-out.
6. Choose output profile and start an asynchronous job with progress, cancellation, and clear error reporting.
7. Validate the resulting container, track presence, durations, timestamps, and audio/video synchronization before reporting success.

## BDS-native output policy
- When the selected source is BDS, BDS Studio decodes it in bounded blocks to a temporary float32 PCM WAV at the original sample rate for AAC compatibility encoding, then removes that temporary file. This avoids an additional integer quantization/clipping stage before AAC. The original `.bds` remains unchanged as the high-quality master sidecar.
- MP4 compatibility audio remains a separate, lower-bitrate lossy AAC track so ordinary players can still produce sound. Do not label a lossy stream as PCM.
- This is not native BDS-in-MP4 muxing: the BDS master is still a separate sidecar until a formal sample-entry/container mapping is specified and tested.
- Keep the compatibility stream configurable, with a conservative default around 96 kbps; allow lower rates where appropriate.
- Preserve source video quality by default: stream-copy/remux when the selected video codec and container permit it; otherwise make transcoding an explicit user choice.
- The exact MP4 track/container representation for BDS audio must be specified and tested before calling it standards-compatible. Never silently replace the native BDS soundtrack with the compatibility stream.

## Engine design
- Keep the assembly/muxing engine separate from UI code.
- Use a bundled, version-pinned FFmpeg toolchain for container operations and compatibility audio encoding. The portable app must not depend on FFmpeg being installed on the user's PC.
- Probe media first, then build a deterministic job plan. Avoid loading full media files into RAM.
- Use the existing audio-master clock and MP4 timestamp/sample-table work as foundations for validation and later playback.
- Treat remuxing and transcoding as distinct operations. Prefer remux when possible to avoid quality loss.
- Write to a temporary destination, verify it, then atomically publish the final output. Preserve an existing destination if finalization fails.
- Bound metadata/artwork/cover handling and report unsupported codecs clearly.

## Initial implementation stages
1. **Media probe and source selection** — video, still image, BDS, FLAC and WAV; show technical properties and validate readable inputs. BDS source decoding for the compatibility track is now connected through a bounded-memory decoder-to-temporary-WAV path.
2. **Timeline planner** — duration policy, audio offset, trim/extend rules, timestamp calculations and unit tests.
3. **Mux/remux engine** — package bundled FFmpeg, generate argument plans safely, stream-copy compatible video, create compatibility audio, and attach BDS-native audio according to the finalized container mapping.
4. **Progress/cancellation and safe output** — background job, bounded logs, cancellation, temp output and rollback.
5. **Post-mux verification** — reopen output, inspect tracks, check duration and timestamp continuity, and compare requested offset against resulting stream timing.
6. **Native UI integration** — guided Video + Audio panel in BDS Studio; no separate application.
7. **Qualification** — synthetic timeline diagnostics plus real music/video fixtures, Windows portable package test, and external-player compatibility test.

## Release gates
- A successful FFmpeg process alone is not proof of a valid BDS music video.
- Do not mark the feature complete until a produced file passes structural inspection, BDS-native audio extraction/playback, compatibility-audio playback in a non-BDS player, synchronization checks, cancellation/overwrite safety tests, and a clean Windows portable test.
- Keep the feature marked experimental until the above gates pass.
