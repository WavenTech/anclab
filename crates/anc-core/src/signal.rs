use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

/// Supported noise source waveforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoiseType {
    Sine,
    WhiteNoise,
}

/// Configuration for the noise source signal generator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalConfig {
    pub noise_type: NoiseType,
    pub frequency_hz: f64,
    pub amplitude: f64,
    pub sample_rate: f64,
    pub seed: u64,
}

impl Default for SignalConfig {
    fn default() -> Self {
        Self {
            noise_type: NoiseType::Sine,
            frequency_hz: 400.0,
            amplitude: 1.0,
            sample_rate: 16_000.0,
            seed: 42,
        }
    }
}

/// Deterministic signal generator supporting sine waves and reproducible white noise.
#[derive(Debug, Clone)]
pub struct SignalGenerator {
    config: SignalConfig,
    sample_index: u64,
    rng_state: u64,
}

impl SignalGenerator {
    pub fn new(config: SignalConfig) -> Self {
        let seed = if config.seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            config.seed
        };
        Self {
            config,
            sample_index: 0,
            rng_state: seed,
        }
    }

    pub fn config(&self) -> &SignalConfig {
        &self.config
    }

    pub fn update_config(&mut self, config: SignalConfig) {
        let seed_changed = self.config.seed != config.seed;
        self.config = config;
        if seed_changed {
            self.rng_state = if self.config.seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                self.config.seed
            };
        }
    }

    pub fn reset(&mut self) {
        self.sample_index = 0;
        self.rng_state = if self.config.seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            self.config.seed
        };
    }

    /// Generate the next sample.
    pub fn next_sample(&mut self) -> f64 {
        let amp = if self.config.amplitude.is_finite() {
            self.config.amplitude
        } else {
            0.0
        };
        let sr = if self.config.sample_rate.is_finite() && self.config.sample_rate > 0.0 {
            self.config.sample_rate
        } else {
            16_000.0
        };

        let value = match self.config.noise_type {
            NoiseType::Sine => {
                let freq = if self.config.frequency_hz.is_finite() {
                    self.config.frequency_hz
                } else {
                    0.0
                };
                let t = self.sample_index as f64 / sr;
                amp * (TAU * freq * t).sin()
            }
            NoiseType::WhiteNoise => {
                // Uniform in [-1.0, 1.0] using SplitMix64 for high quality & reproducibility.
                let u = self.next_uniform_bipolar();
                amp * u
            }
        };

        self.sample_index = self.sample_index.wrapping_add(1);
        value
    }

    /// Generate `count` samples into a new Vec.
    pub fn generate(&mut self, count: usize) -> Vec<f64> {
        (0..count).map(|_| self.next_sample()).collect()
    }

    fn next_u64(&mut self) -> u64 {
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_uniform_bipolar(&mut self) -> f64 {
        // Map top 53 bits to [0, 1), then to [-1, 1)
        let bits = self.next_u64() >> 11;
        let unit = (bits as f64) * (1.0 / ((1u64 << 53) as f64));
        unit * 2.0 - 1.0
    }
}
