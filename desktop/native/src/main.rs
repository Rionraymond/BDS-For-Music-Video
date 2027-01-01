#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VolumePath {
    Hardware,
    Software,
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
                // Hardware volume changes the DAC/analog output without changing PCM samples.
                self.output_rate_hz = self.source_rate_hz;
                self.gain_unity = true;
                self.dsp_disabled = true;
                self.sample_conversion_disabled = true;
            }
            VolumePath::Software => {
                // Compatibility path: target the DAC's highest supported rate.
                // Resampling and digital attenuation mean this path is not bit-perfect.
                self.output_rate_hz = self.dac_max_rate_hz;
                self.sample_conversion_disabled = false;
            }
        }
    }

    fn is_bit_perfect(&self) -> bool {
        self.volume_path == VolumePath::Hardware
            && self.source_rate_hz == self.output_rate_hz
            && self.source_channels == self.output_channels
            && self.gain_unity
            && self.dsp_disabled
            && self.sample_conversion_disabled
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

struct BdsVideoApp {
    policy: OutputPolicy,
    selected_file: String,
    volume_db: f32,
    muted: bool,
    hardware_volume_available: bool,
}

impl Default for BdsVideoApp {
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
            policy,
            selected_file: "No media selected".to_owned(),
            volume_db: 0.0,
            muted: false,
            // Until a real device backend detects this capability, default safely to false.
            hardware_volume_available: false,
        }
    }
}

impl eframe::App for BdsVideoApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.heading("BDS Video");
            ui.label("Native desktop foundation · experimental");
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(12.0);
            ui.heading("Media workspace");
            ui.label(&self.selected_file);
            ui.label("Native media open, demux, decode and playback are not connected yet.");

            ui.separator();
            ui.heading("Audio output policy");
            ui.label("Automatic policy: use verified hardware volume for bit-perfect output; otherwise use software volume and the DAC's highest supported sample rate.");
            ui.horizontal(|ui| {
                ui.label("Volume path:");
                ui.selectable_value(&mut self.policy.volume_path, VolumePath::Hardware, "Hardware · bit-perfect");
                ui.selectable_value(&mut self.policy.volume_path, VolumePath::Software, "Software · compatibility");
            });

            ui.horizontal(|ui| {
                ui.label("Hardware volume detected:");
                ui.checkbox(&mut self.hardware_volume_available, "Device reports hardware volume support");
            });
            if self.policy.volume_path == VolumePath::Hardware && !self.hardware_volume_available {
                ui.colored_label(egui::Color32::YELLOW, "Hardware volume is not verified. Select software volume for adjustable volume, or keep output fixed at 0 dB.");
            }

            self.policy.configure();
            if self.policy.volume_path == VolumePath::Hardware {
                ui.label("Bit-perfect path: source-native sample rate, unchanged PCM samples, DSP off, unity digital gain. Volume is delegated to verified hardware.");
                ui.add_enabled(false, egui::Slider::new(&mut self.volume_db, -60.0..=0.0).text("Hardware volume (dB)"));
            } else {
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.volume_db, -60.0..=0.0).text("Software volume (dB)"));
                    if ui.button(if self.muted { "Unmute" } else { "Mute" }).clicked() {
                        self.muted = !self.muted;
                    }
                });
                let linear = if self.muted { 0.0 } else { 10.0_f32.powf(self.volume_db / 20.0) };
                ui.label(format!("Digital gain: {:.4} · {}", linear, if self.muted { "muted" } else { "active" }));
                ui.label("Compatibility path: software volume is adjustable; output is resampled to the DAC's maximum supported rate. This is not bit-perfect.");
            }

            ui.separator();
            ui.heading("Device capability (preview)");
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
                Ok(()) if self.policy.is_bit_perfect() => {
                    ui.colored_label(egui::Color32::LIGHT_GREEN, "Bit-perfect policy checks passed");
                }
                Ok(()) => {
                    ui.colored_label(egui::Color32::YELLOW, "Compatibility policy checks passed · not bit-perfect");
                }
                Err(reason) => {
                    ui.colored_label(egui::Color32::RED, format!("Output unavailable: {reason}"));
                }
            }
            ui.label("Policy preview only: device detection, resampling, volume routing and playback backend are not connected yet.");
            ui.separator();
            ui.label("Next integration: device capability detection → BDS decoder → WASAPI exclusive/shared backend → output capture verification.");
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("BDS Video")
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([840.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "BDS Video",
        options,
        Box::new(|_cc| Ok(Box::<BdsVideoApp>::default())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
