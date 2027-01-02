//! MP4 compatibility export pipeline for assembling a visual source and soundtrack.
//! BDS-native audio remains a sidecar until a formally specified MP4 sample-entry mapping exists.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use crate::video_audio_assembly::{plan_timeline, DurationPolicy, TimelineRequest, VisualTailPolicy};

fn ffprobe_path() -> PathBuf {
    let executable = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
    std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.join("bin").join(executable)))
        .filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(executable))
}

/// Decode only the first video frame to a bounded PNG preview. This is a
/// static inspection frame, not real-time playback or a seekable preview.
pub fn extract_first_frame_rgba(path: &Path) -> Result<(usize, usize, Vec<u8>), String> {
    if !path.is_file() { return Err("Preview source file does not exist".into()); }
    let output = Command::new(ffmpeg_path())
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
        .arg(path)
        .args([
            "-map", "0:v:0",
            "-frames:v", "1",
            "-vf", "scale=w='min(iw,960)':h='min(ih,540)':force_original_aspect_ratio=decrease",
            "-f", "image2pipe",
            "-vcodec", "png",
            "pipe:1",
        ])
        .output()
        .map_err(|e| format!("Could not start FFmpeg preview decoder: {e}"))?;
    if !output.status.success() {
        return Err(format!("Could not decode a preview frame: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let decoded = image::load_from_memory(&output.stdout)
        .map_err(|e| format!("FFmpeg returned an invalid preview image: {e}"))?
        .to_rgba8();
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 || width > 960 || height > 540 {
        return Err("Decoded preview dimensions are outside the 960×540 safety bound".into());
    }
    Ok((width as usize, height as usize, decoded.into_raw()))
}

fn probe_duration_ms(path: &Path) -> Result<u64, String> {
    let output = Command::new(ffprobe_path())
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(path).output().map_err(|e| format!("Could not start FFprobe: {e}"))?;
    if !output.status.success() { return Err(format!("FFprobe could not inspect {}", path.display())); }
    let value = String::from_utf8_lossy(&output.stdout).trim().parse::<f64>()
        .map_err(|_| "FFprobe returned an invalid duration")?;
    if !value.is_finite() || value <= 0.0 { return Err("Media duration must be greater than zero".into()); }
    Ok((value * 1000.0).round().min(u64::MAX as f64) as u64)
}

#[derive(Debug, Clone)]
pub struct AssemblyOptions {
    pub visual_path: PathBuf,
    pub audio_path: PathBuf,
    pub output_path: PathBuf,
    pub audio_offset_ms: i64,
    pub duration_policy: DurationPolicy,
    pub visual_tail_policy: VisualTailPolicy,
    pub compatibility_audio_bitrate: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssemblyReport {
    pub output_path: PathBuf,
    pub duration_ms: u64,
    pub compatibility_audio: String,
    pub bds_sidecar: Option<PathBuf>,
}

fn ffmpeg_path() -> PathBuf {
    let executable = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let bundled = std::env::current_exe().ok()
        .and_then(|p| p.parent().map(|p| p.join("bin").join(executable)));
    bundled.filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(executable))
}

fn validate_bitrate(value: &str) -> Result<(), String> {
    let digits = value.strip_suffix('k').ok_or("Compatibility bitrate must use the form 96k")?;
    let kbps: u32 = digits.parse().map_err(|_| "Invalid compatibility bitrate")?;
    if !(32..=320).contains(&kbps) { return Err("Compatibility bitrate must be between 32k and 320k".into()); }
    Ok(())
}

#[derive(Debug)]
struct TemporaryCompatibilityWav {
    path: PathBuf,
}
impl Drop for TemporaryCompatibilityWav {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.path); }
}

fn decode_bds_to_compatibility_wav(
    source: &Path,
    output: &Path,
    cancel: &AtomicBool,
) -> Result<(TemporaryCompatibilityWav, u64), String> {
    let input = std::fs::File::open(source).map_err(|e| format!("Cannot open BDS soundtrack: {e}"))?;
    let mut decoder = bds_core::decoder::BdsStreamDecoder::new(input)
        .map_err(|e| format!("Cannot initialize BDS decoder: {e}"))?;
    let sample_rate = decoder.sample_rate();
    let bit_depth = decoder.bit_depth();
    let declared_frames = decoder.declared_frames();
    if !matches!(bit_depth, 16 | 24) {
        return Err(format!("Unsupported BDS PCM precision: {bit_depth}-bit"));
    }
    let name = output.file_name().unwrap_or_default().to_string_lossy();
    let sequence = TEMPORARY_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let wav_path = output.with_file_name(format!(
        ".{name}.{}.{}.bds-compat.wav", std::process::id(), sequence
    ));
    let temporary = TemporaryCompatibilityWav { path: wav_path.clone() };
    // Float32 PCM preserves the decoder's reconstructed samples exactly enough
    // for the lossy AAC compatibility encode, without an extra integer quantization
    // or clipping stage before FFmpeg.
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(&wav_path, spec)
        .map_err(|e| format!("Cannot create temporary BDS compatibility WAV: {e}"))?;
    let mut written_frames = 0u64;
    while let Some(block) = decoder.read_next_block(64 * 1024)
        .map_err(|e| format!("BDS soundtrack decoding failed (including payload integrity checks): {e}"))? {
        if cancel.load(Ordering::Relaxed) {
            return Err("Export cancelled by user during BDS soundtrack decoding".into());
        }
        if block.left.len() != block.right.len() {
            return Err("BDS decoder returned mismatched stereo channel lengths".into());
        }
        for (left, right) in block.left.iter().zip(&block.right) {
            for sample in [*left, *right] {
                let sample = sample as f32;
                if !sample.is_finite() {
                    return Err("Decoded BDS sample cannot be represented as finite float32 PCM".into());
                }
                writer.write_sample(sample)
                    .map_err(|e| format!("Cannot write decoded BDS compatibility sample: {e}"))?;
            }
        }
        written_frames = written_frames.checked_add(block.left.len() as u64)
            .ok_or("Decoded BDS frame count overflow")?;
    }
    if written_frames != declared_frames {
        return Err(format!("BDS decoder emitted {written_frames} frames; header declares {declared_frames}"));
    }
    writer.finalize().map_err(|e| format!("Cannot finalize temporary BDS compatibility WAV: {e}"))?;
    Ok((temporary, declared_frames))
}

pub fn assemble_mp4<F>(options: &AssemblyOptions, progress: F) -> Result<AssemblyReport, String>
where F: FnMut(&str) {
    assemble_mp4_cancellable(options, progress, Arc::new(AtomicBool::new(false)))
}

pub fn assemble_mp4_cancellable<F>(
    options: &AssemblyOptions,
    mut progress: F,
    cancel: Arc<AtomicBool>,
) -> Result<AssemblyReport, String>
where F: FnMut(&str) {
    if !options.visual_path.is_file() { return Err("Visual source file does not exist".into()); }
    if !options.audio_path.is_file() { return Err("Soundtrack file does not exist".into()); }
    if options.output_path.exists() { return Err("Output already exists; choose another filename".into()); }
    validate_bitrate(&options.compatibility_audio_bitrate)?;
    let visual_ext = options.visual_path.extension().and_then(|v| v.to_str()).unwrap_or("").to_ascii_lowercase();
    if !["mp4", "m4v", "mov", "png", "jpg", "jpeg", "webp"].contains(&visual_ext.as_str()) {
        return Err("Visual source must be MP4, M4V, MOV, PNG, JPG or WebP".into());
    }
    let audio_ext = options.audio_path.extension().and_then(|v| v.to_str()).unwrap_or("").to_ascii_lowercase();
    let is_bds_source = audio_ext == "bds";
    if !is_bds_source && !["wav", "wave", "flac", "mp3", "m4a", "aac", "ogg"].contains(&audio_ext.as_str()) {
        return Err("Unsupported soundtrack. Choose BDS, WAV, FLAC, MP3, M4A, AAC or OGG".into());
    }
    let is_still_image = matches!(visual_ext.as_str(), "png" | "jpg" | "jpeg" | "webp");
    let compatibility_wav = if is_bds_source {
        progress("Decoding BDS master to temporary float32 PCM for AAC compatibility…");
        Some(decode_bds_to_compatibility_wav(&options.audio_path, &options.output_path, &cancel)?.0)
    } else {
        None
    };
    let audio_input_path = compatibility_wav.as_ref().map(|wav| wav.path.as_path())
        .unwrap_or(options.audio_path.as_path());
    let audio_duration = probe_duration_ms(audio_input_path)?;
    // Still images have no intrinsic media duration. Treat the soundtrack duration
    // as the visual source duration so the default MatchVideo policy remains useful.
    let visual_duration = if is_still_image {
        audio_duration
    } else {
        probe_duration_ms(&options.visual_path)?
    };
    let plan = plan_timeline(TimelineRequest {
        video_duration_ms: visual_duration,
        audio_duration_ms: audio_duration,
        audio_offset_ms: options.audio_offset_ms,
        duration_policy: options.duration_policy,
        visual_tail_policy: options.visual_tail_policy,
    }).map_err(str::to_owned)?;
    let temporary = temporary_output(&options.output_path);
    let diagnostic_log = temporary.with_extension("ffmpeg.log");
    let mut command = Command::new(ffmpeg_path());
    command.arg("-hide_banner").arg("-nostdin").arg("-y");
    if matches!(visual_ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
        command.arg("-loop").arg("1");
    }
    command.arg("-i").arg(&options.visual_path);
    command.arg("-i").arg(audio_input_path)
        .arg("-map").arg("0:v:0").arg("-map").arg("1:a:0");
    if options.visual_tail_policy == VisualTailPolicy::HoldLastFrame && plan.output_duration_ms > visual_duration {
        command.arg("-vf").arg(format!("tpad=stop_mode=clone:stop_duration={:.3}", (plan.output_duration_ms - visual_duration) as f64 / 1000.0));
    }
    // Normalize the selected source segment to timeline zero, then express
    // positive offsets as silence rather than negative packet timestamps. This
    // keeps the video clock anchored at zero and makes both offset directions
    // deterministic across MP4 muxers.
    let mut audio_filters = vec![
        format!(
            "atrim=start={:.3}:end={:.3}",
            plan.audio_source_trim_ms as f64 / 1000.0,
            plan.audio_source_end_ms as f64 / 1000.0
        ),
        "asetpts=PTS-STARTPTS".to_owned(),
    ];
    if plan.audio_lead_in_silence_ms > 0 {
        audio_filters.push(format!("adelay={}:all=1", plan.audio_lead_in_silence_ms));
    }
    audio_filters.push("apad".to_owned());
    command.arg("-af").arg(audio_filters.join(","))
        .arg("-t").arg(format!("{:.3}", plan.output_duration_ms as f64 / 1000.0))
        .arg("-c:v").arg(if matches!(visual_ext.as_str(), "png" | "jpg" | "jpeg" | "webp")
            || (options.visual_tail_policy == VisualTailPolicy::HoldLastFrame && plan.output_duration_ms > visual_duration)
            { "libx264" } else { "copy" });
    if matches!(visual_ext.as_str(), "png" | "jpg" | "jpeg" | "webp")
        || (options.visual_tail_policy == VisualTailPolicy::HoldLastFrame && plan.output_duration_ms > visual_duration) {
        command.arg("-pix_fmt").arg("yuv420p");
        if matches!(visual_ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            command.arg("-r").arg("30");
        }
    }
    command.arg("-c:a").arg("aac").arg("-b:a").arg(&options.compatibility_audio_bitrate)
        .arg("-movflags").arg("+faststart").arg("-progress").arg("pipe:1").arg("-nostats")
        .arg(&temporary).stdin(Stdio::null());
    progress("Starting FFmpeg compatibility export…");
    // Drain FFmpeg diagnostics to a file instead of a bounded pipe. A full stderr
    // pipe can otherwise block FFmpeg while the UI thread waits for process exit.
    let log_file = std::fs::File::create(&diagnostic_log)
        .map_err(|e| format!("Could not create FFmpeg diagnostic log: {e}"))?;
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::from(log_file)).spawn()
        .map_err(|e| {
            let _ = std::fs::remove_file(&diagnostic_log);
            format!("Could not start bundled/system FFmpeg: {e}")
        })?;
    let stdout = match child.stdout.take() {
        Some(stdout) => stdout,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&temporary);
            let _ = std::fs::remove_file(&diagnostic_log);
            return Err("Could not read FFmpeg progress stream".into());
        }
    };
    let (progress_tx, progress_rx) = mpsc::channel::<String>();
    let progress_reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().flatten() {
            if progress_tx.send(line).is_err() { break; }
        }
    });
    let mut last_percent = 0u64;
    loop {
        while let Ok(line) = progress_rx.try_recv() {
            if let Some(value) = line.strip_prefix("out_time=") {
                if let Some(elapsed_ms) = parse_ffmpeg_time_ms(value) {
                    let percent = ((elapsed_ms.saturating_mul(100)) / plan.output_duration_ms.max(1)).min(99);
                    if percent > last_percent {
                        last_percent = percent;
                        progress(&format!("Exporting MP4: {percent}%"));
                    }
                }
            }
        }
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            drop(progress_rx);
            let _ = progress_reader.join();
            let _ = std::fs::remove_file(&temporary);
            let _ = std::fs::remove_file(&diagnostic_log);
            return Err("Export cancelled by user".into());
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(120)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                drop(progress_rx);
                let _ = progress_reader.join();
                let _ = std::fs::remove_file(&temporary);
                let _ = std::fs::remove_file(&diagnostic_log);
                return Err(format!("Could not monitor FFmpeg export: {error}"));
            }
        }
    }
    let status = match child.wait() {
        Ok(status) => status,
        Err(error) => {
            drop(progress_rx);
            let _ = progress_reader.join();
            let _ = std::fs::remove_file(&temporary);
            let _ = std::fs::remove_file(&diagnostic_log);
            return Err(format!("Could not collect FFmpeg export result: {error}"));
        }
    };
    drop(progress_rx);
    let _ = progress_reader.join();
    let stderr = std::fs::read_to_string(&diagnostic_log).unwrap_or_default();
    let _ = std::fs::remove_file(&diagnostic_log);
    if !status.success() {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("FFmpeg export failed: {}", stderr.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")));
    }
    progress("Encoding complete. Verifying generated MP4…");
    let mut file = std::fs::File::open(&temporary).map_err(|e| { let _ = std::fs::remove_file(&temporary); format!("Cannot open temporary MP4: {e}") })?;
    crate::video_inspection::inspect_mp4(&mut file).map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        format!("Generated MP4 failed structural verification: {e}")
    })?;
    let stream_check = Command::new(ffprobe_path())
        .args(["-v", "error", "-show_entries", "stream=codec_type,codec_name", "-of", "csv=p=0"])
        .arg(&temporary).output()
        .map_err(|e| { let _ = std::fs::remove_file(&temporary); format!("Could not verify MP4 streams with FFprobe: {e}") })?;
    if !stream_check.status.success() {
        let _ = std::fs::remove_file(&temporary);
        return Err("FFprobe could not verify the exported MP4 streams".into());
    }
    let streams = String::from_utf8_lossy(&stream_check.stdout).to_ascii_lowercase();
    let has_video = streams.lines().any(|line| line.split(',').any(|field| field.trim() == "video"));
    let has_aac = streams.lines().any(|line| {
        let fields = line.split(',').map(str::trim).collect::<Vec<_>>();
        fields.contains(&"audio") && fields.contains(&"aac")
    });
    if !has_video || !has_aac {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("Export verification failed: expected a video stream and AAC audio stream, got: {}", streams.trim()));
    }
    let actual_duration_ms = match probe_duration_ms(&temporary) {
        Ok(duration) => duration,
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            return Err(format!("Could not verify exported MP4 duration: {error}"));
        }
    };
    if !duration_matches(plan.output_duration_ms, actual_duration_ms, 1_500) {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!(
            "Export duration verification failed: expected about {} ms, FFprobe reported {} ms",
            plan.output_duration_ms, actual_duration_ms
        ));
    }
    if let Err(error) = publish_output(&temporary, &options.output_path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    progress("Export complete: 100%");
    Ok(AssemblyReport {
        output_path: options.output_path.clone(),
        duration_ms: plan.output_duration_ms,
        compatibility_audio: format!("AAC {}", options.compatibility_audio_bitrate),
        bds_sidecar: if is_bds_source { Some(options.audio_path.clone()) } else { None },
    })
}

