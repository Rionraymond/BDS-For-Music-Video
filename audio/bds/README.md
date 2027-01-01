# BDS Audio Foundation

This directory contains a source snapshot of the BDS Audio Engine from
Rionraymond/BDS-API-Engine, branch feature/bds16-osr128, commit
b3c881d352eaa7eea394000a794a8ee83a52c6ee.

## Scope

- Rust BDS core: BDS1 container, encoder, decoder, DSP, modulator, SIMD helpers,
  CRC32, DSD conversion, and WebAssembly API.
- Browser audio modules: BDS parsing/integrity, encoder worker, realtime player,
  AudioWorklet, playback integrity, FLAC/DSF/WAV helpers, and related tests.

The BDS engine is the audio foundation for VBDS. It remains a separate crate and
is not rewritten as a video codec. VBDS will store BDS audio as a timed track.
The original BDS1 format and .bds behavior must remain unchanged.

## Integration boundary

Video code must call the BDS engine through a narrow adapter. It must not
duplicate BDS encoding/decoding logic or transcode compatibility AAC into BDS.
For dual-track export, BDS and AAC-LC are encoded independently from the same
original audio source.

## Qualification

Copied tests are regression tests, not proof that the new repository has passed
them. BDS16 remains subject to the original real-music quality qualification
policy. Do not mark a profile qualified based only on synthetic fixtures.
