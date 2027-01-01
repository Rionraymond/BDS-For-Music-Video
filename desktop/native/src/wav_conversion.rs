//! Bounded-memory PCM WAV → BDS1 conversion for the native desktop app.
//!
//! The converter accepts stereo integer PCM (16/24/32-bit) and IEEE float32 WAV,
//! plus stereo integer FLAC (16/24/32-bit). FLAC is decoded in bounded blocks to
//! a temporary PCM WAV before the shared BDS streaming encoder runs. The final
//! BDS1 header is patched before the completed output is moved into place.

use bds_core::encoder::BdsStreamEncoder;
use bds_core::Profile;
use claxon::FlacReader;
use hound::{SampleFormat, WavReader, WavSpec};
use serde_json::json;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const BLOCK_FRAMES: usize = 4096;

const MAX_FLAC_METADATA_SCAN_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ARTWORK_BYTES: usize = 10 * 1024 * 1024;

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0] as u32;
        let b = *chunk.get(1).unwrap_or(&0) as u32;
        let d = *chunk.get(2).unwrap_or(&0) as u32;
        let value = (a << 16) | (b << 8) | d;
        output.push(TABLE[((value >> 18) & 63) as usize] as char);
        output.push(TABLE[((value >> 12) & 63) as usize] as char);
        output.push(if chunk.len() > 1 { TABLE[((value >> 6) & 63) as usize] as char } else { '=' });
        output.push(if chunk.len() > 2 { TABLE[(value & 63) as usize] as char } else { '=' });
    }
    output
}

fn parse_flac_picture_block(block: &[u8]) -> Result<Option<serde_json::Value>, String> {
    let mut cursor = 0usize;
    let read_u32 = |cursor: &mut usize| -> Result<u32, String> {
        let end = cursor.checked_add(4).ok_or("FLAC picture offset overflow")?;
        let bytes = block.get(*cursor..end).ok_or("Truncated FLAC picture block")?;
        *cursor = end;
        Ok(u32::from_be_bytes(bytes.try_into().unwrap()))
    };
    let read_text = |cursor: &mut usize| -> Result<String, String> {
        let length = read_u32(cursor)? as usize;
        let end = cursor.checked_add(length).ok_or("FLAC picture text offset overflow")?;
        let bytes = block.get(*cursor..end).ok_or("Truncated FLAC picture text")?;
        *cursor = end;
        String::from_utf8(bytes.to_vec()).map_err(|_| "FLAC picture text is not valid UTF-8".to_owned())
    };
    let picture_type = read_u32(&mut cursor)?;
    let mime_type = read_text(&mut cursor)?;
    let description = read_text(&mut cursor)?;
    let width = read_u32(&mut cursor)?;
    let height = read_u32(&mut cursor)?;
    let color_depth = read_u32(&mut cursor)?;
    let colors = read_u32(&mut cursor)?;
    let data_length = read_u32(&mut cursor)? as usize;
    let end = cursor.checked_add(data_length).ok_or("FLAC picture data offset overflow")?;
    let data = block.get(cursor..end).ok_or("Truncated FLAC picture image data")?;
    if end != block.len() { return Err("FLAC picture block has trailing bytes".to_owned()); }
    if data.is_empty() || data.len() > MAX_ARTWORK_BYTES { return Ok(None); }
    let mime = mime_type.trim().to_ascii_lowercase();
    if !matches!(mime.as_str(), "image/jpeg" | "image/jpg" | "image/png" | "image/webp" | "image/gif" | "image/avif") {
        return Ok(None);
    }
    Ok(Some(json!({
        "type": picture_type,
        "mime_type": mime,
        "description": description,
        "width": width,
        "height": height,
        "color_depth": color_depth,
        "colors": colors,
        "data_base64": encode_base64(data)
    })))
}

