//! OSR128 coefficient research using the actual FIR interpolation and
//! reconstruction chain. This is a measurement harness, not a promotion test:
//! candidates remain separate from the encoder's provisional production setting.

use bds_core::dsp::{
    design_interpolator_for_rate, PolyphaseInterpolator, StereoEncoder, TernaryReconstructor,
};
use bds_core::Profile;
use bds_core::modulator::{ModulatorConfig, TernaryModulator};

const FRAMES: usize = 1024;

fn render_and_measure(feedback_1: f64, feedback_2: f64, amplitude: f64, bin: usize) -> (f64, f64) {
    const OSR: usize = 128;
    let input: Vec<f64> = (0..FRAMES)
        .map(|n| amplitude * (2.0 * std::f64::consts::PI * bin as f64 * n as f64
            / FRAMES as f64).sin())
        .collect();

    let design = design_interpolator_for_rate(OSR, 48_000, None, None, 80.0).unwrap();
    let mut interpolator = PolyphaseInterpolator::new(&design.taps, OSR).unwrap();
    let high_rate = interpolator.process(&input).unwrap();

    let mut modulator = TernaryModulator::new(ModulatorConfig {
        name: "BDS16-OSR128-QUALITY-RESEARCH",
        osr: OSR as u16,
        feedback_1,
        feedback_2,
        state_limit: 16.0,
    }).unwrap();
    let symbols = modulator.process(&high_rate).unwrap();
    let stats = modulator.stats().clone();

    let mut reconstructor = TernaryReconstructor::new(&design).unwrap();
    let mut reconstructed = reconstructor.process(&symbols).unwrap().samples;
    reconstructed.extend(reconstructor.flush().unwrap().samples);

    // Both causal FIR stages contribute one group delay. The design aligns
    // each delay to an integer PCM frame, so compare after their sum.
    let delay = (2.0 * design.group_delay_output_samples / OSR as f64).round() as usize;
    let available = reconstructed.len().saturating_sub(delay).min(FRAMES);
    assert!(available > 128, "insufficient reconstructed frames: {}", reconstructed.len());

    let margin = 32usize.min(available / 4);
    let mut signal_energy = 0.0;
    let mut error_energy = 0.0;
    for i in margin..available - margin {
        let expected = input[i];
        let actual = reconstructed[delay + i];
        signal_energy += expected * expected;
        error_energy += (actual - expected) * (actual - expected);
    }
    let snr_db = 10.0 * (signal_energy / error_energy.max(1e-30)).log10();
    (snr_db, stats.peak_state_1.max(stats.peak_state_2))
}

fn render_44k_high_band_candidate(
    feedback_1: f64,
    feedback_2: f64,
) -> (f64, f64, u64) {
    const OSR: usize = 128;
    const RATE: u32 = 44_100;
    const FRAMES: usize = 4096;
    const FREQUENCY: f64 = 21_500.0;
    const AMPLITUDE: f64 = 0.85;
    let input: Vec<f64> = (0..FRAMES)
        .map(|n| AMPLITUDE * (2.0 * std::f64::consts::PI * FREQUENCY
            * n as f64 / RATE as f64).sin())
        .collect();
    let design = design_interpolator_for_rate(OSR, RATE, None, None, 80.0).unwrap();
    let mut interpolator = PolyphaseInterpolator::new(&design.taps, OSR).unwrap();
    let high_rate = interpolator.process(&input).unwrap();
    let mut modulator = TernaryModulator::new(ModulatorConfig {
        name: "BDS16-OSR128-44K1-975NYQUIST-RESEARCH",
        osr: OSR as u16, feedback_1, feedback_2, state_limit: 16.0,
    }).unwrap();
    let symbols = modulator.process(&high_rate).unwrap();
    let stats = modulator.stats().clone();
    let mut reconstructor = TernaryReconstructor::new(&design).unwrap();
    let mut reconstructed = reconstructor.process(&symbols).unwrap().samples;
    reconstructed.extend(reconstructor.flush().unwrap().samples);

    let delay = (2.0 * design.group_delay_output_samples / OSR as f64).round() as usize;
    let available = reconstructed.len().saturating_sub(delay).min(FRAMES);
    let margin = 32usize.min(available / 4);
    let mut signal_energy = 0.0;
    let mut error_energy = 0.0;
    for i in margin..available.saturating_sub(margin) {
        signal_energy += input[i] * input[i];
        error_energy += (input[i] - reconstructed[delay + i]).powi(2);
    }
    let snr = 10.0 * (signal_energy / error_energy.max(1e-30)).log10();
    (snr, stats.peak_state_1.max(stats.peak_state_2), stats.overload_count)
}

