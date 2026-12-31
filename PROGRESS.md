# BDS Video Progress

## Phase 0 — Repository baseline (complete)
- [x] Repository and GPL-3.0 license baseline.
- [x] Native .vbds extension and VBDS signature selected.
- [x] Initial container and synchronization requirements documented.

## Phase 1 — BDS audio foundation (source integration started)
- [x] Create feature branch feature/bds-audio-core.
- [x] Import Rust BDS engine crate source from BDS-API-Engine branch feature/bds16-osr128.
- [x] Import browser BDS encoder/decoder/playback modules and their existing test files.
- [x] Add Cargo workspace entries for BDS audio and VBDS synchronization core.
- [x] Add initial deterministic timestamp and video scheduling primitives with unit tests.
- [x] Add MP4 browser playback workbench and frame callback diagnostics.
- [x] Add a bounded, PTS-ordered decoded-frame queue with explicit backpressure.
- [ ] Run full Rust and browser test suites in this repository.
- [ ] Verify copied web module import graph and build scripts in CI.
- [ ] Add an explicit adapter boundary between VBDS and BDS audio.

## Phase 2 — Video pipeline (in progress)
- [ ] Select media backend and confirm codec licensing/redistribution.
- [ ] Implement MP4 demux and inspect source timestamps.
- [ ] Implement video decoder adapter and connect it to the bounded frame queue.
- [ ] Connect audio-master scheduler to actual playback output clock.
- [ ] Implement VBDS packet/chunk reader and writer.
- [ ] Implement MP4 muxing with BDS and AAC-LC audio tracks.
- [ ] Add synchronization, seeking, and long-duration tests.

## Windows desktop packaging (portable-first; build pending)
- [x] Add Tauri 2 desktop shell around the existing multi-page BDS web app.
- [x] Change the first Windows delivery target to a portable executable (Tauri build with --no-bundle).
- [x] Add GitHub Actions packaging for both the standalone .exe and a ZIP containing the .exe plus usage notes.
- [x] Keep NSIS installer configuration reserved for a later installer phase; it is not built by the current workflow.
- [x] Keep the Tauri shell separate from the audio/synchronization Cargo workspace.
- [ ] Confirm Windows CI produces the portable executable and ZIP artifact.
- [ ] Test launch on Windows, including WebView2 Runtime availability.
- [ ] Verify BDS audio playback and MP4/VBDS workflows inside the packaged desktop app.

## Qualification policy
Copied tests are regression tests, not proof of passing tests in this repository.
BDS16 remains experimental until real-music and actual playback qualification
criteria pass. Synthetic fixtures are diagnostic only. Do not trade audio
quality or test coverage for speed.

## Imported source provenance
- Source repository: Rionraymond/BDS-API-Engine
- Source ref: feature/bds16-osr128
- Source commit: b3c881d352eaa7eea394000a794a8ee83a52c6ee
