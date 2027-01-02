# BDS Studio Progress

## Unified native desktop application — started
- [x] Define one-app product direction: BDS Converter, BDS Player and BDS Video in one Windows application.
- [x] Add native Rust/egui application shell with shared navigation: Overview, Converter, Player, Video and Settings.
- [x] Keep converter, player and video workspaces modular within one application; engines remain independently testable.
- [x] Add initial output-policy preview: verified hardware-volume path preserves source rate and bit-perfect signal policy; software-volume path uses compatibility policy and DAC maximum output rate.
- [x] Document portable-first distribution: one Windows portable package, followed later by one installer.
- [ ] Connect common media/library services and metadata/artwork presentation; individual BDS/WAV file pickers exist.
- [x] Integrate the BDS streaming encoder into the native Converter for stereo PCM WAV (integer 16/24/32-bit and float32); cancellation, progress, queueing and other source formats remain open.
- [x] Integrate BDS streaming decode and CPAL shared-mode output for `.bds` files; seek, resampling, playlists, device selection and broader formats remain open.
- [ ] Implement actual Windows DAC capability and hardware-volume detection.
- [ ] Implement software volume and resampling in the compatibility audio backend.
- [ ] Implement WASAPI exclusive-mode output and captured-output bit-perfect verification.
- [ ] Integrate native video demux and decoding in the Video workspace.
- [ ] Connect video presentation to the audio-master A/V synchronization clock.
- [ ] Add end-to-end tests across conversion, playback and video.
- [ ] Produce one qualified portable Windows release after the integrated workflows pass.

## Qualification policy
The current UI is an application-shell foundation only. Converter, audio playback and video playback are not yet connected to native UI actions. The hardware-volume capability control is a development preview, not actual DAC detection. Do not claim bit-perfect output until the native backend and captured-output verification prove it. BDS16 remains experimental until real-music qualification is complete.


## 2027-01-01 — Native BDS Player integration checkpoint

- Added the shared `bds-core` crate as a path dependency of the native BDS Studio application.
- Added a native file picker for `.bds` files in the BDS Player workspace.
- Selected files are read and validated through the existing BDS1 parser, including container geometry, metadata, Radix-3 payload checks and CRC32 verification.
- The UI reports profile (BDS4/BDS8/BDS16), sample rate, bit depth, frame count, duration and payload size when validation succeeds; invalid files produce an explicit error.
- Added a native-shell test confirming the BDS profile-to-OSR mapping.
- This is file inspection/integrity integration only. PCM encoding, audio-device playback, output routing and BDS Video decode remain unimplemented and must not be described as working.
- GitHub Actions validation is pending for commit `1be530d710df7cb34639e7299cb5b54825611b77`.


## 2027-01-01 — Native decoder preview and CI repairs

- Connected the native BDS Player to `BdsStreamDecoder` for a bounded one-second PCM decode preview. The UI reports decoded frame count, peak and RMS; this is decoder validation, not audio-device playback.
- Kept whole-file BDS1 parser/CRC validation before preview decode. Decoder output is checked for non-finite samples.
- Fixed the web CI environment: the FLAC streaming integration suite generates fixtures with FFmpeg, so the Ubuntu job now installs FFmpeg before running Node tests. The previous failure was `spawnSync ffmpeg ENOENT`; 62 of 63 tests had passed before the missing dependency stopped the suite.
- Repaired the legacy Tauri portable workflow: it previously launched the CLI from `web/`, where the root-level `src-tauri/` project could not be discovered. The CLI now runs from repository root, and Tauri frontend commands use `npm --prefix web` to match the repository layout.
- Native, web CI and Tauri portable workflows were triggered again after the fixes. Results are pending; no success is claimed until the jobs finish.
- The native portable build from the earlier checkpoint passed and produced artifact `BDS-Studio-Portable` (run 53137212467). It is an experimental shell build, not a finished player/converter release.


## 2027-01-01 — Windows build checkpoint and Tauri workflow correction

- Native BDS Studio Windows workflow completed successfully on commit `3a145fdb8381555a0efe6525da1285b28063a922`: native tests passed, release executable built, portable ZIP assembled and uploaded.
- Artifact: `BDS-Studio-Portable`, run `53137893024`, artifact ID `18401640553`. This is still an experimental application shell with BDS file inspection and bounded PCM preview; it is not a qualified full player/converter/video release.
- Rust workspace tests and web-engine tests both passed in CI run `53137893056`; the FFmpeg fixture dependency is now installed correctly in CI.
- The separate legacy Tauri build exposed a working-directory mismatch: Tauri runs its frontend command from the `web` directory, so `npm --prefix web` incorrectly resolved to `web/web/package.json`. Corrected `src-tauri/tauri.conf.json` to use `npm run dev` and `npm run build` from that working directory. Fix commit: `9322a591201bd32d6b6d2f74577857077530654f`. The earlier failed run predates this fix; the corrected rerun still needs confirmation.
- Next implementation sequence: (1) native audio-device discovery and an explicitly compatibility-mode playback proof, (2) bounded background decoding and queue/transport controls, (3) native PCM-to-BDS conversion with BDS4/BDS8/BDS16/Auto selection, (4) metadata/artwork, (5) Windows WASAPI exclusive-mode path and captured-output verification before any bit-perfect claim, (6) native video demux/decode and audio-master synchronization, (7) integrated long-duration and real-music qualification.
- CPAL is being evaluated only as a cross-platform shared-mode audio backend; it is not evidence of WASAPI exclusive-mode bit-perfect output. No hardware-volume or bit-perfect capability is inferred from a default output device.


## 2027-01-01 — Typography and font import
- Added a Typography section to Settings with a font selector, a default-font option, a catalog of previously imported fonts, and a custom `.ttf` / `.otf` import action.
- Imported fonts are copied to the user's BDS Studio application-data font directory, can be selected again from the font catalog, and the active selection is persisted between launches.
- The active custom font is applied to the egui proportional and monospace font families, retaining the default font definitions as fallback.
- Inspected the supplied `zh-cn.ttf`: internal family `SDK_SC_Web`, style `Heavy`, full name `SDK_SC_Web Heavy`, 33,553 mapped glyphs. This is the planned built-in font candidate.
- Limitation: the custom import path is implemented, but the actual font binary is not yet bundled in the repository/package. It must be committed as an asset before clean installations can select it as a built-in font.


