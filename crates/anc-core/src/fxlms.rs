use crate::fir::FirFilter;
use crate::propagation::{AcousticPath, SceneGeometry};
use serde::{Deserialize, Serialize};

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

/// Configuration for the single-channel feedforward FxLMS ANC controller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FxLmsConfig {
    /// Control FIR filter length (default 64 taps).
    pub filter_len: usize,
    /// FxLMS learning rate mu (normalized step size, stable default: 0.05).
    pub mu: f64,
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
            filter_len: 64,
            mu: 0.05,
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
    /// Controller output to speaker y(n) = W(z) * x(n) (0 when ANC is off).
    pub y_speaker: f64,
    /// Secondary path output at error mic S(z) * y(n).
    pub s_y: f64,
    /// Residual error at error mic e(n) = d(n) + S(z) * y(n).
    pub e_error: f64,
}

/// Single-channel feedforward FxLMS Active Noise Control system.
///
/// Signal definitions:
/// - `x(n)`: reference mic signal
/// - `d(n)`: primary noise at error mic (without ANC)
/// - `y(n)`: controller FIR output to speaker
/// - `e(n) = d(n) + S(z) * y(n)`: residual noise at error mic
///
/// Update rule (gradient descent on 0.5 * e(n)^2):
/// - `x_f(n) = S_hat(z) * x(n)`
/// - `w(n+1) = (1 - leakage) * w(n) - mu_eff * e(n) * x_f_vec(n)`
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
    /// Estimated secondary path S_hat(z)
    path_secondary_est: AcousticPath,
    /// Adaptive control filter W(z)
    control_filter: FirFilter,
    /// Delay line of filtered-x samples x_f(n), ..., x_f(n - L + 1)
    xf_buffer: Vec<f64>,
    xf_head: usize,
}

const MAX_WEIGHT_MAG: f64 = 10.0;
const MAX_OUTPUT_MAG: f64 = 10.0;
const NORM_EPSILON: f64 = 1e-4;
const LEAKAGE: f64 = 1e-5;

impl FxLmsController {
    pub fn new(config: FxLmsConfig, geometry: SceneGeometry) -> Self {
        let filter_len = config.filter_len.clamp(1, 512);
        let sr = sanitize_sample_rate(config.sample_rate);
        let mut cfg = config;
        cfg.filter_len = filter_len;
        cfg.sample_rate = sr;

        let path_noise_to_ref = AcousticPath::between(geometry.noise_source, geometry.ref_mic, sr);
        let path_noise_to_err =
            AcousticPath::between(geometry.noise_source, geometry.error_mic, sr);
        let path_speaker_to_err = AcousticPath::between(geometry.speaker, geometry.error_mic, sr);
        let path_secondary_est =
            Self::build_secondary_estimate(&path_speaker_to_err, cfg.secondary_path_error, sr);

        Self {
            config: cfg,
            geometry,
            path_noise_to_ref,
            path_noise_to_err,
            path_speaker_to_err,
            path_secondary_est,
            control_filter: FirFilter::zeros(filter_len),
            xf_buffer: vec![0.0; filter_len],
            xf_head: 0,
        }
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

    /// Update geometry and rebuild acoustic paths (resets filter state to avoid transients).
    pub fn update_geometry(&mut self, geometry: SceneGeometry) {
        if self.geometry == geometry {
            return;
        }
        self.geometry = geometry;
        let sr = self.config.sample_rate;
        self.path_noise_to_ref =
            AcousticPath::between(self.geometry.noise_source, self.geometry.ref_mic, sr);
        self.path_noise_to_err =
            AcousticPath::between(self.geometry.noise_source, self.geometry.error_mic, sr);
        self.path_speaker_to_err =
            AcousticPath::between(self.geometry.speaker, self.geometry.error_mic, sr);
        self.path_secondary_est = Self::build_secondary_estimate(
            &self.path_speaker_to_err,
            self.config.secondary_path_error,
            sr,
        );
    }

    /// Update configuration parameters. Rebuilds filter/paths when structural parameters change.
    pub fn update_config(&mut self, new_config: FxLmsConfig) {
        let new_len = new_config.filter_len.clamp(1, 512);
        let new_sr = sanitize_sample_rate(new_config.sample_rate);
        let sr_changed = (self.config.sample_rate - new_sr).abs() > 1e-9;
        let len_changed = self.config.filter_len != new_len;
        let sec_err_changed = self.config.secondary_path_error != new_config.secondary_path_error;

        self.config = new_config;
        self.config.filter_len = new_len;
        self.config.sample_rate = new_sr;

        if sr_changed {
            let geom = self.geometry.clone();
            self.path_noise_to_ref = AcousticPath::between(geom.noise_source, geom.ref_mic, new_sr);
            self.path_noise_to_err =
                AcousticPath::between(geom.noise_source, geom.error_mic, new_sr);
            self.path_speaker_to_err = AcousticPath::between(geom.speaker, geom.error_mic, new_sr);
            self.path_secondary_est = Self::build_secondary_estimate(
                &self.path_speaker_to_err,
                self.config.secondary_path_error,
                new_sr,
            );
        } else if sec_err_changed {
            self.path_secondary_est = Self::build_secondary_estimate(
                &self.path_speaker_to_err,
                self.config.secondary_path_error,
                new_sr,
            );
        }

        if len_changed {
            self.control_filter = FirFilter::zeros(new_len);
            self.xf_buffer = vec![0.0; new_len];
            self.xf_head = 0;
        }
    }

    /// Reset all adaptive weights and acoustic path delay lines.
    pub fn reset(&mut self) {
        self.path_noise_to_ref.reset();
        self.path_noise_to_err.reset();
        self.path_speaker_to_err.reset();
        self.path_secondary_est.reset();
        self.control_filter.reset_all();
        self.xf_buffer.fill(0.0);
        self.xf_head = 0;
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

        // Always update filtered-x delay line so switching ANC on/off is smooth.
        let x_f = self.path_secondary_est.process(x_ref);
        let x_f = if x_f.is_finite() { x_f } else { 0.0 };
        let len = self.xf_buffer.len();
        self.xf_buffer[self.xf_head] = x_f;

        // 2. Compute speaker output y(n) and propagate through true secondary path S(z).
        let raw_y = if self.config.anc_enabled {
            self.control_filter.process(x_ref)
        } else {
            // Keep control filter delay line synchronized with x_ref, but output 0.
            let _ = self.control_filter.process(x_ref);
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
            // Flush secondary path with 0 when ANC is off so e(n) == d(n)
            self.path_speaker_to_err.reset();
            0.0
        };

        // 3. Residual error at error mic: e(n) = d(n) + S(z) * y(n)
        let e_error = d_primary + s_y;

        // 4. FxLMS weight update (when ANC is enabled).
        if self.config.anc_enabled && e_error.is_finite() {
            let mu = if self.config.mu.is_finite() && self.config.mu > 0.0 {
                // Cap effective normalized mu to guarantee stability even under extreme UI inputs.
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
                    if idx == 0 {
                        idx = len - 1;
                    } else {
                        idx -= 1;
                    }
                }
            }
        }

        self.xf_head = (self.xf_head + 1) % len;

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

fn sanitize_sample_rate(sr: f64) -> f64 {
    if sr.is_finite() && (100.0..=192_000.0).contains(&sr) {
        sr
    } else {
        16_000.0
    }
}
