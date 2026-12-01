use anc_core::{
    compute_frequency_reduction, reduction_db, rms, AcousticPath, FirFilter, FxLmsConfig,
    FxLmsController, NoiseType, Point3, SceneGeometry, SecondaryPathError, SignalConfig,
    SignalGenerator, SPEED_OF_SOUND,
};
use std::f64::consts::TAU;

/// 1. 正弦波生成正确
#[test]
fn test_sine_wave_generation() {
    let cfg = SignalConfig {
        noise_type: NoiseType::Sine,
        frequency_hz: 1000.0,
        amplitude: 0.8,
        sample_rate: 16_000.0,
        seed: 1,
    };
    let mut gen = SignalGenerator::new(cfg.clone());
    let samples = gen.generate(64);

    for (n, &s) in samples.iter().enumerate() {
        let expected =
            cfg.amplitude * (TAU * cfg.frequency_hz * (n as f64) / cfg.sample_rate).sin();
        assert!(
            (s - expected).abs() < 1e-12,
            "sample {n}: got {s}, expected {expected}"
        );
    }
}

/// 2. FIR 滤波结果正确
#[test]
fn test_fir_filter_convolution() {
    let weights = vec![0.5, -0.25, 0.125];
    let mut fir = FirFilter::from_weights(weights);
    let input = [1.0, 2.0, 3.0, 4.0, 0.0];
    let out = fir.process_block(&input);

    // y[0] = 0.5*1 = 0.5
    // y[1] = 0.5*2 - 0.25*1 = 0.75
    // y[2] = 0.5*3 - 0.25*2 + 0.125*1 = 1.125
    // y[3] = 0.5*4 - 0.25*3 + 0.125*2 = 1.5
    // y[4] = 0.5*0 - 0.25*4 + 0.125*3 = -0.625
    let expected = [0.5, 0.75, 1.125, 1.5, -0.625];
    for (i, (&got, &exp)) in out.iter().zip(expected.iter()).enumerate() {
        assert!(
            (got - exp).abs() < 1e-12,
            "idx {i}: got {got}, expected {exp}"
        );
    }
}

/// 3. 声音传播延迟与距离符合预期（含亚采样线性插值）
#[test]
fn test_acoustic_propagation_delay() {
    let sr = 16_000.0;
    // Choose distance corresponding to 10.5 samples
    let delay_samples = 10.5;
    let dist_m = (delay_samples / sr) * SPEED_OF_SOUND;
    let mut path = AcousticPath::from_distance(dist_m, sr);

    assert!((path.delay_samples() - delay_samples).abs() < 1e-9);
    assert!((path.delay_seconds() - dist_m / SPEED_OF_SOUND).abs() < 1e-12);

    // Send unit impulse
    let mut impulse = [0.0; 20];
    impulse[0] = 1.0;
    let resp = impulse.iter().map(|&x| path.process(x)).collect::<Vec<_>>();

    let atten = path.attenuation();
    assert!((resp[10] - 0.5 * atten).abs() < 1e-9);
    assert!((resp[11] - 0.5 * atten).abs() < 1e-9);
    for (i, &v) in resp.iter().enumerate() {
        if i != 10 && i != 11 {
            assert!(v.abs() < 1e-12, "unexpected non-zero at {i}: {v}");
        }
    }
}

/// 4. 声音距离衰减符合模型
#[test]
fn test_acoustic_distance_attenuation() {
    let sr = 16_000.0;
    let near = AcousticPath::from_distance(0.10, sr);
    let far = AcousticPath::from_distance(0.40, sr);

    // 1/r attenuation: at 4x distance, amplitude should be 1/4
    assert!(near.attenuation() > far.attenuation());
    let ratio = near.attenuation() / far.attenuation();
    assert!(
        (ratio - 4.0).abs() < 1e-9,
        "expected 4.0 attenuation ratio, got {ratio}"
    );
}

/// 5. ANC 关闭时，输出等于原始噪声路径结果
#[test]
fn test_anc_off_equals_primary_path() {
    let geom = SceneGeometry::default();
    let cfg = FxLmsConfig {
        anc_enabled: false,
        ..FxLmsConfig::default()
    };
    let mut ctrl = FxLmsController::new(cfg, geom);
    let mut gen = SignalGenerator::new(SignalConfig::default());

    for _ in 0..500 {
        let s = gen.next_sample();
        let out = ctrl.step(s);
        assert_eq!(out.y_speaker, 0.0);
        assert_eq!(out.s_y, 0.0);
        assert!((out.e_error - out.d_primary).abs() < 1e-12);
    }
}

