# Audio/Video Synchronization Design

**Status:** initial architecture proposal.

## Clock model

Use a single playback master clock for presentation. In normal playback, the audio output clock is the preferred master because audio continuity is sensitive to timing gaps. Video presentation is scheduled against that clock using packet/frame PTS values.

The implementation must also support a monotonic system clock fallback when audio is not yet active, muted, or unavailable. Clock transitions must be explicit and must not introduce a discontinuity.

## Pipeline separation

Run demux/I/O, video decode, audio decode, and presentation scheduling as independently serviced stages with bounded queues. Use backpressure so a slow stage cannot cause unbounded memory growth.

- Demuxer: reads packets and timestamps.
- Audio worker: decodes BDS or AAC packets and submits timed PCM to the output queue.
- Video worker: decodes frames and places them in a bounded presentation queue.
- Scheduler: presents frames when their PTS approaches the master clock.
- Controller: handles pause, seek, track switch, buffering, and clock re-anchoring.

## Drift handling

Continuously compare the next video frame PTS with the master clock. Prefer small scheduling corrections. Frame dropping or duplication is a last-resort video-side recovery mechanism and must never alter audio sample content or silently change playback speed.

Do not correct drift by repeatedly resampling audio unless a separately measured, bounded correction strategy is justified and tested.

## Seeking

1. Resolve the target presentation timestamp through the index.
2. Seek to a preceding video random-access point and the corresponding audio packet boundary.
3. Flush stale decoded queues.
4. Decode forward as needed.
5. Re-anchor the presentation clock and resume audio/video together.

## Buffering and performance

- Use bounded adaptive queues rather than unbounded buffering.
- Keep file I/O asynchronous where supported.
- Avoid copying large compressed packet buffers unnecessarily.
- Apply hardware video decoding only when available and validated; retain a software fallback.
- Keep audio scheduling isolated from expensive video work.
- Expose queue depth, decode latency, dropped-frame count, underruns, and measured A/V offset in diagnostics.

## Initial qualification targets

- A/V offset within ±20 ms in the defined normal playback tests.
- No progressive drift during a 2-hour playback test.
- Seeking returns to stable synchronization within 500 ms after playback resumes.
- No audio underruns in the defined normal-load test profile.
- Tests must cover constant and variable frame rate, pause/resume, seeking, track switching, and CPU-load stress.

These are acceptance targets only. They must be measured on real test runs before being reported as achieved.
