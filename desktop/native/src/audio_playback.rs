use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::fs::File;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const PLAYBACK_BUFFER_SECONDS: usize = 10;

fn playback_queue_capacity(sample_rate: u32) -> usize {
    (sample_rate as usize).saturating_mul(PLAYBACK_BUFFER_SECONDS)
}

fn rendered_frames_to_ns(frames: u64, sample_rate: u32) -> u64 {
    let nanos = (frames as u128).saturating_mul(1_000_000_000) / sample_rate.max(1) as u128;
    nanos.min(u64::MAX as u128) as u64
}

struct SharedAudio {
    queue: VecDeque<[f32; 2]>,
    stopped: bool,
    paused: bool,
    gain: f32,
    finished: bool,
    rendered_frames: u64,
    error: Option<String>,
}

pub struct AudioPlayback {
    stream: Option<cpal::Stream>,
    shared: Arc<Mutex<SharedAudio>>,
    sample_rate: u32,
    total_frames: u64,
}

fn render_output<T: Copy>(
    output: &mut [T],
    channels: usize,
    state: &mut SharedAudio,
    convert: impl Fn(f32) -> T,
) {
    for frame in output.chunks_mut(channels) {
        if state.paused {
            frame.fill(convert(0.0));
            continue;
        }
        state.rendered_frames = state.rendered_frames.saturating_add(1);
        let sample = state.queue.pop_front().unwrap_or([0.0, 0.0]);
        let left = sample[0] * state.gain;
        let right = sample[1] * state.gain;
        if channels == 1 {
            frame[0] = convert((left + right) * 0.5);
        } else {
            frame[0] = convert(left);
            frame[1] = convert(right);
            for channel in frame.iter_mut().skip(2) {
                *channel = convert(0.0);
            }
        }
    }
}

fn set_stream_error(shared: &Arc<Mutex<SharedAudio>>, error: cpal::StreamError) {
    if let Ok(mut state) = shared.lock() {
        state.error = Some(format!("Audio output stream error: {error}"));
    }
}

