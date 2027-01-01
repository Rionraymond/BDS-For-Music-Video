# BDS Video Progress

## Native desktop migration — started
- [x] Add a separate native Rust/egui desktop crate; retain the Tauri/WebView prototype as a reference during migration.
- [x] Add a native Windows CI workflow to test the shell and build a portable ZIP.
- [x] Add initial bit-perfect policy checks for sample-rate match, channel-layout match, unity gain, disabled DSP, and disabled sample conversion.
- [ ] Connect the BDS decoder directly to native audio playback.
- [ ] Implement Windows WASAPI exclusive-mode output and verify supported device formats.
- [ ] Add captured-output / loopback verification before claiming bit-perfect playback.
- [ ] Integrate native MP4 demux and video decoding.
- [ ] Connect decoded video frames to the audio-master AV-sync clock.
- [ ] Add native VBDS reader/writer and end-to-end media tests.
- [ ] Produce a qualified public GitHub release after native playback and video tests pass.

## Qualification policy
The native UI and policy gate are a foundation only; they do not establish bit-perfect output. No stable public release until real BDS music playback, device-level output verification, video playback, and A/V synchronization pass. BDS16 remains experimental until real-music qualification is complete.