fn extract_flac_picture(input_path: &Path) -> Result<Option<serde_json::Value>, String> {
    let mut file = File::open(input_path).map_err(|e| format!("Cannot inspect FLAC metadata: {e}"))?;
    let file_len = file.metadata().map_err(|e| format!("Cannot inspect FLAC file: {e}"))?.len();
    let mut signature = [0u8; 4];
    file.read_exact(&mut signature).map_err(|e| format!("Cannot read FLAC signature: {e}"))?;
    if &signature != b"fLaC" { return Ok(None); }
    let mut scanned = 4u64;
    let mut selected: Option<serde_json::Value> = None;
    loop {
        let mut header = [0u8; 4];
        file.read_exact(&mut header).map_err(|e| format!("Truncated FLAC metadata header: {e}"))?;
        scanned = scanned.saturating_add(4);
        let is_last = header[0] & 0x80 != 0;
        let block_type = header[0] & 0x7f;
        let size = ((header[1] as usize) << 16) | ((header[2] as usize) << 8) | header[3] as usize;
        scanned = scanned.saturating_add(size as u64);
        if scanned > MAX_FLAC_METADATA_SCAN_BYTES || scanned > file_len {
            return Err("FLAC metadata exceeds the 32 MiB scan limit or file length".to_owned());
        }
        if block_type == 6 {
            let mut block = vec![0u8; size];
            file.read_exact(&mut block).map_err(|e| format!("Truncated FLAC picture block: {e}"))?;
            if let Some(picture) = parse_flac_picture_block(&block)? {
                let is_front = picture["type"].as_u64() == Some(3);
                if selected.is_none() || is_front { selected = Some(picture); }
            }
        } else {
            file.seek(SeekFrom::Current(size as i64))
                .map_err(|e| format!("Cannot skip FLAC metadata block: {e}"))?;
        }
        if is_last { break; }
    }
    Ok(selected)
}

/// Shared conversion state. Cancellation is checked between PCM blocks.
#[derive(Debug, Default)]
pub struct ConversionControl {
    cancelled: AtomicBool,
    processed_frames: AtomicU64,
    total_frames: AtomicU64,
}
impl ConversionControl {
    pub fn new() -> Self { Self::default() }
    pub fn cancel(&self) { self.cancelled.store(true, Ordering::Release); }
    pub fn progress(&self) -> (u64, u64) {
        (self.processed_frames.load(Ordering::Acquire), self.total_frames.load(Ordering::Acquire))
    }
    pub fn is_cancelled(&self) -> bool { self.cancelled.load(Ordering::Acquire) }
    fn set_total(&self, total: u64) { let _ = self.total_frames.compare_exchange(0, total, Ordering::AcqRel, Ordering::Acquire); }
    fn add_processed(&self, frames: u64) { self.processed_frames.fetch_add(frames, Ordering::AcqRel); }
    fn reset_progress(&self) { self.processed_frames.store(0, Ordering::Release); }
}

#[derive(Debug, Clone)]
pub struct ConversionReport {
    pub output_path: PathBuf,
    pub sample_rate: u32,
    pub source_bit_depth: u16,
    pub output_bit_depth: u8,
    pub frame_count: u64,
    pub profile: Profile,
    pub output_bytes: u64,
}

fn write_pcm_block(
    encoder: &mut BdsStreamEncoder,
    output: &mut File,
    left: &[f64],
    right: &[f64],
) -> Result<(), String> {
    let payload = encoder.process(left, right)
        .map_err(|error| format!("BDS encoder failed: {error}"))?;
    output.write_all(&payload)
        .map_err(|error| format!("Cannot write BDS payload: {error}"))
}

fn convert_integer_samples<R: Read + Seek>(
    reader: &mut WavReader<R>,
    encoder: &mut BdsStreamEncoder,
    output: &mut File,
    bits: u16,
    expected_frames: u64,
    control: &ConversionControl,
) -> Result<(), String> {
    let divisor = 2.0_f64.powi(bits as i32 - 1);
    let mut samples = reader.samples::<i32>();
    let mut left = Vec::with_capacity(BLOCK_FRAMES);
    let mut right = Vec::with_capacity(BLOCK_FRAMES);
    let mut frames = 0u64;

    loop {
        if control.is_cancelled() { return Err("Conversion cancelled by user".to_owned()); }
        left.clear();
        right.clear();
        for _ in 0..BLOCK_FRAMES {
            let Some(l) = samples.next() else { break };
            let l = l.map_err(|error| format!("Invalid WAV left sample: {error}"))?;
            let r = samples.next()
                .ok_or_else(|| "WAV ended between left and right channel samples".to_owned())?
                .map_err(|error| format!("Invalid WAV right sample: {error}"))?;
            left.push(l as f64 / divisor);
            right.push(r as f64 / divisor);
        }
        if left.is_empty() { break; }
        frames += left.len() as u64;
        control.add_processed(left.len() as u64);
        write_pcm_block(encoder, output, &left, &right)?;
    }
    if frames != expected_frames {
        return Err(format!("WAV frame count changed while reading: expected {expected_frames}, got {frames}"));
    }
    Ok(())
}

