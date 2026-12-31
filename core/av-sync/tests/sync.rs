use vbds_av_sync::{ClockAnchor, FrameAction, MediaTimestamp, SchedulerConfig, TimeBase, VideoScheduler};

#[test]
fn rational_timebase_converts_without_float_rounding() {
    let tb = TimeBase::new(1, 48_000).unwrap();
    assert_eq!(MediaTimestamp { ticks: 48_000, time_base: tb }.as_ns(), Some(1_000_000_000));
}

#[test]
fn rejects_invalid_timebase_and_overflow() {
    assert!(TimeBase::new(0, 1).is_none());
    assert!(TimeBase::new(1, 0).is_none());
    let tb = TimeBase::new(u32::MAX, 1).unwrap();
    assert!(tb.ticks_to_ns(i64::MAX).is_none());
}

#[test]
fn video_waits_until_audio_master_reaches_pts() {
    let scheduler = VideoScheduler::new(SchedulerConfig::default());
    assert_eq!(scheduler.action(100_000_000, 90_000_000), FrameAction::Wait { until_ns: 100_000_000 });
    assert_eq!(scheduler.action(100_000_000, 99_000_000), FrameAction::Present);
}

#[test]
fn very_late_video_frame_is_marked_for_drop_not_audio() {
    let scheduler = VideoScheduler::new(SchedulerConfig::default());
    assert_eq!(scheduler.action(10_000_000, 100_000_000), FrameAction::DropLate);
}

#[test]
fn pause_and_resume_preserve_media_position() {
    let anchor = ClockAnchor::reanchor(5_000_000_000, 1_000_000_000);
    let paused = anchor.pause(1_500_000_000);
    assert_eq!(paused.now_ns(9_000_000_000), 5_500_000_000);
    let resumed = paused.resume(10_000_000_000);
    assert_eq!(resumed.now_ns(10_250_000_000), 5_750_000_000);
}

#[test]
fn scheduler_respects_twenty_millisecond_late_tolerance() {
    let scheduler = VideoScheduler::new(SchedulerConfig::default());
    assert_eq!(scheduler.action(80_000_000, 100_000_000), FrameAction::Present);
    assert_eq!(scheduler.action(79_000_000, 100_000_000), FrameAction::DropLate);
}
