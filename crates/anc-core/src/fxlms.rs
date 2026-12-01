use crate::fir::FirFilter;
use crate::propagation::{AcousticPath, SceneGeometry};
use serde::{Deserialize, Serialize};

/// Supported single-channel ANC algorithms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AncAlgorithm {
    /// Classic FIR Filtered-x LMS (FxLMS).
    FirFxLms,
    /// IIR Filtered-u Recursive LMS (IIR-FxLMS / FuRLMS).
    IirFxLms,
}

/// Configurable mismatch between the true secondary path S(z) and its estimate S_hat(z).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SecondaryPathError {
    /// Multiplicative gain scale applied to S_hat(z) (1.0 = exact).
    pub gain_scale: f64,
    /// Additional delay error in samples applied to S_hat(z) (0.0 = exact).
    pub delay_error_samples: f64,
}

impl Default for SecondaryPathError {
    fn default() -> Self {
        Self {
            gain_scale: 1.0,
            delay_error_samples: 0.0,
        }
    }
}

/// Configuration for the single-channel ANC controller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FxLmsConfig {
    /// Active ANC algorithm.
    pub algorithm: AncAlgorithm,
    /// FIR-FxLMS control filter length (default 64 taps).
    pub filter_len: usize,
    /// Feedforward learning rate mu (used as mu in FIR-FxLMS and mu_a in IIR-FxLMS).
    pub mu: f64,
    /// IIR-FxLMS feedforward numerator A(z) length (default 32 taps).
    pub iir_ff_len: usize,
    /// IIR-FxLMS feedback denominator B(z) length (default 16 taps).
    pub iir_fb_len: usize,
    /// IIR-FxLMS feedback learning rate mu_b (default 0.01).
    pub mu_fb: f64,
    /// Simulation sample rate in Hz (default 16000 Hz).
    pub sample_rate: f64,
    /// Whether ANC is active.
    pub anc_enabled: bool,
    /// Secondary path estimation error.
    pub secondary_path_error: SecondaryPathError,
}

impl Default for FxLmsConfig {
    fn default() -> Self {
        Self {
            algorithm: AncAlgorithm::FirFxLms,
            filter_len: 64,
            mu: 0.05,
            iir_ff_len: 32,
            iir_fb_len: 16,
            mu_fb: 0.01,
            sample_rate: 16_000.0,
            anc_enabled: true,
            secondary_path_error: SecondaryPathError::default(),
        }
    }
}

/// Output signals from a single simulation step.
#[derive(Debug, Clone, Copy, Default)]
pub struct StepOutput {
    /// Source signal s(n).
    pub source: f64,
    /// Reference mic signal x(n) = P_ref(z) * s(n).
    pub x_ref: f64,
    /// Primary noise at error mic d(n) = P_err(z) * s(n) (without ANC).
    pub d_primary: f64,
    /// Controller output to speaker y(n) (0 when ANC is off).
    pub y_speaker: f64,
    /// Secondary path output at error mic S(z) * y(n).
    pub s_y: f64,
    /// Residual error at error mic e(n) = d(n) + S(z) * y(n).
    pub e_error: f64,
}

/// Single-channel ANC controller for FIR-FxLMS and IIR-FxLMS (FuRLMS).
///
/// Signal definitions:
/// - `x(n)`: reference mic signal
/// - `d(n)`: primary noise at error mic (without ANC)
/// - `y(n)`: controller output to speaker
/// - `e(n) = d(n) + S(z) * y(n)`: residual noise at error mic
///
/// FIR-FxLMS:
/// - `y(n) = A(z) * x(n)`
/// - `x_f(n) = S_hat(z) * x(n)`
/// - `a(n+1) = (1 - leakage) * a(n) - mu_eff * e(n) * x_f_vec(n)`
///
/// IIR-FxLMS (FuRLMS):
/// - `y(n) = A(z) * x(n) + sum_{j=1}^{L_b} b_j(n) * y(n - j)`
/// - `x_f(n) = S_hat(z) * x(n)`, `y_f(n) = S_hat(z) * y(n)`
/// - `a(n+1) = (1 - leakage) * a(n) - mu_a_eff * e(n) * x_f_vec(n)`
/// - `b(n+1) = (1 - leakage_fb) * b(n) - mu_b_eff * e(n) * y_f_prev_vec(n)`
///   with L1 pole-stability projection `sum(|b_j|) <= 0.85`.
#[derive(Debug, Clone)]
pub struct FxLmsController {
    config: FxLmsConfig,
    geometry: SceneGeometry,
    /// Noise Source -> Reference Mic
    path_noise_to_ref: AcousticPath,
    /// Noise Source -> Error Mic (primary path)
    path_noise_to_err: AcousticPath,
    /// Speaker -> Error Mic (true secondary path S(z))
    path_speaker_to_err: AcousticPath,
    /// Estimated secondary path S_hat(z) for x(n)
    path_secondary_est: AcousticPath,
    /// Estimated secondary path S_hat(z) for y(n) (used in IIR-FxLMS)
    path_secondary_est_y: AcousticPath,
    /// Adaptive feedforward filter A(z)
    control_filter: FirFilter,
    /// Delay line of filtered-x samples x_f(n), ..., x_f(n - L_a + 1)
    xf_buffer: Vec<f64>,
    xf_head: usize,
    /// IIR feedback weights b_1, ..., b_{L_b}
    fb_weights: Vec<f64>,
    /// Delay line of past speaker outputs y(n-1), ..., y(n - L_b)
    y_prev_buffer: Vec<f64>,
    y_prev_head: usize,
    /// Delay line of past filtered-y samples y_f(n-1), ..., y_f(n - L_b)
    yf_prev_buffer: Vec<f64>,
    yf_prev_head: usize,
}