fn convert_float_samples<R: Read + Seek>(
    reader: &mut WavReader<R>,
    encoder: &mut BdsStreamEncoder,
    output: &mut File,
    expected_frames: u64,
    control: &ConversionControl,
) -> Result<(), String> {
    let mut samples = reader.samples::<f32>();
    let mut left = Vec::with_capacity(BLOCK_FRAMES);
    let mut right = Vec::with_capacity(BLOCK_FRAMES);
    let mut frames = 0u64;

    loop {
        if control.is_cancelled() { return Err("Conversion cancelled by user".to_owned()); }
        left.clear();
        right.clear();
        for _ in 0..BLOCK_FRAMES {
            let Some(l) = samples.next() else { break };
            let l = l.map_err(|error| format!("Invalid WAV left sample: {error}"))?;
            let r = samples.next()
                .ok_or_else(|| "WAV ended between left and right channel samples".to_owned())?
                .map_err(|error| format!("Invalid WAV right sample: {error}"))?;
            if !l.is_finite() || !r.is_finite() || !(-1.0..=1.0).contains(&l) || !(-1.0..=1.0).contains(&r) {
                return Err("WAV float samples must be finite and within [-1.0, 1.0]; no clipping is applied".to_owned());
            }
            left.push(l as f64);
            right.push(r as f64);
        }
        if left.is_empty() { break; }
        frames += left.len() as u64;
        control.add_processed(left.len() as u64);
        write_pcm_block(encoder, output, &left, &right)?;
    }
    if frames != expected_frames {
        return Err(format!("WAV frame count changed while reading: expected {expected_frames}, got {frames}"));
    }
    Ok(())
}

/// Decode stereo FLAC incrementally, preserving its integer PCM precision and tags.
pub fn convert_flac_to_bds_controlled(
    input_path: &Path,
    output_path: &Path,
    profile: Profile,
    output_bit_depth: u8,
    control: &ConversionControl,
) -> Result<ConversionReport, String> {
    if input_path == output_path {
        return Err("Input and output paths must be different".to_owned());
    }
    let mut reader = FlacReader::open(input_path)
        .map_err(|error| format!("Cannot open FLAC source: {error}"))?;
    let info = reader.streaminfo();
    if info.channels != 2 {
        return Err(format!("Only stereo FLAC is supported; source has {} channels", info.channels));
    }
    if !matches!(info.bits_per_sample, 16 | 24 | 32) {
        return Err(format!("Unsupported FLAC bit depth: {}", info.bits_per_sample));
    }
    let frames = info.samples.ok_or_else(|| "FLAC has no declared total sample count".to_owned())?;
    if frames == 0 { return Err("FLAC source contains no audio frames".to_owned()); }
    control.set_total(frames.saturating_mul(2));
    if control.is_cancelled() { return Err("Conversion cancelled by user".to_owned()); }

    let mut tags = serde_json::Map::new();
    for (key, value) in reader.tags() {
        let key = key.to_ascii_uppercase();
        if let Some(existing) = tags.get_mut(&key) {
            if existing.is_array() {
                existing.as_array_mut().unwrap().push(json!(value));
            } else {
                let first = existing.take();
                *existing = json!([first, value]);
            }
        } else {
            tags.insert(key, json!(value));
        }
    }

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("System clock error: {error}"))?.as_nanos();
    let mut decoded_wav = output_path.to_path_buf();
    decoded_wav.set_extension(format!("flac-decode-{}-{nonce}.wav", std::process::id()));
    let spec = WavSpec {
        channels: 2,
        sample_rate: info.sample_rate,
        bits_per_sample: info.bits_per_sample as u16,
        sample_format: SampleFormat::Int,
    };

    let decode_result = (|| -> Result<(), String> {
        let mut writer = hound::WavWriter::create(&decoded_wav, spec)
            .map_err(|error| format!("Cannot create temporary FLAC PCM: {error}"))?;
        let mut samples = reader.samples();
        let mut decoded_frames = 0u64;
        loop {
            if control.is_cancelled() {
                return Err("Conversion cancelled by user".to_owned());
            }
            let mut block_frames = 0u64;
            for _ in 0..BLOCK_FRAMES {
                let Some(left) = samples.next() else { break };
                let left = left.map_err(|error| format!("FLAC decode error: {error}"))?;
                let right = samples.next()
                    .ok_or_else(|| "FLAC ended between stereo samples".to_owned())?
                    .map_err(|error| format!("FLAC decode error: {error}"))?;
                writer.write_sample(left)
                    .map_err(|error| format!("Cannot write temporary FLAC PCM: {error}"))?;
                writer.write_sample(right)
                    .map_err(|error| format!("Cannot write temporary FLAC PCM: {error}"))?;
                block_frames += 1;
            }
            if block_frames == 0 { break; }
            decoded_frames += block_frames;
            control.add_processed(block_frames);
        }
        if decoded_frames != frames {
            return Err(format!("FLAC frame count mismatch: expected {frames}, decoded {decoded_frames}"));
        }
        writer.finalize()
            .map_err(|error| format!("Cannot finalize temporary FLAC PCM: {error}"))?;
        Ok(())
    })();

    if let Err(error) = decode_result {
        remove_if_exists(&decoded_wav);
        return Err(error);
    }
    if control.is_cancelled() {
        remove_if_exists(&decoded_wav);
        return Err("Conversion cancelled by user".to_owned());
    }

    let original_name = input_path.file_name().and_then(|name| name.to_str()).unwrap_or("audio.flac");
    // Artwork is parsed only after the bounded FLAC decode has completed. Keep
    // temporary PCM cleanup on this error path too: `?` in a function argument
    // would otherwise return before `remove_if_exists` runs.
    let artwork = extract_flac_picture(input_path);
    let result = match artwork {
        Ok(artwork) => convert_wav_to_bds_with_source_metadata(
            &decoded_wav,
            output_path,
            profile,
            output_bit_depth,
            control,
            "FLAC",
            serde_json::Value::Object(tags),
            Some(original_name),
            artwork,
        ),
        Err(error) => Err(error),
    };
    remove_if_exists(&decoded_wav);
    result
}