#[test]
#[ignore = "slow 44.1 kHz / 97.5% Nyquist coefficient screen; executed in dedicated CI step"]
fn bds16_44k_high_level_near_nyquist_feedback_grid_is_reported() {
    let candidates = [
        // Second-order candidates with unity DC-noise zero.
        ("sum1-0.00", 0.00, 1.00),
        ("sum1-0.05", 0.05, 0.95),
        ("sum1-0.10", 0.10, 0.90),
        ("sum1-0.15", 0.15, 0.85),
        ("sum1-0.20", 0.20, 0.80),
        ("sum1-0.25", 0.25, 0.75),
        ("sum1-0.30", 0.30, 0.70),
        ("sum1-0.35", 0.35, 0.65),
        ("sum1-0.40", 0.40, 0.60),
        ("sum1-0.50", 0.50, 0.50),
        ("sum1-0.60", 0.60, 0.40),
        // Lower-loop-gain first-order and second-order alternatives.
        ("first-0.50", 0.50, 0.00),
        ("first-0.60", 0.60, 0.00),
        ("first-0.70", 0.70, 0.00),
        ("first-0.80", 0.80, 0.00),
        ("first-0.90", 0.90, 0.00),
        ("first-1.00-integrator", 1.00, 0.00),
        ("second-sum0.90-a0.10", 0.10, 0.80),
        ("second-sum0.90-a0.20", 0.20, 0.70),
        ("second-sum0.95-a0.10", 0.10, 0.85),
        ("second-sum0.95-a0.20", 0.20, 0.75),
    ];
    let mut stable = 0usize;
    for (name, a1, a2) in candidates {
        let (snr, peak, overloads) = render_44k_high_band_candidate(a1, a2);
        assert!(snr.is_finite() && peak.is_finite(), "{name}: non-finite metric");
        if overloads == 0 && peak < 16.0 { stable += 1; }
        if name == "first-1.00-integrator" {
            assert!(overloads > 0 || peak >= 16.0,
                "unity first-order candidate unexpectedly passed the near-Nyquist state screen; require full qualification before considering promotion");
        }
        eprintln!(
            "BDS16_44K1_975NYQUIST candidate={name} a1={a1:.3} a2={a2:.3} peak_state={peak:.6} overloads={overloads} reconstructed_snr_db={snr:.3}"
        );
    }
    assert!(stable > 0, "No candidate remains stable at 44.1 kHz high-level near-Nyquist input");
}

#[test]
#[ignore = "long full-band stability qualification; executed in dedicated CI step"]
fn bds16_lower_feedback_candidate_long_run_near_nyquist_is_stable() {
    const OSR: usize = 128;
    const LONG_FRAMES: usize = 4096;
    let design = design_interpolator_for_rate(OSR, 48_000, None, None, 80.0).unwrap();

    let cases: [(&str, Vec<f64>); 3] = [
        ("near_nyquist_0.85", (0..LONG_FRAMES)
            .map(|n| 0.85 * (2.0 * std::f64::consts::PI * 1950.0 * n as f64
                / LONG_FRAMES as f64).sin()).collect()),
        ("upper_band_0.85", (0..LONG_FRAMES)
            .map(|n| 0.85 * (2.0 * std::f64::consts::PI * 1800.0 * n as f64
                / LONG_FRAMES as f64).sin()).collect()),
        ("near_nyquist_multitone", (0..LONG_FRAMES).map(|n| {
            let phase = 2.0 * std::f64::consts::PI * n as f64 / LONG_FRAMES as f64;
            0.28 * (1950.0 * phase).sin()
                + 0.28 * (1900.0 * phase).sin()
                + 0.28 * (1800.0 * phase).sin()
        }).collect()),
    ];

    for (name, input) in cases {
        let mut interpolator = PolyphaseInterpolator::new(&design.taps, OSR).unwrap();
        let high_rate = interpolator.process(&input).unwrap();
        let mut modulator = TernaryModulator::new(ModulatorConfig {
            name: "BDS16-OSR128-LOWER-FEEDBACK-RESEARCH",
            osr: OSR as u16,
            feedback_1: 0.25,
            feedback_2: 0.75,
            state_limit: 16.0,
        }).unwrap();
        for block in high_rate.chunks(8192) {
            modulator.process(block).unwrap();
        }
        let stats = modulator.stats();
        eprintln!(
            "BDS16_LONG_STABILITY candidate=sum1-0.25 case={name} peak_state={:.6} overloads={} symbols={}",
            stats.peak_state_1.max(stats.peak_state_2),
            stats.overload_count,
            stats.symbols_processed,
        );
        assert_eq!(stats.symbols_processed, (LONG_FRAMES * OSR) as u64, "{name}");
        assert_eq!(stats.overload_count, 0, "{name}: overloads");
        assert!(stats.peak_state_1.max(stats.peak_state_2) < 32.0,
            "{name}: state exceeded limit");
    }
}