const MAX_WEIGHT_MAG: f64 = 10.0;
const MAX_OUTPUT_MAG: f64 = 10.0;
const MAX_FB_L1_NORM: f64 = 0.85;
const NORM_EPSILON: f64 = 1e-4;
const LEAKAGE: f64 = 1e-5;
const LEAKAGE_FB: f64 = 1e-4;

impl FxLmsController {
    pub fn new(config: FxLmsConfig, geometry: SceneGeometry) -> Self {
        let mut cfg = config;
        cfg.filter_len = cfg.filter_len.clamp(1, 512);
        cfg.iir_ff_len = cfg.iir_ff_len.clamp(1, 512);
        cfg.iir_fb_len = cfg.iir_fb_len.clamp(1, 256);
        cfg.sample_rate = sanitize_sample_rate(cfg.sample_rate);

        let sr = cfg.sample_rate;
        let ff_len = active_ff_len(&cfg);
        let fb_len = cfg.iir_fb_len;

        let (path_noise_to_ref, path_noise_to_err, path_speaker_to_err) =
            Self::acoustic_paths(&geometry, sr);
        let path_secondary_est =
            Self::build_secondary_estimate(&path_speaker_to_err, cfg.secondary_path_error, sr);
        let path_secondary_est_y = path_secondary_est.clone();

        Self {
            config: cfg,
            geometry,
            path_noise_to_ref,
            path_noise_to_err,
            path_speaker_to_err,
            path_secondary_est,
            path_secondary_est_y,
            control_filter: FirFilter::zeros(ff_len),
            xf_buffer: vec![0.0; ff_len],
            xf_head: 0,
            fb_weights: vec![0.0; fb_len],
            y_prev_buffer: vec![0.0; fb_len],
            y_prev_head: 0,
            yf_prev_buffer: vec![0.0; fb_len],
            yf_prev_head: 0,
        }
    }

    fn acoustic_paths(g: &SceneGeometry, rate: f64) -> (AcousticPath, AcousticPath, AcousticPath) {
        (
            AcousticPath::between(g.noise_source, g.ref_mic, rate),
            AcousticPath::between(g.noise_source, g.error_mic, rate),
            AcousticPath::between(g.speaker, g.error_mic, rate),
        )
    }

    fn build_secondary_estimate(
        true_path: &AcousticPath,
        err: SecondaryPathError,
        sample_rate: f64,
    ) -> AcousticPath {
        let gain_scale = if err.gain_scale.is_finite() {
            err.gain_scale
        } else {
            1.0
        };
        let delay_err = if err.delay_error_samples.is_finite() {
            err.delay_error_samples
        } else {
            0.0
        };
        let est_delay = (true_path.delay_samples() + delay_err).max(0.0);
        let est_gain = true_path.attenuation() * gain_scale;
        AcousticPath::from_delay_and_gain(est_delay, est_gain, sample_rate)
    }

    pub fn config(&self) -> &FxLmsConfig {
        &self.config
    }

    pub fn geometry(&self) -> &SceneGeometry {
        &self.geometry
    }

    pub fn control_weights(&self) -> &[f64] {
        self.control_filter.weights()
    }

    pub fn feedback_weights(&self) -> &[f64] {
        &self.fb_weights
    }

    pub fn path_noise_to_ref(&self) -> &AcousticPath {
        &self.path_noise_to_ref
    }

    pub fn path_noise_to_err(&self) -> &AcousticPath {
        &self.path_noise_to_err
    }

    pub fn path_speaker_to_err(&self) -> &AcousticPath {
        &self.path_speaker_to_err
    }

