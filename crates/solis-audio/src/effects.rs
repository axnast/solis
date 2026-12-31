//! Audio effects chain: EQ (biquad), compressor, gate, limiter, reverb, delay,
//! chorus, noise reduction (spectral gate), normalization, pitch/time-independent
//! operations are documented limitations.

use crate::buffer::AudioBuffer;

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct EqBand {
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
    pub kind: EqKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EqKind {
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    Notch,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Effect {
    Eq(Vec<EqBand>),
    Compressor {
        threshold_db: f32,
        ratio: f32,
        attack_ms: f32,
        release_ms: f32,
        makeup_db: f32,
    },
    Gate {
        threshold_db: f32,
        attack_ms: f32,
        release_ms: f32,
    },
    Limiter {
        ceiling_db: f32,
    },
    Reverb {
        room: f32,
        damping: f32,
        wet: f32,
        dry: f32,
    },
    Delay {
        time_ms: f32,
        feedback: f32,
        mix: f32,
    },
    Chorus {
        rate_hz: f32,
        depth_ms: f32,
        mix: f32,
    },
    NoiseReduction {
        reduction_db: f32,
        sensitivity: f32,
    },
    Gain {
        db: f32,
    },
    Normalize {
        peak: f32,
    },
    Reverse,
    FadeIn {
        ms: f32,
    },
    FadeOut {
        ms: f32,
    },
}

impl Effect {
    pub fn name(&self) -> &'static str {
        match self {
            Effect::Eq(_) => "Parametric EQ",
            Effect::Compressor { .. } => "Compressor",
            Effect::Gate { .. } => "Noise Gate",
            Effect::Limiter { .. } => "Limiter",
            Effect::Reverb { .. } => "Reverb",
            Effect::Delay { .. } => "Delay",
            Effect::Chorus { .. } => "Chorus",
            Effect::NoiseReduction { .. } => "Spectral Noise Reduction",
            Effect::Gain { .. } => "Gain",
            Effect::Normalize { .. } => "Normalize",
            Effect::Reverse => "Reverse",
            Effect::FadeIn { .. } => "Fade In",
            Effect::FadeOut { .. } => "Fade Out",
        }
    }

    pub fn apply(&self, buf: &mut AudioBuffer) {
        match self {
            Effect::Eq(bands) => {
                for band in bands {
                    apply_eq_band(buf, band);
                }
            }
            Effect::Compressor {
                threshold_db,
                ratio,
                attack_ms,
                release_ms,
                makeup_db,
            } => {
                apply_compressor(
                    buf,
                    *threshold_db,
                    *ratio,
                    *attack_ms,
                    *release_ms,
                    *makeup_db,
                );
            }
            Effect::Gate {
                threshold_db,
                attack_ms,
                release_ms,
            } => {
                apply_gate(buf, *threshold_db, *attack_ms, *release_ms);
            }
            Effect::Limiter { ceiling_db } => {
                let ceil = db_to_lin(*ceiling_db);
                for ch in &mut buf.channels {
                    for v in ch.iter_mut() {
                        *v = v.clamp(-ceil, ceil);
                    }
                }
            }
            Effect::Reverb {
                room,
                damping,
                wet,
                dry,
            } => apply_reverb(buf, *room, *damping, *wet, *dry),
            Effect::Delay {
                time_ms,
                feedback,
                mix,
            } => apply_delay(buf, *time_ms, *feedback, *mix),
            Effect::Chorus {
                rate_hz,
                depth_ms,
                mix,
            } => apply_chorus(buf, *rate_hz, *depth_ms, *mix),
            Effect::NoiseReduction {
                reduction_db,
                sensitivity,
            } => crate::analysis::spectral_denoise(buf, *reduction_db, *sensitivity),
            Effect::Gain { db } => {
                let g = db_to_lin(*db);
                for ch in &mut buf.channels {
                    for v in ch.iter_mut() {
                        *v *= g;
                    }
                }
            }
            Effect::Normalize { peak } => buf.normalize(*peak),
            Effect::Reverse => {
                for ch in &mut buf.channels {
                    ch.reverse();
                }
            }
            Effect::FadeIn { ms } => {
                let n = (ms / 1000.0 * buf.sample_rate as f32) as usize;
                buf.fade_in(n);
            }
            Effect::FadeOut { ms } => {
                let n = (ms / 1000.0 * buf.sample_rate as f32) as usize;
                buf.fade_out(n);
            }
        }
    }
}

pub fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub fn lin_to_db(v: f32) -> f32 {
    20.0 * v.max(1e-9).log10()
}

/// RBJ cookbook biquad coefficients.
#[derive(Clone, Copy)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    pub fn new(kind: EqKind, freq: f32, gain_db: f32, q: f32, sample_rate: f32) -> Self {
        let w0 = std::f32::consts::TAU * (freq / sample_rate).clamp(1e-5, 0.49);
        let (sn, cs) = w0.sin_cos();
        let alpha = sn / (2.0 * q.max(0.01));
        let a = db_to_lin(gain_db);
        let (b0, b1, b2, a0, a1, a2) = match kind {
            EqKind::Peaking => (
                1.0 + alpha * a,
                -2.0 * cs,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cs,
                1.0 - alpha / a,
            ),
            EqKind::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cs + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cs),
                    a * ((a + 1.0) - (a - 1.0) * cs - s),
                    (a + 1.0) + (a - 1.0) * cs + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cs),
                    (a + 1.0) + (a - 1.0) * cs - s,
                )
            }
            EqKind::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cs + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cs),
                    a * ((a + 1.0) + (a - 1.0) * cs - s),
                    (a + 1.0) - (a - 1.0) * cs + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cs),
                    (a + 1.0) - (a - 1.0) * cs - s,
                )
            }
            EqKind::LowPass => (
                (1.0 - cs) / 2.0,
                1.0 - cs,
                (1.0 - cs) / 2.0,
                1.0 + alpha,
                -2.0 * cs,
                1.0 - alpha,
            ),
            EqKind::HighPass => (
                (1.0 + cs) / 2.0,
                -(1.0 + cs),
                (1.0 + cs) / 2.0,
                1.0 + alpha,
                -2.0 * cs,
                1.0 - alpha,
            ),
            EqKind::Notch => (1.0, -2.0 * cs, 1.0, 1.0 + alpha, -2.0 * cs, 1.0 - alpha),
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