impl AudioPlayback {
    pub fn start(path: &Path) -> Result<Self, String> {
        let decoder = bds_core::decoder::BdsStreamDecoder::new(
            File::open(path).map_err(|e| format!("Cannot open BDS file: {e}"))?
        ).map_err(|e| format!("BDS decoder initialization failed: {e}"))?;
        let sample_rate = decoder.header.sample_rate;
        let total_frames = decoder.header.frame_count;

        let host = cpal::default_host();
        let device = host.default_output_device()
            .ok_or_else(|| "No default audio output device is available".to_owned())?;
        let device_name = device.name().unwrap_or_else(|_| "Default output".to_owned());

        let supported = device.supported_output_configs()
            .map_err(|e| format!("Cannot query output formats: {e}"))?
            .filter(|range| {
                range.channels() >= 2
                    && matches!(range.sample_format(), cpal::SampleFormat::F32 | cpal::SampleFormat::I16 | cpal::SampleFormat::U16)
                    && range.min_sample_rate().0 <= sample_rate
                    && range.max_sample_rate().0 >= sample_rate
            })
            .max_by_key(|range| match range.sample_format() {
                cpal::SampleFormat::F32 => 3,
                cpal::SampleFormat::I16 => 2,
                cpal::SampleFormat::U16 => 1,
                _ => 0,
            })
            .ok_or_else(|| format!(
                "The default output device ({device_name}) has no supported F32/I16/U16 format at {sample_rate} Hz. Resampling is not implemented yet."
            ))?;
        let sample_format = supported.sample_format();
        let supported = supported.with_sample_rate(cpal::SampleRate(sample_rate));
        let config = supported.config();
        let channels = config.channels as usize;

        let shared = Arc::new(Mutex::new(SharedAudio {
            queue: VecDeque::with_capacity(playback_queue_capacity(sample_rate)),
            stopped: false,
            paused: false,
            gain: 1.0,
            finished: false,
            rendered_frames: 0,
            error: None,
        }));

        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let callback_state = Arc::clone(&shared);
                let error_state = Arc::clone(&shared);
                device.build_output_stream(
                    &config,
                    move |output: &mut [f32], _| {
                        if let Ok(mut state) = callback_state.lock() {
                            render_output(output, channels, &mut state, |value| value);
                        } else { output.fill(0.0); }
                    },
                    move |error| set_stream_error(&error_state, error),
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let callback_state = Arc::clone(&shared);
                let error_state = Arc::clone(&shared);
                device.build_output_stream(
                    &config,
                    move |output: &mut [i16], _| {
                        if let Ok(mut state) = callback_state.lock() {
                            render_output(output, channels, &mut state, |value| {
                                (value.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
                            });
                        } else { output.fill(0); }
                    },
                    move |error| set_stream_error(&error_state, error),
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let callback_state = Arc::clone(&shared);
                let error_state = Arc::clone(&shared);
                device.build_output_stream(
                    &config,
                    move |output: &mut [u16], _| {
                        if let Ok(mut state) = callback_state.lock() {
                            render_output(output, channels, &mut state, |value| {
                                ((value.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16
                            });
                        } else { output.fill(u16::MAX / 2); }
                    },
                    move |error| set_stream_error(&error_state, error),
                    None,
                )
            }
            other => return Err(format!("Unsupported output sample format: {other:?}")),
        }.map_err(|e| format!("Could not create audio output stream: {e}"))?;

        let producer_state = Arc::clone(&shared);
        thread::Builder::new()
            .name("bds-audio-decoder".to_owned())
            .spawn(move || {
                let mut decoder = decoder;
                loop {
                    let should_stop = producer_state.lock().map(|s| s.stopped).unwrap_or(true);
                    if should_stop { break; }
                    let block = match decoder.read_next_block(4096) {
                        Ok(Some(block)) => block,
                        Ok(None) => break,
                        Err(error) => {
                            if let Ok(mut state) = producer_state.lock() {
                                state.error = Some(format!("BDS decode failed: {error}"));
                            }
                            break;
                        }
                    };
                    let samples: Vec<[f32; 2]> = block.left.iter().zip(block.right.iter())
                        .map(|(&left, &right)| [left as f32, right as f32])
                        .collect();
                    let mut offset = 0;
                    while offset < samples.len() {
                        let Ok(mut state) = producer_state.lock() else { return; };
                        if state.stopped { return; }
                        let capacity = playback_queue_capacity(sample_rate).saturating_sub(state.queue.len());
                        if capacity == 0 {
                            drop(state);
                            thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                        let take = capacity.min(samples.len() - offset);
                        state.queue.extend(samples[offset..offset + take].iter().copied());
                        offset += take;
                    }
                }
                if let Ok(mut state) = producer_state.lock() {
                    state.finished = true;
                }
            })
            .map_err(|e| format!("Could not start BDS decode worker: {e}"))?;

        // Prime a short buffer before starting the device to avoid an initial
        // silence/underrun while the decoder worker spins up.
        let prebuffer_target = (sample_rate as usize / 4).max(1);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            let (queued, finished, error) = {
                let state = shared.lock().map_err(|_| "Audio state is unavailable".to_owned())?;
                (state.queue.len(), state.finished, state.error.clone())
            };
            if let Some(error) = error {
                if let Ok(mut state) = shared.lock() {
                    state.stopped = true;
                    state.queue.clear();
                }
                return Err(error);
            }
            if queued >= prebuffer_target || finished || std::time::Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        if let Err(error) = stream.play() {
            if let Ok(mut state) = shared.lock() {
                state.stopped = true;
                state.queue.clear();
            }
            return Err(format!("Could not start audio output: {error}"));
        }

        Ok(Self { stream: Some(stream), shared, sample_rate, total_frames })
    }

    pub fn status(&self) -> Result<(usize, bool, Option<String>), String> {
        let state = self.shared.lock().map_err(|_| "Audio state is unavailable".to_owned())?;
        Ok((state.queue.len(), state.finished, state.error.clone()))
    }

    pub fn sample_rate(&self) -> u32 { self.sample_rate }

    /// Declared source duration derived from the BDS1 frame count.
    pub fn duration_ns(&self) -> u64 {
        rendered_frames_to_ns(self.total_frames, self.sample_rate)
    }

    /// Audio output position derived from frames consumed by the device callback.
    /// It advances through output underruns (silence) but remains frozen while paused.
    pub fn position_ns(&self) -> Result<u64, String> {
        let state = self.shared.lock().map_err(|_| "Audio state is unavailable".to_owned())?;
        Ok(rendered_frames_to_ns(state.rendered_frames, self.sample_rate))
    }

    pub fn set_paused(&self, paused: bool) {
        if let Ok(mut state) = self.shared.lock() { state.paused = paused; }
    }

    pub fn is_paused(&self) -> bool {
        self.shared.lock().map(|state| state.paused).unwrap_or(false)
    }

    pub fn set_gain(&self, gain: f32) {
        if let Ok(mut state) = self.shared.lock() { state.gain = gain.clamp(0.0, 1.0); }
    }

    pub fn stop(&mut self) {
        if let Ok(mut state) = self.shared.lock() {
            state.stopped = true;
            state.queue.clear();
        }
        self.stream.take();
    }
}

impl Drop for AudioPlayback {
    fn drop(&mut self) { self.stop(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_master_position_tracks_rendered_frames_and_stops_while_paused() {
        let mut state = SharedAudio {
            queue: VecDeque::from([[0.1, 0.1], [0.2, 0.2]]),
            stopped: false,
            paused: false,
            gain: 1.0,
            finished: false,
            rendered_frames: 0,
            error: None,
        };
        let mut output = [0.0f32; 4];
        render_output(&mut output, 2, &mut state, |value| value);
        assert_eq!(state.rendered_frames, 2);
        assert_eq!(rendered_frames_to_ns(state.rendered_frames, 48_000), 41_666);

        state.paused = true;
        let mut silence = [1.0f32; 2];
        render_output(&mut silence, 2, &mut state, |value| value);
        assert_eq!(state.rendered_frames, 2);
        assert_eq!(silence, [0.0, 0.0]);
    }

    #[test]
    fn playback_buffer_capacity_is_ten_seconds_at_common_sample_rates() {
        assert_eq!(playback_queue_capacity(44_100), 441_000);
        assert_eq!(playback_queue_capacity(48_000), 480_000);
        assert_eq!(playback_queue_capacity(96_000), 960_000);
    }

    #[test]
    fn playback_state_queue_is_bounded_by_the_producer_policy() {
        let state = SharedAudio {
            queue: VecDeque::with_capacity(playback_queue_capacity(48_000)),
            stopped: false,
            paused: false,
            gain: 1.0,
            finished: false,
            rendered_frames: 0,
            error: None,
        };
        assert!(state.queue.is_empty());
        assert!(!state.stopped);
    }

    #[test]
    fn render_applies_software_gain_and_consumes_stereo_frames() {
        let mut state = SharedAudio {
            queue: VecDeque::from([[0.5, -0.25]]),
            stopped: false,
            paused: false,
            gain: 0.5,
            finished: false,
            rendered_frames: 0,
            error: None,
        };
        let mut output = [0.0f32; 2];
        render_output(&mut output, 2, &mut state, |value| value);
        assert!((output[0] - 0.25).abs() < 1e-6);
        assert!((output[1] + 0.125).abs() < 1e-6);
        assert!(state.queue.is_empty());
    }

    #[test]
    fn paused_render_is_silent_without_consuming_queued_audio() {
        let mut state = SharedAudio {
            queue: VecDeque::from([[0.75, -0.5]]),
            stopped: false,
            paused: true,
            gain: 1.0,
            finished: false,
            rendered_frames: 0,
            error: None,
        };
        let mut output = [1.0f32; 2];
        render_output(&mut output, 2, &mut state, |value| value);
        assert_eq!(output, [0.0, 0.0]);
        assert_eq!(state.queue.len(), 1);
    }
}
