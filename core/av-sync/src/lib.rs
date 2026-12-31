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