## 2027-01-01 — BDS embedded lyrics support
- Added a lyrics panel to the browser BDS Player with plain-text, line-synchronized (LRC), and word-timed display modes.
- Reads lyrics from extensible BDS1 JSON metadata without changing the 44-byte header, payload layout, CRC scope, or `.bds` extension.
- Canonical metadata fields: `lyrics.plain`; `lyrics.synced` (LRC text or timestamp/text rows); `lyrics.word_timed.lines` with per-word start/end timestamps. Also accepts top-level `lyrics_plain`, `lyrics_lrc`, and `lyrics_word_timed` aliases.
- Timed and word-timed lines follow the player's playback clock. Missing lyrics show an explicit empty state.
- Corrected the Rust crate README metadata limit from 1 MiB to 16 MiB to match MAX_METADATA_SIZE in the BDS1 parser/writer.
- This adds lyrics display/reading support in the browser player. Native egui player remains a decoder preview and does not yet have full audio playback or lyric rendering.


## 2027-01-01 — Lyrics parser hardening and Windows build repair
- Extracted lyric parsing and normalization into a pure browser module, with dedicated tests for LRC sorting, repeated timestamps, word timing, metadata aliases and malformed timestamps.
- Reduced playback-time DOM work: the lyrics panel now updates only when the active line or word changes, avoiding repeated DOM rebuilds and scrolling on every audio buffer callback.
- Fixed Tauri's Windows frontend asset path. Vite runs from `web/` and outputs `web/dist`, so `frontendDist` now points to `../web/dist` from `src-tauri/`.
- The final checks for this checkpoint showed web CI, Rust workspace CI, and the native BDS Studio portable build passing. The separate BDS Video Tauri portable build failed because `src-tauri/icons/icon.ico` was missing; this was the only failed workflow in that checkpoint.
- Fixed the Tauri build prerequisite in `.github/workflows/windows-desktop.yml`: the Windows job now generates a valid minimal ICO before invoking the Tauri build. This also covers the `--no-bundle` path, where Tauri's Windows resource compilation still requires the icon.
- Fix commit: `79886875112de2f7314f25a511b1c4059f80ae57`. The push triggers a fresh run of the affected workflows; build success and artifact upload are still pending verification.


## 2027-01-01 — Native Windows build recovery and audio-device discovery

- Fixed the BDS Video Tauri Windows build by generating the required ICO resource before compilation.
- Re-ran the three workflows on commit `6dd93c9d6c8bfb44c8d9c604ae43e534d725b433`: BDS Video CI passed (web and Rust jobs), BDS Studio Windows Portable passed, and BDS Video Windows Portable passed.
- Confirmed uploaded artifacts:
  - `BDS-Video-Portable-ZIP` and `BDS-Video-Portable-EXE`, run `53141589469`.
  - `BDS-Studio-Portable`, run `53141589394`.
- Began the next native Player milestone: added CPAL-based audio output-device enumeration to BDS Studio. It lists device names, marks the system default device, and displays reported channel counts, sample-rate ranges and sample formats. It refreshes at startup and manually.
- Scope is intentionally limited to discovery. No stream is opened and no playback, resampling, software/hardware volume routing, WASAPI exclusive mode or bit-perfect output is claimed.
- Validation of this new stage is pending the newly triggered Windows native build and Rust/web CI workflows.


## 2027-01-01 — CPAL Linux CI dependency repair

- Investigated the completed workflow set on commit `24e0d9c578827e075ad5ac690909c8bf83f0da36`.
- BDS Studio Windows Portable passed, including native tests, release build and portable package upload.
- BDS Video Windows Portable passed, including EXE and ZIP artifact upload.
- Web CI passed. The only failure was the Rust workspace job: CPAL's Linux backend compiled `alsa-sys`, but the Ubuntu runner lacked the ALSA development package (`alsa.pc` / `libasound2-dev`). This was a CI host dependency failure, not a Rust source-code error.
- Updated `.github/workflows/ci.yml` to install `pkg-config` and `libasound2-dev` before Rust workspace tests. The fix triggers a fresh CI run; its result must be verified before marking the checkpoint green.


## 2027-01-01 — First native BDS audio output milestone

- Added `desktop/native/src/audio_playback.rs`: opens a BDS file with `BdsStreamDecoder`, selects the default CPAL shared-mode output device, and supports F32, I16 and U16 output formats at the exact source sample rate.
- Added a background decoder producer and a bounded three-second stereo PCM queue feeding the audio callback; this avoids decoding the complete track into RAM before playback.
- Connected Play, Pause/Resume and Stop controls to the native BDS Player.
- Added software gain/mute to the output callback. Hardware-volume mode resets software gain to unity; no hardware volume API is claimed.
- Added explicit errors when no matching F32 device format exists. The current backend does not silently resample or change sample rate.
- Corrected UI wording so the CPAL shared-mode F32 path is not described as bit-perfect. The separate source-preservation policy remains a preview only.
- CI dependency repair: Ubuntu Rust jobs now install `pkg-config` and `libasound2-dev` for CPAL's ALSA build dependency. The Rust job on run `53144578605` passed after this change; web and Windows reruns were still running at the time of the next checkpoint.
- Current limitations: no seek, queue/playlist, gapless playback, resampling, alternate output sample-format conversion, output-device selection, WASAPI exclusive mode, DAC hardware-volume detection, or captured-output verification. Physical Windows audio playback and long-duration stress testing remain required.
- CI for the new native playback code is pending final verification. A passing build will establish compile/test status only, not successful sound output on the user's device.


## 2027-01-01 — Autonomous integration audit and current release gate

- Audited the open GitHub issue and pull-request queues; no open issues or pull requests were returned for this repository at the time of inspection.
- Reconciled the native README with the actual CPAL implementation: playback now supports F32/I16/U16 shared-mode output, exact source-rate matching, background streaming decode, bounded buffering, pre-buffering, transport controls and software gain/mute.
- Confirmed current CI on commit `41141d33e3cdbcc7927063cffdcfb61acae87231`: Rust workspace tests passed and web tests/build passed in run `53145515150`. Native Windows build and the separate Tauri Windows package were still compiling when this audit was recorded; no release artifact is claimed from those in-progress jobs.
- Confirmed that `BdsStreamEncoder` exists and emits incremental payload chunks, but the native application does not yet expose a complete WAV/FLAC-to-BDS conversion workflow. Do not label Converter complete.
- Release gate remains blocked on native conversion integration, physical-device playback validation, Windows output-path qualification, video demux/decode/A/V synchronization, and integrated real-media regression tests. The portable ZIP currently identifies itself as an experimental development build; preserve that qualification until these gates pass.
- Next engineering sequence: finish latest Windows CI, implement a bounded-memory PCM/WAV conversion workflow using the existing streaming encoder, add cancellation/error-safe output finalization and end-to-end fixtures, then advance the video engine. FLAC input must not be advertised until an actual decoder is integrated and tested.

## 2027-01-01 — First native WAV converter integration

