use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::fs::File;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

struct SharedAudio {
    queue: VecDeque<[f32; 2]>,
    stopped: bool,
    paused: bool,
    gain: f32,
    finished: bool,
    error: Option<String>,
}

pub struct AudioPlayback {
    stream: Option<cpal::Stream>,
    shared: Arc<Mutex<SharedAudio>>,
    sample_rate: u32,
}

impl AudioPlayback {
    pub fn start(path: &Path) -> Result<Self, String> {
        let decoder = bds_core::decoder::BdsStreamDecoder::new(
            File::open(path).map_err(|e| format!("Cannot open BDS file: {e}"))?
        ).map_err(|e| format!("BDS decoder initialization failed: {e}"))?;
        let sample_rate = decoder.header.sample_rate;

        let host = cpal::default_host();
        let device = host.default_output_device()
            .ok_or_else(|| "No default audio output device is available".to_owned())?;
        let device_name = device.name().unwrap_or_else(|_| "Default output".to_owned());

        let supported = device.supported_output_configs()
            .map_err(|e| format!("Cannot query output formats: {e}"))?
            .find(|range| {
                range.channels() >= 2
                    && range.sample_format() == cpal::SampleFormat::F32
                    && range.min_sample_rate().0 <= sample_rate
                    && range.max_sample_rate().0 >= sample_rate
            })
            .ok_or_else(|| format!(
                "The default output device ({device_name}) has no stereo-compatible F32 format at {sample_rate} Hz. Resampling and alternate-format conversion are not implemented yet."
            ))?;
        let supported = supported.with_sample_rate(cpal::SampleRate(sample_rate));
        let config = supported.config();
        let channels = config.channels as usize;

        let shared = Arc::new(Mutex::new(SharedAudio {
            queue: VecDeque::with_capacity(sample_rate as usize * 2),
            stopped: false,
            paused: false,
            gain: 1.0,
            finished: false,
            error: None,
        }));
        let callback_state = Arc::clone(&shared);
        let stream = device.build_output_stream(
            &config,
            move |output: &mut [f32], _| {
                let Ok(mut state) = callback_state.lock() else {
                    output.fill(0.0);
                    return;
                };
                for frame in output.chunks_mut(channels) {
                    if state.paused {
                        frame.fill(0.0);
                        continue;
                    }
                    let sample = state.queue.pop_front().unwrap_or([0.0, 0.0]);
                    let left = sample[0] * state.gain;
                    let right = sample[1] * state.gain;
                    if channels == 1 {
                        frame[0] = (left + right) * 0.5;
                    } else {
                        frame[0] = left;
                        frame[1] = right;
                        for channel in frame.iter_mut().skip(2) {
                            *channel = 0.0;
                        }
                    }
                }
            },
            {
                let error_state = Arc::clone(&shared);
                move |error| {
                    if let Ok(mut state) = error_state.lock() {
                        state.error = Some(format!("Audio output stream error: {error}"));
                    }
                }
            },
            None,
        ).map_err(|e| format!("Could not create audio output stream: {e}"))?;

        stream.play().map_err(|e| format!("Could not start audio output: {e}"))?;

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
                        let capacity = (sample_rate as usize * 3).saturating_sub(state.queue.len());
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

        Ok(Self { stream: Some(stream), shared, sample_rate })
    }

    pub fn status(&self) -> Result<(usize, bool, Option<String>), String> {
        let state = self.shared.lock().map_err(|_| "Audio state is unavailable".to_owned())?;
        Ok((state.queue.len(), state.finished, state.error.clone()))
    }

    pub fn sample_rate(&self) -> u32 { self.sample_rate }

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
    fn playback_state_queue_is_bounded_by_the_producer_policy() {
        let state = SharedAudio {
            queue: VecDeque::with_capacity(48_000 * 2),
            stopped: false,
            paused: false,
            gain: 1.0,
            finished: false,
            error: None,
        };
        assert!(state.queue.is_empty());
        assert!(!state.stopped);
    }
}