pub fn apply_eq_band(buf: &mut AudioBuffer, band: &EqBand) {
    let sr = buf.sample_rate as f32;
    for ch in &mut buf.channels {
        let mut filter = Biquad::new(band.kind, band.freq, band.gain_db, band.q, sr);
        for v in ch.iter_mut() {
            *v = filter.process(*v);
        }
    }
}

fn apply_compressor(
    buf: &mut AudioBuffer,
    threshold_db: f32,
    ratio: f32,
    attack_ms: f32,
    release_ms: f32,
    makeup_db: f32,
) {
    let sr = buf.sample_rate as f32;
    let attack = (-1.0 / (attack_ms.max(0.01) * 0.001 * sr)).exp();
    let release = (-1.0 / (release_ms.max(0.01) * 0.001 * sr)).exp();
    let ratio = ratio.max(1.0);
    let makeup = db_to_lin(makeup_db);
    let nch = buf.num_channels();
    if nch == 0 {
        return;
    }
    let frames = buf.frames();
    let mut env = 0.0f32;
    for i in 0..frames {
        let mut peak = 0.0f32;
        for c in 0..nch {
            peak = peak.max(buf.channels[c][i].abs());
        }
        if peak > env {
            env = attack * env + (1.0 - attack) * peak;
        } else {
            env = release * env + (1.0 - release) * peak;
        }
        let env_db = lin_to_db(env);
        let over = env_db - threshold_db;
        let gain_db = if over > 0.0 {
            -over * (1.0 - 1.0 / ratio)
        } else {
            0.0
        };
        let g = db_to_lin(gain_db) * makeup;
        for c in 0..nch {
            buf.channels[c][i] *= g;
        }
    }
}

fn apply_gate(buf: &mut AudioBuffer, threshold_db: f32, attack_ms: f32, release_ms: f32) {
    let sr = buf.sample_rate as f32;
    let attack = (-1.0 / (attack_ms.max(0.01) * 0.001 * sr)).exp();
    let release = (-1.0 / (release_ms.max(0.01) * 0.001 * sr)).exp();
    let threshold = db_to_lin(threshold_db);
    let nch = buf.num_channels();
    let frames = buf.frames();
    let mut gain = 0.0f32;
    for i in 0..frames {
        let mut peak = 0.0f32;
        for c in 0..nch {
            peak = peak.max(buf.channels[c][i].abs());
        }
        let target = if peak > threshold { 1.0 } else { 0.0 };
        if target > gain {
            gain = attack * gain + (1.0 - attack) * target;
        } else {
            gain = release * gain + (1.0 - release) * target;
        }
        for c in 0..nch {
            buf.channels[c][i] *= gain;
        }
    }
}