- Added a bounded-memory stereo WAV → BDS1 converter using `BdsStreamEncoder`; PCM is processed in 4,096-frame blocks and payload is streamed to a temporary output file.
- Supported source input: integer PCM 16/24/32-bit and IEEE float32 stereo WAV. Unsupported channel counts/bit depths are rejected explicitly. Float samples outside [-1, 1] and non-finite samples are rejected rather than clipped.
- Added selectable BDS4/BDS8/BDS16 profiles and 16/24-bit BDS output in the native Converter workspace. Conversion runs on a background thread so the UI remains responsive.
- Finalization patches both the finalized 44-byte BDS1 header and updated JSON metadata, appends the final Radix-3 tail, and validates the payload through the encoder's internal length/CRC accounting.
- Output is written to a temporary file first. When replacing an existing destination, the old file is moved to a backup and restored if the final rename fails.
- Added an integration test that generates a stereo PCM WAV fixture, converts it, and verifies the resulting BDS1 container, profile geometry, metadata and CRC using `parse_bds`.
- Not supported yet: FLAC/DSF input in this native workspace, multi-channel audio, conversion cancellation/queueing, real-music quality qualification, and progress percentage. This is a first converter milestone, not a complete format-agnostic converter.
- CI is required to qualify this commit; Windows Actions runs are being tracked before any release claim.


## 2027-01-01 — Bounded-memory inspection and release tracking

- Changed native BDS file inspection to use `BdsStreamReader` on a file handle rather than loading the entire file into a `Vec<u8>`. Header and JSON metadata are inspected immediately; payload CRC32 is checked incrementally as full playback/decode reaches EOF.
- Changed the one-second PCM preview to stream from the file. The UI now explicitly states that a short preview does not verify the complete payload CRC32.
- Added GitHub issue #2 as the release-blocker and integration-bug checklist: https://github.com/Rionraymond/BDS-For-Music-Video/issues/2
- Corrected native README statements that previously described the CPAL player as disconnected and implied that the hardware-volume/bit-perfect policy path was verified. It is a preview; only shared-mode compatibility playback is implemented.


## 2027-01-01 — Unified distribution policy

- Changed the legacy Tauri BDS Video workflow to compile-check the reference workbench only; it no longer assembles or uploads a separate BDS Video EXE/ZIP.
- The intended desktop distribution remains one unified BDS Studio portable package. Converter, Player and Video are workspaces inside that application, not separate downloads.

## 2027-01-01 — Native Converter progress and cancellation

- Expanded native WAV converter regression coverage: stereo PCM 24-bit, PCM 32-bit and IEEE float32 are each converted to BDS and fully decoded in tests, checking frame counts, output bit depth, OSR geometry and finite decoded samples.
- Added shared cooperative conversion control. The encoder checks cancellation between bounded 4,096-frame source blocks and before DSP finalization; cancellation follows the same error-cleanup path as other failures, removing the temporary partial output and preserving any existing destination.
- Added atomic frame progress reporting to the conversion control so the UI can show processed/total frames without polling the worker through blocking calls.
- Connected a Cancel conversion action and progress bar in the native Converter workspace. The worker remains off the UI thread.
- Validation: expanded format-coverage CI passed on commit 04bec0a0c1c2c497af1737b95b117d1b231c6dd3 (native Windows run 53149123518, Rust/web run 53149123466). The cancellation/progress implementation is on aeeeeffe7a2893b19f2ca1847db6c8dcedd9057c; its Windows native, Rust/web and reference-workbench workflows are running. Do not mark this stage complete until those workflows finish.
- Remaining planned work: native FLAC decoding and tests; richer metadata/artwork preservation; queueing and cancellation race tests; native video demux/decode and A/V synchronization; real-world Windows device playback and media qualification. FLAC and video playback remain unsupported in the native app until those implementations and tests land.


## 2027-01-01 — Native stereo FLAC integration

- Added Claxon as a pure-Rust FLAC decoder dependency and implemented a stereo FLAC conversion path for 16/24/32-bit integer sources.
- FLAC samples are decoded incrementally in bounded blocks to a temporary PCM WAV stream, then passed to the existing BDS1 streaming encoder. No sample-rate conversion, normalization or clipping is applied.
- Vorbis comments are copied into the BDS JSON source metadata; the original FLAC filename and source-container identity are retained.
- Added FLAC to the native Converter file picker and dispatches .flac inputs through the FLAC decoder path.
- Explicit limitations: only stereo FLAC is accepted; a declared total sample count is required; embedded FLAC picture blocks/artwork are not yet extracted; multichannel FLAC, DSF/DSD and real-music quality qualification remain outstanding.
- CI evidence: the native Windows build and Rust/web workflow for commit 01ccfd5e succeeded (Windows run 53153687528; Rust/web run 53153687620). The UI integration commit 59e1cd84 has Rust/web run 53153717589 succeeded; Windows run 53153717681 and reference-workbench run 53153717614 were still in progress at the last check.
- Follow-up documentation was corrected in commit 027eb23c so README support statements match the current implementation.
- Do not call FLAC fully qualified until fixture-based decode/conversion tests and real FLAC music-file tests pass. Do not call BDS16 quality-qualified until real-music listening/measurement tests are performed.


## 2027-01-01 — FLAC integration audit and metadata accuracy

- Audited the current main branch after the native Windows portable workflow completed successfully on commit 3b4838f701fac2fe06233cafdcb0a1db70fba4f8 (run 53154126084). The Rust/web workflow also passed (run 53154126183). The separate reference-workbench workflow was still running at the time of this checkpoint.
- Corrected the converter module documentation and native README so they describe the implemented stereo FLAC path rather than the earlier WAV-only state.
- Corrected BDS source metadata so FLAC conversions identify the actual two-stage bounded FLAC-decode/PCM-encode pipeline instead of being mislabeled as direct WAV conversion.
- Current FLAC gate remains open: no committed real FLAC fixture or user music FLAC has yet been converted and decoded end-to-end in this workspace. Picture-block artwork extraction, multichannel FLAC, DSF/DSD, malformed-file regression tests and real-music quality qualification are not claimed complete.
- Latest portable artifact from run 53154126084: BDS-Studio-Portable, 2,492,514 bytes, SHA-256 bdaa4dfa55ab41b1969524aec8aaecd926ec1e4e0103eb26dec00188053f75e3. This is an experimental CI artifact, not a production-qualified release or proof of physical-device playback.


## 2027-01-01 — Native Player buffer expansion

- Increased the native BDS Player's bounded decoded-PCM queue from 3 seconds to 10 seconds at the source sample rate.
- Queue capacity is calculated from the actual sample rate (for example, 480,000 stereo frames at 48 kHz), with saturating arithmetic to avoid integer overflow.
- Kept the approximately 250 ms startup pre-buffer separate: it controls initial start latency, while the 10-second queue is the maximum decoded audio held ahead during playback.
- Added unit coverage for 44.1, 48 and 96 kHz queue capacities. CI must pass before this change is considered verified.


