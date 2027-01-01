#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputMode {
    BitPerfect,
    Compatibility,
}

#[derive(Debug, Clone, Copy)]
struct BitPerfectPolicy {
    enabled: bool,
    source_rate_hz: u32,
    output_rate_hz: u32,
    source_channels: u16,
    output_channels: u16,
    gain_unity: bool,
    dsp_disabled: bool,
    sample_conversion_disabled: bool,
}

impl BitPerfectPolicy {
    fn evaluate(self) -> Result<(), &'static str> {
        if !self.enabled {
            return Err("Bit-perfect mode is disabled");
        }
        if self.source_rate_hz != self.output_rate_hz {
            return Err("Output device sample rate does not match the source");
        }
        if self.source_channels != self.output_channels {
            return Err("Output channel layout does not match the source");
        }
        if !self.gain_unity || !self.dsp_disabled || !self.sample_conversion_disabled {
            return Err("A signal-processing stage would alter the source samples");
        }
        Ok(())
    }
}

struct BdsVideoApp {
    mode: OutputMode,
    policy: BitPerfectPolicy,
    selected_file: String,
    volume_db: f32,
    muted: bool,
}

impl Default for BdsVideoApp {
    fn default() -> Self {
        Self {
            mode: OutputMode::BitPerfect,
            policy: BitPerfectPolicy {
                enabled: true,
                source_rate_hz: 48_000,
                output_rate_hz: 48_000,
                source_channels: 2,
                output_channels: 2,
                gain_unity: true,
                dsp_disabled: true,
                sample_conversion_disabled: true,
            },
            selected_file: "No media selected".to_owned(),
            volume_db: 0.0,
            muted: false,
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
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.mode, OutputMode::BitPerfect, "Bit-perfect");
                ui.selectable_value(&mut self.mode, OutputMode::Compatibility, "Compatibility");
            });

            self.policy.enabled = self.mode == OutputMode::BitPerfect;
            ui.checkbox(&mut self.policy.dsp_disabled, "Disable DSP processing");
            ui.checkbox(&mut self.policy.gain_unity, "Unity gain (0 dB)");
            ui.checkbox(&mut self.policy.sample_conversion_disabled, "Disable sample conversion");

            ui.separator();
            ui.heading("Volume control");
            if self.mode == OutputMode::BitPerfect {
                ui.add_enabled(false, egui::Slider::new(&mut self.volume_db, -60.0..=0.0).text("Digital volume (dB)"));
                ui.label("Locked at 0 dB in bit-perfect mode. Digital attenuation changes the PCM samples.");
                ui.label("If the DAC/driver exposes a genuine hardware volume control, a future device backend can use it without changing the audio samples.");
            } else {
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.volume_db, -60.0..=0.0).text("Volume (dB)"));
                    if ui.button(if self.muted { "Unmute" } else { "Mute" }).clicked() {
                        self.muted = !self.muted;
                    }
                });
                let linear = if self.muted { 0.0 } else { 10.0_f32.powf(self.volume_db / 20.0) };
                ui.label(format!("Digital attenuation: {:.1} dB · linear gain {:.4}", if self.muted { f32::NEG_INFINITY } else { self.volume_db }, linear));
                ui.label("This software volume is convenient for DACs without hardware controls, but this mode is not bit-perfect.");
            }
            ui.horizontal(|ui| {
                ui.label("Source rate:");
                ui.add(egui::DragValue::new(&mut self.policy.source_rate_hz).range(8_000..=768_000).suffix(" Hz"));
                ui.label("Output rate:");
                ui.add(egui::DragValue::new(&mut self.policy.output_rate_hz).range(8_000..=768_000).suffix(" Hz"));
            });
            ui.horizontal(|ui| {
                ui.label("Source channels:");
                ui.add(egui::DragValue::new(&mut self.policy.source_channels).range(1..=32));
                ui.label("Output channels:");
                ui.add(egui::DragValue::new(&mut self.policy.output_channels).range(1..=32));
            });

            match self.policy.evaluate() {
                Ok(()) => {
                    ui.colored_label(egui::Color32::LIGHT_GREEN, "Policy checks passed");
                    ui.label("This validates configuration only; it does not yet prove bit-perfect device output.");
                }
                Err(reason) => {
                    ui.colored_label(egui::Color32::YELLOW, format!("Bit-perfect unavailable: {reason}"));
                }
            }

            ui.separator();
            ui.label("Next integration: BDS decoder → integer PCM transport → WASAPI exclusive-mode backend → loopback/capture verification.");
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

    fn valid_policy() -> BitPerfectPolicy {
        BitPerfectPolicy {
            enabled: true,
            source_rate_hz: 96_000,
            output_rate_hz: 96_000,
            source_channels: 2,
            output_channels: 2,
            gain_unity: true,
            dsp_disabled: true,
            sample_conversion_disabled: true,
        }
    }

    #[test]
    fn bit_perfect_policy_accepts_unchanged_transport_configuration() {
        assert_eq!(valid_policy().evaluate(), Ok(()));
    }

    #[test]
    fn bit_perfect_policy_rejects_sample_rate_conversion() {
        let mut policy = valid_policy();
        policy.output_rate_hz = 48_000;
        assert_eq!(policy.evaluate(), Err("Output device sample rate does not match the source"));
    }

    #[test]
    fn bit_perfect_policy_rejects_processing() {
        let mut policy = valid_policy();
        policy.dsp_disabled = false;
        assert_eq!(policy.evaluate(), Err("A signal-processing stage would alter the source samples"));
    }

    #[test]
    fn bit_perfect_policy_rejects_channel_remapping() {
        let mut policy = valid_policy();
        policy.output_channels = 6;
        assert_eq!(policy.evaluate(), Err("Output channel layout does not match the source"));
    }
}
