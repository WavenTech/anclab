use crate::fir::FirFilter;
use serde::{Deserialize, Serialize};

/// Speed of sound in air at ~20°C (m/s).
pub const SPEED_OF_SOUND: f64 = 343.0;

/// Reference distance (m) for simplified 1/r attenuation normalization.
pub const REF_DISTANCE_M: f64 = 0.05;

/// Minimum clamped distance (m) to avoid singularity at r = 0.
pub const MIN_DISTANCE_M: f64 = 0.01;

/// 3D point in meters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Point3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn distance_to(self, other: Point3) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        let dz = self.z - other.z;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }
}

/// Spatial layout of the simplified ear-clip ANC scene (all coordinates in meters).
///
/// Default layout satisfies feedforward causality:
/// Noise Source is in front/outside of the Reference Mic, which is outside the Ear/Error Mic,
/// while the Speaker is very close to the Error Mic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneGeometry {
    pub noise_source: Point3,
    pub ref_mic: Point3,
    pub speaker: Point3,
    pub error_mic: Point3,
}

impl Default for SceneGeometry {
    fn default() -> Self {
        Self {
            // Head center at origin (0, 0, 0), right ear around (0.10, 0.0, 0.0)
            noise_source: Point3::new(0.65, 0.05, 0.15),
            ref_mic: Point3::new(0.16, 0.01, 0.02),
            speaker: Point3::new(0.125, 0.0, 0.005),
            error_mic: Point3::new(0.105, 0.0, 0.0),
        }
    }
}

/// Result of feedforward ANC causality analysis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CausalityReport {
    /// Propagation time from noise source to reference mic (seconds).
    pub t_noise_to_ref: f64,
    /// Propagation time from noise source to error mic (seconds).
    pub t_noise_to_err: f64,
    /// Propagation time from speaker to error mic (seconds).
    pub t_speaker_to_err: f64,
    /// Causal time margin: t_noise_to_err - (t_noise_to_ref + t_speaker_to_err).
    /// Positive means feedforward ANC has time to react before noise reaches the error mic.
    pub margin_seconds: f64,
    /// True if margin_seconds >= 0.0.
    pub is_causal: bool,
}

impl SceneGeometry {
    /// Check whether the current spatial layout satisfies feedforward ANC causality.
    pub fn check_causality(&self) -> CausalityReport {
        let t_noise_to_ref = self.noise_source.distance_to(self.ref_mic) / SPEED_OF_SOUND;
        let t_noise_to_err = self.noise_source.distance_to(self.error_mic) / SPEED_OF_SOUND;
        let t_speaker_to_err = self.speaker.distance_to(self.error_mic) / SPEED_OF_SOUND;
        let margin_seconds = t_noise_to_err - (t_noise_to_ref + t_speaker_to_err);
        CausalityReport {
            t_noise_to_ref,
            t_noise_to_err,
            t_speaker_to_err,
            margin_seconds,
            is_causal: margin_seconds >= 0.0,
        }
    }
}

/// Geometric acoustic propagation path represented as a fractional-delay FIR filter.
#[derive(Debug, Clone)]
pub struct AcousticPath {
    distance_m: f64,
    delay_seconds: f64,
    delay_samples: f64,
    attenuation: f64,
    fir: FirFilter,
}

/// Precompute the same fractional-delay taps as the geometric acoustic path.
pub struct GeometricDelay {
    delay: usize,
    first: f64,
    second: f64,
}
impl GeometricDelay {
    pub fn new(distance: f64, rate: f64) -> Self {
        let samples = distance / SPEED_OF_SOUND * rate;
        let gain = AcousticPath::compute_attenuation(distance);
        Self {
            delay: samples as usize,
            first: gain * (1.0 - samples.fract()),
            second: gain * samples.fract(),
        }
    }
    pub fn sample(&self, history: &[f64], n: usize) -> f64 {
        let Some(i) = n.checked_sub(self.delay) else {
            return 0.0;
        };
        history[i] * self.first
            + if i > 0 {
                history[i - 1] * self.second
            } else {
                0.0
            }
    }
}

