//! Research-only 8x8x2 multistage decimator for BDS16 OSR128.
//! Each stage preserves the final PCM passband through 0.99*Nyquist and
//! rejects from that stage's post-decimation Nyquist.
//! This is an offline candidate, not wired into production.

use bds_core::dsp::{design_interpolator_for_rate, PolyphaseInterpolator};
use bds_core::modulator::{ModulatorConfig, TernaryModulator};

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let y = x * x / 4.0;
    for k in 1..256 {
        let k = k as f64;
        term *= y / (k * k);
        sum += term;
        if term <= sum * 1e-16 { break; }
    }
    sum
}

fn kaiser_beta(a: f64) -> f64 {
    if a > 50.0 { 0.1102 * (a - 8.7) }
    else if a >= 21.0 {
        0.5842 * (a - 21.0).powf(0.4) + 0.07886 * (a - 21.0)
    } else { 0.0 }
}

fn design_stage(sample_rate: f64, pass_hz: f64, stop_hz: f64, attenuation_db: f64) -> Vec<f64> {
    assert!(sample_rate > 0.0 && pass_hz > 0.0 && pass_hz < stop_hz && stop_hz < sample_rate / 2.0 + 1e-9);
    let delta = (stop_hz - pass_hz) / sample_rate;
    let order_f = ((attenuation_db - 8.0) / (2.285 * 2.0 * std::f64::consts::PI * delta)).ceil();
    let mut order = order_f as usize;
    if order % 2 != 0 { order += 1; }
    let mid = (order / 2) as isize;
    let cutoff = (pass_hz + stop_hz) / (2.0 * sample_rate);
    let beta = kaiser_beta(attenuation_db);
    let denom = bessel_i0(beta);
    let mut taps = Vec::with_capacity(order + 1);
    for n in 0..=order {
        let m = n as isize - mid;
        let x = m as f64;
        let sinc = if m == 0 { 2.0 * cutoff }
            else { (2.0 * std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * x) };
        let normalized = x / mid.max(1) as f64;
        let window = bessel_i0(beta * (1.0 - normalized * normalized).max(0.0).sqrt()) / denom;
        taps.push(sinc * window);
    }
    let sum: f64 = taps.iter().sum();
    for tap in &mut taps { *tap /= sum; }
    taps
}

fn decimate_by_factor(input: &[f64], taps: &[f64], factor: usize) -> Vec<f64> {
    assert!(factor >= 2);
    let mid = (taps.len() / 2) as isize;
    let output_len = input.len().div_ceil(factor);
    let mut output = vec![0.0; output_len];
    for (out_index, value) in output.iter_mut().enumerate() {
        let center = (out_index * factor) as isize;
        let mut sum = 0.0;
        for (tap_index, tap) in taps.iter().enumerate() {
            let source_index = center + tap_index as isize - mid;
            if source_index >= 0 && (source_index as usize) < input.len() {
                sum += tap * input[source_index as usize];
            }
        }
        *value = sum;
    }
    output
}

fn response_db(taps: &[f64], sample_rate: f64, frequency: f64) -> f64 {
    let mid = (taps.len() / 2) as f64;
    let mut real = 0.0;
    let mut imag = 0.0;
    for (index, tap) in taps.iter().enumerate() {
        let phase = -2.0 * std::f64::consts::PI * frequency
            * (index as f64 - mid) / sample_rate;
        real += tap * phase.cos();
        imag += tap * phase.sin();
    }
    20.0 * real.hypot(imag).max(1e-30).log10()
}

fn measure_amplitude(samples: &[f64], rate: f64, frequency: f64, margin: usize) -> f64 {
    let end = samples.len().saturating_sub(margin);
    let count = end.saturating_sub(margin);
    let (mut real, mut imag) = (0.0, 0.0);
    for n in margin..end {
        let phase = 2.0 * std::f64::consts::PI * frequency * n as f64 / rate;
        real += samples[n] * phase.cos();
        imag += samples[n] * phase.sin();
    }
    2.0 * real.hypot(imag) / count.max(1) as f64
}

