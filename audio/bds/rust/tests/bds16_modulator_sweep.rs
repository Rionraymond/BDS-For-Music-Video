//! Reproducible OSR128 EF2 coefficient sweep.
//!
//! This is a bounded-state screening test, not an audio-fidelity qualification.
//! It deliberately keeps the candidate coefficients separate from the shipped
//! BDS16 provisional configuration so later spectral tests can compare them.
use bds_core::modulator::{ModulatorConfig, TernaryModulator};

fn stimuli() -> Vec<(&'static str, Vec<f64>)> {
    let n = 65_536usize;
    let silence = vec![0.0; n];
    let dc = vec![0.25; n];
    let low_tone = (0..n)
        .map(|i| 0.9 * (2.0 * std::f64::consts::PI * i as f64 / 8192.0).sin())
        .collect();
    let upper_tone = (0..n)
        .map(|i| 0.9 * (2.0 * std::f64::consts::PI * i as f64 / 256.0).sin())
        .collect();
    let mut state = 0x1234_5678u32;
    let noise = (0..n).map(|_| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((state >> 8) as f64 / 16_777_216.0) * 1.8 - 0.9
    }).collect();
    vec![
        ("silence", silence),
        ("dc-0.25", dc),
        ("low-tone", low_tone),
        ("upper-tone", upper_tone),
        ("deterministic-noise", noise),
    ]
}

#[test]
fn bds16_osr128_ef2_candidate_sweep_has_bounded_state() {
    // Each pair preserves a1 + a2 = 1.0. These are research candidates,
    // not claims of an optimal noise-transfer function.
    let candidates = [
        (1.75, -0.75),
        (1.8125, -0.8125),
        (1.875, -0.875), // current provisional BDS16 setting
        (1.9375, -0.9375),
        (2.0, -1.0),
    ];
    for (a1, a2) in candidates {
        for (name, input) in stimuli() {
            let config = ModulatorConfig {
                name: "BDS16-EF2-SWEEP",
                osr: 128,
                feedback_1: a1,
                feedback_2: a2,
                state_limit: 16.0,
            };
            let mut modulator = TernaryModulator::new(config).unwrap();
            let symbols = modulator.process(&input)
                .unwrap_or_else(|e| panic!("candidate ({a1}, {a2}), {name}: {e}"));
            let stats = modulator.stats();
            assert_eq!(symbols.len(), input.len());
            assert_eq!(stats.symbols_processed, input.len() as u64);
            assert_eq!(stats.overload_count, 0,
                "candidate ({a1}, {a2}) overloaded on {name}; peak states=({}, {})",
                stats.peak_state_1, stats.peak_state_2);
            assert!(stats.peak_state_1.is_finite() && stats.peak_state_2.is_finite());
            assert!(stats.peak_state_1.max(stats.peak_state_2) < 8.0,
                "candidate ({a1}, {a2}) has insufficient state margin on {name}: ({}, {})",
                stats.peak_state_1, stats.peak_state_2);
        }
    }
}

#[test]
fn bds16_osr128_candidate_processing_is_chunk_boundary_invariant() {
    let input: Vec<f64> = (0..32_771)
        .map(|i| 0.72 * (2.0 * std::f64::consts::PI * i as f64 / 997.0).sin())
        .collect();
    let config = ModulatorConfig {
        name: "BDS16-EF2-SWEEP",
        osr: 128,
        feedback_1: 1.875,
        feedback_2: -0.875,
        state_limit: 16.0,
    };
    let mut whole = TernaryModulator::new(config).unwrap();
    let expected = whole.process(&input).unwrap();

    let mut chunked = TernaryModulator::new(config).unwrap();
    let mut actual = Vec::with_capacity(input.len());
    for chunk in input.chunks(257) {
        actual.extend(chunked.process(chunk).unwrap());
    }
    assert_eq!(actual, expected);
    assert_eq!(chunked.stats(), whole.stats());
}


#[test]
fn bds16_osr128_long_duration_multilevel_stress_has_state_margin() {
    // More than one million symbols across changing levels and abrupt transitions.
    // The deterministic LCG makes failures exactly reproducible in CI.
    let n = 1_048_576usize;
    let mut state = 0x6d2b_79f5u32;
    let input: Vec<f64> = (0..n).map(|i| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = ((state >> 8) as f64 / 16_777_216.0) * 2.0 - 1.0;
        let level = match (i / 131_072) % 4 {
            0 => 0.10,
            1 => 0.35,
            2 => 0.65,
            _ => 0.90,
        };
        let transient = if i % 131_072 < 64 { 0.08 } else { 0.0 };
        level * (0.65 * noise + 0.35 * (2.0 * std::f64::consts::PI * i as f64 / 4093.0).sin())
            + transient
    }).collect();

    for (a1, a2) in [(1.75, -0.75), (1.8125, -0.8125), (1.875, -0.875),
                     (1.9375, -0.9375), (2.0, -1.0)] {
        let config = ModulatorConfig {
            name: "BDS16-EF2-LONG-STRESS",
            osr: 128,
            feedback_1: a1,
            feedback_2: a2,
            state_limit: 16.0,
        };
        let mut modulator = TernaryModulator::new(config).unwrap();
        for chunk in input.chunks(4096) {
            let symbols = modulator.process(chunk).unwrap();
            assert_eq!(symbols.len(), chunk.len());
            let (s1, s2) = modulator.states();
            assert!(s1.is_finite() && s2.is_finite(),
                "non-finite state for candidate ({a1}, {a2})");
            assert!(s1.abs().max(s2.abs()) < 8.0,
                "state margin exceeded for candidate ({a1}, {a2}): ({s1}, {s2})");
        }
        assert_eq!(modulator.stats().symbols_processed, n as u64);
        assert_eq!(modulator.stats().overload_count, 0,
            "candidate ({a1}, {a2}) overloaded during long-duration stress");
    }
}

#[test]
fn bds16_osr128_frequency_sweep_produces_finite_bounded_output() {
    let n = 262_144usize;
    let mut phase = 0.0_f64;
    let mut input = Vec::with_capacity(n);
    for i in 0..n {
        let frequency = 0.0005 + 0.48 * (i as f64 / n as f64);
        phase += 2.0 * std::f64::consts::PI * frequency;
        input.push(0.92 * phase.sin());
    }
    let mut modulator = TernaryModulator::new(ModulatorConfig {
        name: "BDS16-EF2-FREQUENCY-SWEEP",
        osr: 128,
        feedback_1: 1.875,
        feedback_2: -0.875,
        state_limit: 16.0,
    }).unwrap();
    for chunk in input.chunks(1024) {
        let symbols = modulator.process(chunk).unwrap();
        assert!(symbols.iter().all(|s| (-1..=1).contains(s)));
        let (s1, s2) = modulator.states();
        assert!(s1.is_finite() && s2.is_finite());
        assert!(s1.abs().max(s2.abs()) < 8.0,
            "frequency sweep state exceeded screening margin: ({s1}, {s2})");
    }
    assert_eq!(modulator.stats().symbols_processed, n as u64);
    assert_eq!(modulator.stats().overload_count, 0);
}
