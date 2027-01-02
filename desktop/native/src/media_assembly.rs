//! MP4 compatibility export pipeline for assembling a visual source and soundtrack.
//! BDS-native audio remains a sidecar until a formally specified MP4 sample-entry mapping exists.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::video_audio_assembly::{plan_timeline, DurationPolicy, TimelineRequest, VisualTailPolicy};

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

pub fn assemble_mp4<F>(options: &AssemblyOptions, mut progress: F) -> Result<AssemblyReport, String>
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
    if audio_ext == "bds" {
        return Err("Direct BDS decoding is not yet connected to the MP4 export pipeline. Use a WAV/FLAC compatibility source; keep the original .bds as the lossless BDS soundtrack sidecar.".into());
    }
    if !["wav", "wave", "flac", "mp3", "m4a", "aac", "ogg"].contains(&audio_ext.as_str()) {
        return Err("Unsupported soundtrack. Choose WAV, FLAC, MP3, M4A, AAC or OGG".into());
    }
    let temporary = temporary_output(&options.output_path);
    let mut command = Command::new(ffmpeg_path());
    command.arg("-hide_banner").arg("-nostdin").arg("-y")
        .arg("-i").arg(&options.visual_path)
        .arg("-i").arg(&options.audio_path);
    if matches!(visual_ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
        command.arg("-loop").arg("1");
    }
    command.arg("-map").arg("0:v:0").arg("-map").arg("1:a:0")
        .arg("-c:v").arg("copy")
        .arg("-c:a").arg("aac").arg("-b:a").arg(&options.compatibility_audio_bitrate)
        .arg("-movflags").arg("+faststart")
        .arg("-shortest")
        .arg(&temporary)
        .stdin(Stdio::null());
    progress("Starting FFmpeg compatibility export…");
    let output = command.output().map_err(|e| format!("Could not start bundled/system FFmpeg: {e}"))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&temporary);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("FFmpeg export failed: {}", stderr.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")));
    }
    progress("Verifying generated MP4…");
    let mut file = std::fs::File::open(&temporary).map_err(|e| format!("Cannot open temporary MP4: {e}"))?;
    crate::video_inspection::inspect_mp4(&mut file).map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        format!("Generated MP4 failed structural verification: {e}")
    })?;
    std::fs::rename(&temporary, &options.output_path)
        .map_err(|e| { let _ = std::fs::remove_file(&temporary); format!("Could not publish output file: {e}") })?;
    let sidecar = if audio_ext == "bds" { Some(options.audio_path.clone()) } else { None };
    let _ = sidecar;
    Ok(AssemblyReport {
        output_path: options.output_path.clone(),
        duration_ms: 0,
        compatibility_audio: format!("AAC {}", options.compatibility_audio_bitrate),
        bds_sidecar: None,
    })
}

fn temporary_output(output: &Path) -> PathBuf {
    let name = output.file_name().unwrap_or_default().to_string_lossy();
    output.with_file_name(format!(".{name}.bds-studio-tmp.mp4"))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(temporary_output(path), PathBuf::from("exports/.final.mp4.bds-studio-tmp.mp4"));
    }
}
