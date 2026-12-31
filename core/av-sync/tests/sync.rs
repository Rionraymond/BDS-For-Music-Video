use vbds_av_sync::{ClockAnchor, FrameAction, FrameQueue, MediaTimestamp, QueuePoll, QueuedFrame, SchedulerConfig, TimeBase, VideoScheduler};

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

#[test]
fn frame_queue_orders_decode_reordered_frames_by_presentation_timestamp() {
    let mut queue = FrameQueue::new(4).unwrap();
    queue.push(QueuedFrame { pts_ns: 30, duration_ns: Some(10), payload: "third" }).unwrap();
    queue.push(QueuedFrame { pts_ns: 10, duration_ns: Some(10), payload: "first" }).unwrap();
    queue.push(QueuedFrame { pts_ns: 20, duration_ns: Some(10), payload: "second" }).unwrap();
    let scheduler = VideoScheduler::new(SchedulerConfig { late_tolerance_ns: 100, early_tolerance_ns: 0 });
    assert_eq!(queue.poll(10, &scheduler), QueuePoll::Ready(QueuedFrame { pts_ns: 10, duration_ns: Some(10), payload: "first" }));
    assert_eq!(queue.poll(20, &scheduler), QueuePoll::Ready(QueuedFrame { pts_ns: 20, duration_ns: Some(10), payload: "second" }));
    assert_eq!(queue.poll(30, &scheduler), QueuePoll::Ready(QueuedFrame { pts_ns: 30, duration_ns: Some(10), payload: "third" }));
    assert_eq!(queue.poll(30, &scheduler), QueuePoll::Empty);
}

#[test]
fn full_frame_queue_returns_frame_for_backpressure_without_silent_loss() {
    let mut queue = FrameQueue::new(1).unwrap();
    queue.push(QueuedFrame { pts_ns: 1, duration_ns: None, payload: 1 }).unwrap();
    let rejected = queue.push(QueuedFrame { pts_ns: 2, duration_ns: None, payload: 2 }).unwrap_err();
    assert_eq!(rejected.payload, 2);
    assert_eq!(queue.len(), 1);
}

#[test]
fn queue_waits_for_future_frame_and_drops_only_late_video() {
    let mut queue = FrameQueue::new(3).unwrap();
    queue.push(QueuedFrame { pts_ns: 100, duration_ns: None, payload: "future" }).unwrap();
    let scheduler = VideoScheduler::new(SchedulerConfig { late_tolerance_ns: 20, early_tolerance_ns: 2 });
    assert_eq!(queue.poll(90, &scheduler), QueuePoll::Wait { until_ns: 100 });
    assert_eq!(queue.poll(121, &scheduler), QueuePoll::Dropped(QueuedFrame { pts_ns: 100, duration_ns: None, payload: "future" }));
    assert!(queue.is_empty());
}

#[test]
fn frame_queue_rejects_zero_capacity_and_clear_releases_queued_frames() {
    assert!(FrameQueue::<u8>::new(0).is_none());
    let mut queue = FrameQueue::new(2).unwrap();
    queue.push(QueuedFrame { pts_ns: 0, duration_ns: None, payload: 1 }).unwrap();
    queue.clear();
    assert!(queue.is_empty());
}
