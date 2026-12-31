# VBDS Native Container — Initial Requirements

**Status:** draft specification. This document defines requirements, not a finalized byte-level ABI.

## Identity

- File extension: .vbds
- Four-byte file signature: ASCII VBDS
- Container family: separate from BDS Music .bds / BDS1.
- Versioning: the header must carry a major and minor format version. Readers must reject unsupported major versions cleanly and may ignore explicitly skippable optional metadata.

## Logical tracks

A VBDS file may contain:
- One or more video tracks.
- One or more BDS audio tracks.
- One or more compatibility audio tracks (initially AAC-LC).
- Subtitle tracks.
- Metadata, cover art, chapters, and seek/index information.

The first playable milestone may constrain this to one video track, one BDS track, and one AAC-LC compatibility track.

## Timing model

Every timed packet must carry:
- Track identifier.
- Decode timestamp (DTS) when decoding order differs from presentation order.
- Presentation timestamp (PTS).
- Duration or a defined way to infer duration.
- Payload length and integrity information.

Timestamps must use an explicitly declared rational timebase. Floating-point seconds must not be used as the stored canonical timestamp representation.

Audio packet timestamps must be derived from sample position and sample rate. Video packet timestamps must preserve the source frame cadence, including variable-frame-rate sources.

## Storage and indexing

The format must support:
- Sequential reading with bounded memory.
- Index-based seeking without scanning the entire file.
- Large files through 64-bit offsets and lengths.
- Incremental integrity validation.
- Unknown optional chunks that can be skipped using their declared lengths.

A future byte-level specification must define endianness, header sizes, alignment, chunk framing, index layout, checksum algorithm, and recovery behavior before a production writer is released.

## Compatibility and safety rules

- Do not modify or reinterpret BDS1 files.
- Do not create BDS audio by encoding from the lossy AAC compatibility track.
- Compatibility audio is a separate encode from the same original audio source.
- Missing or corrupt optional metadata must not make otherwise recoverable media payloads unreadable.