#[test]
#[ignore = "slow coefficient qualification screen; executed in dedicated CI step"]
fn bds16_osr128_quality_candidate_screen_is_reproducible() {
    // Screen a wider sum(a1,a2)=1 family to retain zero DC gain in the
    // linearized error-feedback model while varying the secondary pole.
    // Memoryless is included only as a stability/noise baseline.
    let candidates = [
        ("memoryless", 0.0, 0.0),
        ("BDS16-EF2-D", 0.0, 1.0),
        ("BDS16-EF1-C", 0.8, 0.0),
        ("first-0.5", 0.5, 0.0),
        ("sum1-0.25", 0.25, 0.75),
        ("sum1-0.50", 0.50, 0.50),
        ("sum1-0.75", 0.75, 0.25),
        ("first-order", 1.0, 0.0),
        ("low-2nd-order", 1.25, -0.25),
        ("mid-2nd-order", 1.50, -0.50),
        ("upper-2nd-order", 1.75, -0.75),
        ("baseline", 1.875, -0.875),
    ];
    let amplitudes = [0.30, 0.85];
    // Coherent tones span low, mid, upper, and near-Nyquist regions at 48 kHz.
    let bins = [8usize, 128, 256, 450, 490];

    let mut stable_candidates = 0usize;
    for (name, a1, a2) in candidates {
        let mut scores = Vec::new();
        let mut per_bin: Vec<Vec<f64>> = vec![Vec::new(); bins.len()];
        let mut peak = 0.0_f64;
        let mut over_limit_cases = 0usize;
        for amplitude in amplitudes {
            for (bin_index, bin) in bins.iter().copied().enumerate() {
                let (snr, state_peak) = render_and_measure(a1, a2, amplitude, bin);
                assert!(snr.is_finite(), "{name}: non-finite SNR");
                assert!(state_peak.is_finite(), "{name}: non-finite state");
                if state_peak >= 16.0 { over_limit_cases += 1; }
                scores.push(snr);
                per_bin[bin_index].push(snr);
                peak = peak.max(state_peak);
            }
        }
        let mean_snr = scores.iter().sum::<f64>() / scores.len() as f64;
        let min_snr = scores.iter().copied().fold(f64::INFINITY, f64::min);
        let by_frequency = bins.iter().zip(per_bin.iter()).map(|(bin, values)| {
            let mean = values.iter().sum::<f64>() / values.len() as f64;
            let min = values.iter().copied().fold(f64::INFINITY, f64::min);
            format!("{}Hz:{:.2}/{:.2}dB", *bin as f64 * 48_000.0 / FRAMES as f64, mean, min)
        }).collect::<Vec<_>>().join(",");
        let stability = if over_limit_cases == 0 { "stable" } else { "over-limit" };
        if over_limit_cases == 0 { stable_candidates += 1; }
        eprintln!(
            "BDS16_OSR128 candidate={name} a1={a1:.6} a2={a2:.6} stability={stability} over_limit_cases={over_limit_cases} mean_snr_db={mean_snr:.3} min_snr_db={min_snr:.3} peak_state={peak:.6} by_frequency=[{by_frequency}]"
        );
    }
    assert!(stable_candidates > 0, "No screened coefficient candidate stays below the state limit");
}

