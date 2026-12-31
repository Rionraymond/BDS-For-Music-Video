# Video Pipeline

The video subsystem is intentionally separate from the BDS audio codec.

Planned stages:
1. Container demux and timestamp normalization.
2. Video decoder adapter (software first; hardware acceleration when validated).
3. Bounded decoded-frame queue.
4. Audio-master presentation scheduler from core/av-sync.
5. Video encoder adapter and MP4/VBDS muxing.

Initial codec support is not yet implemented. H.264, H.265, and AV1 remain planned
codec targets. Decoder and encoder selection must be based on actual backend
availability and license/redistribution constraints.
