# bds-core

Rust implementation of the established BDS1 v1 .bds container.

## On-disk compatibility

- 44-byte little-endian BDS1 v1 header.
- UTF-8 JSON object metadata, maximum 16 MiB (16,777,216 bytes).
- Radix-3 payload, five ternary symbols per byte.
- CRC-32/ISO-HDLC covers the payload only, matching the existing BDS1 v1 implementation.
- No BDSN magic, 160-byte header, BDCH chunks, or BDIX index.
- OSR32 maps to BDS4 and OSR64 maps to BDS8 while retaining the same BDS1 v1 file layout.

## Implemented

The BDS1 reader/writer keeps the legacy file layout unchanged; profile selection is carried by the existing OSR header field.

- Full-slice parser with strict header/size/metadata/payload/CRC/padding validation.
- Streaming writer using Write + Seek; payload is written incrementally and the 44-byte header is patched at finalization.
- Streaming reader using caller-owned buffers and incremental payload CRC validation.
- Existing JSON metadata remains extensible for source provenance, profile name, encoder details, conversion data, artwork references, and lyrics fields.

## Important limits

BDS1 v1 has one contiguous payload and no chunk headers or seek index. Streaming processing is supported at the I/O/API level; random access to arbitrary encoded chunks is not part of this legacy container. The reader validates payload CRC and final Radix-3 padding when finish() is called.

This crate validates container structure only. It does not certify encoder/decoder audio fidelity.

## Embedded lyrics metadata

Lyrics are optional UTF-8 fields inside the existing BDS1 JSON metadata object. The 16 MiB metadata limit applies to the complete JSON object, including lyrics and artwork metadata. No separate lyrics file is required.

Canonical shape:

```json
{
  "lyrics": {
    "plain": "Full plain-text lyrics",
    "synced": "[00:01.20]First line\n[00:04.50]Second line",
    "word_timed": {
      "lines": [
        {
          "start": 1.2,
          "end": 2.8,
          "text": "First line",
          "words": [
            { "start": 1.2, "end": 1.7, "text": "First" },
            { "start": 1.7, "end": 2.8, "text": "line" }
          ]
        }
      ]
    }
  }
}
```

- `plain` is optional plain text with line breaks preserved.
- `synced` accepts LRC text or an array of `{ "start": seconds, "text": line }` entries.
- `word_timed.lines` contains timestamped lines; each word has `start`, `end` in seconds and `text`.
- The player uses the audio playback clock; lyric timestamps are relative to track start.
- These fields are additive and do not change the BDS1 header, payload encoding, CRC scope, or `.bds` extension.