    pub fn set_anc_enabled(&mut self, enabled: bool) {
        self.config.anc_enabled = enabled;
    }

    /// Update geometry and rebuild acoustic paths.
    pub fn update_geometry(&mut self, geometry: SceneGeometry) {
        if self.geometry == geometry {
            return;
        }
        self.geometry = geometry;
        self.rebuild_paths();
    }

    fn rebuild_paths(&mut self) {
        let sr = self.config.sample_rate;
        (
            self.path_noise_to_ref,
            self.path_noise_to_err,
            self.path_speaker_to_err,
        ) = Self::acoustic_paths(&self.geometry, sr);
        self.path_secondary_est = Self::build_secondary_estimate(
            &self.path_speaker_to_err,
            self.config.secondary_path_error,
            sr,
        );
        self.path_secondary_est_y = self.path_secondary_est.clone();
    }

    /// Update configuration parameters. Rebuilds filters/paths when structural parameters change.
    pub fn update_config(&mut self, mut new_config: FxLmsConfig) {
        new_config.filter_len = new_config.filter_len.clamp(1, 512);
        new_config.iir_ff_len = new_config.iir_ff_len.clamp(1, 512);
        new_config.iir_fb_len = new_config.iir_fb_len.clamp(1, 256);
        new_config.sample_rate = sanitize_sample_rate(new_config.sample_rate);

        let old_ff_len = active_ff_len(&self.config);
        let new_ff_len = active_ff_len(&new_config);
        let algo_changed = self.config.algorithm != new_config.algorithm;
        let sr_changed = (self.config.sample_rate - new_config.sample_rate).abs() > 1e-9;
        let ff_len_changed = old_ff_len != new_ff_len;
        let fb_len_changed = self.config.iir_fb_len != new_config.iir_fb_len;
        let sec_err_changed = self.config.secondary_path_error != new_config.secondary_path_error;

        self.config = new_config;
        let new_sr = self.config.sample_rate;

        if sr_changed {
            self.rebuild_paths();
        } else if sec_err_changed {
            self.path_secondary_est = Self::build_secondary_estimate(
                &self.path_speaker_to_err,
                self.config.secondary_path_error,
                new_sr,
            );
            self.path_secondary_est_y = self.path_secondary_est.clone();
        }

        if algo_changed || ff_len_changed {
            self.control_filter = FirFilter::zeros(new_ff_len);
            self.xf_buffer = vec![0.0; new_ff_len];
            self.xf_head = 0;
        }
        if algo_changed || fb_len_changed {
            let fb_len = self.config.iir_fb_len;
            self.fb_weights = vec![0.0; fb_len];
            self.y_prev_buffer = vec![0.0; fb_len];
            self.y_prev_head = 0;
            self.yf_prev_buffer = vec![0.0; fb_len];
            self.yf_prev_head = 0;
            self.path_secondary_est_y.reset();
        }
    }

    /// Reset all adaptive weights and acoustic path delay lines.
    pub fn reset(&mut self) {
        self.path_noise_to_ref.reset();
        self.path_noise_to_err.reset();
        self.path_speaker_to_err.reset();
        self.path_secondary_est.reset();
        self.path_secondary_est_y.reset();
        self.control_filter.reset_all();
        self.xf_buffer.fill(0.0);
        self.xf_head = 0;
        self.fb_weights.fill(0.0);
        self.y_prev_buffer.fill(0.0);
        self.y_prev_head = 0;
        self.yf_prev_buffer.fill(0.0);
        self.yf_prev_head = 0;
    }