## 2027-01-01 — Continuous FLAC conversion progress

- Changed the native FLAC conversion progress model to one two-pass total: FLAC decode contributes the first half and BDS streaming encode contributes the second half.
- Removed the progress reset between phases, so the UI can advance continuously rather than jumping back to zero.
- Added an integration assertion that a completed 4,096-frame FLAC conversion reports 8,192/8,192 work units.
- The shared conversion control now initializes its total only once, preserving the two-pass total when the decoded temporary WAV enters the common encoder.
- Validation is pending on the new GitHub Actions run. Embedded FLAC PICTURE-block artwork extraction is still not implemented in the native converter; the browser FLAC metadata parser already supports it. Do not mark native artwork support complete until an actual native parser and fixture test exist.


## 2027-01-01 — Native FLAC artwork extraction

- Added a bounded native FLAC metadata scan (maximum 32 MiB) that reads metadata block headers and extracts FLAC PICTURE blocks without loading the audio payload.
- Parses picture type, MIME type, description, dimensions, color depth, palette colors and image bytes with explicit truncation/offset checks.
- Selects front-cover picture type 3 when available; otherwise uses the first supported picture.
- Encodes artwork into the shared BDS metadata field album_art using the interoperable data_base64 representation already consumed by the browser album-art helper.
- Unsupported image MIME types and image payloads over 10 MiB are omitted; malformed picture blocks fail with a clear conversion error.
- Added native unit tests for valid picture parsing/base64 output and truncated picture rejection.
- The BDS core enforces the authoritative 16 MiB serialized metadata limit when the encoder initializes. CI validation is pending for this implementation.

## 2027-01-01 — Native Player embedded artwork and lyrics integration

- Added bounded image decoding for PNG, JPEG, WebP and GIF artwork in the native Player. Artwork is decoded from the BDS1 metadata `album_art.data_base64` field and downscaled to a maximum 640×640 before being uploaded as an egui texture.
- Added plain/synced lyrics metadata lookup from top-level BDS metadata and common Vorbis tag fields, with a scrollable embedded-lyrics panel.
- Added defensive Base64 decoding and tests for valid/invalid input and lyrics extraction.
- AVIF remains accepted by the FLAC metadata parser/browser helper but is not decoded by the native Player yet.
- Validation is pending on GitHub Actions for commit `afedfcbb`; no native UI runtime or real music listening test has been performed in this environment.

## 2027-01-01 — Native Player metadata rendering and audio-clock foundation

- Corrected the FLAC artwork integration fixture expectation: FFmpeg emits the fixture PICTURE block with picture type 0 (Other), not type 3 (Front Cover). The parser still prefers type 3 whenever a real front-cover block exists. The correction is in commit `ab799b93`.
- Added native image decoding and display for embedded PNG, JPEG, WebP and GIF album artwork. The UI downsizes decoded artwork to at most 640×640. AVIF remains unsupported by the native image decoder.
- Added dimension checks before full image decode: maximum 12,000 pixels per side and 40 million total pixels, in addition to the existing bounded Base64 payload.
- Added native embedded lyrics display for plain text and LRC-style text carried by top-level metadata or common Vorbis comment keys.
- Added tests for Base64 validation, lyrics extraction and playback rendered-frame clock behavior.
- Added an audio-master position primitive based on frames rendered by the CPAL callback. It advances across underruns as output silence and freezes while paused. It is a foundation only; the native video presentation scheduler is not yet wired to it.
- Relevant commits: `cdc50c82` (image dependency), `0ae62cb4` (artwork/lyrics UI), `afedfcbb` (tests), `82afcf0f` (image dimension safety), `056124b8` and `a5690845` (audio clock and test initialization), `112c8def` (clock conversion test helper), `ee312052` (documentation).
- Validation status at this checkpoint: Rust/web workflow run 150 on `a94f3bc5` completed successfully. Native Windows run 122 was still building the executable; later runs for `82afcf0f`, `056124b8`, and newer commits were still in progress. Do not mark the latest native implementation fully validated until Windows portable CI completes.
- No actual user FLAC music file or physical Windows audio device was available for listening qualification. BDS16 real-music quality remains unqualified.

## 2027-01-01 — FLAC cleanup hardening, AV-sync tests and rendered playback clock

- Fixed a temporary-file cleanup bug in native FLAC conversion: if FLAC PICTURE-block parsing fails after the audio has been decoded, the temporary PCM WAV is now removed before the error is returned.
- Added regression coverage to the AV-sync foundation for time-base conversion and overflow, scheduler wait/present/drop boundaries, PTS reordering, bounded-queue backpressure, and clock pause/resume behavior.
- Connected the native Player status display to the CPAL rendered-frame clock. The UI now shows the playback position and buffered duration, preserves the paused state in its status text, and schedules periodic repaint while playback is active.
- Added a playback-position formatting test.
- CI status at documentation time:
  - The FLAC cleanup commit's Rust workspace and web jobs passed (run 53163020178); its Windows portable job was still building.
  - The AV-sync test commit's Rust/web and Windows portable jobs were still running (runs 53163113169 and 53163113217).
  - The rendered-clock UI commit's Rust/web and Windows portable jobs were still running (runs 53163226281 and 53163226447).
- The latest previously completed Windows portable build on commit f5a88008 passed (run 53162444156) and produced the experimental BDS-Studio-Portable artifact. The later source changes still require their own Windows workflow to pass.
- The native Video workspace remains a shell only: native MP4 demux, video decoding, frame presentation, seek and A/V synchronization are not yet integrated. The existing browser MP4 tool provides bounded metadata/timestamp diagnostics, not a finished native video player.
- No real user FLAC music file or physical Windows audio device has been tested in this environment. BDS16 listening/measurement qualification and bit-perfect output qualification remain open.


## 2027-01-01 — Native MP4 container inspection milestone

- Added a bounded MP4 metadata inspector in `desktop/native/src/video_inspection.rs`. It reads the top-level `ftyp` and `moov` atoms without loading the complete video file into memory.
- The inspector extracts the major/compatible brands, movie duration, track handlers, track IDs, dimensions and media time bases/durations where present.
- Added atom-boundary, truncation, nesting-depth and metadata-size checks; the `moov` payload is capped at 32 MiB before allocation.
- Connected the inspector to the unified BDS Studio Video workspace with an MP4/M4V/MOV file picker and visible container/track summary.
- Added tests for valid MP4 brand/duration parsing, malformed/truncated files and oversized metadata rejection.
- Scope is deliberately limited: this is container metadata inspection, not sample-table demux, compressed packet extraction, audio/video decoding, rendering or playback. Fragmented MP4 without a conventional `moov` is not supported by this inspector.
- Validation is pending on the exact main commit `7f27d1095bdbfeece695bcd8d4c94ac590270aeb`; Windows portable, Rust/web and reference-workbench workflows have been triggered.