impl AcousticPath {
    /// Build an acoustic propagation path between two 3D points at `sample_rate`.
    pub fn between(from: Point3, to: Point3, sample_rate: f64) -> Self {
        let distance_m = from.distance_to(to);
        Self::from_distance(distance_m, sample_rate)
    }

    /// Build an acoustic propagation path from a distance in meters.
    pub fn from_distance(distance_m: f64, sample_rate: f64) -> Self {
        let sr = if sample_rate.is_finite() && sample_rate > 0.0 {
            sample_rate
        } else {
            16_000.0
        };
        let d = if distance_m.is_finite() && distance_m >= 0.0 {
            distance_m
        } else {
            0.0
        };

        let delay_seconds = d / SPEED_OF_SOUND;
        let delay_samples = delay_seconds * sr;
        let attenuation = Self::compute_attenuation(d);
        let weights = Self::build_fractional_delay_weights(delay_samples, attenuation);

        Self {
            distance_m: d,
            delay_seconds,
            delay_samples,
            attenuation,
            fir: FirFilter::from_weights(weights),
        }
    }

    /// Build an acoustic path with explicit delay in samples and attenuation gain.
    pub fn from_delay_and_gain(delay_samples: f64, attenuation: f64, sample_rate: f64) -> Self {
        let sr = if sample_rate.is_finite() && sample_rate > 0.0 {
            sample_rate
        } else {
            16_000.0
        };
        let delay_samples = if delay_samples.is_finite() && delay_samples >= 0.0 {
            delay_samples
        } else {
            0.0
        };
        let attenuation = if attenuation.is_finite() {
            attenuation
        } else {
            0.0
        };
        let delay_seconds = delay_samples / sr;
        let distance_m = delay_seconds * SPEED_OF_SOUND;
        let weights = Self::build_fractional_delay_weights(delay_samples, attenuation);

        Self {
            distance_m,
            delay_seconds,
            delay_samples,
            attenuation,
            fir: FirFilter::from_weights(weights),
        }
    }

    /// Simplified free-field 1/r distance attenuation, normalized at `REF_DISTANCE_M`
    /// and clamped to `<= 1.0` for very short distances.
    pub fn compute_attenuation(distance_m: f64) -> f64 {
        let effective_r = distance_m.max(MIN_DISTANCE_M);
        (REF_DISTANCE_M / effective_r).min(1.0)
    }

    /// Evaluate a signal `history` at time index `n` after propagating over `distance_m`
    /// at `sample_rate`, using the exact same fractional-delay linear interpolation and
    /// distance attenuation as `AcousticPath::from_distance`.
    pub fn sample_propagated(history: &[f64], n: usize, distance_m: f64, sample_rate: f64) -> f64 {
        GeometricDelay::new(distance_m, sample_rate).sample(history, n)
    }

    /// Construct a discrete FIR impulse response with linear interpolation for sub-sample delay.
    fn build_fractional_delay_weights(delay_samples: f64, gain: f64) -> Vec<f64> {
        let d_int = delay_samples.floor() as usize;
        let frac = delay_samples - (d_int as f64);
        // Cap maximum taps to prevent runaway allocation on extreme distances
        let d_int = d_int.min(4096);
        let len = if frac > 1e-9 { d_int + 2 } else { d_int + 1 };
        let mut weights = vec![0.0; len];
        weights[d_int] = gain * (1.0 - frac);
        if frac > 1e-9 {
            weights[d_int + 1] = gain * frac;
        }
        weights
    }

    pub fn distance_m(&self) -> f64 {
        self.distance_m
    }

    pub fn delay_seconds(&self) -> f64 {
        self.delay_seconds
    }

    pub fn delay_samples(&self) -> f64 {
        self.delay_samples
    }

    pub fn attenuation(&self) -> f64 {
        self.attenuation
    }

    pub fn fir(&self) -> &FirFilter {
        &self.fir
    }

    pub fn process(&mut self, input: f64) -> f64 {
        self.fir.process(input)
    }

    pub fn reset(&mut self) {
        self.fir.reset_state();
    }
}