fn remove_if_exists(path: &Path) {
    if path.exists() {
        let _ = fs::remove_file(path);
    }
}

pub fn convert_wav_to_bds(
    input_path: &Path,
    output_path: &Path,
    profile: Profile,
    output_bit_depth: u8,
) -> Result<ConversionReport, String> {
    convert_wav_to_bds_controlled(input_path, output_path, profile, output_bit_depth, &ConversionControl::new())
}

pub fn convert_wav_to_bds_controlled(
    input_path: &Path,
    output_path: &Path,
    profile: Profile,
    output_bit_depth: u8,
    control: &ConversionControl,
) -> Result<ConversionReport, String> {
    convert_wav_to_bds_with_source_metadata(input_path, output_path, profile, output_bit_depth, control, "WAV", json!({}), None, None)
}

fn convert_wav_to_bds_with_source_metadata(
    input_path: &Path,
    output_path: &Path,
    profile: Profile,
    output_bit_depth: u8,
    control: &ConversionControl,
    source_container: &str,
    source_tags: serde_json::Value,
    original_file_name: Option<&str>,
    album_art: Option<serde_json::Value>,
) -> Result<ConversionReport, String> {
    if !matches!(output_bit_depth, 16 | 24) {
        return Err("BDS output bit depth must be 16 or 24".to_owned());
    }
    if input_path == output_path {
        return Err("Input and output paths must be different".to_owned());
    }

    let mut reader = WavReader::open(input_path)
        .map_err(|error| format!("Cannot open WAV source: {error}"))?;
    let spec: WavSpec = reader.spec();
    if spec.channels != 2 {
        return Err(format!("Only stereo WAV is supported in this converter; source has {} channels", spec.channels));
    }
    if !matches!(spec.sample_format, SampleFormat::Int | SampleFormat::Float) {
        return Err("Unsupported WAV sample format".to_owned());
    }
    match spec.sample_format {
        SampleFormat::Int if !matches!(spec.bits_per_sample, 16 | 24 | 32) =>
            return Err(format!("Integer WAV bit depth {} is unsupported; use 16, 24 or 32-bit PCM", spec.bits_per_sample)),
        SampleFormat::Float if spec.bits_per_sample != 32 =>
            return Err(format!("Float WAV bit depth {} is unsupported; use 32-bit float", spec.bits_per_sample)),
        _ => {}
    }

    let frame_count = reader.duration() as u64;
    control.set_total(frame_count);
    if control.is_cancelled() { return Err("Conversion cancelled by user".to_owned()); }
    if frame_count == 0 {
        return Err("WAV source contains no audio frames".to_owned());
    }
    if output_path.exists() && output_path.is_dir() {
        return Err("Output path points to a directory".to_owned());
    }
    if let (Ok(input), Ok(output)) = (input_path.canonicalize(), output_path.canonicalize()) {
        if input == output { return Err("Input and output resolve to the same file".to_owned()); }
    }

    let file_name = original_file_name.unwrap_or_else(|| input_path.file_name().and_then(|name| name.to_str()).unwrap_or("audio.wav"));
    let mut metadata = json!({
        "source": {
            "container": source_container,
            "tags": source_tags,
            "file_name": file_name,
            "sample_rate_hz": spec.sample_rate,
            "channels": spec.channels,
            "bit_depth": spec.bits_per_sample,
            "sample_format": match spec.sample_format { SampleFormat::Int => "integer_pcm", SampleFormat::Float => "ieee_float" }
        },
        "conversion": {
            "application": "BDS Studio",
            "pipeline": if source_container == "FLAC" { "bounded_flac_decode_then_streaming_pcm_to_bds1" } else { "streaming_wav_pcm_to_bds1" },
            "block_frames": BLOCK_FRAMES
        }
    });
    if let Some(artwork) = album_art {
        metadata.as_object_mut().unwrap().insert("album_art".to_owned(), artwork);
    }
    let metadata_size = serde_json::to_vec(&metadata)
        .map_err(|error| format!("Cannot serialize BDS metadata: {error}"))?.len();
    if metadata_size > bds_core::MAX_METADATA_SIZE && metadata.get("album_art").is_some() {
        metadata.as_object_mut().unwrap().remove("album_art");
        metadata.as_object_mut().unwrap().entry("conversion".to_owned())
            .or_insert_with(|| json!({}))
            .as_object_mut().unwrap()
            .insert("album_art_omitted".to_owned(), json!("Artwork omitted to preserve the BDS1 16 MiB metadata limit"));
    }
    let metadata_size = serde_json::to_vec(&metadata)
        .map_err(|error| format!("Cannot serialize BDS metadata: {error}"))?.len();
    if metadata_size > bds_core::MAX_METADATA_SIZE {
        return Err(format!(
            "BDS metadata is {metadata_size} bytes after optional artwork removal; the BDS1 limit is {} bytes. Reduce embedded tags or artwork.",
            bds_core::MAX_METADATA_SIZE
        ));
    }
    let mut encoder = BdsStreamEncoder::new(
        profile, spec.sample_rate, output_bit_depth, frame_count, metadata,
    ).map_err(|error| format!("Cannot initialize BDS encoder: {error}"))?;

    let mut temporary_path = output_path.to_path_buf();
    let extension = output_path.extension().and_then(|value| value.to_str()).unwrap_or("bds");
    temporary_path.set_extension(format!("{extension}.partial"));
    remove_if_exists(&temporary_path);
    let mut output = OpenOptions::new().write(true).read(true).create_new(true)
        .open(&temporary_path)
        .map_err(|error| format!("Cannot create temporary BDS output: {error}"))?;

    let result = (|| -> Result<(), String> {
        let prefix = encoder.prefix();
        let metadata_length = prefix.len().checked_sub(bds_core::HEADER_SIZE)
            .ok_or_else(|| "BDS encoder returned an invalid prefix".to_owned())?;
        output.write_all(&prefix)
            .map_err(|error| format!("Cannot write BDS prefix: {error}"))?;

        match spec.sample_format {
            SampleFormat::Int => convert_integer_samples(&mut reader, &mut encoder, &mut output, spec.bits_per_sample, frame_count, control)?,
            SampleFormat::Float => convert_float_samples(&mut reader, &mut encoder, &mut output, frame_count, control)?,
        }

        if control.is_cancelled() { return Err("Conversion cancelled by user".to_owned()); }
        let drained = encoder.flush_dsp()
            .map_err(|error| format!("Cannot flush BDS DSP: {error}"))?;
        output.write_all(&drained)
            .map_err(|error| format!("Cannot write BDS DSP tail: {error}"))?;

        let final_parts = encoder.finalize()
            .map_err(|error| format!("Cannot finalize BDS container: {error}"))?;
        let tail_start = bds_core::HEADER_SIZE.checked_add(metadata_length)
            .ok_or_else(|| "BDS metadata offset overflow".to_owned())?;
        let final_prefix = final_parts.get(..tail_start)
            .ok_or_else(|| "BDS encoder returned a truncated final header/metadata prefix".to_owned())?;
        let tail = final_parts.get(tail_start..)
            .ok_or_else(|| "BDS encoder returned a truncated final tail".to_owned())?;

        output.seek(SeekFrom::End(0))
            .and_then(|_| output.write_all(tail))
            .and_then(|_| output.seek(SeekFrom::Start(0)))
            .and_then(|_| output.write_all(final_prefix))
            .and_then(|_| output.flush())
            .map_err(|error| format!("Cannot finalize BDS output file: {error}"))?;
        Ok(())
    })();

    if let Err(error) = result {
        drop(output);
        remove_if_exists(&temporary_path);
        return Err(error);
    }
    drop(output);
    if control.is_cancelled() {
        remove_if_exists(&temporary_path);
        return Err("Conversion cancelled by user".to_owned());
    }

    let backup_path = output_path.with_extension(format!("{extension}.backup-{}", std::process::id()));
    let had_existing_output = output_path.exists();
    if had_existing_output {
        if backup_path.exists() {
            remove_if_exists(&temporary_path);
            return Err(format!("Cannot safely replace output: backup path already exists ({})", backup_path.display()));
        }
        fs::rename(output_path, &backup_path)
            .map_err(|error| {
                remove_if_exists(&temporary_path);
                format!("Cannot preserve existing output before replacement: {error}")
            })?;
    }
    if let Err(error) = fs::rename(&temporary_path, output_path) {
        if had_existing_output {
            let _ = fs::rename(&backup_path, output_path);
        }
        remove_if_exists(&temporary_path);
        return Err(format!("Cannot move completed BDS file into place: {error}"));
    }
    if had_existing_output {
        remove_if_exists(&backup_path);
    }
    let output_bytes = fs::metadata(output_path).map(|metadata| metadata.len())
        .map_err(|error| format!("Cannot inspect completed BDS file: {error}"))?;

    Ok(ConversionReport {
        output_path: output_path.to_path_buf(),
        sample_rate: spec.sample_rate,
        source_bit_depth: spec.bits_per_sample,
        output_bit_depth,
        frame_count,
        profile,
        output_bytes,
    })
}