- CI caught an MP4 inspector compile error (mutable/immutable borrow overlap in the extended-atom header path); fixed by copying the four-byte atom type before reading the extended size.
- Corrected extended-size atom payload accounting to subtract the full 16-byte header, not the standard 8-byte header.
- Replaced a weak oversized-`moov` test with a sparse virtual reader so the 32 MiB rejection path is actually exercised without allocating a 32 MiB fixture; added an extended-size `ftyp` regression test.
- Revalidation for these fixes is pending on commits `d534b8f9` and `57a171bf`.


## 2027-01-01 — MP4 sample-table demux foundation

- Added a bounded MP4 sample-table parser for a selected track: codec sample-entry FourCC (stsd), decode timing (stts), chunk-to-sample mapping (stsc), sample sizes (stsz), 32-/64-bit chunk offsets (stco/co64), and optional sync-sample indexes (stss).
- Builds a sample index with byte offsets, sizes, DTS, durations and sync flags; absent stss means every sample is treated as a sync sample as required by ISO BMFF.
- Added lazy sample-byte reading through Read + Seek; it does not load the media file or all sample payloads into memory.
- Added hard limits for table entry counts, total sample count and individual sample reads, plus checks for malformed tables, arithmetic overflow, sample-count mismatches and file-bound violations.
- Added unit fixtures covering chunk mapping, DTS expansion, sync flags, lazy reads and inconsistent timing/sample-size tables.
- Scope is sample indexing only. Codec configuration parsing, packet decode, fragmented MP4 (moof/traf), edit-list timestamp offsets, composition-time offsets (ctts), and playback scheduling are not implemented yet.
- CI validation is pending for the new parser; do not treat the demuxer as release-qualified until Windows and Rust test workflows pass and real MP4 files are exercised.


## 2027-01-01 — MP4 sample-index preview in BDS Studio

- Added file-level MP4 sample-table discovery: the reader scans top-level atoms, loads only the bounded moov atom, and indexes a requested track without reading the complete media file.
- Connected the Video workspace to a first-video-track sample-index action. It reports track ID/handler, codec FourCC, sample count, sync-sample count, media timescale, duration and first sample byte range.
- The sample index is bounded to two million samples to limit metadata memory growth. Individual sample reads remain lazy and capped at 512 MiB.
- The displayed timing is decode-time (DTS) only. Composition offsets (ctts), edit-list offsets, fragmented MP4, codec configuration parsing, actual packet decode and rendering remain unsupported; do not use this index as a presentation timeline yet.
- A fixture initially had an invalid stsc mapping (two samples per chunk across both chunks while stsz declared only three samples). The test fixture was corrected to describe two samples in chunk 1 and one in chunk 2; parser rejection of inconsistent mapping remains intentional.
- Latest validation runs are pending. The first Rust run exposed only this invalid fixture; the corrected fixture and UI integration are being re-tested on the latest main commit.

- Follow-up compiler validation found the same Rust borrow-check issue pattern in the file-level extended-atom scan: the atom type was borrowed from the header while reading its 64-bit extended size. The atom FourCC is now copied into a fixed array before the mutable read; validation is pending on commit c999900917e2e2290698cdc64457325b728d8dc8.

- Hardened file-level indexing further: the top-level scan now continues after moov to collect all mdat payload ranges, then verifies every indexed sample is fully contained in an mdat payload. It also rejects stsc chunk references and stss sync indexes outside their respective tables. This prevents a structurally plausible offset from accidentally pointing into metadata or beyond a media-data atom.


## 2027-01-02 — MP4 composition timestamps (ctts)

- Added bounded parsing for ISO BMFF `ctts` version 0 (unsigned offsets) and version 1 (signed offsets).
- Each indexed sample now carries both DTS and signed PTS (DTS + composition offset), with overflow checks and strict sample-count matching.
- Added regression tests for unsigned/signed offsets and malformed count handling.
- Updated the native Video workspace status text: presentation timestamps now include `ctts`; edit-list timeline mapping is still pending.
- CI validation for commits `399c5533`, `fd320cab` and `14f9dcbf` is pending. Do not treat the new timestamp support as validated until the latest Rust/web and Windows portable workflows pass.


## 2027-01-02 — Video + Audio assembly planning and UI design

- Added `docs/VIDEO_AUDIO_ASSEMBLY.md` defining the integrated music-video workflow, native BDS soundtrack intent, lower-bitrate lossy compatibility audio, FFmpeg packaging requirements, safe output finalization, and release gates.
- Added `desktop/native/src/video_audio_assembly.rs` with a deterministic timeline planner for match-video, match-audio, and explicit-duration modes; signed audio offset; audio head/tail trimming; visual-tail handling; and six unit tests.
- Registered the planner in the native application module tree so Rust workspace tests can compile it.
- Added `docs/BDS_STUDIO_VIDEO_UI.md` describing the Video + Audio workspace: source cards, preview/timeline, duration and offset controls, export settings, progress/cancellation, failure states, and visual/accessibility direction.
- Current scope is a timeline-planning foundation and UI specification only. Actual media probing, FFmpeg mux/remux execution, BDS-native MP4 track mapping, compatibility-audio generation, verification, and full UI controls are not implemented yet.
- CI runs triggered on the latest main commit `527e32d8e8218fbdea2a686955e9cbdb9a6eda04`; Windows Portable, BDS Video CI, and Reference Workbench CI are pending. Do not mark this milestone complete until their results and media integration tests pass.


## 2027-01-02 — Media assembly integration follow-up

- Connected the MP4 assembly action to a background worker; progress messages are polled by the UI so long exports no longer run on the immediate UI callback.
- Added FFprobe duration probing and applied the timeline planner's audio offset and duration policy to the export command.
- Fixed held-last-frame exports to re-encode the video stream when frame padding is required; ordinary compatible video inputs retain stream-copy behavior.
- Added post-export FFprobe validation requiring both a video stream and AAC audio before publishing the temporary output.
- Updated the Windows portable workflow to copy FFmpeg and FFprobe into the package's `bin` directory. Runtime lookup already checks this bundled location.
- Added a timeline validation test for offsets that leave no audible audio overlap.
- Current limitations: export cancellation is not implemented; progress currently reports stages rather than percentage; BDS decoding and a standardized BDS-in-MP4 sample entry remain unimplemented. No native BDS track is claimed.
- CI has been triggered by the commits above; results must be checked before treating this batch as passing.