/// 6. 在满足因果性条件的简单场景中，FxLMS 能够降低误差 RMS
#[test]
fn test_fxlms_reduces_noise_in_causal_scene() {
    let geom = SceneGeometry::default();
    let causality = geom.check_causality();
    assert!(causality.is_causal, "default geometry must be causal");

    // Test with both sine wave and broadband white noise
    for noise_type in [NoiseType::Sine, NoiseType::WhiteNoise] {
        let sig_cfg = SignalConfig {
            noise_type,
            frequency_hz: 400.0,
            amplitude: 1.0,
            sample_rate: 16_000.0,
            seed: 123,
        };
        let mut gen = SignalGenerator::new(sig_cfg);
        let fxlms_cfg = FxLmsConfig {
            filter_len: 64,
            mu: 0.1,
            sample_rate: 16_000.0,
            anc_enabled: true,
            secondary_path_error: SecondaryPathError::default(),
            ..FxLmsConfig::default()
        };
        let mut ctrl = FxLmsController::new(fxlms_cfg, geom.clone());

        let mut d_tail = Vec::new();
        let mut e_tail = Vec::new();
        for n in 0..8000 {
            let s = gen.next_sample();
            let out = ctrl.step(s);
            if n >= 6000 {
                d_tail.push(out.d_primary);
                e_tail.push(out.e_error);
            }
        }

        let rms_off = rms(&d_tail);
        let rms_on = rms(&e_tail);
        let red_db = reduction_db(rms_off, rms_on);

        assert!(
            rms_on < rms_off * 0.5,
            "FxLMS failed to reduce {noise_type:?}: rms_off={rms_off}, rms_on={rms_on}, red={red_db:.2} dB"
        );
        assert!(
            red_db > 6.0,
            "Expected > 6 dB reduction for {noise_type:?}, got {red_db:.2} dB"
        );
    }
}

/// 7. 次级路径估计错误时，能够观察到降噪效果变化
#[test]
fn test_secondary_path_estimation_error_affects_performance() {
    let geom = SceneGeometry::default();
    let run_with_err = |sec_err: SecondaryPathError| -> f64 {
        let sig_cfg = SignalConfig {
            noise_type: NoiseType::Sine,
            frequency_hz: 600.0,
            amplitude: 1.0,
            sample_rate: 16_000.0,
            seed: 7,
        };
        let mut gen = SignalGenerator::new(sig_cfg);
        let cfg = FxLmsConfig {
            filter_len: 64,
            mu: 0.08,
            sample_rate: 16_000.0,
            anc_enabled: true,
            secondary_path_error: sec_err,
            ..FxLmsConfig::default()
        };
        let mut ctrl = FxLmsController::new(cfg, geom.clone());

        let mut d_tail = Vec::new();
        let mut e_tail = Vec::new();
        for n in 0..4000 {
            let out = ctrl.step(gen.next_sample());
            if n >= 3000 {
                d_tail.push(out.d_primary);
                e_tail.push(out.e_error);
            }
        }
        reduction_db(rms(&d_tail), rms(&e_tail))
    };

    let exact_db = run_with_err(SecondaryPathError::default());
    // Large phase/delay error (> 90 deg at 600 Hz, period = 26.67 samples, half period = 13.3 samples)
    let bad_db = run_with_err(SecondaryPathError {
        gain_scale: 1.0,
        delay_error_samples: 12.0,
    });

    assert!(
        exact_db > bad_db + 3.0,
        "Expected exact secondary path ({exact_db:.2} dB) to outperform large delay error ({bad_db:.2} dB)"
    );
}

/// 8. 算法参数异常时，不出现 NaN、Inf 或无限发散
#[test]
fn test_abnormal_parameters_no_nan_or_divergence() {
    let geom = SceneGeometry::default();
    let abnormal_configs = [
        FxLmsConfig {
            filter_len: 0,
            mu: 1e6,
            sample_rate: -100.0,
            anc_enabled: true,
            secondary_path_error: SecondaryPathError {
                gain_scale: f64::NAN,
                delay_error_samples: f64::INFINITY,
            },
            ..FxLmsConfig::default()
        },
        FxLmsConfig {
            filter_len: 64,
            mu: f64::NAN,
            sample_rate: 16_000.0,
            anc_enabled: true,
            secondary_path_error: SecondaryPathError {
                gain_scale: -10.0,
                delay_error_samples: 50.0,
            },
            ..FxLmsConfig::default()
        },
    ];

    for cfg in abnormal_configs {
        let mut ctrl = FxLmsController::new(cfg, geom.clone());
        for i in 0..1000 {
            let s = if i == 10 {
                f64::NAN
            } else if i == 20 {
                1e9
            } else {
                (i as f64).sin()
            };
            let out = ctrl.step(s);
            assert!(out.e_error.is_finite(), "e_error not finite at {i}");
            assert!(out.y_speaker.is_finite(), "y_speaker not finite at {i}");
            assert!(out.y_speaker.abs() <= 10.0 + 1e-9);
        }
        for &w in ctrl.control_weights() {
            assert!(w.is_finite(), "weight not finite");
        }
    }
}