    /// Advance the ANC simulation by one sample given the external noise source sample `s(n)`.
    pub fn step(&mut self, source_sample: f64) -> StepOutput {
        let s = if source_sample.is_finite() {
            source_sample
        } else {
            0.0
        };

        // 1. Propagate noise source through independent paths to ref mic and error mic.
        let x_ref = self.path_noise_to_ref.process(s);
        let d_primary = self.path_noise_to_err.process(s);

        // Update filtered-x delay line.
        let x_f = self.path_secondary_est.process(x_ref);
        let x_f = if x_f.is_finite() { x_f } else { 0.0 };
        let ff_len = self.xf_buffer.len();
        self.xf_buffer[self.xf_head] = x_f;

        // 2. Compute speaker output y(n).
        let ff_out = self.control_filter.process(x_ref);
        let fb_out = if self.config.algorithm == AncAlgorithm::IirFxLms {
            dot_ring_latest(&self.fb_weights, &self.y_prev_buffer, self.y_prev_head)
        } else {
            0.0
        };

        let raw_y = if self.config.anc_enabled {
            ff_out + fb_out
        } else {
            0.0
        };
        let y_speaker = if raw_y.is_finite() {
            raw_y.clamp(-MAX_OUTPUT_MAG, MAX_OUTPUT_MAG)
        } else {
            0.0
        };

        let s_y = if self.config.anc_enabled {
            self.path_speaker_to_err.process(y_speaker)
        } else {
            self.path_speaker_to_err.reset();
            0.0
        };

        // 3. Residual error at error mic: e(n) = d(n) + S(z) * y(n)
        let e_error = d_primary + s_y;

        // 4. Adaptive weight update (when ANC is enabled).
        if self.config.anc_enabled && e_error.is_finite() {
            let mu = if self.config.mu.is_finite() && self.config.mu > 0.0 {
                self.config.mu.min(1.5)
            } else {
                0.0
            };

            if mu > 0.0 {
                let norm_sq: f64 = self.xf_buffer.iter().map(|&v| v * v).sum();
                let step_scale = mu / (norm_sq + NORM_EPSILON);

                let weights = self.control_filter.weights_mut();
                let mut idx = self.xf_head;
                for w in weights.iter_mut() {
                    let updated =
                        (1.0 - LEAKAGE) * (*w) - step_scale * e_error * self.xf_buffer[idx];
                    *w = if updated.is_finite() {
                        updated.clamp(-MAX_WEIGHT_MAG, MAX_WEIGHT_MAG)
                    } else {
                        0.0
                    };
                    idx = if idx == 0 { ff_len - 1 } else { idx - 1 };
                }
            }

            if self.config.algorithm == AncAlgorithm::IirFxLms {
                let mu_fb = if self.config.mu_fb.is_finite() && self.config.mu_fb > 0.0 {
                    self.config.mu_fb.min(0.5)
                } else {
                    0.0
                };
                if mu_fb > 0.0 && !self.fb_weights.is_empty() {
                    let fb_len = self.fb_weights.len();
                    let norm_sq: f64 = self.yf_prev_buffer.iter().map(|&v| v * v).sum();
                    let step_scale = mu_fb / (norm_sq + NORM_EPSILON);

                    let mut idx = self.yf_prev_head;
                    for b in &mut self.fb_weights {
                        let updated = (1.0 - LEAKAGE_FB) * (*b)
                            - step_scale * e_error * self.yf_prev_buffer[idx];
                        *b = if updated.is_finite() {
                            updated.clamp(-MAX_FB_L1_NORM, MAX_FB_L1_NORM)
                        } else {
                            0.0
                        };
                        idx = if idx == 0 { fb_len - 1 } else { idx - 1 };
                    }

                    // Sufficient BIBO stability condition for 1 / (1 - sum b_j z^-j):
                    // project L1 norm of feedback weights onto <= MAX_FB_L1_NORM.
                    let l1: f64 = self.fb_weights.iter().map(|v| v.abs()).sum();
                    if l1 > MAX_FB_L1_NORM {
                        let scale = MAX_FB_L1_NORM / l1;
                        for b in &mut self.fb_weights {
                            *b *= scale;
                        }
                    }
                }
            }
        }

        // Advance delay lines for next sample
        self.xf_head = (self.xf_head + 1) % ff_len;

        if self.config.algorithm == AncAlgorithm::IirFxLms && !self.y_prev_buffer.is_empty() {
            let fb_len = self.y_prev_buffer.len();
            self.y_prev_head = (self.y_prev_head + 1) % fb_len;
            self.y_prev_buffer[self.y_prev_head] = y_speaker;

            let y_f = self.path_secondary_est_y.process(y_speaker);
            let y_f = if y_f.is_finite() { y_f } else { 0.0 };
            self.yf_prev_head = (self.yf_prev_head + 1) % fb_len;
            self.yf_prev_buffer[self.yf_prev_head] = y_f;
        }

        StepOutput {
            source: s,
            x_ref,
            d_primary,
            y_speaker,
            s_y,
            e_error,
        }
    }
}

fn active_ff_len(cfg: &FxLmsConfig) -> usize {
    match cfg.algorithm {
        AncAlgorithm::FirFxLms => cfg.filter_len,
        AncAlgorithm::IirFxLms => cfg.iir_ff_len,
    }
}

fn dot_ring_latest(weights: &[f64], ring: &[f64], latest_idx: usize) -> f64 {
    let len = weights.len();
    if len == 0 {
        return 0.0;
    }
    let mut acc = 0.0;
    let mut idx = latest_idx;
    for &w in weights {
        acc += w * ring[idx];
        idx = if idx == 0 { len - 1 } else { idx - 1 };
    }
    acc
}

fn sanitize_sample_rate(sr: f64) -> f64 {
    if sr.is_finite() && (100.0..=192_000.0).contains(&sr) {
        sr
    } else {
        16_000.0
    }
}