- Added native UI controls for soundtrack offset, output-duration policy (match soundtrack / match visual), and AAC compatibility bitrate. The export job consumes these values when it starts.

- Added cooperative FFmpeg process cancellation: the UI exposes a Cancel export action, the worker polls the cancellation flag, terminates FFmpeg, and removes the temporary output.
- The export remains a first compatibility path; exact percentage progress, fade controls, BDS decode/track packaging, and full media playback remain future work.


## 2027-01-02 — Android port direction recorded; Windows media-export hardening

- Recorded the agreed Android follow-up in `docs/ANDROID_PORT_PLAN.md`: reuse platform-neutral Rust/BDS engines where compatible, build a separate touch-first Android UI, and use GitHub Actions for reproducible APK artifacts.
- Android remains a future platform target. No Android project or APK workflow is claimed to exist; Windows Portable remains the active priority.
- Fixed still-image media assembly duration probing. PNG/JPG/JPEG/WebP sources have no intrinsic duration, so the export planner now uses soundtrack duration as the visual-duration basis instead of failing when FFprobe reports no image duration.
- Changed FFmpeg diagnostic handling from a bounded stderr pipe to a temporary log file. This prevents FFmpeg from deadlocking if its stderr pipe fills while the UI worker waits for process completion.
- Temporary diagnostic logs are removed after process completion, startup failure, monitoring failure or cancellation.
- Validation is pending on the Windows Portable, BDS Video and Reference Workbench workflows triggered by these commits. No successful build is claimed until Actions completes.


## 2027-01-02 — Portable CI checkpoint and media assembly integration test

- Verified all three workflows on commit `70cbbd4b1be0bc3be94cae81266ffce726e38bca`: BDS Studio Windows Portable run `53288289213`, BDS Video CI run `53288289248`, and Reference Workbench CI run `53288289160` all completed successfully.
- Confirmed the Windows Portable workflow uploaded the `BDS-Studio-Portable` artifact (artifact ID `18461343592`, 187,634,860 bytes). This is a CI-produced experimental package, not yet manually launched and qualified on a clean Windows machine.
- Added an end-to-end native media assembly regression test that generates a PNG still image and WAV soundtrack with FFmpeg, exports MP4 with AAC compatibility audio, and verifies the output streams using FFprobe.
- Corrected the Video workspace's explanatory text so it no longer implies that the new assembly export is only a metadata-inspection feature. It now distinguishes working export from unfinished live preview/playback and native BDS-in-MP4 mapping.
- Validation of the new end-to-end test and UI wording is pending the workflows triggered by the follow-up commits.


## 2027-01-02 — CI green checkpoint and concurrent-export temp-file isolation

- Verified all three workflows on main commit `174a2ea10b599dac3d0121139deca9952a8ccbb0`: Windows Portable run `53290834384`, BDS Video CI run `53290834433`, and Reference Workbench CI run `53290834485` all completed successfully.
- The Windows Portable workflow completed the native shell tests/build, bundled FFmpeg and FFprobe, assembled the portable package, and uploaded artifact `BDS-Studio-Portable` (artifact ID `18462164620`, 187,634,805 bytes; SHA-256 `398b2bc31b733e38856eed4aa0572ac76b7d005bac9ba6c32c35f2700d2b22d3`). This is still an experimental CI artifact; a clean-machine Windows launch and real media playback/export session have not been performed here.
- Added process-specific names to media-export temporary MP4 files. Concurrent export jobs no longer share the same predictable temporary filename for a given destination, reducing accidental temp-file collisions. Updated the unit test accordingly.
- Next validation is the CI run triggered by this hardening change. Remaining major milestones include real MP4/MOV-source integration coverage, clean Windows runtime qualification, exact export progress, native video decode/render/seek, and a formally specified BDS-in-MP4 mapping. Native BDS soundtrack muxing is not claimed complete.


## 2027-01-02 — MP4-source media assembly regression and unique temporary outputs

- Added an end-to-end integration test that generates a short H.264 MP4 visual source and WAV soundtrack, runs the MP4 assembly pipeline, then checks the resulting video and AAC streams with FFprobe.
- Kept the still-image + WAV integration test as a separate path so both still and moving visual inputs receive direct coverage.
- Hardened temporary MP4 naming with a process ID plus an atomic per-process sequence. This avoids collisions not only between separate app processes but also between concurrent export jobs in one app process.
- Added a unit assertion that sequential temporary-output requests are unique.
- Validation is pending on GitHub Actions for this commit. These tests exercise generated fixtures; real user media and a clean Windows runtime session remain required before release qualification.


## 2027-01-02 — Safe MP4 publication and temporary-file cleanup

- Fixed a verification error path that could leave a failed temporary MP4 behind when the file could not be opened for structural inspection.
- Replaced final-path rename with same-directory hard-link publication. This creates the destination atomically and refuses to overwrite a file that appears during export, including on platforms where rename would otherwise replace it.
- Added tests for successful atomic publication and protection of an existing destination.
- GitHub Actions validation is pending; the portable package and tests are not considered requalified until the new runs complete.


## 2027-01-02 — FFmpeg percentage progress

- Enabled FFmpeg's machine-readable progress stream for media assembly.
- Added a dedicated stdout reader thread so progress reporting does not block FFmpeg or interfere with the separate diagnostic log.
- Parsed FFmpeg output timestamps and report monotonic export percentages up to 99%; the UI receives a final 100% verification-stage message only after FFmpeg exits successfully.
- Kept cancellation responsive by continuing to poll the child process and cancellation flag while draining progress messages.
- Added timestamp parser tests for normal, multi-minute and malformed values.
- GitHub Actions validation is pending for this change. Percentage progress is an FFmpeg encode-time estimate; MP4 structural and stream verification still runs afterward.


- Refined progress semantics: 99% is the encode-time ceiling; 100% is emitted only after structural/stream verification and safe publication succeed.

## 2027-01-02 — Graphite UI foundation and Windows portable artifact

- Applied the first visual UI pass to the native egui desktop shell: graphite/dark surfaces, restrained red accent, clearer application header, grouped workspace navigation, and a three-column Overview dashboard.
- Added direct Overview actions to open Converter, Player and Video workspaces. This is a real native UI code change, not a mockup.
- Kept feature-status copy conservative: video preview/playback, device-level output qualification and other unfinished functions remain explicitly marked as in progress.
- The preceding main commit `cd9ec4fe66701be3d5dc9cb595320ba04b8992fe` passed Windows Portable and BDS Video CI. Its Windows job built the release executable, bundled FFmpeg/FFprobe, assembled and uploaded `BDS-Studio-Portable` artifact ID `18466012477` (187,647,032 bytes; SHA-256 `23dd1028e3e813bce6cf608ed2393eba605edbc3862de808f2e6c2ca5601b5e4`).
- The artifact is an experimental portable development build; clean-machine launch and real-media end-to-end qualification have not been completed. The graphite UI changes in the subsequent commit still require their own Windows CI run before they are included in a newly qualified package.

