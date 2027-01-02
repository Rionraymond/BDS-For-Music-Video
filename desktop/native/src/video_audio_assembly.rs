//! Deterministic timeline planning for BDS music-video assembly.
//! This module plans timing only; it does not encode, mux, or decode media.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DurationPolicy {
    MatchVideo,
    MatchAudio,
    Explicit(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualTailPolicy {
    TrimVideo,
    HoldLastFrame,
    ExtendStillImage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelineRequest {
    pub video_duration_ms: u64,
    pub audio_duration_ms: u64,
    /// Positive values delay the soundtrack; negative values advance it.
    pub audio_offset_ms: i64,
    pub duration_policy: DurationPolicy,
    pub visual_tail_policy: VisualTailPolicy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelinePlan {
    pub output_duration_ms: u64,
    /// Amount of source audio discarded before it enters the output timeline.
    pub audio_source_trim_ms: u64,
    /// Empty time before audio starts in the output timeline.
    pub audio_lead_in_silence_ms: u64,
    /// Audio source end position, exclusive, in milliseconds.
    pub audio_source_end_ms: u64,
    /// Amount of video discarded from its tail.
    pub video_tail_trim_ms: u64,
    /// Amount by which a still image must be extended.
    pub still_extension_ms: u64,
    pub audio_ends_before_video: bool,
}

pub fn plan_timeline(request: TimelineRequest) -> Result<TimelinePlan, &'static str> {
    if request.video_duration_ms == 0 || request.audio_duration_ms == 0 {
        return Err("Video and audio durations must both be greater than zero");
    }

    let output_duration_ms = match request.duration_policy {
        DurationPolicy::MatchVideo => request.video_duration_ms,
        DurationPolicy::MatchAudio => {
            let audio_end = i128::from(request.audio_offset_ms)
                + i128::from(request.audio_duration_ms);
            u64::try_from(audio_end.max(1)).map_err(|_| "Audio timeline duration overflow")?
        }
        DurationPolicy::Explicit(value) if value > 0 => value,
        DurationPolicy::Explicit(_) => return Err("Explicit output duration must be greater than zero"),
    };

    let offset = i128::from(request.audio_offset_ms);
    let audio_duration = i128::from(request.audio_duration_ms);
    let output_duration = i128::from(output_duration_ms);
    let source_trim = (-offset).max(0).min(audio_duration);
    let lead_in = offset.max(0).min(output_duration);
    let available_audio = (audio_duration - source_trim).max(0);
    let timeline_audio_end = (offset.max(0) + available_audio).min(output_duration);
    let audio_source_end = (source_trim + (timeline_audio_end - lead_in).max(0)).min(audio_duration);
    if audio_source_end <= source_trim {
        return Err("The selected audio offset and output duration leave no audible soundtrack overlap");
    }

    let video_tail_trim_ms = if request.video_duration_ms > output_duration_ms
        && request.visual_tail_policy == VisualTailPolicy::TrimVideo {
        request.video_duration_ms - output_duration_ms
    } else { 0 };

    let still_extension_ms = if request.video_duration_ms < output_duration_ms
        && request.visual_tail_policy == VisualTailPolicy::ExtendStillImage {
        output_duration_ms - request.video_duration_ms
    } else { 0 };

    Ok(TimelinePlan {
        output_duration_ms,
        audio_source_trim_ms: source_trim as u64,
        audio_lead_in_silence_ms: lead_in as u64,
        audio_source_end_ms: audio_source_end as u64,
        video_tail_trim_ms,
        still_extension_ms,
        audio_ends_before_video: timeline_audio_end < output_duration,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(policy: DurationPolicy, offset: i64, tail: VisualTailPolicy) -> TimelineRequest {
        TimelineRequest {
            video_duration_ms: 180_000,
            audio_duration_ms: 200_000,
            audio_offset_ms: offset,
            duration_policy: policy,
            visual_tail_policy: tail,
        }
    }

    #[test]
    fn match_video_trims_audio_tail_and_keeps_duration() {
        let plan = plan_timeline(request(DurationPolicy::MatchVideo, 0, VisualTailPolicy::TrimVideo)).unwrap();
        assert_eq!(plan.output_duration_ms, 180_000);
        assert_eq!(plan.audio_source_trim_ms, 0);
        assert_eq!(plan.audio_source_end_ms, 180_000);
    }

    #[test]
    fn positive_offset_creates_lead_in_silence() {
        let plan = plan_timeline(request(DurationPolicy::MatchVideo, 1_500, VisualTailPolicy::TrimVideo)).unwrap();
        assert_eq!(plan.audio_lead_in_silence_ms, 1_500);
        assert_eq!(plan.audio_source_trim_ms, 0);
    }

    #[test]
    fn negative_offset_trims_audio_head() {
        let plan = plan_timeline(request(DurationPolicy::MatchVideo, -2_000, VisualTailPolicy::TrimVideo)).unwrap();
        assert_eq!(plan.audio_source_trim_ms, 2_000);
        assert_eq!(plan.audio_lead_in_silence_ms, 0);
    }

    #[test]
    fn match_audio_can_extend_still_visual() {
        let plan = plan_timeline(request(DurationPolicy::MatchAudio, 0, VisualTailPolicy::ExtendStillImage)).unwrap();
        assert_eq!(plan.output_duration_ms, 200_000);
        assert_eq!(plan.still_extension_ms, 20_000);
    }

    #[test]
    fn rejects_zero_duration() {
        let mut input = request(DurationPolicy::MatchVideo, 0, VisualTailPolicy::TrimVideo);
        input.audio_duration_ms = 0;
        assert!(plan_timeline(input).is_err());
    }

    #[test]
    fn rejects_offset_that_removes_entire_soundtrack() {
        let mut input = request(DurationPolicy::MatchVideo, -200_000, VisualTailPolicy::TrimVideo);
        input.audio_duration_ms = 200_000;
        assert!(plan_timeline(input).is_err());
        let mut delayed = request(DurationPolicy::MatchVideo, 180_000, VisualTailPolicy::TrimVideo);
        delayed.video_duration_ms = 180_000;
        assert!(plan_timeline(delayed).is_err());
    }

    #[test]
    fn explicit_duration_is_honoured() {
        let plan = plan_timeline(request(DurationPolicy::Explicit(90_000), 0, VisualTailPolicy::TrimVideo)).unwrap();
        assert_eq!(plan.output_duration_ms, 90_000);
        assert_eq!(plan.video_tail_trim_ms, 90_000);
    }

    #[test]
    fn explicit_duration_can_hold_video_tail_without_trimming() {
        let plan = plan_timeline(request(DurationPolicy::Explicit(240_000), 0, VisualTailPolicy::HoldLastFrame)).unwrap();
        assert_eq!(plan.output_duration_ms, 240_000);
        assert_eq!(plan.video_tail_trim_ms, 0);
        assert_eq!(plan.still_extension_ms, 0);
    }

    #[test]
    fn explicit_duration_with_positive_offset_preserves_lead_in() {
        let plan = plan_timeline(request(DurationPolicy::Explicit(60_000), 2_500, VisualTailPolicy::TrimVideo)).unwrap();
        assert_eq!(plan.audio_lead_in_silence_ms, 2_500);
        assert_eq!(plan.audio_source_trim_ms, 0);
        assert_eq!(plan.audio_source_end_ms, 57_500);
    }

    #[test]
    fn match_audio_accounts_for_positive_offset() {
        let plan = plan_timeline(request(DurationPolicy::MatchAudio, 3_000, VisualTailPolicy::HoldLastFrame)).unwrap();
        assert_eq!(plan.output_duration_ms, 203_000);
        assert_eq!(plan.audio_lead_in_silence_ms, 3_000);
        assert_eq!(plan.audio_source_end_ms, 200_000);
    }

    #[test]
    fn trim_policy_records_video_tail_trim() {
        let plan = plan_timeline(request(DurationPolicy::Explicit(120_000), 0, VisualTailPolicy::TrimVideo)).unwrap();
        assert_eq!(plan.video_tail_trim_ms, 60_000);
    }
}