#[test]
#[ignore = "full-duration 44.1 kHz / near-Nyquist stability qualification"]
fn bds16_selected_candidate_is_stable_for_full_duration_44100_near_nyquist_audio() {
    const RATE: u32 = 44_100;
    const FRAMES: usize = RATE as usize * 2;
    const BLOCK: usize = 2048;
    for amplitude in [0.85_f64, 0.98_f64, 0.999_f64] {
        let mut encoder = StereoEncoder::new(Profile::Bds16, RATE, None, None).unwrap();
        for first in (0..FRAMES).step_by(BLOCK) {
            let count = (FRAMES - first).min(BLOCK);
            let left: Vec<f64> = (first..first + count)
                .map(|n| amplitude * (2.0 * std::f64::consts::PI * 21_500.0 * n as f64 / RATE as f64).sin())
                .collect();
            let right: Vec<f64> = (first..first + count)
                .map(|n| amplitude * (2.0 * std::f64::consts::PI * 21_200.0 * n as f64 / RATE as f64).sin())
                .collect();
            encoder.process(&left, &right).unwrap();
        }
        let _ = encoder.flush().unwrap();
        let expected_symbols = (FRAMES * 128 + 2 * encoder.interpolation_delay_output_symbols()) as u64;
        for (channel, stats) in [
            ("left", encoder.left_stats()),
            ("right", encoder.right_stats()),
        ] {
            eprintln!(
                "BDS16_FULL_DURATION_44K1 amplitude={amplitude:.2} channel={channel} peak_state={:.6} overloads={} symbols={}",
                stats.peak_state_1.max(stats.peak_state_2),
                stats.overload_count,
                stats.symbols_processed,
            );
            assert_eq!(stats.overload_count, 0, "{channel}: sustained near-Nyquist overload at amplitude {amplitude}");
            assert!(stats.peak_state_1.max(stats.peak_state_2) < 32.0,
                "{channel}: state exceeded limit at amplitude {amplitude}");
            assert_eq!(stats.symbols_processed, expected_symbols);
        }
    }
}




#[test]
#[ignore = "one-second full-rate first-order candidate C stress; executed in dedicated CI step"]
fn bds16_candidate_c_first_order_long_44100_stress_is_reported() {
    const RATE: u32 = 44_100;
    const FRAMES: usize = RATE as usize;
    const OSR: usize = 128;
    let design = design_interpolator_for_rate(OSR, RATE, None, None, 80.0).unwrap();
    // Candidate C (0.8, 0) trades some average noise-shaping performance
    // for substantially lower state peaks. Keep it experimental until its
    // long-run and multi-signal measurements are compared with candidate D.
    for amplitude in [0.30_f64, 0.85, 0.98, 0.999] {
        for (channel, frequency) in [("left", 21_500.0), ("right", 21_200.0)] {
            let input: Vec<f64> = (0..FRAMES)
                .map(|n| amplitude * (2.0 * std::f64::consts::PI * frequency * n as f64 / RATE as f64).sin())
                .collect();
            let mut interpolator = PolyphaseInterpolator::new(&design.taps, OSR).unwrap();
            let high_rate = interpolator.process(&input).unwrap();
            let mut modulator = TernaryModulator::new(ModulatorConfig {
                name: "BDS16-EF1-CANDIDATE-C-LONG-STRESS",
                osr: OSR as u16,
                feedback_1: 0.8,
                feedback_2: 0.0,
                state_limit: 16.0,
            }).unwrap();
            for block in high_rate.chunks(16_384) {
                modulator.process(block).unwrap();
            }
            let stats = modulator.stats();
            let peak = stats.peak_state_1.max(stats.peak_state_2);
            eprintln!(
                "BDS16_CANDIDATE_C_LONG amplitude={amplitude:.3} channel={channel} peak_state={peak:.6} overloads={} symbols={}",
                stats.overload_count, stats.symbols_processed,
            );
            assert!(peak.is_finite(), "{channel}: non-finite state at amplitude {amplitude}");
            assert_eq!(stats.overload_count, 0, "{channel}: candidate C crossed state limit at amplitude {amplitude}");
            assert!(peak < 16.0, "{channel}: candidate C exceeded state target at amplitude {amplitude}");
            assert_eq!(stats.symbols_processed, (FRAMES * OSR) as u64);
        }
    }
}