## 2027-01-02 — Graphite UI portable build verified

- The graphite UI foundation commit `7c9be7ff60eb221d099b8ec4967948128dd473db` passed all three workflows: Windows Portable, BDS Video CI and Reference Workbench CI.
- Windows Portable artifact `BDS-Studio-Portable` is available as artifact ID `18466187536`, size 187,655,948 bytes, SHA-256 `234b1e70b5122093ca0c9898356ea6c1e7711e68312f9c9e57048ba5f8754501`. This package includes the graphite Overview dashboard and theme.
- The build verifies compilation and package assembly; clean Windows machine launch, hardware/audio behavior and real-user media qualification remain outstanding.
- Follow-up UI commit `4863496` organizes the Video workspace into a clearer inspection section, an explicitly non-functional preview placeholder, and a separate music-video assembly section. It does not claim that video preview/playback has been implemented; its Windows and cross-workspace CI are pending.

## 2027-01-02 — Player/Converter UI checkpoint and timeline controls

- Verified commit `5cb04fd0775dfc626e5f4835cd1f5cd259a7932b`: Windows Portable run `53306196973`, BDS Video CI run `53306196999`, and Reference Workbench run `53306196976` all completed successfully.
- Windows Portable artifact `BDS-Studio-Portable` was produced as artifact ID `18468553046` (187,665,858 bytes). It is a CI build artifact; a clean-machine launch and real-device playback/export qualification remain outstanding.
- Refined the Player workspace with a clearer now-selected panel, artwork placeholder, embedded-lyrics section, and grouped audio-output disclosure.
- Refined the Converter workspace with grouped encoding profile and source/conversion controls, explicit profile/precision labels, progress percentage, and cancellation status.
- Added BDS Player duration reporting derived from the BDS1 declared frame count and a progress indicator using the playback engine's rendered-frame position. This does not add seeking; seek controls are still not implemented.
- Added Video timeline UI choices for match soundtrack, match visual, and a custom output duration (1–86,400 seconds), plus a choice to hold the final video frame or trim the visual tail.
- Connected those UI choices to the existing deterministic timeline planner and FFmpeg assembly options.
- Added planner regression tests for explicit duration, positive audio offset, match-audio duration with offset, and visual-tail trimming/holding.
- The new timeline-control commits `0f3e6a554917699476499806f355e64e689713cc` and `3f385d734cf26a9ed2a1880187dac6e88f0d76ad` require fresh CI validation. Do not consider these latest changes verified until the Windows Portable, BDS Video and Reference Workbench workflows complete successfully.
- Remaining major milestones: real-time video preview/decode/render/seek, waveform visualization, BDS-native soundtrack decode and MP4 track mapping, clean Windows runtime qualification, and real user-media synchronization tests.

## 2027-01-02 — Timeline validation and export verification hardening

- Extended the MP4 assembly post-check beyond stream presence: FFprobe must now report a valid output duration within a 1.5-second tolerance of the requested timeline duration before the file can be published.
- Added a regression test for the duration-tolerance boundary.
- Fixed the FFmpeg progress-reader cleanup path so a child-process wait error also closes the receiver, joins the reader thread and removes temporary files.
- Updated the Video UI design document to distinguish implemented numeric/radio timeline controls from the still-unimplemented draggable timeline and waveform.
- Validation for the timeline UI, planner tests and media verification changes is running in GitHub Actions; no pass is claimed until all three workflows complete.

## 2027-01-02 — BDS soundtrack input for music-video compatibility export

- Connected the existing BDS1 streaming decoder to the media-assembly pipeline. BDS files can now be selected as soundtrack sources for MP4 compatibility export.
- Decodes BDS payloads incrementally in bounded blocks into a temporary stereo float32 PCM WAV at the source sample rate, avoiding an extra integer quantization or clipping stage before AAC encoding. The decoder's finalization path validates the complete payload CRC and declared frame count before the WAV is accepted.
- The temporary WAV is removed automatically after the assembly call completes or fails. The original .bds is never modified and is reported as the retained high-quality master sidecar.
- The MP4 still contains AAC compatibility audio only. This change does not define or claim a native BDS MP4 track; that remains blocked on a formal container/sample-entry mapping.
- Added a regression test that creates a small BDS fixture, decodes it to WAV, checks sample rate/channel/precision/frame count, and confirms the original BDS file remains present.
- Added BDS to the soundtrack file picker and updated the UI to explain that the original BDS master remains separate from the MP4.
- The BDS compatibility decode, custom timeline controls, duration verification and Windows packaging changes are awaiting GitHub Actions validation. No new portable release is qualified yet.
- The BDS-to-compatibility intermediate is float32 WAV, preserving reconstructed decoder samples without an extra integer quantization/clipping stage before AAC. Cancellation is checked between decoder blocks, and the temporary WAV is guarded for cleanup. A full MP4+BDS integration fixture now verifies AAC output, duration, sidecar byte identity and temporary-file removal.

## 2027-01-02 — Windows checkpoint for BDS compatibility input

- Windows Portable run `53310141907` on commit `a3b59caa2213d2bf17cea1943d7d02a82e69a541` completed successfully, including `cargo test -p bds-video-native`, release build, FFmpeg/FFprobe bundling and ZIP packaging.
- The resulting intermediate `BDS-Studio-Portable` artifact is ID `18471126581` (187,665,175 bytes). It includes BDS soundtrack decoding to float32 PCM for AAC compatibility export and the updated Player/Converter/timeline UI available at that commit.
- This is not the newest code snapshot: later commits add cancellation during BDS decoding, full MP4+BDS integration coverage, publication-failure cleanup and workflow concurrency/path filters. Those later changes still require CI validation before a replacement artifact is treated as current.

## 2027-01-02 — CI queue management and finalization cleanup

- Added per-workflow concurrency groups with `cancel-in-progress` so newer runs on the same branch supersede older runs instead of accumulating indefinitely.
- Added source-path filters: Rust/web CI runs for engine, desktop, web or workspace changes; native Windows packaging runs for native desktop/BDS engine changes; the legacy reference workbench compile check runs for web/Tauri changes. Documentation-only edits no longer needlessly rebuild all targets.
- The first concurrency edit placed the block inside the `on` section and produced invalid workflow attempts. The YAML was corrected to make `concurrency` a root-level workflow key; path filters were then applied. The corrected workflow definitions still need their own Actions confirmation.
- Hardened media export finalization so a failed atomic publication also removes the temporary MP4 rather than leaving an orphaned file.
- Latest main includes these workflow and cleanup changes; do not treat the newest revision as release-qualified until its applicable Actions runs complete.

