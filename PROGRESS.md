# BDS Studio Progress

## Unified native desktop application — started
- [x] Define one-app product direction: BDS Converter, BDS Player and BDS Video in one Windows application.
- [x] Add native Rust/egui application shell with shared navigation: Overview, Converter, Player, Video and Settings.
- [x] Keep converter, player and video workspaces modular within one application; engines remain independently testable.
- [x] Add initial output-policy preview: verified hardware-volume path preserves source rate and bit-perfect signal policy; software-volume path uses compatibility policy and DAC maximum output rate.
- [x] Document portable-first distribution: one Windows portable package, followed later by one installer.
- [ ] Connect native file selection and common media/library services.
- [ ] Integrate BDS encoder into the Converter workspace and add conversion job management.
- [ ] Integrate BDS decoder and supported audio formats into the Player workspace.
- [ ] Implement actual Windows DAC capability and hardware-volume detection.
- [ ] Implement software volume and resampling in the compatibility audio backend.
- [ ] Implement WASAPI exclusive-mode output and captured-output bit-perfect verification.
- [ ] Integrate native video demux and decoding in the Video workspace.
- [ ] Connect video presentation to the audio-master A/V synchronization clock.
- [ ] Add end-to-end tests across conversion, playback and video.
- [ ] Produce one qualified portable Windows release after the integrated workflows pass.

## Qualification policy
The current UI is an application-shell foundation only. Converter, audio playback and video playback are not yet connected to native UI actions. The hardware-volume capability control is a development preview, not actual DAC detection. Do not claim bit-perfect output until the native backend and captured-output verification prove it. BDS16 remains experimental until real-music qualification is complete.