#[cfg(test)]
mod tests {
    use super::*;
    use hound::{WavWriter, WavSpec};
    use std::time::{SystemTime, UNIX_EPOCH};


    fn append_be_string(target: &mut Vec<u8>, value: &[u8]) {
        target.extend_from_slice(&(value.len() as u32).to_be_bytes());
        target.extend_from_slice(value);
    }

    #[test]
    fn parses_flac_picture_block_and_encodes_artwork() {
        let mut block = Vec::new();
        block.extend_from_slice(&3u32.to_be_bytes());
        append_be_string(&mut block, b"image/png");
        append_be_string(&mut block, "Cover depan".as_bytes());
        for value in [1u32, 1, 24, 0] { block.extend_from_slice(&value.to_be_bytes()); }
        let image = [0x89, b'P', b'N', b'G'];
        block.extend_from_slice(&(image.len() as u32).to_be_bytes());
        block.extend_from_slice(&image);

        let parsed = parse_flac_picture_block(&block).unwrap().unwrap();
        assert_eq!(parsed["type"], 3);
        assert_eq!(parsed["mime_type"], "image/png");
        assert_eq!(parsed["description"], "Cover depan");
        assert_eq!(parsed["width"], 1);
        assert_eq!(parsed["height"], 1);
        assert_eq!(parsed["data_base64"], "iVBORw==");
    }