/// 9. 固定随机种子时，噪声生成结果可重复
#[test]
fn test_white_noise_reproducibility_with_fixed_seed() {
    let cfg = SignalConfig {
        noise_type: NoiseType::WhiteNoise,
        frequency_hz: 400.0,
        amplitude: 0.75,
        sample_rate: 16_000.0,
        seed: 20260101,
    };
    let mut gen1 = SignalGenerator::new(cfg.clone());
    let mut gen2 = SignalGenerator::new(cfg);

    let a = gen1.generate(256);
    let b = gen2.generate(256);
    assert_eq!(a, b);
}

/// Extra: Causality check detects non-causal layout
#[test]
fn test_causality_warning_detection() {
    let mut geom = SceneGeometry::default();
    assert!(geom.check_causality().is_causal);

    // Move noise source behind the error mic so it reaches error mic BEFORE ref mic
    geom.noise_source = Point3::new(-0.5, 0.0, 0.0);
    let report = geom.check_causality();
    assert!(!report.is_causal);
    assert!(report.margin_seconds < 0.0);
}

/// Extra: Frequency reduction curve calculation
#[test]
fn test_frequency_reduction_curve() {
    let sr = 16_000.0;
    let n = 1024;
    let d: Vec<f64> = (0..n)
        .map(|i| (TAU * 500.0 * i as f64 / sr).sin())
        .collect();
    let e: Vec<f64> = d.iter().map(|&v| v * 0.1).collect(); // 20 dB reduction
    let bins = compute_frequency_reduction(&d, &e, sr);
    assert!(!bins.is_empty());
    let bin_500 = bins
        .iter()
        .min_by(|a, b| {
            (a.freq_hz - 500.0)
                .abs()
                .partial_cmp(&(b.freq_hz - 500.0).abs())
                .unwrap()
        })
        .unwrap();
    assert!(
        (bin_500.reduction_db - 20.0).abs() < 1.0,
        "expected ~20 dB at 500 Hz, got {:.2}",
        bin_500.reduction_db
    );
}

/// IIR-FxLMS (FuRLMS) reduces noise in a causal scene and remains stable.
#[test]
fn test_iir_fxlms_reduces_noise_in_causal_scene() {
    let geom = SceneGeometry::default();
    assert!(geom.check_causality().is_causal);

    for noise_type in [NoiseType::Sine, NoiseType::WhiteNoise] {
        let sig_cfg = SignalConfig {
            noise_type,
            frequency_hz: 400.0,
            amplitude: 1.0,
            sample_rate: 16_000.0,
            seed: 456,
        };
        let mut gen = SignalGenerator::new(sig_cfg);
        let cfg = FxLmsConfig {
            algorithm: anc_core::AncAlgorithm::IirFxLms,
            iir_ff_len: 32,
            iir_fb_len: 16,
            mu: 0.1,
            mu_fb: 0.02,
            sample_rate: 16_000.0,
            anc_enabled: true,
            ..FxLmsConfig::default()
        };
        let mut ctrl = FxLmsController::new(cfg, geom.clone());

        let mut d_tail = Vec::new();
        let mut e_tail = Vec::new();
        for n in 0..8000 {
            let out = ctrl.step(gen.next_sample());
            assert!(out.e_error.is_finite());
            assert!(out.y_speaker.is_finite());
            if n >= 6000 {
                d_tail.push(out.d_primary);
                e_tail.push(out.e_error);
            }
        }

        let red_db = reduction_db(rms(&d_tail), rms(&e_tail));
        assert!(
            red_db > 6.0,
            "IIR-FxLMS expected > 6 dB reduction for {noise_type:?}, got {red_db:.2} dB"
        );
        let l1: f64 = ctrl.feedback_weights().iter().map(|v| v.abs()).sum();
        assert!(
            l1 <= 0.85 + 1e-9,
            "IIR feedback L1 norm exceeded bound: {l1}"
        );
    }
}
