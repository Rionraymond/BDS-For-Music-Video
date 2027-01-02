# BDS Studio — Video + Audio Assembly UI Design

## Product intent
A modern, relaxed, desktop-first workspace for making music videos without exposing users to muxing terminology unless they open Advanced settings. The assembly flow lives inside the single BDS Studio application.

## Main workspace
- Left navigation remains Overview, Converter, Player, Video, Settings.
- Video workspace uses a two-level navigation: **Inspect** and **Create Music Video**.
- The Create Music Video page is a guided workspace, not a separate app or modal wizard.

## Layout
### Header
- Project title and current output profile.
- Save/open project controls (project persistence is a later milestone).
- Primary action: Export Music Video.
- Job state indicator: Ready / Probing / Rendering / Verifying / Complete / Failed.

### Source panel
Two side-by-side cards:
- **Visual**: Add video or still image; show thumbnail, filename, dimensions, frame rate, duration, video codec, and audio-track presence.
- **Soundtrack**: Add BDS, FLAC, or WAV; show album artwork when available, filename, duration, sample rate, channel count, and BDS profile where relevant.
- Replace/remove actions are visible and keyboard accessible.
- Unsupported inputs show a specific explanation and supported alternatives.

### Preview and timeline
- Large 16:9 preview canvas. The current native workspace can asynchronously decode and display the first frame of an inspected MP4, scaled to a maximum of 960×540; this is a static frame, not real-time playback.
- Timeline ruler with video/image lane and soundtrack lane.
- Waveform is not implemented yet; when added it must be generated from a bounded preview decode, never by loading the full track.
- Draggable audio offset plus a numeric millisecond field.
- Timeline duration policy selector (implemented in the current native workspace): match visual, match soundtrack, or a custom duration from 1 second to 24 hours.
- Visual tail behavior (implemented): trim the moving visual to the output duration or hold its final frame when the output extends beyond it. Still images are looped for the selected export duration.
- Current timeline controls are numeric/radio controls; a draggable timeline and waveform are not yet implemented.
- Audio trim handles and optional fade-in/fade-out controls.
- A clear duration marker and warning when soundtrack ends early or visual duration exceeds audio.

### Export panel
- Container: MP4 (initial target).
- Video: Keep source (stream copy) by default when compatible; otherwise show an explicit transcode choice and quality controls.
- Native audio: BDS soundtrack track for BDS Studio.
- Compatibility audio: lossy AAC track, default target around 96 kbps, with a note that this is for ordinary-player compatibility.
- Output path and overwrite confirmation.
- Advanced section: timestamp mode, audio compatibility bitrate, metadata/artwork, and detailed diagnostics.
- Export progress, cancel button, and phase labels: Probe → Plan → Mux/Encode → Verify → Publish.

## Visual language
- Calm dark graphite base with restrained accent color, subtle translucent surfaces and clear contrast.
- Rounded panels with modest radii; avoid excessive glass blur that reduces text legibility.
- One strong primary action; secondary actions remain neutral.
- Use consistent spacing and compact typography so source properties and timeline remain visible.
- Status colors only for meaningful states (success, warning, error).
- No decorative gradients behind dense technical data.

## Interaction and accessibility
- File selection works by button and drag-and-drop.
- All controls have keyboard focus and descriptive labels.
- Duration and offset values are editable numerically as well as by timeline gestures.
- Destructive replace/remove and overwrite operations require confirmation.
- Export remains disabled until source validation and a valid timeline plan succeed.
- Errors identify the failing phase and retain the user's source selections for correction.

## Empty and failure states
- Empty: two clear Add media cards and a short explanation of supported inputs.
- Probe failure: show which source failed and why.
- Unsupported native BDS-in-MP4 mapping: block export rather than silently omit or replace the BDS soundtrack.
- Verification failure: preserve the previous output and retain a diagnostic log.
- Cancellation: remove temporary output and leave any existing destination untouched.

## UI implementation order
1. Source cards and metadata summaries.
2. Timeline duration/offset controls backed by the pure timeline planner.
3. Export settings and disabled-state validation.
4. Background job progress/cancel.
5. Preview and waveform.
6. Accessibility, keyboard shortcuts, and visual polish.