/// Stage-isolation diagnostic for the unresolved near-Nyquist gain rise.
/// Measures the interpolator output, ternary symbol fundamental, and FIR
/// reconstruction response independently. This is diagnostic only and does
/// not change production coefficients or acceptance thresholds.
#[test]
#[ignore = "near-Nyquist stage isolation diagnostic; run in dedicated CI research step"]
fn bds16_near_nyquist_stage_isolation_is_reported() {
    const OSR: usize = 128;
    const RATE: f64 = 44_100.0;
    const FRAMES: usize = 4096;
    const FREQUENCY: f64 = 21_500.0;
    const AMPLITUDE: f64 = 0.85;
    let input: Vec<f64> = (0..FRAMES)
        .map(|n| AMPLITUDE * (2.0 * std::f64::consts::PI * FREQUENCY * n as f64 / RATE).sin())
        .collect();
    let design = design_interpolator_for_rate(OSR, RATE as u32, None, None, 80.0).unwrap();
    let mut interpolator = PolyphaseInterpolator::new(&design.taps, OSR).unwrap();
    let high_rate = interpolator.process(&input).unwrap();
    let mut modulator = TernaryModulator::new(ModulatorConfig {
        name: "BDS16-STAGE-ISOLATION",
        osr: OSR as u16,
        feedback_1: 0.0,
        feedback_2: 1.0,
        state_limit: 32.0,
    }).unwrap();
    let symbols = modulator.process(&high_rate).unwrap();

    // Complex projection at the exact high-rate frequency. Exclude FIR startup
    // and drain regions; use the same sample indices for input and symbols.
    let omega = 2.0 * std::f64::consts::PI * FREQUENCY / (RATE * OSR as f64);
    let start = 128 * OSR;
    let end = high_rate.len() - 128 * OSR;
    let projection = |values: &[f64]| {
        let (mut real, mut imag) = (0.0, 0.0);
        for i in start..end {
            let phase = omega * i as f64;
            real += values[i] * phase.cos();
            imag += values[i] * phase.sin();
        }
        2.0 * real.hypot(imag) / (end - start) as f64
    };
    let symbol_values: Vec<f64> = symbols.iter().map(|&v| v as f64).collect();
    let interpolated_amplitude = projection(&high_rate);
    let symbol_fundamental = projection(&symbol_values);

    // Exact magnitude of the linear reconstruction FIR at this frequency.
    let (mut fir_real, mut fir_imag) = (0.0, 0.0);
    for (index, tap) in design.taps.iter().enumerate() {
        let phase = omega * index as f64;
        fir_real += (tap / OSR as f64) * phase.cos();
        fir_imag -= (tap / OSR as f64) * phase.sin();
    }
    let fir_gain = fir_real.hypot(fir_imag);

    let mut reconstructor = TernaryReconstructor::new(&design).unwrap();
    let mut decoded = reconstructor.process(&symbols).unwrap().samples;
    decoded.extend(reconstructor.flush().unwrap().samples);
    let delay = (2.0 * design.group_delay_output_samples / OSR as f64).round() as usize;
    let mut source_real = 0.0;
    let mut source_imag = 0.0;
    let mut decoded_real = 0.0;
    let mut decoded_imag = 0.0;
    let margin = 128usize;
    let count = FRAMES - 2 * margin;
    for n in margin..FRAMES - margin {
        let phase = 2.0 * std::f64::consts::PI * FREQUENCY * n as f64 / RATE;
        source_real += input[n] * phase.cos();
        source_imag += input[n] * phase.sin();
        decoded_real += decoded[delay + n] * phase.cos();
        decoded_imag += decoded[delay + n] * phase.sin();
    }
    let source_amp = 2.0 * source_real.hypot(source_imag) / count as f64;
    let decoded_amp = 2.0 * decoded_real.hypot(decoded_imag) / count as f64;
    let end_to_end_gain_db = 20.0 * (decoded_amp / source_amp).log10();

    // Predict the decimated PCM tone by summing every high-rate symbol
    // spectral component at f + k*Fs that aliases to this PCM frequency.
    // This directly tests whether out-of-band ternary energy explains the
    // excess fundamental, while preserving the actual FIR phase and delay.
    let gd = design.group_delay_output_samples.round() as usize;
    let alias_start = margin * OSR + gd;
    let alias_end = (FRAMES - margin) * OSR + gd;
    let alias_count = alias_end - alias_start;
    let mut alias_sum_re = 0.0;
    let mut alias_sum_im = 0.0;
    for alias in -64_i32..64_i32 {
        let alias_frequency = FREQUENCY + alias as f64 * RATE;
        let omega = 2.0 * std::f64::consts::PI * alias_frequency
            / (RATE * OSR as f64);
        let step_re = omega.cos();
        let step_im = omega.sin();
        let mut phase_re = (omega * alias_start as f64).cos();
        let mut phase_im = (omega * alias_start as f64).sin();
        let (mut symbol_re, mut symbol_im) = (0.0, 0.0);
        for (offset, index) in (alias_start..alias_end).enumerate() {
            let value = symbols[index] as f64;
            symbol_re += value * phase_re;
            symbol_im -= value * phase_im;
            let next_re = phase_re * step_re - phase_im * step_im;
            phase_im = phase_re * step_im + phase_im * step_re;
            phase_re = next_re;
            if offset % 4096 == 4095 {
                let norm = phase_re.hypot(phase_im);
                phase_re /= norm;
                phase_im /= norm;
            }
        }
        symbol_re *= 2.0 / alias_count as f64;
        symbol_im *= 2.0 / alias_count as f64;

        let mut fir_re = 0.0;
        let mut fir_im = 0.0;
        let mut tap_phase_re = 1.0;
        let mut tap_phase_im = 0.0;
        for tap in &design.taps {
            let coefficient = *tap / OSR as f64;
            fir_re += coefficient * tap_phase_re;
            fir_im -= coefficient * tap_phase_im;
            let next_re = tap_phase_re * step_re - tap_phase_im * step_im;
            tap_phase_im = tap_phase_re * step_im + tap_phase_im * step_re;
            tap_phase_re = next_re;
        }
        let filtered_re = symbol_re * fir_re - symbol_im * fir_im;
        let filtered_im = symbol_re * fir_im + symbol_im * fir_re;
        let delay_phase = omega * (2 * gd) as f64;
        let rotation_re = delay_phase.cos();
        let rotation_im = delay_phase.sin();
        alias_sum_re += filtered_re * rotation_re - filtered_im * rotation_im;
        alias_sum_im += filtered_re * rotation_im + filtered_im * rotation_re;
    }
    let decoded_phasor_re = 2.0 * decoded_real / count as f64;
    let decoded_phasor_im = -2.0 * decoded_imag / count as f64;
    let alias_sum_amp = alias_sum_re.hypot(alias_sum_im);
    let alias_prediction_error = (decoded_phasor_re - alias_sum_re)
        .hypot(decoded_phasor_im - alias_sum_im);
    let alias_prediction_error_db =
        20.0 * (alias_prediction_error / decoded_amp.max(1e-30)).log10();

    // Research-only anti-alias candidate: keep the PCM passband through
    // 0.91*Nyquist and complete the transition by source Nyquist. This is
    // intentionally separate from the interpolation design (whose transition
    // belongs above Nyquist for image rejection). It tests whether out-of-band
    // shaped quantization noise aliases into the decoded audio band.
    let nyquist = RATE / 2.0;
    let reconstruction_design = design_interpolator_for_rate(
        OSR, RATE as u32, Some(nyquist * 0.91), Some(nyquist * 0.09), 80.0,
    ).unwrap();
    let mut anti_alias_reconstructor =
        TernaryReconstructor::new(&reconstruction_design).unwrap();
    let mut anti_alias_decoded =
        anti_alias_reconstructor.process(&symbols).unwrap().samples;
    anti_alias_decoded.extend(anti_alias_reconstructor.flush().unwrap().samples);
    let anti_alias_delay = (
        (design.group_delay_output_samples
            + reconstruction_design.group_delay_output_samples) / OSR as f64
    ).round() as usize;
    let mut aa_real = 0.0;
    let mut aa_imag = 0.0;
    for n in margin..FRAMES - margin {
        let phase = 2.0 * std::f64::consts::PI * FREQUENCY * n as f64 / RATE;
        aa_real += anti_alias_decoded[anti_alias_delay + n] * phase.cos();
        aa_imag += anti_alias_decoded[anti_alias_delay + n] * phase.sin();
    }
    let anti_alias_amp = 2.0 * aa_real.hypot(aa_imag) / count as f64;
    let anti_alias_gain_db = 20.0 * (anti_alias_amp / source_amp).log10();

    let fir_response = |taps: &[f64], frequency_hz: f64| {
        let omega = 2.0 * std::f64::consts::PI * frequency_hz
            / (RATE * OSR as f64);
        let (mut real, mut imag) = (0.0, 0.0);
        for (index, tap) in taps.iter().enumerate() {
            let phase = omega * index as f64;
            real += (tap / OSR as f64) * phase.cos();
            imag -= (tap / OSR as f64) * phase.sin();
        }
        20.0 * real.hypot(imag).log10()
    };
    // Compare the production reconstruction design's late stopband with the
    // candidate's transition and stopband. The original design transitions
    // above Nyquist, so it is not a strict decimation anti-alias filter.
    let original_105_db = fir_response(&design.taps, nyquist * 1.05);
    let passband_90_db = fir_response(&reconstruction_design.taps, nyquist * 0.90);
    let transition_975_db = fir_response(&reconstruction_design.taps, nyquist * 0.975);
    let stopband_105_db = fir_response(&reconstruction_design.taps, nyquist * 1.05);
    // If the reconstructed fundamental exceeds the symbol-stream fundamental
    // after the measured linear FIR gain, non-fundamental symbol energy is
    // contributing at the same PCM tone after decimation (alias folding or an
    // equivalent phase/alignment defect). This is a diagnostic delta, not a
    // stand-alone proof of the exact alias path.
    let symbol_fundamental_expected_amp = symbol_fundamental * fir_gain;
    let nonfundamental_output_excess_db =
        20.0 * (decoded_amp / symbol_fundamental_expected_amp).log10();

    eprintln!(
        "BDS16_STAGE_ISOLATION frequency_hz={FREQUENCY:.1} source_amp={source_amp:.6} interpolated_amp={interpolated_amplitude:.6} symbol_fundamental={symbol_fundamental:.6} modulator_gain_db={:.4} reconstruction_fir_gain_db={:.4} decoded_amp={decoded_amp:.6} end_to_end_gain_db={end_to_end_gain_db:.4} nonfundamental_output_excess_db={nonfundamental_output_excess_db:.4} alias_sum_predicted_amp={alias_sum_amp:.6} alias_sum_prediction_error_db={alias_prediction_error_db:.4} peak_state={:.6} overloads={} original_fir_105db={original_105_db:.4} aa_candidate_taps={} aa_passband_90db={passband_90_db:.4} aa_transition_975db={transition_975_db:.4} aa_stopband_105db={stopband_105_db:.4} aa_decoded_amp={anti_alias_amp:.6} aa_end_to_end_gain_db={anti_alias_gain_db:.4}",
        20.0 * (symbol_fundamental / interpolated_amplitude).log10(),
        20.0 * fir_gain.log10(),
        modulator.stats().peak_state_1.max(modulator.stats().peak_state_2),
        modulator.stats().overload_count,
        reconstruction_design.taps.len(),
    );
    assert!(interpolated_amplitude.is_finite() && symbol_fundamental.is_finite());
    assert!(fir_gain.is_finite() && (fir_gain - 1.0).abs() < 0.01,
        "linear reconstruction FIR is not unity at diagnostic tone: {fir_gain}");
    assert!(decoded_amp.is_finite() && end_to_end_gain_db.is_finite());
    assert!(nonfundamental_output_excess_db.is_finite());
    assert!(alias_sum_amp.is_finite() && alias_prediction_error_db.is_finite());
}
