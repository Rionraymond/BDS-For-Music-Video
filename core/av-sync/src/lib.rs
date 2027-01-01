//! Deterministic timestamp and video-presentation scheduling primitives.
//! The audio output clock is the preferred playback master. This crate never
//! modifies audio samples; it only decides when a decoded video frame is due.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeBase {
    pub numerator: u32,
    pub denominator: u32,
}

impl TimeBase {
    pub fn new(numerator: u32, denominator: u32) -> Option<Self> {
        if numerator == 0 || denominator == 0 { return None; }
        Some(Self { numerator, denominator })
    }

    pub fn ticks_to_ns(self, ticks: i64) -> Option<i64> {
        let value = (ticks as i128)
            .checked_mul(self.numerator as i128)?
            .checked_mul(1_000_000_000)?
            / self.denominator as i128;
        i64::try_from(value).ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaTimestamp {
    pub ticks: i64,
    pub time_base: TimeBase,
}

impl MediaTimestamp {
    pub fn as_ns(self) -> Option<i64> {
        self.time_base.ticks_to_ns(self.ticks)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameAction {
    Present,
    Wait { until_ns: i64 },
    DropLate,
}

#[derive(Debug, Clone, Copy)]
pub struct SchedulerConfig {
    /// Frames later than this threshold may be dropped to recover video timing.
    pub late_tolerance_ns: i64,
    /// Present slightly early within this window to absorb scheduling jitter.
    pub early_tolerance_ns: i64,
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        Self { late_tolerance_ns: 20_000_000, early_tolerance_ns: 2_000_000 }
    }
}

pub struct VideoScheduler {
    config: SchedulerConfig,
}

impl VideoScheduler {
    pub fn new(config: SchedulerConfig) -> Self { Self { config } }

    /// Compare a frame PTS with the current audio-master presentation clock.
    /// Audio is never dropped or resampled by this scheduling decision.
    pub fn action(&self, frame_pts_ns: i64, master_clock_ns: i64) -> FrameAction {
        let delta = frame_pts_ns.saturating_sub(master_clock_ns);
        if delta > self.config.early_tolerance_ns {
            FrameAction::Wait { until_ns: frame_pts_ns }
        } else if delta < -self.config.late_tolerance_ns {
            FrameAction::DropLate
        } else {
            FrameAction::Present
        }
    }
}

/// A decoded video frame and its canonical presentation timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedFrame<T> {
    pub pts_ns: i64,
    pub duration_ns: Option<i64>,
    pub payload: T,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueuePoll<T> {
    Empty,
    Wait { until_ns: i64 },
    Dropped(QueuedFrame<T>),
    Ready(QueuedFrame<T>),
}

/// Small, bounded presentation queue. Frames are sorted by PTS because decoder
/// output can arrive in decode order (not presentation order), especially with
/// reordered pictures. A full queue applies backpressure rather than silently
/// discarding an arbitrary frame.
pub struct FrameQueue<T> {
    capacity: usize,
    frames: Vec<QueuedFrame<T>>,
}

impl<T> FrameQueue<T> {
    pub fn new(capacity: usize) -> Option<Self> {
        if capacity == 0 { return None; }
        Some(Self { capacity, frames: Vec::with_capacity(capacity) })
    }

    pub fn len(&self) -> usize { self.frames.len() }
    pub fn is_empty(&self) -> bool { self.frames.is_empty() }
    pub fn capacity(&self) -> usize { self.capacity }

    /// Inserts by presentation timestamp. Returns the original frame if full.
    pub fn push(&mut self, frame: QueuedFrame<T>) -> Result<(), QueuedFrame<T>> {
        if self.frames.len() >= self.capacity { return Err(frame); }
        let index = self.frames.partition_point(|queued| queued.pts_ns <= frame.pts_ns);
        self.frames.insert(index, frame);
        Ok(())
    }

    /// Polls the earliest PTS against the audio-master clock.
    pub fn poll(&mut self, master_clock_ns: i64, scheduler: &VideoScheduler) -> QueuePoll<T> {
        let Some(next) = self.frames.first() else { return QueuePoll::Empty; };
        match scheduler.action(next.pts_ns, master_clock_ns) {
            FrameAction::Wait { until_ns } => QueuePoll::Wait { until_ns },
            FrameAction::Present => QueuePoll::Ready(self.frames.remove(0)),
            FrameAction::DropLate => QueuePoll::Dropped(self.frames.remove(0)),
        }
    }

    pub fn clear(&mut self) { self.frames.clear(); }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockAnchor {
    pub media_time_ns: i64,
    pub monotonic_time_ns: i64,
    pub paused: bool,
}

impl ClockAnchor {
    pub fn now_ns(self, monotonic_now_ns: i64) -> i64 {
        if self.paused {
            self.media_time_ns
        } else {
            self.media_time_ns.saturating_add(
                monotonic_now_ns.saturating_sub(self.monotonic_time_ns).max(0)
            )
        }
    }

    pub fn pause(self, monotonic_now_ns: i64) -> Self {
        Self {
            media_time_ns: self.now_ns(monotonic_now_ns),
            monotonic_time_ns: monotonic_now_ns,
            paused: true,
        }
    }

    pub fn resume(self, monotonic_now_ns: i64) -> Self {
        Self { media_time_ns: self.media_time_ns, monotonic_time_ns: monotonic_now_ns, paused: false }
    }

    pub fn reanchor(media_time_ns: i64, monotonic_time_ns: i64) -> Self {
        Self { media_time_ns, monotonic_time_ns, paused: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_base_converts_video_pts_and_rejects_invalid_values() {
        let base = TimeBase::new(1, 90_000).unwrap();
        assert_eq!(base.ticks_to_ns(90_000), Some(1_000_000_000));
        assert_eq!(base.ticks_to_ns(-45_000), Some(-500_000_000));
        assert!(TimeBase::new(0, 90_000).is_none());
        assert!(TimeBase::new(1, 0).is_none());
    }

    #[test]
    fn time_base_reports_nanosecond_overflow() {
        let base = TimeBase::new(u32::MAX, 1).unwrap();
        assert_eq!(base.ticks_to_ns(i64::MAX), None);
    }

    #[test]
    fn scheduler_waits_presents_and_drops_only_video_frames() {
        let scheduler = VideoScheduler::new(SchedulerConfig::default());
        assert_eq!(scheduler.action(102_000_001, 100_000_000),
            FrameAction::Wait { until_ns: 102_000_001 });
        assert_eq!(scheduler.action(100_000_000, 100_000_000), FrameAction::Present);
        assert_eq!(scheduler.action(79_999_999, 100_000_000), FrameAction::DropLate);
        assert_eq!(scheduler.action(80_000_000, 100_000_000), FrameAction::Present);
    }

    #[test]
    fn frame_queue_sorts_decode_order_by_presentation_timestamp() {
        let mut queue = FrameQueue::new(3).unwrap();
        queue.push(QueuedFrame { pts_ns: 30, duration_ns: None, payload: "third" }).unwrap();
        queue.push(QueuedFrame { pts_ns: 10, duration_ns: None, payload: "first" }).unwrap();
        queue.push(QueuedFrame { pts_ns: 20, duration_ns: None, payload: "second" }).unwrap();
        let scheduler = VideoScheduler::new(SchedulerConfig {
            late_tolerance_ns: 100,
            early_tolerance_ns: 0,
        });
        assert_eq!(queue.poll(10, &scheduler),
            QueuePoll::Ready(QueuedFrame { pts_ns: 10, duration_ns: None, payload: "first" }));
        assert_eq!(queue.poll(20, &scheduler),
            QueuePoll::Ready(QueuedFrame { pts_ns: 20, duration_ns: None, payload: "second" }));
        assert_eq!(queue.poll(30, &scheduler),
            QueuePoll::Ready(QueuedFrame { pts_ns: 30, duration_ns: None, payload: "third" }));
        assert!(queue.is_empty());
    }

    #[test]
    fn frame_queue_waits_and_drops_late_frames_without_affecting_audio() {
        let mut queue = FrameQueue::new(2).unwrap();
        queue.push(QueuedFrame { pts_ns: 100, duration_ns: None, payload: 1 }).unwrap();
        let scheduler = VideoScheduler::new(SchedulerConfig {
            late_tolerance_ns: 20,
            early_tolerance_ns: 2,
        });
        assert_eq!(queue.poll(90, &scheduler), QueuePoll::Wait { until_ns: 100 });
        assert_eq!(queue.poll(121, &scheduler),
            QueuePoll::Dropped(QueuedFrame { pts_ns: 100, duration_ns: None, payload: 1 }));
    }

    #[test]
    fn frame_queue_applies_backpressure_when_full() {
        let mut queue = FrameQueue::new(1).unwrap();
        queue.push(QueuedFrame { pts_ns: 10, duration_ns: None, payload: "kept" }).unwrap();
        let rejected = QueuedFrame { pts_ns: 20, duration_ns: None, payload: "retry" };
        assert_eq!(queue.push(rejected.clone()), Err(rejected));
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn clock_anchor_pause_and_resume_do_not_jump() {
        let anchor = ClockAnchor::reanchor(5_000, 1_000);
        assert_eq!(anchor.now_ns(4_000), 8_000);
        let paused = anchor.pause(4_000);
        assert!(paused.paused);
        assert_eq!(paused.media_time_ns, 8_000);
        assert_eq!(paused.now_ns(9_000), 8_000);
        let resumed = paused.resume(9_000);
        assert_eq!(resumed.now_ns(10_500), 9_500);
    }

    #[test]
    fn clock_anchor_clamps_backwards_monotonic_samples() {
        let anchor = ClockAnchor::reanchor(7_000, 5_000);
        assert_eq!(anchor.now_ns(4_000), 7_000);
    }
}