fn apply_reverb(buf: &mut AudioBuffer, room: f32, damping: f32, wet: f32, dry: f32) {
    let sr = buf.sample_rate as f32;
    // 4 comb filters + 2 allpass per channel (Schroeder).
    let combs = [1116.0, 1188.0, 1277.0, 1356.0];
    let allpass = [556.0, 441.0];
    let room = room.clamp(0.0, 0.98);
    let damp = damping.clamp(0.0, 0.99);
    for ch in &mut buf.channels {
        let frames = ch.len();
        let mut out = vec![0.0f32; frames];
        for &c_len in &combs {
            let len = ((c_len * sr / 44100.0) as usize).max(1);
            let mut delay = vec![0.0f32; len];
            let mut idx = 0;
            let mut lp = 0.0f32;
            for i in 0..frames {
                let input = ch[i];
                let d = delay[idx];
                lp = d * (1.0 - damp) + lp * damp;
                delay[idx] = input + lp * room;
                out[i] += d * 0.25;
                idx = (idx + 1) % len;
            }
        }
        for &a_len in &allpass {
            let len = ((a_len * sr / 44100.0) as usize).max(1);
            let mut delay = vec![0.0f32; len];
            let mut idx = 0;
            for i in 0..frames {
                let d = delay[idx];
                let input = out[i];
                let y = -input + d;
                delay[idx] = input + d * 0.5;
                out[i] = y;
                idx = (idx + 1) % len;
            }
        }
        for i in 0..frames {
            ch[i] = ch[i] * dry + out[i] * wet;
        }
    }
}

fn apply_delay(buf: &mut AudioBuffer, time_ms: f32, feedback: f32, mix: f32) {
    let sr = buf.sample_rate as f32;
    let len = ((time_ms / 1000.0 * sr) as usize).max(1);
    let fb = feedback.clamp(0.0, 0.99);
    let mix = mix.clamp(0.0, 1.0);
    for ch in &mut buf.channels {
        let frames = ch.len();
        let mut delay = vec![0.0f32; len];
        let mut idx = 0;
        for i in 0..frames {
            let d = delay[idx];
            let dry = ch[i];
            delay[idx] = dry + d * fb;
            ch[i] = dry * (1.0 - mix) + d * mix;
            idx = (idx + 1) % len;
        }
    }
}

fn apply_chorus(buf: &mut AudioBuffer, rate_hz: f32, depth_ms: f32, mix: f32) {
    let sr = buf.sample_rate as f32;
    let frames = buf.frames();
    let max_delay = ((depth_ms * 2.0 + 2.0) / 1000.0 * sr) as usize + 2;
    let mix = mix.clamp(0.0, 1.0);
    for ch in &mut buf.channels {
        let mut delay = vec![0.0f32; max_delay];
        let mut idx = 0usize;
        for i in 0..frames {
            let t = i as f32 / sr;
            let lfo = (t * rate_hz * std::f32::consts::TAU).sin() * 0.5 + 0.5;
            let d_samples = ((depth_ms * lfo + 1.0) / 1000.0 * sr) as usize;
            let d_idx = (idx + max_delay - (d_samples % max_delay)) % max_delay;
            let wet = delay[d_idx];
            let dry = ch[i];
            delay[idx] = dry;
            ch[i] = dry * (1.0 - mix) + wet * mix;
            idx = (idx + 1) % max_delay;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_scales_signal() {
        let mut b = AudioBuffer::new(1, 100, 48000);
        b.channels[0].fill(0.5);
        Effect::Gain { db: -6.0206 }.apply(&mut b);
        assert!((b.channels[0][0] - 0.25).abs() < 1e-3);
    }

    #[test]
    fn limiter_clamps() {
        let mut b = AudioBuffer::new(1, 100, 48000);
        b.channels[0][10] = 2.0;
        b.channels[0][20] = -2.0;
        Effect::Limiter { ceiling_db: 0.0 }.apply(&mut b);
        assert!(b.peak() <= 1.0 + 1e-6);
    }

    #[test]
    fn compressor_reduces_loud_signal() {
        let mut b = AudioBuffer::new(1, 48000, 48000);
        b.channels[0].fill(0.9);
        Effect::Compressor {
            threshold_db: -12.0,
            ratio: 4.0,
            attack_ms: 1.0,
            release_ms: 50.0,
            makeup_db: 0.0,
        }
        .apply(&mut b);
        assert!(b.channels[0][20000] < 0.5, "{}", b.channels[0][20000]);
    }

    #[test]
    fn eq_highpass_attenuates_dc() {
        let mut b = AudioBuffer::new(1, 4800, 48000);
        b.channels[0].fill(1.0);
        Effect::Eq(vec![EqBand {
            freq: 200.0,
            gain_db: 0.0,
            q: 0.707,
            kind: EqKind::HighPass,
        }])
        .apply(&mut b);
        assert!(b.channels[0][4000].abs() < 0.1, "{}", b.channels[0][4000]);
    }

    #[test]
    fn reverse_flips() {
        let mut b = AudioBuffer::new(1, 4, 48000);
        b.channels[0] = vec![1.0, 2.0, 3.0, 4.0];
        Effect::Reverse.apply(&mut b);
        assert_eq!(b.channels[0], vec![4.0, 3.0, 2.0, 1.0]);
    }
}
