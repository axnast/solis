//! Non-destructive timeline model: tracks, clips, transitions, markers, sequences.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Video,
    Audio,
    Title,
    Adjustment,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MediaRef {
    File {
        path: String,
        proxy: Option<String>,
    },
    SolidColor {
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    },
    /// Procedural generator (color bars, countdown, gradient, checkerboard).
    Generator {
        kind: String,
        seed: u32,
    },
    /// Nested sequence by id.
    Sequence {
        id: u64,
    },
}

impl MediaRef {
    pub fn file(path: &str) -> Self {
        MediaRef::File {
            path: path.to_string(),
            proxy: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transition {
    /// e.g. "dissolve", "wipe_left", "slide_up", "dip_to_black"
    pub kind: String,
    /// Duration in seconds.
    pub duration: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    pub name: String,
    pub media: MediaRef,
    /// Timeline start in seconds.
    pub start: f64,
    /// Duration on the timeline in seconds.
    pub duration: f64,
    /// Trim-in offset into the source media, seconds.
    pub source_in: f64,
    pub speed: f64,
    pub opacity: f32,
    /// Transform in normalized clip coordinates.
    pub scale: [f32; 2],
    pub position: [f32; 2],
    pub rotation_deg: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    /// LUT path (applied in grade pass).
    pub lut: Option<String>,
    /// Keyframed properties (name -> keyframes).
    pub keyframes: Vec<Keyframe>,
    /// Simple transition into the previous clip on the same track.
    pub transition_in: Option<Transition>,
    /// Volume for audio (linear, 0..2).
    pub volume: f32,
    /// Speed-ramp keyframes (time, speed multiplier).
    pub speed_ramp: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Keyframe {
    pub property: String,
    pub time: f64,
    pub value: f32,
    /// Interpolation: "linear", "hold", "ease_in", "ease_out", "ease_in_out"
    pub interp: String,
}

impl Clip {
    pub fn new(
        id: u64,
        name: impl Into<String>,
        media: MediaRef,
        start: f64,
        duration: f64,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            media,
            start,
            duration,
            source_in: 0.0,
            speed: 1.0,
            opacity: 1.0,
            scale: [1.0, 1.0],
            position: [0.0, 0.0],
            rotation_deg: 0.0,
            flip_h: false,
            flip_v: false,
            lut: None,
            keyframes: Vec::new(),
            transition_in: None,
            volume: 1.0,
            speed_ramp: Vec::new(),
        }
    }

    pub fn end(&self) -> f64 {
        self.start + self.duration
    }

    pub fn contains_time(&self, t: f64) -> bool {
        t >= self.start && t < self.end()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: u64,
    pub name: String,
    pub kind: TrackKind,
    pub clips: Vec<Clip>,
    pub muted: bool,
    pub solo: bool,
    pub locked: bool,
    pub visible: bool,
    pub opacity: f32,
    pub blend_mode: solis_color::BlendMode,
}

impl Track {
    pub fn new(id: u64, name: impl Into<String>, kind: TrackKind) -> Self {
        Self {
            id,
            name: name.into(),
            kind,
            clips: Vec::new(),
            muted: false,
            solo: false,
            locked: false,
            visible: true,
            opacity: 1.0,
            blend_mode: solis_color::BlendMode::Normal,
        }
    }

    pub fn end(&self) -> f64 {
        self.clips.iter().map(|c| c.end()).fold(0.0, f64::max)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Marker {
    pub time: f64,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub schema_version: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub sample_rate: u32,
    pub duration: f64,
    pub tracks: Vec<Track>,
    pub markers: Vec<Marker>,
    pub next_id: u64,
    /// Global grade LUT path.
    pub master_lut: Option<String>,
    /// Working color space tag.
    pub color_space: String,
    pub audio_sample_rate: u32,
}

impl Project {
    pub fn new(name: impl Into<String>, width: u32, height: u32, fps: f64) -> Self {
        Self {
            schema_version: 1,
            name: name.into(),
            width,
            height,
            fps,
            sample_rate: 48000,
            duration: 0.0,
            tracks: Vec::new(),
            markers: Vec::new(),
            next_id: 1,
            master_lut: None,
            color_space: "sRGB".into(),
            audio_sample_rate: 48000,
        }
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn add_track(&mut self, kind: TrackKind, name: &str) -> usize {
        let id = self.alloc_id();
        self.tracks.push(Track::new(id, name, kind));
        self.tracks.len() - 1
    }

    pub fn recompute_duration(&mut self) -> f64 {
        let d = self.tracks.iter().map(|t| t.end()).fold(0.0, f64::max);
        self.duration = d;
        d
    }

    pub fn frame_count(&self) -> u64 {
        (self.duration * self.fps).round().max(0.0) as u64
    }

    pub fn snap_to_frame(&self, t: f64) -> f64 {
        if self.fps <= 0.0 {
            return t;
        }
        (t * self.fps).round() / self.fps
    }

    /// Find a track by id.
    pub fn track(&self, id: u64) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }
    pub fn track_mut(&mut self, id: u64) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    /// Split the clip at `time` on track `track_id`. Returns the new clip id.
    pub fn split_clip(&mut self, track_id: u64, clip_id: u64, time: f64) -> Option<u64> {
        let new_id = self.next_id;
        let mut allocated = false;
        let result = {
            let track = self.tracks.iter_mut().find(|t| t.id == track_id)?;
            let idx = track.clips.iter().position(|c| c.id == clip_id)?;
            let clip = &track.clips[idx];
            if time <= clip.start || time >= clip.end() {
                return None;
            }
            let left_dur = time - clip.start;
            let right_dur = clip.duration - left_dur;
            let mut right = clip.clone();
            right.id = new_id;
            right.start = time;
            right.duration = right_dur;
            right.source_in = clip.source_in + left_dur * clip.speed;
            right.transition_in = None;
            let left = &mut track.clips[idx];
            left.duration = left_dur;
            track.clips.insert(idx + 1, right);
            allocated = true;
            Some(new_id)
        };
        if allocated {
            self.next_id += 1;
        }
        result
    }

    /// Ripple delete: remove a clip and shift later clips on the same track left.
    pub fn ripple_delete(&mut self, track_id: u64, clip_id: u64) -> bool {
        let Some(track) = self.tracks.iter_mut().find(|t| t.id == track_id) else {
            return false;
        };
        let Some(idx) = track.clips.iter().position(|c| c.id == clip_id) else {
            return false;
        };
        let removed = track.clips.remove(idx);
        for c in track.clips.iter_mut().skip(idx) {
            if c.start >= removed.end() - 1e-6 {
                c.start = (c.start - removed.duration).max(0.0);
            }
        }
        true
    }

    /// Snap a candidate time to the nearest clip edge or marker within `threshold`.
    pub fn snap_time(&self, t: f64, threshold: f64) -> f64 {
        let mut best = t;
        let mut best_d = threshold;
        let mut consider = |candidate: f64| {
            let d = (candidate - t).abs();
            if d < best_d {
                best_d = d;
                best = candidate;
            }
        };
        for track in &self.tracks {
            for clip in &track.clips {
                consider(clip.start);
                consider(clip.end());
            }
        }
        for m in &self.markers {
            consider(m.time);
        }
        consider(0.0);
        best
    }

    /// Validate structural invariants (used by tests and on load).
    pub fn validate(&self) -> Result<(), String> {
        if self.width == 0 || self.height == 0 {
            return Err("zero project dimensions".into());
        }
        if self.fps <= 0.0 {
            return Err("fps must be positive".into());
        }
        let mut ids = std::collections::HashSet::new();
        for t in &self.tracks {
            if !ids.insert(t.id) {
                return Err(format!("duplicate track id {}", t.id));
            }
            for c in &t.clips {
                if !ids.insert(c.id) {
                    return Err(format!("duplicate clip id {}", c.id));
                }
                if c.duration <= 0.0 {
                    return Err(format!("clip {} has non-positive duration", c.id));
                }
                if c.speed <= 0.0 {
                    return Err(format!("clip {} has non-positive speed", c.id));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_project() -> Project {
        let mut p = Project::new("Test", 1920, 1080, 30.0);
        let ti = p.add_track(TrackKind::Video, "V1");
        let id = p.alloc_id();
        let clip = Clip::new(id, "clip", MediaRef::file("a.mp4"), 0.0, 10.0);
        p.tracks[ti].clips.push(clip);
        p
    }

    #[test]
    fn split_creates_two_clips() {
        let mut p = demo_project();
        let tid = p.tracks[0].id;
        let cid = p.tracks[0].clips[0].id;
        let new_id = p.split_clip(tid, cid, 4.0).unwrap();
        assert_eq!(p.tracks[0].clips.len(), 2);
        let left = &p.tracks[0].clips[0];
        let right = &p.tracks[0].clips[1];
        assert_eq!(left.duration, 4.0);
        assert_eq!(right.id, new_id);
        assert_eq!(right.start, 4.0);
        assert_eq!(right.duration, 6.0);
        assert_eq!(right.source_in, 4.0);
    }

    #[test]
    fn ripple_delete_shifts_following() {
        let mut p = demo_project();
        let tid = p.tracks[0].id;
        let cid = p.tracks[0].clips[0].id;
        let new_id = p.split_clip(tid, cid, 4.0).unwrap();
        let first = p.tracks[0].clips[0].id;
        assert!(p.ripple_delete(tid, first));
        assert_eq!(p.tracks[0].clips.len(), 1);
        assert_eq!(p.tracks[0].clips[0].id, new_id);
        assert_eq!(p.tracks[0].clips[0].start, 0.0);
    }

    #[test]
    fn snap_finds_clip_edge() {
        let p = demo_project();
        assert_eq!(p.snap_time(9.95, 0.1), 10.0);
        assert_eq!(p.snap_time(0.04, 0.1), 0.0);
    }

    #[test]
    fn validate_ok() {
        let p = demo_project();
        assert!(p.validate().is_ok());
    }

    #[test]
    fn project_roundtrip_json() {
        let p = demo_project();
        let s = serde_json::to_string(&p).unwrap();
        let back: Project = serde_json::from_str(&s).unwrap();
        assert_eq!(back.tracks.len(), 1);
        assert_eq!(back.width, 1920);
    }
}
