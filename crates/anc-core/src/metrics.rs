use rustfft::{num_complex::Complex, FftPlanner};
use std::f64::consts::TAU;

/// Compute Root Mean Square (RMS) of a signal slice.
pub fn rms(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .filter(|v| v.is_finite())
        .map(|&v| v * v)
        .sum();
    (sum_sq / samples.len() as f64).sqrt()
}

/// Compute relative noise reduction in dB:
/// `Reduction_dB = 20 * log10(RMS_off / RMS_on)`.
///
/// Note: This is a relative reduction metric, NOT absolute dB SPL.
pub fn reduction_db(rms_off: f64, rms_on: f64) -> f64 {
    if !rms_off.is_finite() || !rms_on.is_finite() || rms_off <= 1e-12 {
        return 0.0;
    }
    let denom = rms_on.max(1e-12);
    20.0 * (rms_off / denom).log10()
}

/// A single frequency bin with relative noise reduction in dB.
#[derive(Debug, Clone, Copy)]
pub struct FrequencyBin {
    pub freq_hz: f64,
    pub reduction_db: f64,
    pub mag_off: f64,
    pub mag_on: f64,
}

/// Compute frequency-dependent noise reduction curve from primary noise `d_samples` (ANC off)
/// and residual error `e_samples` (ANC on) using a Hann-windowed FFT.
pub fn compute_frequency_reduction(
    d_samples: &[f64],
    e_samples: &[f64],
    sample_rate: f64,
) -> Vec<FrequencyBin> {
    let n = d_samples.len().min(e_samples.len());
    if n < 16 || !sample_rate.is_finite() || sample_rate <= 0.0 {
        return Vec::new();
    }

    // Use largest power of two <= n (capped at 2048 for fast UI updates)
    let fft_len = n.next_power_of_two();
    let fft_len = if fft_len > n { fft_len / 2 } else { fft_len }.min(2048);
    if fft_len < 16 {
        return Vec::new();
    }

    let d_slice = &d_samples[d_samples.len() - fft_len..];
    let e_slice = &e_samples[e_samples.len() - fft_len..];

    let mut planner = FftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(fft_len);

    let mut d_buf: Vec<Complex<f64>> = d_slice
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let w = 0.5 * (1.0 - (TAU * i as f64 / fft_len as f64).cos());
            Complex::new(v * w, 0.0)
        })
        .collect();
    let mut e_buf: Vec<Complex<f64>> = e_slice
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let w = 0.5 * (1.0 - (TAU * i as f64 / fft_len as f64).cos());
            Complex::new(v * w, 0.0)
        })
        .collect();

    fft.process(&mut d_buf);
    fft.process(&mut e_buf);

    let half = fft_len / 2;
    let bin_hz = sample_rate / fft_len as f64;
    let mut bins = Vec::with_capacity(half);

    for k in 1..half {
        let freq_hz = k as f64 * bin_hz;
        let mag_off = d_buf[k].norm() / fft_len as f64;
        let mag_on = e_buf[k].norm() / fft_len as f64;
        let red = if mag_off > 1e-9 {
            20.0 * (mag_off / mag_on.max(1e-12)).log10()
        } else {
            0.0
        };
        bins.push(FrequencyBin {
            freq_hz,
            reduction_db: red.clamp(-30.0, 60.0),
            mag_off,
            mag_on,
        });
    }

    bins
}

/// Extract the complex phasor `(re, im)` of a signal at `freq_hz` via single-bin DFT.
/// Used to extract the actual speaker amplitude & phase from the ANC controller output
/// for the 3D single-frequency free-field sound field visualization.
pub fn extract_complex_phasor(samples: &[f64], freq_hz: f64, sample_rate: f64) -> (f64, f64) {
    if samples.is_empty() || !freq_hz.is_finite() || !sample_rate.is_finite() || sample_rate <= 0.0
    {
        return (0.0, 0.0);
    }
    let n = samples.len() as f64;
    let omega = TAU * freq_hz / sample_rate;
    let mut re = 0.0;
    let mut im = 0.0;
    for (i, &x) in samples.iter().enumerate() {
        let angle = omega * (i as f64);
        re += x * angle.cos();
        im -= x * angle.sin();
    }
    // Scale by 2/N so a unit-amplitude cosine has phasor magnitude ~1.0
    (2.0 * re / n, 2.0 * im / n)
}
