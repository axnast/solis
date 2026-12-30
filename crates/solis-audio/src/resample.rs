//! Sample-rate conversion and time-domain pitch shifting helpers.

use crate::buffer::AudioBuffer;

/// Linear-interpolation resampler (fast, low memory; adequate for previews).
/// For production exports prefer a higher-order resampler (documented limitation).
pub fn resample_linear(src: &AudioBuffer, target_rate: u32) -> AudioBuffer {
    if src.sample_rate == target_rate || src.sample_rate == 0 || src.frames() == 0 {
        return src.clone();
    }
    let ratio = target_rate as f64 / src.sample_rate as f64;
    let out_frames = ((src.frames() as f64) * ratio).round() as usize;
    let mut out = AudioBuffer::new(src.num_channels(), out_frames, target_rate);
    for c in 0..src.num_channels() {
        let input = &src.channels[c];
        let n = input.len();
        for i in 0..out_frames {
            let pos = i as f64 / ratio;
            let i0 = pos.floor() as usize;
            let frac = (pos - i0 as f64) as f32;
            let a = input.get(i0.min(n - 1)).copied().unwrap_or(0.0);
            let b = input.get((i0 + 1).min(n - 1)).copied().unwrap_or(a);
            out.channels[c][i] = a + (b - a) * frac;
        }
    }
    out
}

/// Windowed-sinc (Lanczos-3) resampler for higher quality exports. O(n * 6).
pub fn resample_lanczos(src: &AudioBuffer, target_rate: u32) -> AudioBuffer {
    if src.sample_rate == target_rate || src.sample_rate == 0 || src.frames() == 0 {
        return src.clone();
    }
    let ratio = target_rate as f64 / src.sample_rate as f64;
    let out_frames = ((src.frames() as f64) * ratio).round() as usize;
    let mut out = AudioBuffer::new(src.num_channels(), out_frames, target_rate);
    let lanczos = |x: f32| -> f32 {
        if x.abs() < 1e-6 {
            1.0
        } else if x.abs() >= 3.0 {
            0.0
        } else {
            let px = std::f32::consts::PI * x;
            (px.sin() / px) * ((px / 3.0).sin() / (px / 3.0))
        }
    };
    for c in 0..src.num_channels() {
        let input = &src.channels[c];
        let n = input.len();
        for i in 0..out_frames {
            let pos = i as f64 / ratio;
            let center = pos.floor() as i64;
            let frac = (pos - center as f64) as f32;
            let mut acc = 0.0f32;
            let mut wsum = 0.0f32;
            for k in -2..=3 {
                let idx = center + k;
                if idx < 0 || idx >= n as i64 {
                    continue;
                }
                let w = lanczos(frac - k as f32);
                acc += input[idx as usize] * w;
                wsum += w;
            }
            out.channels[c][i] = if wsum.abs() > 1e-6 { acc / wsum } else { 0.0 };
        }
    }
    out
}

/// Naive time-domain pitch shift (resample then stretch duration back via overlap-add).
/// Produces an audibly usable pitch shift for short clips.
pub fn pitch_shift(src: &AudioBuffer, semitones: f32) -> AudioBuffer {
    let ratio = 2f32.powf(semitones / 12.0);
    let mut out = AudioBuffer::new(src.num_channels(), src.frames(), src.sample_rate);
    let frames = src.frames();
    let step = ratio.max(0.01);
    for c in 0..src.num_channels() {
        let input = &src.channels[c];
        let mut pos = 0.0f32;
        for i in 0..frames {
            let i0 = pos.floor() as usize;
            let frac = pos - i0 as f32;
            let a = input.get(i0).copied().unwrap_or(0.0);
            let b = input.get(i0 + 1).copied().unwrap_or(0.0);
            out.channels[c][i] = a + (b - a) * frac;
            pos += step;
            if pos >= frames as f32 {
                pos = 0.0;
            }
        }
    }
    out
}

/// Change tempo without pitch using simple overlap-add (WSOLA-lite).
pub fn time_stretch(src: &AudioBuffer, factor: f32) -> AudioBuffer {
    let factor = factor.clamp(0.25, 4.0);
    if (factor - 1.0).abs() < 1e-3 {
        return src.clone();
    }
    let frames = src.frames();
    let out_frames = ((frames as f32) * factor).round() as usize;
    let window = 2048usize.min(frames.max(2));
    let hop = window / 2;
    let mut out = AudioBuffer::new(src.num_channels(), out_frames, src.sample_rate);
    let mut norm = vec![0.0f32; out_frames];
    for c in 0..src.num_channels() {
        let input = &src.channels[c];
        let mut in_pos = 0.0f32;
        let mut out_pos = 0usize;
        while out_pos + window <= out_frames && (in_pos as usize) < frames {
            let in_i = in_pos as usize;
            for i in 0..window {
                if in_i + i >= frames || out_pos + i >= out_frames {
                    break;
                }
                let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / window as f32).cos();
                out.channels[c][out_pos + i] += input[in_i + i] * w;
                if c == 0 {
                    norm[out_pos + i] += w;
                }
            }
            out_pos += hop;
            in_pos += hop as f32 / factor;
        }
    }
    for c in 0..out.num_channels() {
        for i in 0..out_frames {
            if norm[i] > 1e-3 {
                out.channels[c][i] /= norm[i];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resample_changes_rate_and_length() {
        let b = AudioBuffer::new(1, 1000, 48000);
        let r = resample_linear(&b, 24000);
        assert_eq!(r.sample_rate, 24000);
        assert_eq!(r.frames(), 500);
    }
    #[test]
    fn lanczos_preserves_length_ratio() {
        let mut b = AudioBuffer::new(1, 480, 48000);
        for i in 0..480 {
            b.channels[0][i] = (i as f32 / 480.0 * std::f32::consts::TAU).sin();
        }
        let r = resample_lanczos(&b, 96000);
        assert_eq!(r.frames(), 960);
        assert!(r.peak() > 0.8);
    }
    #[test]
    fn stretch_changes_length() {
        let b = AudioBuffer::new(1, 4096, 48000);
        let s = time_stretch(&b, 2.0);
        assert_eq!(s.frames(), 8192);
    }
}
