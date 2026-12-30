//! Spectral analysis: FFT magnitude spectrum and spectral noise reduction.

use crate::buffer::AudioBuffer;
use rustfft::{num_complex::Complex, FftPlanner};

/// Compute a magnitude spectrum for a window starting at `start` (mono mixdown).
/// Returns `n_fft/2 + 1` magnitudes.
pub fn magnitude_spectrum(buf: &AudioBuffer, start: usize, n_fft: usize) -> Vec<f32> {
    let n_fft = n_fft.next_power_of_two().max(16);
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(n_fft);
    let mut data: Vec<Complex<f32>> = vec![Complex::new(0.0, 0.0); n_fft];
    let frames = buf.frames();
    let nch = buf.num_channels().max(1);
    for i in 0..n_fft {
        let idx = start + i;
        if idx < frames {
            let mut s = 0.0;
            for ch in &buf.channels {
                s += ch[idx];
            }
            // Hann window
            let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (n_fft as f32 - 1.0)).cos();
            data[i] = Complex::new((s / nch as f32) * w, 0.0);
        }
    }
    fft.process(&mut data);
    data.iter().take(n_fft / 2 + 1).map(|c| c.norm()).collect()
}

/// Convert a magnitude spectrum to dB (relative to full scale).
pub fn to_db(mags: &[f32]) -> Vec<f32> {
    mags.iter()
        .map(|m| 20.0 * (m / mags.len().max(1) as f32).max(1e-9).log10())
        .collect()
}

/// Estimate per-bin noise floor from the quietest frames (simple spectral gate).
pub fn estimate_noise_profile(buf: &AudioBuffer, n_fft: usize, hop: usize) -> Vec<f32> {
    let n_fft = n_fft.next_power_of_two().max(256);
    let frames = buf.frames();
    let hop = hop.max(1);
    let bins = n_fft / 2 + 1;
    let mut profile = vec![f32::INFINITY; bins];
    let mut count = 0usize;
    let mut pos = 0usize;
    while pos + n_fft <= frames && count < 64 {
        let mags = magnitude_spectrum(buf, pos, n_fft);
        for (p, m) in profile.iter_mut().zip(mags.iter()) {
            *p = p.min(*m);
        }
        pos += hop;
        count += 1;
    }
    profile
        .into_iter()
        .map(|v| if v.is_finite() { v } else { 0.0 })
        .collect()
}

/// Spectral gate noise reduction: STFT with 50% overlap, bins below
/// `noise_profile * sensitivity` are attenuated by `reduction_db`.
pub fn spectral_denoise(buf: &mut AudioBuffer, reduction_db: f32, sensitivity: f32) {
    let n_fft = 1024usize;
    let hop = n_fft / 2;
    let profile = estimate_noise_profile(buf, n_fft, hop);
    let floor_gain = crate::effects::db_to_lin(-reduction_db.abs());
    let sens = sensitivity.max(0.1);
    let frames = buf.frames();
    if frames < n_fft {
        return;
    }
    let nch = buf.num_channels();
    for c in 0..nch {
        let input = buf.channels[c].clone();
        let mut output = vec![0.0f32; frames];
        let mut window_sum = vec![0.0f32; frames];
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(n_fft);
        let ifft = planner.plan_fft_inverse(n_fft);
        let window: Vec<f32> = (0..n_fft)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (n_fft as f32 - 1.0)).cos())
            .collect();
        let mut pos = 0usize;
        while pos + n_fft <= frames {
            let mut data: Vec<Complex<f32>> = (0..n_fft)
                .map(|i| Complex::new(input[pos + i] * window[i], 0.0))
                .collect();
            fft.process(&mut data);
            for (b, d) in data.iter_mut().enumerate().take(n_fft / 2 + 1) {
                let mag = d.norm();
                let noise = profile.get(b).copied().unwrap_or(0.0) * sens;
                let gain = if mag > noise && mag > 1e-9 {
                    1.0
                } else {
                    floor_gain
                };
                d.re = d.re * gain;
                d.im = d.im * gain;
            }
            // Mirror spectrum for conjugate symmetry
            for b in 1..n_fft / 2 {
                data[n_fft - b] = data[b].conj();
            }
            ifft.process(&mut data);
            let norm = 1.0 / n_fft as f32;
            for i in 0..n_fft {
                output[pos + i] += data[i].re * norm * window[i];
                window_sum[pos + i] += window[i] * window[i];
            }
            pos += hop;
        }
        for i in 0..frames {
            if window_sum[i] > 1e-6 {
                buf.channels[c][i] = output[i] / window_sum[i];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sine_peak_found() {
        let sr = 48000;
        let mut b = AudioBuffer::new(1, sr as usize, sr);
        let freq = 1000.0f32;
        for i in 0..b.frames() {
            b.channels[0][i] = (std::f32::consts::TAU * freq * i as f32 / sr as f32).sin();
        }
        let mags = magnitude_spectrum(&b, 0, 4096);
        let peak_bin = mags
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .unwrap()
            .0;
        let peak_freq = peak_bin as f32 * sr as f32 / 4096.0;
        assert!((peak_freq - 1000.0).abs() < 25.0, "peak={peak_freq}");
    }
}
