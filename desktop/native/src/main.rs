#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

mod audio_devices;
mod audio_playback;
mod wav_conversion;
mod video_inspection;
mod mp4_demux;
mod video_audio_assembly;
mod media_assembly;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModulePage { Home, Converter, Player, Video, Settings }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VolumePath { Hardware, Software }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VideoDurationMode { MatchAudio, MatchVisual, Explicit }

fn format_playback_position(position_ns: u64) -> String {
    let total_seconds = position_ns / 1_000_000_000;
    let hours = total_seconds / 3_600;
    let minutes = (total_seconds % 3_600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

#[derive(Debug, Clone, Copy)]
struct OutputPolicy {
    volume_path: VolumePath,
    source_rate_hz: u32,
    dac_max_rate_hz: u32,
    output_rate_hz: u32,
    source_channels: u16,
    output_channels: u16,
    gain_unity: bool,
    dsp_disabled: bool,
    sample_conversion_disabled: bool,
}

impl OutputPolicy {
    fn configure(&mut self) {
        match self.volume_path {
            VolumePath::Hardware => {
                self.output_rate_hz = self.source_rate_hz;
                self.gain_unity = true;
                self.dsp_disabled = true;
                self.sample_conversion_disabled = true;
            }
            VolumePath::Software => {
                self.output_rate_hz = self.dac_max_rate_hz;
                self.sample_conversion_disabled = false;
            }
        }
    }

    fn is_bit_perfect(&self) -> bool {
        self.volume_path == VolumePath::Hardware
            && self.source_rate_hz == self.output_rate_hz
            && self.source_channels == self.output_channels
            && self.gain_unity && self.dsp_disabled && self.sample_conversion_disabled
    }

    fn evaluate(&self) -> Result<(), &'static str> {
        if self.output_rate_hz > self.dac_max_rate_hz {
            return Err("Selected output rate exceeds the DAC capability");
        }
        if self.source_channels != self.output_channels {
            return Err("Output channel layout does not match the source");
        }
        if self.volume_path == VolumePath::Hardware && !self.is_bit_perfect() {
            return Err("Hardware-volume bit-perfect path has altered the source format");
        }
        Ok(())
    }
}

struct BdsStudioApp {
    page: ModulePage,
    policy: OutputPolicy,
    selected_file: String,
    volume_db: f32,
    muted: bool,
    hardware_volume_available: bool,
    bds_inspection: Option<String>,
    inspection_error: Option<String>,
    selected_path: Option<PathBuf>,
    decode_preview: Option<String>,
    active_font_path: Option<PathBuf>,
    active_font_name: String,
    font_status: Option<String>,
    font_initialized: bool,
    available_fonts: Vec<(String, PathBuf)>,
    audio_devices_initialized: bool,
    output_devices: Vec<audio_devices::OutputDeviceInfo>,
    output_device_status: Option<String>,
    playback: Option<audio_playback::AudioPlayback>,
    playback_status: Option<String>,
    converter_profile: bds_core::Profile,
    converter_bit_depth: u8,
    converter_status: Option<String>,
    converter_receiver: Option<Receiver<Result<wav_conversion::ConversionReport, String>>>,
    converter_control: Option<Arc<wav_conversion::ConversionControl>>,
    album_art_rgba: Option<(usize, usize, Vec<u8>)>,
    album_art_texture: Option<egui::TextureHandle>,
    embedded_lyrics: Option<String>,
    video_file: Option<PathBuf>,
    video_inspection: Option<String>,
    video_demux_summary: Option<String>,
    video_error: Option<String>,
    video_preview_receiver: Option<Receiver<Result<(usize, usize, Vec<u8>), String>>>,
    video_preview_texture: Option<egui::TextureHandle>,
    video_preview_status: Option<String>,
    video_assembly_status: Option<String>,
    media_assembly_receiver: Option<Receiver<(String, Option<Result<media_assembly::AssemblyReport, String>>)>>,
    video_audio_offset_ms: i64,
    video_duration_mode: VideoDurationMode,
    video_explicit_duration_seconds: u32,
    video_hold_last_frame: bool,
    video_compatibility_bitrate_kbps: u32,
    media_assembly_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    theme_initialized: bool,
}

impl Default for BdsStudioApp {
    fn default() -> Self {
        let mut policy = OutputPolicy {
            volume_path: VolumePath::Hardware,
            source_rate_hz: 48_000,
            dac_max_rate_hz: 384_000,
            output_rate_hz: 48_000,
            source_channels: 2,
            output_channels: 2,
            gain_unity: true,
            dsp_disabled: true,
            sample_conversion_disabled: true,
        };
        policy.configure();
        Self {
            page: ModulePage::Home,
            policy,
            selected_file: "No media selected".to_owned(),
            volume_db: 0.0,
            muted: false,
            hardware_volume_available: false,
            bds_inspection: None,
            inspection_error: None,
            selected_path: None,
            decode_preview: None,
            active_font_path: None,
            active_font_name: "Default".to_owned(),
            font_status: None,
            font_initialized: false,
            available_fonts: Vec::new(),
            audio_devices_initialized: false,
            output_devices: Vec::new(),
            output_device_status: None,
            playback: None,
            playback_status: None,
            converter_profile: bds_core::Profile::Bds8,
            converter_bit_depth: 24,
            converter_status: None,
            converter_receiver: None,
            converter_control: None,
            album_art_rgba: None,
            album_art_texture: None,
            embedded_lyrics: None,
            video_file: None,
            video_inspection: None,
            video_demux_summary: None,
            video_error: None,
            video_preview_receiver: None,
            video_preview_texture: None,
            video_preview_status: None,
            video_assembly_status: None,
            media_assembly_receiver: None,
            video_audio_offset_ms: 0,
            video_duration_mode: VideoDurationMode::MatchAudio,
            video_explicit_duration_seconds: 180,
            video_hold_last_frame: true,
            video_compatibility_bitrate_kbps: 96,
            media_assembly_cancel: None,
            theme_initialized: false,
        }
    }
}

impl BdsStudioApp {
    fn font_directory() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
            .unwrap_or_else(std::env::temp_dir);
        base.join("BDS Studio").join("fonts")
    }

    fn font_settings_path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
            .unwrap_or_else(std::env::temp_dir);
        base.join("BDS Studio").join("font-selection.txt")
    }

    fn apply_selected_font(&mut self, ctx: &egui::Context) {
        let Some(path) = self.active_font_path.clone() else {
            self.active_font_name = "Default".to_owned();
            ctx.set_fonts(egui::FontDefinitions::default());
            self.font_status = Some("Using BDS Studio default font.".to_owned());
            return;
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let name = self.active_font_name.clone();
                let mut definitions = egui::FontDefinitions::default();
                definitions.font_data.insert(
                    name.clone(),
                    std::sync::Arc::new(egui::FontData::from_owned(bytes)),
                );
                definitions.families.entry(egui::FontFamily::Proportional)
                    .or_default().insert(0, name.clone());
                definitions.families.entry(egui::FontFamily::Monospace)
                    .or_default().insert(0, name);
                ctx.set_fonts(definitions);
                self.font_status = Some(format!("Loaded font: {}", path.display()));
            }
            Err(error) => self.font_status = Some(format!("Could not load font: {error}")),
        }
    }

    fn import_font(&mut self, ctx: &egui::Context) {
        let Some(source) = rfd::FileDialog::new()
            .add_filter("Font files", &["ttf", "otf"])
            .pick_file() else { return; };
        let Some(extension) = source.extension().and_then(|value| value.to_str()) else {
            self.font_status = Some("Unsupported font file. Choose a .ttf or .otf file.".to_owned());
            return;
        };
        if !["ttf", "otf"].iter().any(|value| extension.eq_ignore_ascii_case(value)) {
            self.font_status = Some("Unsupported font file. Choose a .ttf or .otf file.".to_owned());
            return;
        }
        let Some(file_name) = source.file_name() else { return; };
        let destination_dir = Self::font_directory();
        let result = (|| -> Result<PathBuf, String> {
            std::fs::create_dir_all(&destination_dir).map_err(|e| e.to_string())?;
            let destination = destination_dir.join(file_name);
            std::fs::copy(&source, &destination).map_err(|e| e.to_string())?;
            // Validate that the file is readable before selecting it. egui performs
            // the actual font parsing when the definitions are applied.
            let bytes = std::fs::read(&destination).map_err(|e| e.to_string())?;
            if bytes.len() < 12 || &bytes[..4] != b"\x00\x01\x00\x00" && &bytes[..4] != b"OTTO" {
                return Err("The selected file does not appear to be a supported TrueType/OpenType font.".to_owned());
            }
            Ok(destination)
        })();
        match result {
            Ok(path) => {
                self.active_font_name = source.file_stem().and_then(|s| s.to_str())
                    .unwrap_or("Imported font").to_owned();
                self.active_font_path = Some(path.clone());
                self.refresh_available_fonts();
                if let Some(parent) = Self::font_settings_path().parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(Self::font_settings_path(), path.to_string_lossy().as_bytes());
                self.apply_selected_font(ctx);
            }
            Err(error) => self.font_status = Some(format!("Font import failed: {error}")),
        }
    }

    fn refresh_available_fonts(&mut self) {
        self.available_fonts.clear();
        let directory = Self::font_directory();
        let Ok(entries) = std::fs::read_dir(directory) else { return; };
        for entry in entries.flatten() {
            let path = entry.path();
            let supported = path.extension().and_then(|value| value.to_str())
                .map(|value| value.eq_ignore_ascii_case("ttf") || value.eq_ignore_ascii_case("otf"))
                .unwrap_or(false);
            if !supported || !path.is_file() { continue; }
            let name = path.file_stem().and_then(|value| value.to_str())
                .unwrap_or("Imported font").to_owned();
            self.available_fonts.push((name, path));
        }
        self.available_fonts.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    }

    fn initialize_font(&mut self, ctx: &egui::Context) {
        if self.font_initialized { return; }
        self.font_initialized = true;
        self.refresh_available_fonts();
        if let Ok(path) = std::fs::read_to_string(Self::font_settings_path()) {
            let path = PathBuf::from(path.trim());
            if path.is_file() {
                self.active_font_name = path.file_stem().and_then(|s| s.to_str())
                    .unwrap_or("Imported font").to_owned();
                self.active_font_path = Some(path);
                self.apply_selected_font(ctx);
            }
        }
    }

    fn font_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Typography");
        ui.label("Choose the application font or import your own TrueType/OpenType font.");
        let options = self.available_fonts.clone();
        let mut selected = self.active_font_path.clone();
        egui::ComboBox::from_label("Font family")
            .selected_text(self.active_font_name.clone())
            .show_ui(ui, |ui| {
                if ui.selectable_value(&mut selected, None, "Default").clicked() {}
                for (name, path) in &options {
                    ui.selectable_value(&mut selected, Some(path.clone()), name);
                }
            });
        if selected != self.active_font_path {
            self.active_font_path = selected;
            self.active_font_name = self.active_font_path.as_ref()
                .and_then(|path| path.file_stem()).and_then(|value| value.to_str())
                .unwrap_or("Default").to_owned();
            if let Some(path) = &self.active_font_path {
                let _ = std::fs::write(Self::font_settings_path(), path.to_string_lossy().as_bytes());
            } else {
                let _ = std::fs::remove_file(Self::font_settings_path());
            }
            self.apply_selected_font(ctx);
        }
        ui.horizontal(|ui| {
            if ui.button("Import font (.ttf / .otf)…").clicked() {
                self.import_font(ctx);
            }
            if ui.button("Use default font").clicked() {
                self.active_font_path = None;
                self.active_font_name = "Default".to_owned();
                let _ = std::fs::remove_file(Self::font_settings_path());
                ctx.set_fonts(egui::FontDefinitions::default());
                self.refresh_available_fonts();
                self.font_status = Some("Using BDS Studio default font.".to_owned());
            }
        });
        ui.label(format!("Selected font: {}", self.active_font_name));
        if let Some(status) = &self.font_status { ui.weak(status); }
        ui.weak("Imported fonts are copied to %APPDATA%/BDS Studio/fonts and remembered between launches. The bundled SDK_SC_Web Heavy font will be added to the built-in font list in a later portable build.");
    }

    fn start_wav_conversion(&mut self) {
        if self.converter_receiver.is_some() {
            self.converter_status = Some("A conversion job is already running.".to_owned());
            return;
        }
        let Some(input_path) = rfd::FileDialog::new()
            .add_filter("Supported audio", &["wav", "wave", "flac"])
            .pick_file() else { return; };
        let suggested_name = input_path.file_stem()
            .and_then(|name| name.to_str())
            .map(|name| format!("{name}.bds"))
            .unwrap_or_else(|| "converted.bds".to_owned());
        let Some(output_path) = rfd::FileDialog::new()
            .add_filter("BDS audio", &["bds"])
            .set_file_name(&suggested_name)
            .save_file() else { return; };

        let profile = self.converter_profile;
        let bit_depth = self.converter_bit_depth;
        let (sender, receiver) = mpsc::channel();
        let control = Arc::new(wav_conversion::ConversionControl::new());
        let worker_control = Arc::clone(&control);
        self.converter_control = Some(control);
        self.converter_receiver = Some(receiver);
        self.converter_status = Some(format!("Preparing {} → BDS conversion…", input_path.display()));
        thread::spawn(move || {
            let is_flac = input_path.extension().and_then(|value| value.to_str())
                .map(|value| value.eq_ignore_ascii_case("flac")).unwrap_or(false);
            let result = if is_flac {
                wav_conversion::convert_flac_to_bds_controlled(
                    &input_path, &output_path, profile, bit_depth, &worker_control,
                )
            } else {
                wav_conversion::convert_wav_to_bds_controlled(
                    &input_path, &output_path, profile, bit_depth, &worker_control,
                )
            };
            let _ = sender.send(result);
        });
    }

    fn refresh_converter_status(&mut self) {
        let received = match self.converter_receiver.as_ref() {
            Some(receiver) => match receiver.try_recv() {
                Ok(result) => Some(Some(result)),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(None),
            },
            None => None,
        };
        if let Some(received) = received {
            self.converter_receiver = None;
            self.converter_control = None;
            self.converter_status = Some(match received {
                Some(Ok(report)) => format!(
                    "Conversion complete · {} · {} Hz · {}-bit output · {} · {:.2} MiB",
                    report.output_path.display(),
                    report.sample_rate,
                    report.output_bit_depth,
                    match report.profile {
                        bds_core::Profile::Bds4 => "BDS4",
                        bds_core::Profile::Bds8 => "BDS8",
                        bds_core::Profile::Bds16 => "BDS16",
                    },
                    report.output_bytes as f64 / (1024.0 * 1024.0)
                ),
                Some(Err(error)) => format!("Conversion failed: {error}"),
                None => "Conversion worker stopped unexpectedly.".to_owned(),
            });
        }
    }

    fn choose_bds_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("BDS audio", &["bds"])
            .pick_file()
        {
            self.inspect_bds_file(path);
        }
    }

    fn decode_base64(value: &str) -> Option<Vec<u8>> {
        if value.is_empty() || value.len() % 4 != 0 || value.len() > 16 * 1024 * 1024 { return None; }
        let mut output = Vec::with_capacity(value.len() / 4 * 3);
        let mut chunk = [0u8; 4];
        let mut count = 0usize;
        for byte in value.bytes() {
            let decoded = match byte {
                b'A'..=b'Z' => byte - b'A',
                b'a'..=b'z' => byte - b'a' + 26,
                b'0'..=b'9' => byte - b'0' + 52,
                b'+' => 62, b'/' => 63, b'=' => 64,
                _ => return None,
            };
            chunk[count] = decoded;
            count += 1;
            if count == 4 {
                if chunk[0] >= 64 || chunk[1] >= 64 || (chunk[2] == 64 && chunk[3] != 64) { return None; }
                output.push((chunk[0] << 2) | (chunk[1] >> 4));
                if chunk[2] != 64 {
                    output.push((chunk[1] << 4) | (chunk[2] >> 2));
                    if chunk[3] != 64 { output.push((chunk[2] << 6) | chunk[3]); }
                }
                count = 0;
            }
        }
        Some(output)
    }

    fn load_embedded_metadata(&mut self, metadata: &serde_json::Value) {
        self.album_art_rgba = None;
        self.album_art_texture = None;
        if let Some(art) = metadata.get("album_art") {
            let mime = art.get("mime_type").and_then(|v| v.as_str()).unwrap_or("");
            let encoded = art.get("data_base64").and_then(|v| v.as_str()).unwrap_or("");
            if matches!(mime, "image/jpeg" | "image/jpg" | "image/png" | "image/webp" | "image/gif") {
                if let Some(bytes) = Self::decode_base64(encoded) {
                    let dimensions = image::ImageReader::new(std::io::Cursor::new(bytes.as_slice()))
                        .with_guessed_format().ok().and_then(|reader| reader.into_dimensions().ok());
                    if let Some((width, height)) = dimensions {
                        let pixels = (width as u64).saturating_mul(height as u64);
                        if width > 0 && height > 0 && width <= 12_000 && height <= 12_000 && pixels <= 40_000_000 {
                            if let Ok(decoded) = image::load_from_memory(&bytes) {
                                let decoded = decoded.thumbnail(640, 640).to_rgba8();
                                let (width, height) = decoded.dimensions();
                                self.album_art_rgba = Some((width as usize, height as usize, decoded.into_raw()));
                            }
                        }
                    }
                }
            }
        }
        let tags = metadata.get("source").and_then(|v| v.get("tags")).or_else(|| metadata.get("tags"));
        let plain = metadata.get("lyrics_plain").or_else(|| metadata.get("lyrics"))
            .and_then(|v| v.as_str())
            .or_else(|| tags.and_then(|v| v.get("LYRICS")).and_then(|v| v.as_str()))
            .or_else(|| tags.and_then(|v| v.get("UNSYNCEDLYRICS")).and_then(|v| v.as_str()));
        let synced = metadata.get("lyrics_lrc").and_then(|v| v.as_str())
            .or_else(|| tags.and_then(|v| v.get("LYRICS_LRC")).and_then(|v| v.as_str()));
        self.embedded_lyrics = plain.or(synced).map(str::to_owned);
    }

    fn inspect_bds_file(&mut self, path: PathBuf) {
        self.album_art_rgba = None;
        self.album_art_texture = None;
        self.embedded_lyrics = None;
        self.selected_file = path.display().to_string();
        self.selected_path = Some(path.clone());
        self.bds_inspection = None;
        self.inspection_error = None;
        self.decode_preview = None;
        let result = (|| -> Result<String, String> {
            let file = std::fs::File::open(&path)
                .map_err(|error| format!("Cannot open BDS file: {error}"))?;
            let reader = bds_core::BdsStreamReader::new(file)
                .map_err(|error| format!("BDS1 header/metadata validation failed: {error}"))?;
            self.load_embedded_metadata(&reader.metadata);
            let header = reader.header;
            let profile = match header.profile() {
                bds_core::Profile::Bds4 => "BDS4",
                bds_core::Profile::Bds8 => "BDS8",
                bds_core::Profile::Bds16 => "BDS16",
            };
            Ok(format!(
                "BDS1 metadata valid · {} · {} Hz · {}-bit stereo · {} frames · {:.2} s · payload CRC32 is checked incrementally during full playback/decode",
                profile, header.sample_rate, header.bit_depth,
                header.frame_count,
                header.frame_count as f64 / header.sample_rate as f64
            ))
        })();
        match result {
            Ok(info) => self.bds_inspection = Some(info),
            Err(error) => self.inspection_error = Some(error),
        }
    }

    fn decode_one_second_preview(&mut self) {
        let Some(path) = self.selected_path.clone() else { return; };
        self.decode_preview = None;
        let result = (|| -> Result<String, String> {
            let file = std::fs::File::open(&path)
                .map_err(|error| format!("Cannot open BDS file: {error}"))?;
            let mut decoder = bds_core::decoder::BdsStreamDecoder::new(file)
                .map_err(|error| format!("Decoder initialization failed: {error}"))?;
            let sample_rate = decoder.sample_rate();
            let target_frames = decoder.declared_frames().min(sample_rate as u64);
            let mut frames = 0u64;
            let mut peak = 0.0f64;
            let mut sum_squares = 0.0f64;
            while frames < target_frames {
                let Some(block) = decoder.read_next_block(4096)
                    .map_err(|error| format!("BDS decode failed: {error}"))? else { break; };
                let take = (target_frames - frames).min(block.left.len() as u64) as usize;
                for (&left, &right) in block.left.iter().zip(&block.right).take(take) {
                    if !left.is_finite() || !right.is_finite() {
                        return Err("Decoded preview contains a non-finite sample".to_owned());
                    }
                    peak = peak.max(left.abs()).max(right.abs());
                    sum_squares += left * left + right * right;
                }
                frames += take as u64;
            }
            if frames == 0 { return Err("No PCM frames were decoded".to_owned()); }
            let rms = (sum_squares / (frames * 2) as f64).sqrt();
            Ok(format!(
                "Decoded {frames} PCM frames · peak {:.6} · RMS {:.6} · payload CRC32 is not fully checked by this short preview",
                peak, rms
            ))
        })();
        match result {
            Ok(summary) => self.decode_preview = Some(summary),
            Err(error) => self.decode_preview = Some(format!("Preview failed: {error}")),
        }
    }

    fn module_card(ui: &mut egui::Ui, title: &str, description: &str, status: &str) {
        ui.group(|ui| {
            ui.heading(title);
            ui.label(description);
            ui.add_space(4.0);
            ui.weak(status);
        });
    }

    fn start_playback(&mut self) {
        let Some(path) = self.selected_path.clone() else {
            self.playback_status = Some("Select a BDS file first.".to_owned());
            return;
        };
        self.stop_playback();
        match audio_playback::AudioPlayback::start(&path) {
            Ok(player) => {
                self.playback_status = Some(format!("Playing through the default output at {} Hz · shared mode · PCM output", player.sample_rate()));
                self.playback = Some(player);
            }
            Err(error) => self.playback_status = Some(error),
        }
    }

    fn toggle_pause(&mut self) {
        if let Some(player) = &self.playback {
            let paused = !player.is_paused();
            player.set_paused(paused);
            self.playback_status = Some(if paused { "Playback paused." } else { "Playback resumed." }.to_owned());
        }
    }

    fn stop_playback(&mut self) {
        if let Some(mut player) = self.playback.take() { player.stop(); }
        self.playback_status = Some("Playback stopped.".to_owned());
    }

    fn refresh_playback_status(&mut self) {
        let Some(player) = &self.playback else { return; };
        match player.status() {
            Ok((_queued, _finished, Some(error))) => {
                self.playback_status = Some(error);
                self.playback = None;
            }
            Ok((queued, true, None)) if queued == 0 => {
                self.playback_status = Some("Playback finished.".to_owned());
                self.playback = None;
            }
            Ok((queued, _, _)) => {
                let position = player.position_ns()
                    .map(format_playback_position)
                    .unwrap_or_else(|_| "--:--".to_owned());
                let state = if player.is_paused() { "Paused" } else { "Playing" };
                self.playback_status = Some(format!(
                    "{state} · {position} · {:.2} s buffered",
                    queued as f64 / player.sample_rate() as f64,
                ));
            }
            Err(error) => self.playback_status = Some(error),
        }
    }

    fn refresh_output_devices(&mut self) {
        match audio_devices::enumerate_output_devices() {
            Ok(devices) => {
                let count = devices.len();
                self.output_devices = devices;
                self.output_device_status = Some(format!("Detected {count} audio output device(s)."));
            }
            Err(error) => {
                self.output_devices.clear();
                self.output_device_status = Some(error);
            }
        }
    }

    fn audio_device_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Audio output devices");
        if ui.button("Refresh output devices").clicked() {
            self.refresh_output_devices();
        }
        if let Some(status) = &self.output_device_status {
            ui.weak(status);
        }
        if self.output_devices.is_empty() {
            ui.label("No output devices listed yet. Refresh the device list or check the Windows audio service.");
        } else {
            let devices = self.output_devices.clone();
            for device in devices {
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.strong(&device.name);
                        if device.is_default {
                            ui.colored_label(egui::Color32::LIGHT_GREEN, "Default");
                        }
                    });
                    for config in &device.supported_configs {
                        ui.weak(config);
                    }
                });
            }
        }
        ui.weak("Device listing is informational. Playback currently uses the default device in shared mode; listing does not prove exclusive/bit-perfect output.");
    }

    fn output_settings(&mut self, ui: &mut egui::Ui) {
        self.audio_device_settings(ui);
        ui.separator();
        ui.heading("Audio output policy");
        ui.label("Output policy preview. The CPAL shared-mode F32/I16/U16 backend is not bit-perfect; hardware-volume routing and DAC capability are not implemented.");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.policy.volume_path, VolumePath::Hardware, "Hardware volume · unverified");
            ui.selectable_value(&mut self.policy.volume_path, VolumePath::Software, "Software · compatibility");
        });
        ui.label("Hardware volume capability detection is not connected yet; the checkbox below is a development preview.");
        ui.checkbox(&mut self.hardware_volume_available, "Preview: DAC reports hardware volume support");

        self.policy.configure();
        if self.policy.volume_path == VolumePath::Hardware {
            if let Some(player) = &self.playback { player.set_gain(1.0); }
            ui.label("Planned source-native route only. No verified hardware-volume API is connected, and current CPAL playback remains shared-mode F32.");
            ui.add_enabled(false, egui::Slider::new(&mut self.volume_db, -60.0..=0.0).text("Hardware volume (dB)"));
            if !self.hardware_volume_available {
                ui.colored_label(egui::Color32::YELLOW, "No verified hardware volume yet. Adjustable volume is not available in this path.");
            }
        } else {
            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(&mut self.volume_db, -60.0..=0.0).text("Software volume (dB)"));
                if ui.button(if self.muted { "Unmute" } else { "Mute" }).clicked() {
                    self.muted = !self.muted;
                }
            });
            let gain = if self.muted { 0.0 } else { 10.0_f32.powf(self.volume_db / 20.0) };
            if let Some(player) = &self.playback { player.set_gain(gain); }
            ui.label(format!("Digital gain: {:.4} · {}", gain, if self.muted { "muted" } else { "active" }));
            ui.label("Software attenuation changes samples: this path is not bit-perfect.");
        }

        ui.separator();
        ui.heading("Device capability preview");
        ui.horizontal(|ui| {
            ui.label("Source rate:");
            ui.add(egui::DragValue::new(&mut self.policy.source_rate_hz).range(8_000..=768_000).suffix(" Hz"));
            ui.label("DAC maximum:");
            ui.add(egui::DragValue::new(&mut self.policy.dac_max_rate_hz).range(8_000..=768_000).suffix(" Hz"));
        });
        ui.horizontal(|ui| {
            ui.label("Source channels:");
            ui.add(egui::DragValue::new(&mut self.policy.source_channels).range(1..=32));
            ui.label("Output channels:");
            ui.add(egui::DragValue::new(&mut self.policy.output_channels).range(1..=32));
        });
        self.policy.configure();
        ui.label(format!("Selected output rate: {} Hz", self.policy.output_rate_hz));
        match self.policy.evaluate() {
            Ok(()) if self.policy.is_bit_perfect() => { ui.colored_label(egui::Color32::LIGHT_GREEN, "Source-preservation preview checks passed · backend unverified"); }
            Ok(()) => { ui.colored_label(egui::Color32::YELLOW, "Compatibility policy checks passed · not bit-perfect"); }
            Err(reason) => { ui.colored_label(egui::Color32::RED, format!("Output unavailable: {reason}")); }
        }
        ui.weak("The shared-mode playback backend supports F32/I16/U16 at the source rate. DAC detection, resampling, hardware volume, exclusive mode and captured-output bit-perfect verification are not implemented.");
    }
}