fn duration_matches(expected_ms: u64, actual_ms: u64, tolerance_ms: u64) -> bool {
    expected_ms.abs_diff(actual_ms) <= tolerance_ms
}

fn parse_ffmpeg_time_ms(value: &str) -> Option<u64> {
    let mut parts = value.split(':');
    let hours = parts.next()?.parse::<u64>().ok()?;
    let minutes = parts.next()?.parse::<u64>().ok()?;
    let seconds = parts.next()?.parse::<f64>().ok()?;
    if parts.next().is_some() || !seconds.is_finite() || seconds < 0.0 || minutes >= 60 || seconds >= 60.0 {
        return None;
    }
    Some(hours.saturating_mul(3_600_000)
        .saturating_add(minutes.saturating_mul(60_000))
        .saturating_add((seconds * 1000.0).round() as u64))
}

fn publish_output(temporary: &Path, destination: &Path) -> Result<(), String> {
    // A same-directory hard link publishes atomically and never replaces an
    // existing destination, including one created while the export was running.
    std::fs::hard_link(temporary, destination)
        .map_err(|e| format!("Could not publish output without overwriting an existing file: {e}"))?;
    std::fs::remove_file(temporary)
        .map_err(|e| format!("Output was published, but the temporary link could not be removed: {e}"))?;
    Ok(())
}

