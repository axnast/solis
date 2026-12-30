//! De-interleaved f32 audio buffer with bounded helpers.

#[derive(Debug, Clone)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    /// One Vec per channel.
    pub channels: Vec<Vec<f32>>,
}

impl AudioBuffer {
    pub fn new(channels: usize, frames: usize, sample_rate: u32) -> Self {
        Self {
            sample_rate,
            channels: vec![vec![0.0; frames]; channels],
        }
    }

    pub fn num_channels(&self) -> usize {
        self.channels.len()
    }

    pub fn frames(&self) -> usize {
        self.channels.first().map(|c| c.len()).unwrap_or(0)
    }

    pub fn duration_secs(&self) -> f32 {
        if self.sample_rate == 0 {
            0.0
        } else {
            self.frames() as f32 / self.sample_rate as f32
        }
    }

    /// Peak absolute value across all channels.
    pub fn peak(&self) -> f32 {
        self.channels
            .iter()
            .flat_map(|c| c.iter())
            .fold(0.0f32, |a, b| a.max(b.abs()))
    }

    /// RMS across all channels.
    pub fn rms(&self) -> f32 {
        let mut sum = 0.0f64;
        let mut n = 0u64;
        for ch in &self.channels {
            for v in ch {
                sum += (*v as f64) * (*v as f64);
                n += 1;
            }
        }
        if n == 0 {
            0.0
        } else {
            (sum / n as f64).sqrt() as f32
        }
    }

    pub fn fade_in(&mut self, frames: usize) {
        let n = frames.min(self.frames());
        if n == 0 {
            return;
        }
        for ch in &mut self.channels {
            for i in 0..n {
                let g = i as f32 / n as f32;
                ch[i] *= g;
            }
        }
    }

    pub fn fade_out(&mut self, frames: usize) {
        let total = self.frames();
        let n = frames.min(total);
        for ch in &mut self.channels {
            for i in 0..n {
                let g = (n - i) as f32 / n as f32;
                ch[total - n + i] *= g;
            }
        }
    }

    /// Normalize to a target peak (no-op for silence).
    pub fn normalize(&mut self, target_peak: f32) {
        let p = self.peak();
        if p <= 1e-9 {
            return;
        }
        let g = target_peak / p;
        for ch in &mut self.channels {
            for v in ch.iter_mut() {
                *v *= g;
            }
        }
    }

    /// Hard clip to [-1, 1].
    pub fn clip(&mut self) {
        for ch in &mut self.channels {
            for v in ch.iter_mut() {
                *v = v.clamp(-1.0, 1.0);
            }
        }
    }

    /// Extract a slice; out-of-range frames are zero-filled.
    pub fn slice(&self, start: usize, len: usize) -> AudioBuffer {
        let mut out = AudioBuffer::new(self.num_channels(), len, self.sample_rate);
        for (c, ch) in self.channels.iter().enumerate() {
            for i in 0..len {
                let src = start + i;
                out.channels[c][i] = ch.get(src).copied().unwrap_or(0.0);
            }
        }
        out
    }

    pub fn trim_silence(&mut self, threshold: f32) {
        let frames = self.frames();
        if frames == 0 {
            return;
        }
        let loud = |i: usize| -> bool {
            self.channels.iter().any(|ch| ch[i].abs() > threshold)
        };
        let mut start = 0;
        while start < frames && !loud(start) {
            start += 1;
        }
        let mut end = frames;
        while end > start && !loud(end - 1) {
            end -= 1;
        }
        if start == 0 && end == frames {
            return;
        }
        let sliced = self.slice(start, end.saturating_sub(start));
        *self = sliced;
    }

    /// Downsample into waveform peaks for display: returns (min,max) pairs per bucket.
    pub fn waveform_peaks(&self, buckets: usize) -> Vec<(f32, f32)> {
        let frames = self.frames();
        if frames == 0 || buckets == 0 {
            return Vec::new();
        }
        let per = (frames as f32 / buckets as f32).max(1.0);
        let mut out = Vec::with_capacity(buckets);
        for b in 0..buckets {
            let start = (b as f32 * per) as usize;
            let end = (((b + 1) as f32 * per) as usize).min(frames);
            let mut lo = 0.0f32;
            let mut hi = 0.0f32;
            for ch in &self.channels {
                for i in start..end {
                    lo = lo.min(ch[i]);
                    hi = hi.max(ch[i]);
                }
            }
            out.push((lo, hi));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalize_reaches_target() {
        let mut b = AudioBuffer::new(2, 100, 48000);
        for v in b.channels[0].iter_mut() {
            *v = 0.25;
        }
        b.normalize(0.9);
        assert!((b.peak() - 0.9).abs() < 1e-4);
    }
    #[test]
    fn trim_removes_edges() {
        let mut b = AudioBuffer::new(1, 100, 48000);
        b.channels[0][50] = 1.0;
        b.trim_silence(0.01);
        assert!(b.frames() <= 2);
    }
}