## 2027-01-02 — Static video preview frame

- Added a bounded FFmpeg first-frame extraction path for MP4 inspection. It decodes one frame only and scales it within 960×540 before converting to RGBA for the native UI.
- Connected the extraction to an asynchronous worker so media decoding does not block the egui event loop. The Video workspace now displays the static preview frame and reports decode failures.
- Added a fixture test that generates a small MP4 and verifies preview dimensions and RGBA buffer geometry.
- This is explicitly a static first-frame preview, not real-time video playback, scrubbing, seeking or a full timeline preview. Those remain separate milestones.
- CI validation is pending for the preview implementation and its regression test.

## 2027-01-02 — BDS compatibility cancellation checkpoint

- Windows Portable run `53310256052` on commit `f10706bf7f9353ed7b55751e75ca12681034eb2b` completed successfully, including native tests, release build, FFmpeg/FFprobe bundling and portable ZIP packaging.
- Artifact `BDS-Studio-Portable` ID `18470991358` (187,665,188 bytes) includes BDS-to-float32 compatibility decoding with cancellation checks between decoder blocks.
- The subsequent full MP4 + BDS integration-test commit `daa151111a6904366beb703f126b2abeb5c7f78e` has also passed the Windows native test step; its executable/package build is still running. This test covers AAC export, original BDS byte identity, duration and cleanup of the temporary decode WAV.
- Static first-frame preview is now implemented in main, but its Windows/Rust CI is still pending.


## 2027-01-02 — Static preview CI regression fix

- The Rust CI run `53311150880` exposed a preview fixture mismatch: the FFmpeg scale filter enlarged a 160×120 source frame to 720×540 even though the preview is intended only to fit within a 960×540 bound.
- Updated the filter to cap each dimension at the source size and the preview bound, preserving native dimensions for smaller videos instead of upscaling them.
- This is a targeted regression fix; the corrected Rust and Windows packaging workflows must complete before the preview checkpoint is marked validated.


## 2027-01-02 — Windows Portable build checkpoint (verified)

- Fixed the static preview regression by preventing FFmpeg from upscaling small source frames; the preview test now passes in CI.
- BDS Video CI run: `53311839024` — web job passed; Rust job passed. The native BDS Video test suite reported 57 passed, 0 failed, including the static preview extraction test.
- Windows Portable run: `53311838946` — native test, release executable build, bundled FFmpeg/FFprobe, portable packaging, and artifact upload all passed.
- Artifact: `BDS-Studio-Portable`, artifact ID `18471911357`, 187,680,563 bytes. Downloaded and inspected the nested portable ZIP; it contains `BDS-Studio.exe`, `bin/ffmpeg.exe`, `bin/ffprobe.exe`, and `README.txt`. ZIP integrity check passed and the executable is a Windows x86-64 PE GUI binary.
- Portable package SHA-256 (inner ZIP): `ebfd7f10d2cc1190184b9a315b43216151f14c601c50321951e4f58cb37e360b`.
- This confirms a reproducible CI build and valid package structure, not a manual launch test on a clean Windows PC. The app remains experimental; real-time video playback/seeking, draggable timeline/waveform, native BDS-in-MP4, and real-music BDS16 qualification remain unfinished.


## 2027-01-02 — Native BDS Studio UI visual-polish pass

- Refined the shared dark graphite theme with clearer foreground contrast, stronger selected/hover states, restrained red accent treatment, and more consistent control spacing.
- Reworked the application header to show the active workspace and portable/experimental build state.
- Reworked the left navigation into a branded workspace rail with clearer Library, Workspaces and Settings grouping.
- Added a persistent bottom status strip for Ready, active playback and export-running states.
- Refined the Overview hero copy and hierarchy. Existing media workflows and engine behavior were intentionally left unchanged.
- This is a UI foundation/polish pass, not the final visual release. Per-page layout refinement, timeline interaction, waveform, real-time video preview and clean-Windows visual QA remain open.
- Source commit: `9ff4bff0b4a7303b14b136e912ad5052ec183643`. Windows Portable and Rust/web CI must pass before this UI build is considered validated.


## 2027-01-02 — UI memory-footprint pass

- Released the decoded album-art RGBA buffer immediately after it is uploaded to the egui texture. The UI now retains the display texture rather than keeping an additional full CPU-side pixel copy for the entire playback session.
- Kept embedded artwork decoding bounded to the existing 640×640 thumbnail limit; the texture remains available when navigating away from and back to the Player page.
- Moved the fixed graphite theme/style initialization behind a one-time guard. The app no longer clones and reapplies the same egui style and visuals on every frame.
- These are targeted reductions in avoidable UI-side allocations, not a claim that total process RAM has already fallen by a measured amount. The next Windows artifact and Task Manager comparison will provide the real measurement.
- Source commit: `027adab0b357cdc966eee2d17db840d1dbb41ce0`. Windows Portable and BDS Video CI validation are pending.

## 2027-01-02 — Liquid-glass styling and workspace scrolling fix

- Added a restrained liquid-glass-inspired treatment to native egui surfaces using translucent graphite fills and softer layered borders. This is a glass-like visual treatment, not true backdrop blur; the current native egui renderer does not provide live background blur here.
- Wrapped the central workspace content in a persistent vertical ScrollArea so long Player, Video, Converter and Settings pages can scroll in both directions.
- Added an independent vertical scroll area to the navigation rail so its lower entries remain reachable on shorter windows.
- Kept the scroll areas page-stable with explicit IDs and disabled automatic shrink to avoid content-height feedback.
- Source commit: `b7ee184272841b4782b644303f15c6ead36e4749`.
- The previous memory/UI checkpoint Windows Portable run `53316510659` and BDS Video CI run `53316510631` both completed successfully. Those runs validate the preceding commit, not this new scroll/glass change; fresh CI validation is required.
- Visual QA on a live Windows desktop and before/after RAM measurement are still outstanding.

## 2027-01-02 — Scroll closure correction

- The first CI run after adding the central workspace ScrollArea exposed a missing closing brace around the page match expression. Both Windows native tests and Linux Rust tests caught the same compile error before packaging.
- Corrected the closure/match delimiter structure in `desktop/native/src/main.rs`.
- Fix commit: `e2e2405c092c352dbe80975d37a32568ef07b0c0`.
- The earlier BDS Video web job passed; native build validation is pending on the corrected commit.