    #[test]
    fn rejects_truncated_flac_picture_block() {
        assert!(parse_flac_picture_block(&[0, 0, 0, 3]).is_err());
    }

    fn unique_path(extension: &str) -> PathBuf {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!(
            "bds-studio-wav-converter-{}-{nonce}.{extension}",
            std::process::id()
        ))
    }

    #[test]
    fn converts_stereo_pcm_wav_streaming_and_writes_valid_bds1() {
        let input = unique_path("wav");
        let output = unique_path("bds");
        let spec = WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut writer = WavWriter::create(&input, spec).unwrap();
            for frame in 0..2048i32 {
                let left = ((frame as f64 * 0.031).sin() * 20_000.0) as i16;
                let right = ((frame as f64 * 0.047).cos() * 18_000.0) as i16;
                writer.write_sample(left).unwrap();
                writer.write_sample(right).unwrap();
            }
            writer.finalize().unwrap();
        }

        let report = convert_wav_to_bds(&input, &output, Profile::Bds4, 24).unwrap();
        let bytes = fs::read(&output).unwrap();
        let parsed = bds_core::parse_bds(&bytes).unwrap();
        assert_eq!(parsed.header.sample_rate, 44_100);
        assert_eq!(parsed.header.bit_depth, 24);
        assert_eq!(parsed.header.osr, 32);
        assert_eq!(parsed.header.frame_count, 2048);
        assert_eq!(parsed.metadata["source"]["container"], "WAV");
        assert_eq!(report.frame_count, 2048);
        assert_eq!(report.output_path, output);

        // Exercise the streaming decoder too: this verifies that the patched
        // final metadata (including interpolation pre/post-roll) is consistent.
        let mut decoder = bds_core::decoder::BdsStreamDecoder::new(std::io::Cursor::new(bytes))
            .expect("converted BDS must initialize the streaming decoder");
        let mut decoded_frames = 0u64;
        while let Some(block) = decoder.read_next_block(1024).unwrap() {
            assert_eq!(block.left.len(), block.right.len());
            assert!(block.left.iter().chain(&block.right).all(|sample| sample.is_finite()));
            decoded_frames += block.left.len() as u64;
        }
        assert_eq!(decoded_frames, 2048);

        fs::remove_file(input).unwrap();
        fs::remove_file(output).unwrap();
    }

    fn assert_valid_conversion(input: &Path, output: &Path, profile: Profile, output_depth: u8, expected_frames: u64) {
        let report = convert_wav_to_bds(input, output, profile, output_depth).unwrap();
        assert_eq!(report.frame_count, expected_frames);
        let bytes = fs::read(output).unwrap();
        let parsed = bds_core::parse_bds(&bytes).unwrap();
        assert_eq!(parsed.header.frame_count, expected_frames);
        assert_eq!(parsed.header.osr, match profile {
            Profile::Bds4 => 32,
            Profile::Bds8 => 64,
            Profile::Bds16 => 128,
        });
        assert_eq!(parsed.header.bit_depth, output_depth);
        let mut decoder = bds_core::decoder::BdsStreamDecoder::new(std::io::Cursor::new(bytes)).unwrap();
        let mut decoded = 0u64;
        while let Some(block) = decoder.read_next_block(257).unwrap() {
            assert!(block.left.iter().chain(&block.right).all(|sample| sample.is_finite()));
            decoded += block.left.len() as u64;
        }
        assert_eq!(decoded, expected_frames);
    }

    #[test]
    fn converts_stereo_24_bit_pcm_wav() {
        let input = unique_path("wav");
        let output = unique_path("bds");
        let spec = WavSpec { channels: 2, sample_rate: 48_000, bits_per_sample: 24, sample_format: SampleFormat::Int };
        {
            let mut writer = WavWriter::create(&input, spec).unwrap();
            for i in 0..1024i32 {
                writer.write_sample(((i * 7919) % 7_000_000) - 3_500_000).unwrap();
                writer.write_sample(((i * 3571) % 6_000_000) - 3_000_000).unwrap();
            }
            writer.finalize().unwrap();
        }
        assert_valid_conversion(&input, &output, Profile::Bds8, 24, 1024);
        fs::remove_file(input).unwrap();
        fs::remove_file(output).unwrap();
    }

    #[test]
    fn converts_stereo_32_bit_pcm_wav() {
        let input = unique_path("wav");
        let output = unique_path("bds");
        let spec = WavSpec { channels: 2, sample_rate: 96_000, bits_per_sample: 32, sample_format: SampleFormat::Int };
        {
            let mut writer = WavWriter::create(&input, spec).unwrap();
            for i in 0..1024i32 {
                writer.write_sample(i.wrapping_mul(1_000_003)).unwrap();
                writer.write_sample(i.wrapping_mul(-700_001)).unwrap();
            }
            writer.finalize().unwrap();
        }
        assert_valid_conversion(&input, &output, Profile::Bds16, 24, 1024);
        fs::remove_file(input).unwrap();
        fs::remove_file(output).unwrap();
    }

    #[test]
    fn converts_stereo_float32_wav_without_clipping() {
        let input = unique_path("wav");
        let output = unique_path("bds");
        let spec = WavSpec { channels: 2, sample_rate: 44_100, bits_per_sample: 32, sample_format: SampleFormat::Float };
        {
            let mut writer = WavWriter::create(&input, spec).unwrap();
            for i in 0..1024 {
                let phase = i as f32 * 0.017;
                writer.write_sample(phase.sin() * 0.95).unwrap();
                writer.write_sample(phase.cos() * 0.85).unwrap();
            }
            writer.finalize().unwrap();
        }
        assert_valid_conversion(&input, &output, Profile::Bds4, 16, 1024);
        fs::remove_file(input).unwrap();
        fs::remove_file(output).unwrap();
    }


    #[test]
    fn converts_stereo_flac_with_vorbis_tags_and_round_trips_bds() {
        use std::process::Command;
        let wav = unique_path("wav");
        let flac = unique_path("flac");
        let cover = unique_path("png");
        let output = unique_path("bds");
        let spec = WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut writer = WavWriter::create(&wav, spec).unwrap();
            for frame in 0..4096i32 {
                let left = ((frame as f64 * 0.021).sin() * 24_000.0) as i16;
                let right = ((frame as f64 * 0.037).cos() * 21_000.0) as i16;
                writer.write_sample(left).unwrap();
                writer.write_sample(right).unwrap();
            }
            writer.finalize().unwrap();
        }
        let cover_generated = Command::new("ffmpeg")
            .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi",
                   "-i", "color=c=red:s=16x16", "-frames:v", "1"])
            .arg(&cover)
            .status()
            .expect("FFmpeg must be installed in the native CI job");
        assert!(cover_generated.success(), "FFmpeg failed to generate cover fixture");
        let encoded = Command::new("ffmpeg")
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(&wav)
            .args(["-i"])
            .arg(&cover)
            .args(["-map", "0:a:0", "-map", "1:v:0", "-c:a", "flac",
                   "-c:v", "copy", "-disposition:v:0", "attached_pic",
                   "-metadata", "title=BDS Native FLAC Fixture",
                   "-metadata", "artist=Automated Test", "-metadata", "genre=Test"])
            .arg(&flac)
            .status()
            .expect("FFmpeg must be installed in the native CI job");
        assert!(encoded.success(), "FFmpeg failed to generate FLAC fixture with embedded artwork");

        let control = ConversionControl::new();
        let report = convert_flac_to_bds_controlled(
            &flac, &output, Profile::Bds8, 24, &control,
        ).expect("native FLAC conversion should succeed");
        assert_eq!(report.frame_count, 4096);
        assert_eq!(report.sample_rate, 48_000);
        // FLAC decode and BDS encode are both included in one continuous
        // progress scale; completion must reach the full two-pass total.
        assert_eq!(control.progress(), (8192, 8192));
        let bytes = fs::read(&output).unwrap();
        let parsed = bds_core::parse_bds(&bytes).unwrap();
        assert_eq!(parsed.header.frame_count, 4096);
        assert_eq!(parsed.header.osr, 64);
        assert_eq!(parsed.metadata["source"]["container"], "FLAC");
        assert_eq!(parsed.metadata["source"]["file_name"],
                   flac.file_name().unwrap().to_str().unwrap());
        assert_eq!(parsed.metadata["source"]["tags"]["TITLE"], "BDS Native FLAC Fixture");
        assert_eq!(parsed.metadata["source"]["tags"]["ARTIST"], "Automated Test");
        assert_eq!(parsed.metadata["source"]["tags"]["GENRE"], "Test");
        assert_eq!(parsed.metadata["album_art"]["type"], 0, "FFmpeg fixture is encoded as the FLAC Other picture type");
        assert_eq!(parsed.metadata["album_art"]["mime_type"], "image/png");
        assert!(!parsed.metadata["album_art"]["data_base64"].as_str().unwrap().is_empty());

        let mut decoder = bds_core::decoder::BdsStreamDecoder::new(std::io::Cursor::new(bytes))
            .expect("BDS decoder must accept converted FLAC");
        let mut decoded_frames = 0u64;
        while let Some(block) = decoder.read_next_block(511).unwrap() {
            assert!(block.left.iter().chain(&block.right).all(|sample| sample.is_finite()));
            decoded_frames += block.left.len() as u64;
        }
        assert_eq!(decoded_frames, 4096);
        for path in [&wav, &flac, &cover, &output] { remove_if_exists(path); }
    }

    #[test]
    fn cancellation_before_conversion_does_not_create_output() {
        let input = unique_path("wav");
        let output = unique_path("bds");
        let spec = WavSpec { channels: 2, sample_rate: 48_000, bits_per_sample: 16, sample_format: SampleFormat::Int };
        {
            let mut writer = WavWriter::create(&input, spec).unwrap();
            for _ in 0..8192 {
                writer.write_sample(1234i16).unwrap();
                writer.write_sample(-1234i16).unwrap();
            }
            writer.finalize().unwrap();
        }
        let control = ConversionControl::new();
        control.cancel();
        let result = convert_wav_to_bds_controlled(&input, &output, Profile::Bds4, 16, &control);
        assert!(result.unwrap_err().contains("cancelled"));
        assert!(!output.exists());
        let partial = output.with_extension("bds.partial");
        assert!(!partial.exists());
        fs::remove_file(input).unwrap();
    }

}