impl eframe::App for BdsStudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.theme_initialized {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = egui::Color32::from_rgb(20, 22, 27);
            visuals.window_fill = egui::Color32::from_rgb(25, 28, 34);
            visuals.extreme_bg_color = egui::Color32::from_rgb(13, 15, 19);
            visuals.faint_bg_color = egui::Color32::from_rgb(31, 34, 41);
            visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(29, 32, 39);
            visuals.widgets.noninteractive.fg_stroke.color = egui::Color32::from_rgb(218, 221, 229);
            visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(39, 43, 52);
            visuals.widgets.inactive.fg_stroke.color = egui::Color32::from_rgb(225, 227, 233);
            visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(54, 60, 72);
            visuals.widgets.hovered.fg_stroke.color = egui::Color32::WHITE;
            visuals.widgets.active.bg_fill = egui::Color32::from_rgb(190, 63, 68);
            visuals.widgets.active.fg_stroke.color = egui::Color32::WHITE;
            visuals.selection.bg_fill = egui::Color32::from_rgb(145, 48, 55);
            visuals.selection.stroke.color = egui::Color32::from_rgb(239, 105, 110);
            visuals.hyperlink_color = egui::Color32::from_rgb(225, 126, 128);
            visuals.window_stroke.color = egui::Color32::from_rgb(76, 83, 98);
            // Translucent surfaces suggest liquid glass; egui does not provide true backdrop blur.
            visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgba_unmultiplied(35, 39, 48, 226);
            visuals.widgets.noninteractive.bg_stroke.color = egui::Color32::from_rgba_unmultiplied(112, 122, 142, 105);
            visuals.widgets.inactive.bg_stroke.color = egui::Color32::from_rgb(67, 74, 88);
            visuals.widgets.hovered.bg_stroke.color = egui::Color32::from_rgb(145, 153, 171);
            let mut style = (*ctx.style()).clone();
            style.spacing.item_spacing = egui::vec2(10.0, 9.0);
            style.spacing.button_padding = egui::vec2(12.0, 8.0);
            style.spacing.indent = 18.0;
            ctx.set_style(style);
            ctx.set_visuals(visuals);
            self.theme_initialized = true;
        }
        self.initialize_font(ctx);
        self.refresh_playback_status();
        self.refresh_converter_status();
        if self.converter_receiver.is_some() || self.playback.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if !self.audio_devices_initialized {
            self.refresh_output_devices();
            self.audio_devices_initialized = true;
        }
        egui::TopBottomPanel::top("studio_header")
            .frame(egui::Frame::new().fill(egui::Color32::from_rgb(17, 19, 24)).inner_margin(egui::Margin::symmetric(18, 10)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("BDS").size(22.0).strong().color(egui::Color32::from_rgb(230, 91, 96)));
                    ui.heading(egui::RichText::new("STUDIO").size(19.0).strong());
                    ui.separator();
                    ui.label(egui::RichText::new(match self.page {
                        ModulePage::Home => "Overview",
                        ModulePage::Converter => "Audio conversion",
                        ModulePage::Player => "Music player",
                        ModulePage::Video => "Video workspace",
                        ModulePage::Settings => "Application settings",
                    }).color(egui::Color32::from_rgb(174, 180, 192)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new("PORTABLE BUILD").small().strong()
                            .color(egui::Color32::from_rgb(220, 165, 94)));
                        ui.separator();
                        ui.weak("Windows · Experimental");
                    });
                });
            });

        egui::SidePanel::left("module_navigation")
            .resizable(false)
            .exact_width(218.0)
            .frame(egui::Frame::new().fill(egui::Color32::from_rgb(17, 19, 24))
                .inner_margin(egui::Margin { left: 14, right: 14, top: 18, bottom: 12 }))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("navigation_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("B").size(25.0).strong()
                        .color(egui::Color32::from_rgb(230, 91, 96)));
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("BDS STUDIO").strong());
                        ui.label(egui::RichText::new("MEDIA WORKSPACE").small()
                            .color(egui::Color32::from_rgb(135, 143, 157)));
                    });
                });
                ui.add_space(24.0);
                ui.label(egui::RichText::new("LIBRARY").small().strong()
                    .color(egui::Color32::from_rgb(135, 143, 157)));
                ui.add_space(8.0);
                ui.selectable_value(&mut self.page, ModulePage::Home, "⌂   Overview");
                ui.add_space(18.0);
                ui.label(egui::RichText::new("WORKSPACES").small().strong()
                    .color(egui::Color32::from_rgb(135, 143, 157)));
                ui.add_space(8.0);
                ui.selectable_value(&mut self.page, ModulePage::Converter, "⇄   Converter");
                ui.selectable_value(&mut self.page, ModulePage::Player, "♫   Player");
                ui.selectable_value(&mut self.page, ModulePage::Video, "▣   Video");
                ui.add_space(14.0);
                ui.separator();
                ui.add_space(5.0);
                ui.selectable_value(&mut self.page, ModulePage::Settings, "⚙   Settings");
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.separator();
                    ui.label(egui::RichText::new("ONE APP · MODULAR ENGINES").small()
                        .color(egui::Color32::from_rgb(135, 143, 157)));
                    ui.label(egui::RichText::new("BDS Studio").strong());
                    ui.label(egui::RichText::new("Build 0.2 · Experimental").small()
                        .color(egui::Color32::from_rgb(220, 165, 94)));
                });
                    });
            });

        egui::TopBottomPanel::bottom("studio_status")
            .frame(egui::Frame::new().fill(egui::Color32::from_rgb(17, 19, 24))
                .inner_margin(egui::Margin::symmetric(16, 6)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (label, color) = if self.media_assembly_receiver.is_some() {
                        ("Export running", egui::Color32::from_rgb(220, 165, 94))
                    } else if self.playback.is_some() {
                        ("Audio session active", egui::Color32::from_rgb(112, 190, 145))
                    } else {
                        ("Ready", egui::Color32::from_rgb(135, 143, 157))
                    };
                    ui.label(egui::RichText::new("●").color(color));
                    ui.label(egui::RichText::new(label).small());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.weak("BDS1 · .bds");
                    });
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("workspace_content_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.add_space(10.0);
            match self.page {
                ModulePage::Home => {
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("YOUR MEDIA WORKSPACE").small().strong()
                        .color(egui::Color32::from_rgb(230, 105, 110)));
                    ui.heading(egui::RichText::new("Your creative space.").size(32.0).strong());
                    ui.label(egui::RichText::new("Audio conversion, music playback and video assembly — together in one place.")
                        .color(egui::Color32::from_rgb(174, 180, 192)));
                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("WORKSPACES").strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.weak("Choose a workspace to get started");
                        });
                    });
                    ui.add_space(8.0);
                    ui.columns(3, |columns| {
                        columns[0].group(|ui| {
                            ui.add_space(5.0);
                            ui.heading("⇄  Converter");
                            ui.label("Create BDS audio from supported WAV and FLAC sources.");
                            ui.add_space(10.0);
                            ui.weak("BDS4 · BDS8 · BDS16");
                            ui.add_space(8.0);
                            if ui.button("Open Converter  →").clicked() { self.page = ModulePage::Converter; }
                        });
                        columns[1].group(|ui| {
                            ui.add_space(5.0);
                            ui.heading("♫  Player");
                            ui.label("Inspect and listen to BDS tracks with embedded artwork and lyrics.");
                            ui.add_space(10.0);
                            ui.weak("BDS playback · metadata");
                            ui.add_space(8.0);
                            if ui.button("Open Player  →").clicked() { self.page = ModulePage::Player; }
                        });
                        columns[2].group(|ui| {
                            ui.add_space(5.0);
                            ui.heading("▣  Video");
                            ui.label("Inspect MP4 media and combine visuals with a soundtrack.");
                            ui.add_space(10.0);
                            ui.weak("MP4 · AAC compatibility export");
                            ui.add_space(8.0);
                            if ui.button("Open Video  →").clicked() { self.page = ModulePage::Video; }
                        });
                    });
                    ui.add_space(18.0);
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.heading("Build status");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.colored_label(egui::Color32::from_rgb(224, 174, 90), "EXPERIMENTAL");
                            });
                        });
                        ui.label("Windows portable package is generated by GitHub Actions. Playback, video preview and device-level output qualification are still in progress.");
                        ui.add_space(4.0);
                        ui.weak("One application · modular audio, playback and video engines");
                    });
                }
                ModulePage::Converter => {
                    ui.heading("BDS Converter");
                    ui.label("Create a BDS1 .bds file from a supported stereo audio source.");
                    ui.separator();
                    ui.group(|ui| {
                        ui.strong("Encoding profile");
                        ui.add_space(5.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label("BDS profile");
                            egui::ComboBox::from_id_salt("converter_profile")
                                .selected_text(match self.converter_profile {
                                    bds_core::Profile::Bds4 => "BDS4 · OSR32",
                                    bds_core::Profile::Bds8 => "BDS8 · OSR64",
                                    bds_core::Profile::Bds16 => "BDS16 · OSR128",
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.converter_profile, bds_core::Profile::Bds4, "BDS4 · OSR32");
                                    ui.selectable_value(&mut self.converter_profile, bds_core::Profile::Bds8, "BDS8 · OSR64");
                                    ui.selectable_value(&mut self.converter_profile, bds_core::Profile::Bds16, "BDS16 · OSR128");
                                });
                            ui.label("Output precision");
                            egui::ComboBox::from_id_salt("converter_bit_depth")
                                .selected_text(format!("{}-bit", self.converter_bit_depth))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.converter_bit_depth, 16, "16-bit");
                                    ui.selectable_value(&mut self.converter_bit_depth, 24, "24-bit");
                                });
                        });
                        ui.weak("BDS4 · OSR32   /   BDS8 · OSR64   /   BDS16 · OSR128");
                    });
                    ui.add_space(8.0);
                    ui.group(|ui| {
                        ui.strong("Source and conversion");
                        ui.label("Supported input: stereo PCM WAV or stereo FLAC. Multichannel sources are not yet supported.");
                        let running = self.converter_receiver.is_some();
                        if ui.add_enabled(!running, egui::Button::new("Choose source and convert…")).clicked() {
                            self.start_wav_conversion();
                        }
                        if running {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Conversion in progress");
                                if ui.button("Cancel").clicked() {
                                    if let Some(control) = &self.converter_control { control.cancel(); }
                                    self.converter_status = Some("Cancellation requested; cleaning temporary output…".to_owned());
                                }
                            });
                            if let Some(control) = &self.converter_control {
                                let (done, total) = control.progress();
                                if total > 0 {
                                    let fraction = (done as f32 / total as f32).clamp(0.0, 1.0);
                                    ui.add(egui::ProgressBar::new(fraction).text(format!("{:.1}% · {done} / {total} frames", fraction * 100.0)));
                                } else {
                                    ui.label("Preparing source…");
                                }
                            }
                        }
                        if let Some(status) = &self.converter_status {
                            ui.add_space(4.0);
                            ui.label(status);
                        }
                    });
                    ui.add_space(8.0);
                    ui.weak("No resampling, normalization or clipping is applied. The output retains the existing BDS1 container and .bds extension.");
                    ui.weak("Input support: stereo integer PCM WAV (16/24/32-bit), IEEE float32 WAV, and stereo FLAC (16/24/32-bit).");
                }
                ModulePage::Player => {
                    ui.horizontal(|ui| {
                        ui.heading("BDS Player");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Open BDS file…").clicked() { self.choose_bds_file(); }
                        });
                    });
                    ui.separator();
                    ui.group(|ui| {
                        ui.horizontal_top(|ui| {
                            if self.album_art_texture.is_none() {
                                if let Some((width, height, rgba)) = self.album_art_rgba.take() {
                                    let color_image = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                                    self.album_art_texture = Some(ui.ctx().load_texture("bds-album-art", color_image, egui::TextureOptions::LINEAR));
                                    // The GPU texture is now the retained copy; release the CPU RGBA buffer.
                                }
                            }
                            if let Some(texture) = &self.album_art_texture {
                                ui.add(egui::Image::new(texture).max_size(egui::vec2(250.0, 250.0)));
                            } else {
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(190.0, 190.0), egui::Sense::hover());
                                ui.painter().rect_filled(rect, 8.0, egui::Color32::from_rgb(38, 41, 46));
                                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "BDS\nAUDIO", egui::FontId::proportional(20.0), egui::Color32::from_gray(135));
                            }
                            ui.vertical(|ui| {
                                ui.strong("NOW SELECTED");
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new(&self.selected_file).size(18.0).strong());
                                ui.add_space(8.0);
                                if let Some(info) = &self.bds_inspection {
                                    ui.colored_label(egui::Color32::LIGHT_GREEN, info);
                                } else {
                                    ui.weak("Open a .bds file to inspect its stream and embedded metadata.");
                                }
                                if let Some(error) = &self.inspection_error {
                                    ui.colored_label(egui::Color32::RED, error);
                                }
                                if let Some(status) = &self.playback_status {
                                    ui.add_space(6.0);
                                    ui.label(status);
                                }
                            });
                        });
                        if let Some(player) = &self.playback {
                            let duration = player.duration_ns();
                            let position = player.position_ns().unwrap_or(0).min(duration);
                            let fraction = if duration > 0 { position as f32 / duration as f32 } else { 0.0 };
                            ui.add(egui::ProgressBar::new(fraction.clamp(0.0, 1.0))
                                .text(format!("{} / {}", format_playback_position(position), format_playback_position(duration))));
                        }
                        ui.add_space(8.0);
                        if self.selected_path.is_some() {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("▶  Play").clicked() { self.start_playback(); }
                                if let Some(player) = &self.playback {
                                    let label = if player.is_paused() { "Resume" } else { "Ⅱ  Pause" };
                                    if ui.button(label).clicked() { self.toggle_pause(); }
                                }
                                if ui.button("■  Stop").clicked() { self.stop_playback(); }
                                if ui.button("Decode 1-second PCM preview").clicked() { self.decode_one_second_preview(); }
                            });
                        }
                    });
                    if let Some(summary) = &self.decode_preview {
                        ui.colored_label(egui::Color32::LIGHT_GREEN, summary);
                    }
                    ui.add_space(8.0);
                    if let Some(lyrics) = &self.embedded_lyrics {
                        ui.collapsing("Embedded lyrics", |ui| {
                            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                                ui.label(egui::RichText::new(lyrics).text_style(egui::TextStyle::Body));
                            });
                        });
                    }
                    ui.collapsing("Audio output and playback path", |ui| {
                        ui.label("Current output uses the default shared-mode CPAL device. It requires a supported F32/I16/U16 format at the exact source sample rate; resampling, device selection and a verified bit-perfect path are not yet available.");
                        self.output_settings(ui);
                    });
                }
                ModulePage::Video => {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("VIDEO WORKSPACE").small().strong().color(egui::Color32::from_rgb(210, 105, 108)));
                    ui.heading(egui::RichText::new("BDS Video").size(26.0).strong());
                    ui.label("Inspect MP4 files and assemble a music video from a visual source and soundtrack.");
                    ui.add_space(10.0);
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.strong("Media inspection");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.weak("MP4 · M4V · MOV");
                            });
                        });
                        ui.label("Read container metadata and build a sample index for the first video track.");
                    });
                    if ui.button("Open MP4 file for inspection…").clicked() {
                        if let Some(path) = rfd::FileDialog::new().add_filter("MP4 video", &["mp4", "m4v", "mov"]).pick_file() {
                            self.video_file = Some(path.clone());
                            self.video_inspection = None;
                            self.video_demux_summary = None;
                            self.video_error = None;
                            self.video_preview_texture = None;
                            self.video_preview_status = Some("Decoding first preview frame…".to_owned());
                            let (preview_sender, preview_receiver) = mpsc::channel();
                            self.video_preview_receiver = Some(preview_receiver);
                            let preview_path = path.clone();
                            thread::spawn(move || {
                                let result = media_assembly::extract_first_frame_rgba(&preview_path);
                                let _ = preview_sender.send(result);
                            });
                            let result = (|| -> Result<String, String> {
                                let mut file = std::fs::File::open(&path).map_err(|e| format!("Cannot open video: {e}"))?;
                                let info = video_inspection::inspect_mp4(&mut file)?;
                                let duration = info.duration_ns.map(format_playback_position).unwrap_or_else(|| "unknown".to_owned());
                                let tracks = info.tracks.iter().map(|t| format!(
                                    "{} track · id {} · {}",
                                    t.kind,
                                    t.track_id.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
                                    match (t.width, t.height) { (Some(w), Some(h)) => format!("{w}×{h}"), _ => "dimensions n/a".into() }
                                )).collect::<Vec<_>>().join("\n");
                                Ok(format!("MP4 container recognized · brand {} · duration {} · {} track(s) · moov metadata {:.1} KiB\n{}",
                                    info.major_brand, duration, info.tracks.len(), info.moov_bytes as f64 / 1024.0, tracks))
                            })();
                            match result {
                                Ok(summary) => self.video_inspection = Some(summary),
                                Err(error) => self.video_error = Some(error),
                            }
                        }
                    }
                    if let Some(path) = &self.video_file { ui.label(path.display().to_string()); }
                    if self.video_inspection.is_some() && ui.button("Build sample index for first video track").clicked() {
                        let result = (|| -> Result<String, String> {
                            let path = self.video_file.as_ref().ok_or("No MP4 file selected")?;
                            let mut file = std::fs::File::open(path).map_err(|e| format!("Cannot open video: {e}"))?;
                            let info = video_inspection::inspect_mp4(&mut file)?;
                            let track = info.tracks.iter().find(|track| track.kind == "vide")
                                .or_else(|| info.tracks.first())
                                .ok_or("MP4 contains no indexed tracks")?;
                            let track_id = track.track_id.ok_or("Selected MP4 track has no track ID")?;
                            let table = mp4_demux::inspect_mp4_track_sample_table(&mut file, track_id)?;
                            let sync_count = table.samples.iter().filter(|sample| sample.is_sync).count();
                            let total_ticks = table.samples.last().map(|sample| sample.dts + sample.duration as u64).unwrap_or(0);
                            let duration = total_ticks as f64 / table.timescale as f64;
                            let first = table.samples.first().ok_or("Selected track has no samples")?;
                            Ok(format!(
                                "Sample index ready · track {} ({}) · codec {} · {} samples · {} sync samples · timescale {} Hz · {:.3} s · PTS includes ctts composition offsets (edit lists not yet applied) · first sample: offset {}, {} bytes",
                                table.track_id, table.handler, table.codec, table.samples.len(), sync_count,
                                table.timescale, duration, first.offset, first.size
                            ))
                        })();
                        self.video_demux_summary = Some(match result {
                            Ok(summary) => summary,
                            Err(error) => format!("Sample indexing failed: {error}"),
                        });
                    }
                    if let Some(summary) = &self.video_demux_summary {
                        ui.colored_label(egui::Color32::LIGHT_BLUE, summary);
                    }
                    if let Some(info) = &self.video_inspection {
                        ui.colored_label(egui::Color32::LIGHT_GREEN, info);
                    }
                    if let Some(error) = &self.video_error {
                        ui.colored_label(egui::Color32::RED, error);
                    }
                    if self.video_preview_receiver.is_some() {
                        ctx.request_repaint_after(std::time::Duration::from_millis(150));
                    }
                    let preview_update = self.video_preview_receiver.as_ref().and_then(|receiver| {
                        match receiver.try_recv() {
                            Ok(result) => Some(result),
                            Err(std::sync::mpsc::TryRecvError::Empty) => None,
                            Err(std::sync::mpsc::TryRecvError::Disconnected) =>
                                Some(Err("Preview decoder stopped before returning a frame".to_owned())),
                        }
                    });
                    if let Some(result) = preview_update {
                        self.video_preview_receiver = None;
                        match result {
                            Ok((width, height, rgba)) => {
                                let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                                self.video_preview_texture = Some(ctx.load_texture(
                                    "bds-video-static-preview", image, egui::TextureOptions::LINEAR
                                ));
                                self.video_preview_status = Some(format!("Static preview frame · {width}×{height}"));
                            }
                            Err(error) => {
                                self.video_preview_status = Some(format!("Preview unavailable: {error}"));
                            }
                        }
                    }
                    if self.media_assembly_receiver.is_some() {
                        ctx.request_repaint_after(std::time::Duration::from_millis(150));
                    }
                    let assembly_updates = self.media_assembly_receiver.as_ref()
                        .map(|receiver| receiver.try_iter().collect::<Vec<_>>())
                        .unwrap_or_default();
                    for (stage, result) in assembly_updates {
                        self.video_assembly_status = Some(stage);
                        if let Some(result) = result {
                            match result {
                                Ok(report) => {
                                    self.video_assembly_status = Some("Export complete: 100%".to_owned());
                                    self.video_demux_summary = Some(format!(
                                        "Export complete · {} · {:.2} minutes · {}{}",
                                        report.output_path.display(),
                                        report.duration_ms as f64 / 60_000.0,
                                        report.compatibility_audio,
                                        report.bds_sidecar.as_ref().map(|path| format!(" · BDS master retained: {}", path.display())).unwrap_or_default()
                                    ));
                                }
                                Err(error) => {
                                    self.video_assembly_status = Some("Export failed".to_owned());
                                    self.video_error = Some(error);
                                },
                            }
                            self.media_assembly_receiver = None;
                            self.media_assembly_cancel = None;
                        }
                    }
                    if let Some(status) = &self.video_assembly_status {
                        ui.colored_label(egui::Color32::LIGHT_BLUE, status);
                        if let Some(percent) = status.strip_prefix("Exporting MP4: ")
                            .and_then(|value| value.strip_suffix('%'))
                            .and_then(|value| value.parse::<f32>().ok()) {
                            ui.add(egui::ProgressBar::new((percent / 100.0).clamp(0.0, 0.99))
                                .text(format!("{percent:.0}%")));
                        } else if self.media_assembly_receiver.is_some() {
                            ui.spinner();
                        } else if status == "Export complete: 100%" {
                            ui.add(egui::ProgressBar::new(1.0).text("100% · verified and published"));
                        }
                    }
                    if self.media_assembly_receiver.is_some() && ui.button("Cancel export").clicked() {
                        if let Some(cancel) = &self.media_assembly_cancel {
                            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        self.video_assembly_status = Some("Cancelling export…".to_owned());
                    }
                    ui.add_space(12.0);
                    ui.group(|ui| {
                        ui.heading("Preview");
                        if let Some(texture) = &self.video_preview_texture {
                            ui.add(egui::Image::new(texture).max_size(egui::vec2(960.0, 540.0)));
                        } else if let Some(status) = &self.video_preview_status {
                            ui.label(status);
                        } else {
                            ui.label("Open an MP4 file in Media inspection to extract a preview frame.");
                        }
                        ui.weak("This is a static first-frame preview only. Real-time playback, seeking and a draggable timeline are not connected yet.");
                    });
                    ui.add_space(12.0);
                    ui.separator();
                    ui.heading(egui::RichText::new("Create music video").size(20.0).strong());
                    ui.label("Choose a visual source and soundtrack, adjust timing, then export a standard MP4 with AAC compatibility audio.");
                    ui.horizontal(|ui| {
                        ui.label("Audio offset (ms)");
                        ui.add(egui::DragValue::new(&mut self.video_audio_offset_ms).speed(10).range(-600_000..=600_000));
                    });
                    ui.group(|ui| {
                        ui.strong("Timeline settings");
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Output duration");
                            ui.radio_value(&mut self.video_duration_mode, VideoDurationMode::MatchAudio, "Match soundtrack");
                            ui.radio_value(&mut self.video_duration_mode, VideoDurationMode::MatchVisual, "Match visual");
                            ui.radio_value(&mut self.video_duration_mode, VideoDurationMode::Explicit, "Custom");
                        });
                        if self.video_duration_mode == VideoDurationMode::Explicit {
                            ui.horizontal(|ui| {
                                ui.label("Custom duration");
                                ui.add(egui::DragValue::new(&mut self.video_explicit_duration_seconds)
                                    .range(1..=86_400).speed(1).suffix(" seconds"));
                            });
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.label("When visual ends first");
                            ui.radio_value(&mut self.video_hold_last_frame, true, "Hold final frame");
                            ui.radio_value(&mut self.video_hold_last_frame, false, "Trim to duration");
                        });
                        ui.weak("Hold final frame applies to moving video when the selected output duration is longer. Still images are looped for the export duration.");
                    });
                    ui.horizontal(|ui| {
                        ui.label("AAC compatibility bitrate");
                        ui.add(egui::Slider::new(&mut self.video_compatibility_bitrate_kbps, 64..=192).suffix(" kbps"));
                    });
                    if ui.button("Assemble music video…").clicked() {
                        let visual = rfd::FileDialog::new()
                            .add_filter("Visual source", &["mp4", "m4v", "mov", "png", "jpg", "jpeg", "webp"])
                            .pick_file();
                        if let Some(visual_path) = visual {
                            let audio = rfd::FileDialog::new()
                                .add_filter("Soundtrack", &["bds", "wav", "wave", "flac", "mp3", "m4a", "aac", "ogg"])
                                .pick_file();
                            if let Some(audio_path) = audio {
                                let suggested = visual_path.file_stem().and_then(|v| v.to_str())
                                    .map(|v| format!("{v}-music-video.mp4"))
                                    .unwrap_or_else(|| "music-video.mp4".into());
                                if let Some(output_path) = rfd::FileDialog::new()
                                    .add_filter("MP4 video", &["mp4"])
                                    .set_file_name(&suggested).save_file() {
                                    let options = media_assembly::AssemblyOptions {
                                        visual_path, audio_path, output_path,
                                        audio_offset_ms: self.video_audio_offset_ms,
                                        duration_policy: match self.video_duration_mode {
                                            VideoDurationMode::MatchAudio => video_audio_assembly::DurationPolicy::MatchAudio,
                                            VideoDurationMode::MatchVisual => video_audio_assembly::DurationPolicy::MatchVideo,
                                            VideoDurationMode::Explicit => video_audio_assembly::DurationPolicy::Explicit(
                                                u64::from(self.video_explicit_duration_seconds) * 1_000
                                            ),
                                        },
                                        visual_tail_policy: if self.video_hold_last_frame {
                                            video_audio_assembly::VisualTailPolicy::HoldLastFrame
                                        } else {
                                            video_audio_assembly::VisualTailPolicy::TrimVideo
                                        },
                                        compatibility_audio_bitrate: format!("{}k", self.video_compatibility_bitrate_kbps),
                                    };
                                    self.video_error = None;
                                    self.video_assembly_status = Some("Preparing export…".to_owned());
                                    let (sender, receiver) = mpsc::channel();
                                    self.media_assembly_receiver = Some(receiver);
                                    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                                    self.media_assembly_cancel = Some(cancel.clone());
                                    thread::spawn(move || {
                                        let result = media_assembly::assemble_mp4_cancellable(&options, |stage| {
                                            let _ = sender.send((stage.to_owned(), None));
                                        }, cancel);
                                        let _ = sender.send(("Export finished".to_owned(), Some(result)));
                                    });
                                }
                            }
                        }
                    }
                    ui.weak("Soundtrack inputs: BDS, WAV, FLAC, MP3, M4A, AAC and OGG. A BDS source is decoded to temporary PCM for AAC compatibility encoding; the original .bds is retained as the high-quality master sidecar. A native BDS track inside MP4 is not yet specified.");
                    ui.add_space(8.0);
                    ui.weak("The current export creates a standard MP4 with AAC compatibility audio. When the source is BDS, its original .bds file remains separate and unchanged; native BDS-in-MP4 mapping is not yet specified.");
                    ui.weak("Video playback and live timeline preview are separate unfinished milestones; the current assembly path exports media without a real-time preview.");
                }
                ModulePage::Settings => {
                    ui.heading("Settings");
                    ui.label("Shared device and application settings");
                    ui.separator();
                    self.output_settings(ui);
                    ui.separator();
                    self.font_settings(ui, ctx);
                }
            }
                });
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("BDS Studio")
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "BDS Studio",
        options,
        Box::new(|_cc| Ok(Box::<BdsStudioApp>::default())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_position_format_is_minutes_and_seconds() {
        assert_eq!(format_playback_position(0), "00:00");
        assert_eq!(format_playback_position(61_999_999_999), "01:01");
        assert_eq!(format_playback_position(3_600_000_000_000), "01:00:00");
        assert_eq!(format_playback_position(3_661_000_000_000), "01:01:01");
    }

    fn policy(path: VolumePath) -> OutputPolicy {
        OutputPolicy {
            volume_path: path,
            source_rate_hz: 96_000,
            dac_max_rate_hz: 384_000,
            output_rate_hz: 96_000,
            source_channels: 2,
            output_channels: 2,
            gain_unity: true,
            dsp_disabled: true,
            sample_conversion_disabled: true,
        }
    }

    #[test]
    fn embedded_metadata_extracts_plain_and_synced_lyrics() {
        let mut app = BdsStudioApp::default();
        app.load_embedded_metadata(&serde_json::json!({
            "lyrics_plain": "First line\nSecond line",
            "source": { "tags": { "TITLE": "Test" } }
        }));
        assert_eq!(app.embedded_lyrics.as_deref(), Some("First line\nSecond line"));
    }

    #[test]
    fn base64_decoder_accepts_valid_payload_and_rejects_invalid_data() {
        assert_eq!(BdsStudioApp::decode_base64("aGVsbG8="), Some(b"hello".to_vec()));
        assert!(BdsStudioApp::decode_base64("aGVsbG8!").is_none());
        assert!(BdsStudioApp::decode_base64("abc").is_none());
    }

    #[test]
    fn hardware_volume_keeps_source_rate_and_bit_perfect() {
        let mut p = policy(VolumePath::Hardware);
        p.configure();
        assert_eq!(p.output_rate_hz, 96_000);
        assert!(p.is_bit_perfect());
        assert_eq!(p.evaluate(), Ok(()));
    }

    #[test]
    fn software_volume_targets_dac_maximum_rate_and_is_not_bit_perfect() {
        let mut p = policy(VolumePath::Software);
        p.configure();
        assert_eq!(p.output_rate_hz, 384_000);
        assert!(!p.is_bit_perfect());
        assert_eq!(p.evaluate(), Ok(()));
    }

    #[test]
    fn output_rate_above_dac_limit_is_rejected() {
        let mut p = policy(VolumePath::Hardware);
        p.dac_max_rate_hz = 48_000;
        p.configure();
        assert_eq!(p.evaluate(), Err("Selected output rate exceeds the DAC capability"));
    }

    #[test]
    fn channel_remapping_is_rejected() {
        let mut p = policy(VolumePath::Hardware);
        p.output_channels = 6;
        p.configure();
        assert_eq!(p.evaluate(), Err("Output channel layout does not match the source"));
    }
}
