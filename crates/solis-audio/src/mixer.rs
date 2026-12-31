//! Multitrack audio mixing: tracks with gain, pan, mute/solo, clips and effect chains.

use crate::buffer::AudioBuffer;
use crate::effects::Effect;

#[derive(Debug, Clone)]
pub struct Clip {
    pub buffer: AudioBuffer,
    /// Start frame on the timeline.
    pub start_frame: usize,
    /// Offset into the source buffer.
    pub source_offset: usize,
    pub gain_db: f32,
    pub fade_in_frames: usize,
    pub fade_out_frames: usize,
}

#[derive(Debug, Clone)]
pub struct Track {
    pub name: String,
    pub clips: Vec<Clip>,
    pub gain_db: f32,
    /// -1.0 (left) .. 1.0 (right)
    pub pan: f32,
    pub muted: bool,
    pub solo: bool,
    pub effects: Vec<Effect>,
}

impl Track {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            clips: Vec::new(),
            gain_db: 0.0,
            pan: 0.0,
            muted: false,
            solo: false,
            effects: Vec::new(),
        }
    }

    pub fn end_frame(&self) -> usize {
        self.clips
            .iter()
            .map(|c| c.start_frame + c.buffer.frames().saturating_sub(c.source_offset))
            .max()
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone)]
pub struct Mixer {
    pub sample_rate: u32,
    pub tracks: Vec<Track>,
    pub master_gain_db: f32,
    pub master_effects: Vec<Effect>,
}

impl Mixer {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            tracks: Vec::new(),
            master_gain_db: 0.0,
            master_effects: Vec::new(),
        }
    }

    pub fn add_track(&mut self, track: Track) -> usize {
        self.tracks.push(track);
        self.tracks.len() - 1
    }

    pub fn duration_frames(&self) -> usize {
        self.tracks.iter().map(|t| t.end_frame()).max().unwrap_or(0)
    }

    /// Render the full mixdown. Stereo output. Bounded memory: one track at a time.
    pub fn render(&self) -> AudioBuffer {
        let total = self.duration_frames().max(1);
        let mut mix = AudioBuffer::new(2, total, self.sample_rate);
        let any_solo = self.tracks.iter().any(|t| t.solo);
        for track in &self.tracks {
            if track.muted || (any_solo && !track.solo) {
                continue;
            }
            let mut rendered = AudioBuffer::new(2, total, self.sample_rate);
            for clip in &track.clips {
                let src_frames = clip.buffer.frames().saturating_sub(clip.source_offset);
                let gain = crate::effects::db_to_lin(clip.gain_db);
                for i in 0..src_frames {
                    let dst_i = clip.start_frame + i;
                    if dst_i >= total {
                        break;
                    }
                    let mut g = gain;
                    if clip.fade_in_frames > 0 && i < clip.fade_in_frames {
                        g *= i as f32 / clip.fade_in_frames as f32;
                    }
                    if clip.fade_out_frames > 0 && i + clip.fade_out_frames >= src_frames {
                        let rem = src_frames - i;
                        g *= rem as f32 / clip.fade_out_frames as f32;
                    }
                    for out_c in 0..2 {
                        let src_c = out_c.min(clip.buffer.num_channels().saturating_sub(1));
                        rendered.channels[out_c][dst_i] +=
                            clip.buffer.channels[src_c][clip.source_offset + i] * g;
                    }
                }
            }
            for fx in &track.effects {
                fx.apply(&mut rendered);
            }
            let gain = crate::effects::db_to_lin(track.gain_db);
            let pan = track.pan.clamp(-1.0, 1.0);
            // Constant-power pan law
            let angle = (pan + 1.0) * 0.25 * std::f32::consts::PI;
            let gl = angle.cos() * gain;
            let gr = angle.sin() * gain;
            for i in 0..total {
                mix.channels[0][i] += rendered.channels[0][i] * gl;
                mix.channels[1][i] += rendered.channels[1][i] * gr;
            }
        }
        let mg = crate::effects::db_to_lin(self.master_gain_db);
        for ch in &mut mix.channels {
            for v in ch.iter_mut() {
                *v *= mg;
            }
        }
        for fx in &self.master_effects {
            fx.apply(&mut mix);
        }
        mix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frames: usize, sr: u32, amp: f32) -> AudioBuffer {
        let mut b = AudioBuffer::new(1, frames, sr);
        for i in 0..frames {
            b.channels[0][i] = (std::f32::consts::TAU * 440.0 * i as f32 / sr as f32).sin() * amp;
        }
        b
    }

    #[test]
    fn two_tracks_sum() {
        let sr = 48000;
        let mut m = Mixer::new(sr);
        let t1 = Track {
            clips: vec![Clip {
                buffer: tone(1000, sr, 0.5),
                start_frame: 0,
                source_offset: 0,
                gain_db: 0.0,
                fade_in_frames: 0,
                fade_out_frames: 0,
            }],
            ..Track::new("A")
        };
        let t2 = Track {
            clips: vec![Clip {
                buffer: tone(1000, sr, 0.5),
                start_frame: 0,
                source_offset: 0,
                gain_db: 0.0,
                fade_in_frames: 0,
                fade_out_frames: 0,
            }],
            ..Track::new("B")
        };
        m.add_track(t1);
        m.add_track(t2);
        let out = m.render();
        assert_eq!(out.frames(), 1000);
        assert!(out.peak() > 0.5);
    }

    #[test]
    fn mute_removes_track() {
        let sr = 48000;
        let mut m = Mixer::new(sr);
        let mut t = Track::new("Muted");
        t.muted = true;
        t.clips.push(Clip {
            buffer: tone(100, sr, 1.0),
            start_frame: 0,
            source_offset: 0,
            gain_db: 0.0,
            fade_in_frames: 0,
            fade_out_frames: 0,
        });
        m.add_track(t);
        let out = m.render();
        assert!(out.peak() < 1e-6);
    }

    #[test]
    fn pan_left_silences_right() {
        let sr = 48000;
        let mut m = Mixer::new(sr);
        let mut t = Track::new("Left");
        t.pan = -1.0;
        t.clips.push(Clip {
            buffer: tone(100, sr, 1.0),
            start_frame: 0,
            source_offset: 0,
            gain_db: 0.0,
            fade_in_frames: 0,
            fade_out_frames: 0,
        });
        m.add_track(t);
        let out = m.render();
        assert!(out.channels[1].iter().all(|v| v.abs() < 1e-3));
        assert!(out.channels[0].iter().any(|v| v.abs() > 0.5));
    }
}