#[test]
#[ignore = "offline BDS16 8x8x2 multistage response sweep; run in dedicated CI step"]
fn bds16_8x8x2_decimator_preserves_music_band_and_reports_cost() {
    const OSR: usize = 128;
    const RATE: f64 = 44_100.0;
    const FRAMES: usize = 4096;
    const ATTENUATION_DB: f64 = 80.0;
    // Integer-cycle coherent tones from the lower band to 97.7% Nyquist.
    const BINS: [usize; 8] = [64, 512, 1024, 1536, 1792, 1920, 1984, 2000];
    const AMPLITUDES: [f64; 2] = [0.30, 0.85];
    let candidates = [
        ("D-0.00-1.00", 0.00, 1.00),
        ("B-0.25-0.75", 0.25, 0.75),
        ("sum1-0.10-0.90", 0.10, 0.90),
        ("sum1-0.50-0.50", 0.50, 0.50),
    ];

    let mut total_cases = 0usize;
    let mut worst_decimator_error_db = 0.0_f64;
    let mut worst_source_gain_deviation_db = 0.0_f64;
    for bin in BINS {
        let frequency = bin as f64 * RATE / FRAMES as f64;
        for amplitude in AMPLITUDES {
            let input: Vec<f64> = (0..FRAMES)
                .map(|n| amplitude * (2.0 * std::f64::consts::PI * bin as f64
                    * n as f64 / FRAMES as f64).sin())
                .collect();
            let design = design_interpolator_for_rate(OSR, RATE as u32, None, None, ATTENUATION_DB).unwrap();
            let mut interpolator = PolyphaseInterpolator::new(&design.taps, OSR).unwrap();
            let high_rate = interpolator.process(&input).unwrap();

            for (name, feedback_1, feedback_2) in candidates {
                let mut modulator = TernaryModulator::new(ModulatorConfig {
                    name: "BDS16-OSR128-MULTISTAGE-DECIMATOR-RESEARCH",
                    osr: OSR as u16,
                    feedback_1,
                    feedback_2,
                    state_limit: 32.0,
                }).unwrap();
                let symbols = modulator.process(&high_rate).unwrap();
                assert_eq!(symbols.len(), FRAMES * OSR);

                let mut stage_rate = RATE * OSR as f64;
                let mut stage_input = symbols.iter().map(|&v| v as f64).collect::<Vec<_>>();
                let mut total_taps = 0usize;
                let mut total_macs = 0u64;
                let mut cascade_gain_db = 0.0;
                for factor in [8usize, 8, 2] {
                    // Every stage suppresses the complete band above its new
                    // Nyquist. The later stages remove intermediate aliases.
                    let stop_hz = stage_rate / (2.0 * factor as f64);
                    let taps = design_stage(stage_rate, 0.99 * RATE / 2.0, stop_hz, ATTENUATION_DB);
                    cascade_gain_db += response_db(&taps, stage_rate, frequency);
                    total_taps += taps.len();
                    let output_len = stage_input.len().div_ceil(factor);
                    total_macs += (output_len as u64) * (taps.len() as u64);
                    stage_input = decimate_by_factor(&stage_input, &taps, factor);
                    stage_rate /= factor as f64;
                }
                assert_eq!(stage_input.len(), FRAMES, "decimator must return exact PCM frame count");
                assert!(total_macs <= 16_000_000,
                    "8x8x2 MAC budget exceeded: {total_macs} for {FRAMES} PCM frames");

                let symbol_samples = symbols.iter().map(|&v| v as f64).collect::<Vec<_>>();
                let source_amp = measure_amplitude(&input, RATE, frequency, 256);
                let symbol_amp = measure_amplitude(
                    &symbol_samples, RATE * OSR as f64, frequency, OSR * 256
                );
                let decoded_amp = measure_amplitude(&stage_input, RATE, frequency, 256);
                let modulator_gain_db = 20.0 * (symbol_amp / source_amp).log10();
                let decimator_error_db = 20.0 * (decoded_amp / symbol_amp).log10();
                let end_to_end_gain_db = 20.0 * (decoded_amp / source_amp).log10();
                let state_peak = modulator.stats().peak_state_1.max(modulator.stats().peak_state_2);
                worst_decimator_error_db = worst_decimator_error_db.max(decimator_error_db.abs());
                worst_source_gain_deviation_db = worst_source_gain_deviation_db
                    .max(end_to_end_gain_db.abs());
                total_cases += 1;

                eprintln!(
                    "BDS16_MULTISTAGE_SWEEP candidate={name} bin={bin} frequency_hz={frequency:.3} amplitude={amplitude:.2} source_amp={source_amp:.6} symbol_amp={symbol_amp:.6} decoded_amp={decoded_amp:.6} modulator_gain_db={modulator_gain_db:.4} decimator_error_db={decimator_error_db:.4} end_to_end_gain_db={end_to_end_gain_db:.4} cascade_filter_gain_db={cascade_gain_db:.4} taps={total_taps} estimated_macs={total_macs} state_peak={state_peak:.6} overloads={}",
                    modulator.stats().overload_count
                );
                assert!(modulator_gain_db.is_finite() && decimator_error_db.is_finite());
                assert_eq!(modulator.stats().overload_count, 0,
                    "{name} at {frequency:.1} Hz / amplitude {amplitude}");
                assert!(state_peak < 32.0, "{name}: state bound");
                // The multistage anti-alias chain must retain the symbol
                // fundamental within 0.25 dB over this tested source band.
                assert!(decimator_error_db.abs() < 0.25,
                    "{name}: decimator error {decimator_error_db:.4} dB at {frequency:.1} Hz");
            }
        }
    }
    eprintln!(
        "BDS16_MULTISTAGE_SWEEP_SUMMARY cases={total_cases} worst_decimator_error_db={worst_decimator_error_db:.4} worst_source_gain_deviation_db={worst_source_gain_deviation_db:.4}"
    );
    assert_eq!(total_cases, BINS.len() * AMPLITUDES.len() * candidates.len());
}