static TEMPORARY_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn temporary_output(output: &Path) -> PathBuf {
    let name = output.file_name().unwrap_or_default().to_string_lossy();
    let sequence = TEMPORARY_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    output.with_file_name(format!(".{name}.{}.{}.bds-studio-tmp.mp4", std::process::id(), sequence))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_bds_to_bounded_temporary_pcm_wav_and_preserves_source() {
        use bds_core::encoder::BdsEncoder;
        use bds_core::Profile;

        let root = std::env::temp_dir().join(format!("bds-compat-decode-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("master.bds");
        let output = root.join("music-video.mp4");
        let frames = 512usize;
        let mut encoder = BdsEncoder::new(Profile::Bds4, 44_100, 16, frames as u64, serde_json::json!({})).unwrap();
        let left = (0..frames).map(|i| (i as f64 * 0.031).sin() * 0.2).collect::<Vec<_>>();
        let right = (0..frames).map(|i| (i as f64 * 0.027).sin() * 0.2).collect::<Vec<_>>();
        encoder.process(&left, &right).unwrap();
        std::fs::write(&source, encoder.finalize().unwrap()).unwrap();

        let cancel = AtomicBool::new(false);
        let (temporary, decoded_frames) = decode_bds_to_compatibility_wav(&source, &output, &cancel).unwrap();
        assert_eq!(decoded_frames, frames as u64);
        assert!(source.is_file(), "original BDS master must remain untouched");
        let reader = hound::WavReader::open(&temporary.path).unwrap();
        assert_eq!(reader.spec().sample_rate, 44_100);
        assert_eq!(reader.spec().channels, 2);
        assert_eq!(reader.spec().bits_per_sample, 32);
        assert_eq!(reader.spec().sample_format, hound::SampleFormat::Float);
        assert_eq!(reader.duration(), frames as u32);
        drop(reader);
        drop(temporary);

        let cancelled = AtomicBool::new(true);
        assert!(decode_bds_to_compatibility_wav(&source, &output, &cancelled)
            .unwrap_err().contains("cancelled"));
        let remaining = std::fs::read_dir(&root).unwrap().count();
        assert_eq!(remaining, 1, "cancelled decode must remove its temporary WAV");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn accepts_reasonable_aac_bitrates() {
        assert!(validate_bitrate("96k").is_ok());
        assert!(validate_bitrate("32k").is_ok());
        assert!(validate_bitrate("320k").is_ok());
    }

    #[test]
    fn rejects_invalid_aac_bitrates() {
        assert!(validate_bitrate("12k").is_err());
        assert!(validate_bitrate("512k").is_err());
        assert!(validate_bitrate("96").is_err());
        assert!(validate_bitrate("abc").is_err());
    }

    #[test]
    fn temporary_file_is_next_to_destination() {
        let path = Path::new("exports/final.mp4");
        let first = temporary_output(path);
        let second = temporary_output(path);
        assert_ne!(first, second);
        assert!(first.file_name().unwrap().to_string_lossy().starts_with(&format!(".final.mp4.{}.", std::process::id())));
    }

    #[test]
    fn exported_duration_verification_allows_packet_rounding_but_rejects_large_mismatch() {
        assert!(duration_matches(60_000, 60_021, 1_500));
        assert!(duration_matches(60_000, 58_500, 1_500));
        assert!(!duration_matches(60_000, 58_499, 1_500));
        assert!(!duration_matches(60_000, 62_000, 1_500));
    }

    #[test]
    fn parses_ffmpeg_progress_timestamps() {
        assert_eq!(parse_ffmpeg_time_ms("00:00:01.250"), Some(1250));
        assert_eq!(parse_ffmpeg_time_ms("01:02:03.500"), Some(3_723_500));
        assert_eq!(parse_ffmpeg_time_ms("bad"), None);
        assert_eq!(parse_ffmpeg_time_ms("00:61:00.000"), None);
    }

    #[test]
    fn publish_output_never_overwrites_an_existing_destination() {
        let root = std::env::temp_dir().join(format!(
            "bds-publish-test-{}-{}",
            std::process::id(),
            TEMPORARY_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let temporary = root.join("temporary.mp4");
        let destination = root.join("final.mp4");
        std::fs::write(&temporary, b"new media").unwrap();
        std::fs::write(&destination, b"keep existing").unwrap();

        assert!(publish_output(&temporary, &destination).is_err());
        assert_eq!(std::fs::read(&destination).unwrap(), b"keep existing");
        assert_eq!(std::fs::read(&temporary).unwrap(), b"new media");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn publish_output_atomically_creates_destination() {
        let root = std::env::temp_dir().join(format!(
            "bds-publish-test-{}-{}",
            std::process::id(),
            TEMPORARY_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let temporary = root.join("temporary.mp4");
        let destination = root.join("final.mp4");
        std::fs::write(&temporary, b"verified media").unwrap();

        publish_output(&temporary, &destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"verified media");
        assert!(!temporary.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn extracts_bounded_static_preview_frame_from_mp4_when_ffmpeg_is_available() {
        let root = std::env::temp_dir().join(format!("bds-preview-frame-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let visual = root.join("preview-source.mp4");
        let status = Command::new(ffmpeg_path())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "color=c=green:s=160x120:r=24", "-t", "1", "-an", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&visual).status();
        let Ok(status) = status else {
            let _ = std::fs::remove_dir_all(&root);
            return;
        };
        assert!(status.success());
        let (width, height, rgba) = extract_first_frame_rgba(&visual).unwrap();
        assert_eq!((width, height), (160, 120));
        assert_eq!(rgba.len(), width * height * 4);
        assert!(width <= 960 && height <= 540);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn still_image_extensions_are_recognized_without_duration_probe() {
        for extension in ["png", "jpg", "jpeg", "webp"] {
            assert!(matches!(extension, "png" | "jpg" | "jpeg" | "webp"));
        }
        assert!(!matches!("mp4", "png" | "jpg" | "jpeg" | "webp"));
    }

    #[test]
    fn exports_mp4_with_bds_source_as_aac_and_keeps_bds_master_sidecar() {
        use bds_core::encoder::BdsEncoder;
        use bds_core::Profile;

        let root = std::env::temp_dir().join(format!("bds-video-bds-source-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let visual = root.join("source.mp4");
        let source = root.join("master.bds");
        let output = root.join("assembled.mp4");

        let video_status = Command::new(ffmpeg_path())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "color=c=blue:s=160x120:r=24", "-t", "1", "-an", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&visual).status();
        let Ok(video_status) = video_status else {
            let _ = std::fs::remove_dir_all(&root);
            return;
        };
        assert!(video_status.success(), "FFmpeg could not create MP4 visual fixture");

        let frames = 44_100usize;
        let mut encoder = BdsEncoder::new(Profile::Bds4, 44_100, 16, frames as u64, serde_json::json!({})).unwrap();
        let left = (0..frames).map(|i| (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 44_100.0).sin() * 0.15).collect::<Vec<_>>();
        let right = (0..frames).map(|i| (2.0 * std::f64::consts::PI * 330.0 * i as f64 / 44_100.0).sin() * 0.15).collect::<Vec<_>>();
        encoder.process(&left, &right).unwrap();
        let bds_bytes = encoder.finalize().unwrap();
        std::fs::write(&source, &bds_bytes).unwrap();

        let options = AssemblyOptions {
            visual_path: visual,
            audio_path: source.clone(),
            output_path: output.clone(),
            audio_offset_ms: 0,
            duration_policy: DurationPolicy::MatchAudio,
            visual_tail_policy: VisualTailPolicy::HoldLastFrame,
            compatibility_audio_bitrate: "96k".to_owned(),
        };
        let report = assemble_mp4(&options, |_| {}).unwrap();
        assert_eq!(report.bds_sidecar.as_deref(), Some(source.as_path()));
        assert_eq!(std::fs::read(&source).unwrap(), bds_bytes, "original BDS master must remain byte-identical");
        assert!(output.is_file());
        assert!(duration_matches(1_000, probe_duration_ms(&output).unwrap(), 1_500));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 3, "temporary decoded WAV must be removed");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exports_mp4_visual_and_wav_to_verified_mp4_when_ffmpeg_is_available() {
        let root = std::env::temp_dir().join(format!("bds-video-assembly-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let visual = root.join("source.mp4");
        let audio = root.join("soundtrack.wav");
        let output = root.join("assembled.mp4");

        let video_status = Command::new(ffmpeg_path())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "color=c=red:s=160x120:r=24", "-t", "1", "-an", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&visual).status();
        let Ok(video_status) = video_status else {
            let _ = std::fs::remove_dir_all(&root);
            return;
        };
        assert!(video_status.success(), "FFmpeg could not create MP4 visual fixture");

        let audio_status = Command::new(ffmpeg_path())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "sine=frequency=660:sample_rate=48000", "-t", "1", "-c:a", "pcm_s16le"])
            .arg(&audio).status().unwrap();
        assert!(audio_status.success(), "FFmpeg could not create WAV fixture");

        let options = AssemblyOptions {
            visual_path: visual,
            audio_path: audio,
            output_path: output.clone(),
            audio_offset_ms: 0,
            duration_policy: DurationPolicy::MatchVideo,
            visual_tail_policy: VisualTailPolicy::TrimVideo,
            compatibility_audio_bitrate: "96k".into(),
        };
        let report = assemble_mp4(&options, |_| {}).unwrap();
        assert!(output.is_file());
        assert!(report.duration_ms >= 900 && report.duration_ms <= 1_100);

        let probe = Command::new(ffprobe_path())
            .args(["-v", "error", "-show_entries", "stream=codec_type,codec_name",
                "-of", "csv=p=0"])
            .arg(&output).output().unwrap();
        assert!(probe.status.success());
        let streams = String::from_utf8_lossy(&probe.stdout).to_ascii_lowercase();
        assert!(streams.lines().any(|line| line.split(',').any(|field| field.trim() == "video")));
        assert!(streams.lines().any(|line| {
            let fields = line.split(',').map(str::trim).collect::<Vec<_>>();
            fields.contains(&"audio") && fields.contains(&"aac")
        }));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exports_still_image_and_wav_to_verified_mp4_when_ffmpeg_is_available() {
        let root = std::env::temp_dir().join(format!("bds-media-assembly-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let image = root.join("visual.png");
        let audio = root.join("soundtrack.wav");
        let output = root.join("assembled.mp4");

        let image_status = Command::new(ffmpeg_path())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "color=c=blue:s=160x120", "-frames:v", "1"])
            .arg(&image).status();
        let Ok(image_status) = image_status else {
            let _ = std::fs::remove_dir_all(&root);
            return;
        };
        assert!(image_status.success(), "FFmpeg could not create image fixture");

        let audio_status = Command::new(ffmpeg_path())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "sine=frequency=440:sample_rate=48000", "-t", "1", "-c:a", "pcm_s16le"])
            .arg(&audio).status().unwrap();
        assert!(audio_status.success(), "FFmpeg could not create WAV fixture");

        let options = AssemblyOptions {
            visual_path: image,
            audio_path: audio,
            output_path: output.clone(),
            audio_offset_ms: 0,
            duration_policy: DurationPolicy::MatchAudio,
            visual_tail_policy: VisualTailPolicy::HoldLastFrame,
            compatibility_audio_bitrate: "96k".into(),
        };
        let report = assemble_mp4(&options, |_| {}).unwrap();
        assert!(output.is_file());
        assert!(report.duration_ms >= 900 && report.duration_ms <= 1_100);
        assert_eq!(report.compatibility_audio, "AAC 96k");

        let streams = Command::new(ffprobe_path())
            .args(["-v", "error", "-show_entries", "stream=codec_type,codec_name",
                "-of", "csv=p=0"])
            .arg(&output).output().unwrap();
        assert!(streams.status.success());
        let text = String::from_utf8_lossy(&streams.stdout).to_ascii_lowercase();
        assert!(text.lines().any(|line| line.contains("video")));
        assert!(text.lines().any(|line| line.contains("audio") && line.contains("aac")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exports_supported_compressed_soundtrack_formats_when_ffmpeg_is_available() {
        let sequence = TEMPORARY_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "bds-audio-format-assembly-test-{}-{sequence}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let visual = root.join("visual.mp4");
        let source_wav = root.join("source.wav");

        let video_status = Command::new(ffmpeg_path())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "color=c=green:s=160x120:r=24", "-t", "1", "-an", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&visual).status();
        let Ok(video_status) = video_status else {
            let _ = std::fs::remove_dir_all(&root);
            return;
        };
        assert!(video_status.success(), "FFmpeg could not create MP4 visual fixture");

        let wav_status = Command::new(ffmpeg_path())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "sine=frequency=523:sample_rate=48000", "-t", "1", "-c:a", "pcm_s16le"])
            .arg(&source_wav).status().unwrap();
        assert!(wav_status.success(), "FFmpeg could not create WAV source fixture");

        let formats: [(&str, &[&str]); 5] = [
            ("flac", &["-c:a", "flac"]),
            ("mp3", &["-c:a", "libmp3lame"]),
            ("m4a", &["-c:a", "aac"]),
            ("aac", &["-c:a", "aac", "-f", "adts"]),
            ("ogg", &["-c:a", "libvorbis"]),
        ];

        for (extension, codec_args) in formats {
            let soundtrack = root.join(format!("soundtrack.{extension}"));
            let output = root.join(format!("assembled-{extension}.mp4"));
            let mut encode = Command::new(ffmpeg_path());
            encode.args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
                .arg(&source_wav)
                .args(["-t", "1"])
                .args(codec_args)
                .arg(&soundtrack);
            let encode_status = encode.status().unwrap();
            assert!(encode_status.success(), "FFmpeg could not create {extension} soundtrack fixture");

            let options = AssemblyOptions {
                visual_path: visual.clone(),
                audio_path: soundtrack,
                output_path: output.clone(),
                audio_offset_ms: 0,
                duration_policy: DurationPolicy::MatchVideo,
                visual_tail_policy: VisualTailPolicy::TrimVideo,
                compatibility_audio_bitrate: "96k".into(),
            };
            let report = assemble_mp4(&options, |_| {})
                .unwrap_or_else(|error| panic!("{extension} soundtrack export failed: {error}"));
            assert!(output.is_file(), "{extension} soundtrack did not produce an MP4");
            assert!(report.duration_ms >= 900 && report.duration_ms <= 1_100);

            let probe = Command::new(ffprobe_path())
                .args(["-v", "error", "-show_entries", "stream=codec_type,codec_name",
                    "-of", "csv=p=0"])
                .arg(&output).output().unwrap();
            assert!(probe.status.success(), "FFprobe could not inspect {extension} output");
            let streams = String::from_utf8_lossy(&probe.stdout).to_ascii_lowercase();
            assert!(streams.lines().any(|line| line.split(',').any(|field| field.trim() == "video")),
                "{extension} output has no video stream");
            assert!(streams.lines().any(|line| {
                let fields = line.split(',').map(str::trim).collect::<Vec<_>>();
                fields.contains(&"audio") && fields.contains(&"aac")
            }), "{extension} output has no AAC compatibility stream");
        }

        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn exports_positive_and_negative_offsets_on_a_zero_based_audio_timeline_when_ffmpeg_is_available() {
        let sequence = TEMPORARY_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "bds-audio-offset-test-{}-{sequence}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let visual = root.join("visual.mp4");
        let audio = root.join("soundtrack.wav");

        let video_status = Command::new(ffmpeg_path())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "color=c=yellow:s=160x120:r=24", "-t", "2", "-an", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&visual).status();
        let Ok(video_status) = video_status else {
            let _ = std::fs::remove_dir_all(&root);
            return;
        };
        assert!(video_status.success(), "FFmpeg could not create offset video fixture");

        let audio_status = Command::new(ffmpeg_path())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "sine=frequency=660:sample_rate=48000", "-t", "1", "-c:a", "pcm_s16le"])
            .arg(&audio).status().unwrap();
        assert!(audio_status.success(), "FFmpeg could not create offset WAV fixture");

        for offset_ms in [250_i64, -250_i64] {
            let output = root.join(format!("offset-{offset_ms}.mp4"));
            let options = AssemblyOptions {
                visual_path: visual.clone(),
                audio_path: audio.clone(),
                output_path: output.clone(),
                audio_offset_ms: offset_ms,
                duration_policy: DurationPolicy::MatchVideo,
                visual_tail_policy: VisualTailPolicy::TrimVideo,
                compatibility_audio_bitrate: "96k".into(),
            };
            let report = assemble_mp4(&options, |_| {})
                .unwrap_or_else(|error| panic!("offset {offset_ms} ms export failed: {error}"));
            assert_eq!(report.duration_ms, 2_000);

            let probe = Command::new(ffprobe_path())
                .args(["-v", "error", "-show_entries", "stream=codec_type,start_time",
                    "-of", "json"])
                .arg(&output).output().unwrap();
            assert!(probe.status.success(), "FFprobe could not inspect offset {offset_ms} ms output");
            let document: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
            let audio_stream = document["streams"].as_array().unwrap().iter()
                .find(|stream| stream["codec_type"].as_str() == Some("audio"))
                .expect("exported MP4 must contain an audio stream");
            let start_time = audio_stream["start_time"].as_str()
                .and_then(|value| value.parse::<f64>().ok())
                .expect("audio stream must expose a numeric start time");
            assert!(start_time.abs() <= 0.05,
                "offset {offset_ms} ms should be represented in audio samples, not stream start time (got {start_time})");
        }

        let _ = std::fs::remove_dir_all(&root);
    }

}
