# BDS Video Progress

## Current phase: 0 — repository and architecture baseline

- [x] Repository created.
- [x] Native extension selected: .vbds.
- [x] Native signature selected: VBDS.
- [x] Existing BDS Music .bds / BDS1 compatibility protected by design.
- [x] Initial A/V synchronization targets documented.
- [ ] Confirm and freeze VBDS binary layout.
- [ ] Define timestamp timebase, track IDs, and index strategy.
- [ ] Select implementation language and media backend.
- [ ] Add container reader/writer and unit tests.
- [ ] Integrate BDS audio through the existing BDS Audio Engine.
- [ ] Add AAC-LC compatibility track.
- [ ] Add MP4 import/export path.
- [ ] Implement player scheduling, seeking, and adaptive buffering.
- [ ] Run synchronization and long-duration qualification.

## Qualification policy

A feature is not marked complete because it compiles or plays once. Container, synchronization, performance, and audio-quality checks must pass at their relevant checkpoints. Real music files remain the primary evidence for BDS audio quality; synthetic fixtures are for isolated diagnostics.

## Latest verified repository baseline

- Default branch: main.
- Initial commit: 5676b74304bf49a13236a644aa004ce2be68319e.
- Initial repository contained the GPL-3.0 license file.
- No implementation or playback tests have been run yet.
