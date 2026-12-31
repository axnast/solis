//! The Motion document: a `solis_media::timeline::Project` plus editor-owned
//! metadata (project settings that the engine does not carry).
//!
//! The engine `Project` is serialized verbatim inside the `.solisproj` JSON so
//! that `solis-media`'s compositor and exporter can be handed a project
//! directly, without translation.

use serde::{Deserialize, Serialize};
use solis_media::timeline::{Clip, MediaRef, Project, TrackKind};

/// What a clip's media is, in terms the editor cares about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Video,
    Image,
    Audio,
    Solid,
    Generator,
}

impl MediaKind {
    pub fn label(&self) -> &'static str {
        match self {
            MediaKind::Video => "video",
            MediaKind::Image => "image",
            MediaKind::Audio => "audio",
            MediaKind::Solid => "solid",
            MediaKind::Generator => "generator",
        }
    }
}

pub fn media_kind(m: &MediaRef) -> MediaKind {
    match m {
        MediaRef::SolidColor { .. } => MediaKind::Solid,
        MediaRef::Generator { .. } => MediaKind::Generator,
        MediaRef::Sequence { .. } => MediaKind::Video,
        MediaRef::File { path, .. } => {
            let ext = std::path::Path::new(path)
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            match ext.as_str() {
                "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "webp" | "gif" | "qoi" | "tga"
                | "exr" | "hdr" => MediaKind::Image,
                "wav" | "mp3" | "ogg" | "flac" | "aac" | "m4a" | "aiff" | "opus" => MediaKind::Audio,
                _ => MediaKind::Video,
            }
        }
    }
}

/// Editor-only state that lives alongside the engine project.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionDoc {
    pub project: Project,
    /// Playhead position in seconds (persisted so reopening resumes where you left off).
    pub playhead: f64,
    /// Timeline zoom, pixels per second.
    pub pixels_per_second: f32,
    /// Tracks that are audio-only (derived from TrackKind::Audio, kept in sync).
    #[serde(default)]
    pub notes: String,
}

impl Default for MotionDoc {
    fn default() -> Self {
        Self::new_default_project()
    }
}

impl MotionDoc {
    /// A 1920×1080 / 30 fps project with V1, A1, T1 — the minimum useful layout.
    pub fn new_default_project() -> Self {
        Self::from_project(Project::new("Untitled", 1920, 1080, 30.0))
    }

    pub fn from_project(mut project: Project) -> Self {
        if project.tracks.is_empty() {
            project.add_track(TrackKind::Video, "V1");
            project.add_track(TrackKind::Audio, "A1");
            project.add_track(TrackKind::Title, "T1");
        }
        Self {
            project,
            playhead: 0.0,
            pixels_per_second: 80.0,
            notes: String::new(),
        }
    }

    /// A new project with the given format.
    pub fn new_project(name: &str, width: u32, height: u32, fps: f64) -> Self {
        Self::from_project(Project::new(name, width, height, fps))
    }

    pub fn duration(&self) -> f64 {
        self.project.duration
    }

    /// Snap a time to the nearest frame boundary.
    pub fn snap_frame(&self, t: f64) -> f64 {
        self.project.snap_to_frame(t.max(0.0))
    }

    /// Snap a time to clip edges / markers / zero within a pixel-derived threshold.
    pub fn snap_magnetic(&self, t: f64) -> f64 {
        let threshold = 8.0 / self.pixels_per_second.max(1.0) as f64;
        let snapped = self.project.snap_time(t, threshold);
        // Always land on a frame boundary after magnetic snapping.
        self.project.snap_to_frame(snapped.max(0.0))
    }

    /// Total frames in the project timeline.
    pub fn frame_count(&self) -> u64 {
        self.project.frame_count()
    }

    /// Human timecode for the playhead at the project frame rate.
    pub fn timecode(&self, t: f64) -> String {
        solis_core::units::format_timecode(t, self.project.fps)
    }
}

/// Helper: does this clip overlap `[start, end)` on the same track?
pub fn overlaps(c: &Clip, start: f64, end: f64) -> bool {
    c.start < end - 1e-9 && c.end() > start + 1e-9
}

/// Find a free slot on `track_index` of at least `duration` starting at or after
/// `preferred`, scanning later if occupied. Returns the start time.
pub fn find_free_slot(project: &Project, track_index: usize, preferred: f64, duration: f64) -> f64 {
    let Some(track) = project.tracks.get(track_index) else {
        return preferred.max(0.0);
    };
    let mut t = preferred.max(0.0);
    // Sort by start; walk forward past anything that overlaps.
    let mut clips: Vec<&Clip> = track.clips.iter().collect();
    clips.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    let mut guard = 0;
    loop {
        guard += 1;
        if guard > 10_000 {
            return t;
        }
        let hit = clips
            .iter()
            .find(|c| c.start < t + duration - 1e-9 && c.end() > t + 1e-9);
        match hit {
            Some(c) => t = c.end(),
            None => return t,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_project_has_video_audio_title() {
        let d = MotionDoc::default();
        assert_eq!(d.project.tracks.len(), 3);
        assert_eq!(d.project.width, 1920);
        assert_eq!(d.project.fps, 30.0);
        assert!(d.project.tracks.iter().any(|t| t.kind == TrackKind::Video));
        assert!(d.project.tracks.iter().any(|t| t.kind == TrackKind::Audio));
        assert!(d.project.tracks.iter().any(|t| t.kind == TrackKind::Title));
    }

    #[test]
    fn snap_frame_rounds_to_frame() {
        let d = MotionDoc::default();
        assert!((d.snap_frame(0.51) - 0.5).abs() < 1e-9);
        assert!((d.snap_frame(0.0) - 0.0).abs() < 1e-9);
        assert!((d.snap_frame(-3.0) - 0.0).abs() < 1e-9);
    }

    #[test]
    fn media_kind_classifies_extensions() {
        assert_eq!(
            media_kind(&MediaRef::file("a/b/c.mp4")),
            MediaKind::Video
        );
        assert_eq!(
            media_kind(&MediaRef::file("a/b/c.PNG")),
            MediaKind::Image
        );
        assert_eq!(media_kind(&MediaRef::file("x.wav")), MediaKind::Audio);
        assert_eq!(
            media_kind(&MediaRef::SolidColor {
                r: 1,
                g: 2,
                b: 3,
                a: 4
            }),
            MediaKind::Solid
        );
        assert_eq!(
            media_kind(&MediaRef::Generator {
                kind: "color_bars".into(),
                seed: 0
            }),
            MediaKind::Generator
        );
    }

    #[test]
    fn find_free_slot_skips_occupied() {
        let mut d = MotionDoc::default();
        let tid = d.project.tracks[0].id;
        let cid = d.project.alloc_id();
        d.project.tracks[0].clips.push(Clip::new(
            cid,
            "a",
            MediaRef::file("a.mp4"),
            0.0,
            5.0,
        ));
        assert_eq!(find_free_slot(&d.project, 0, 0.0, 2.0), 5.0);
        assert_eq!(find_free_slot(&d.project, 0, 6.0, 2.0), 6.0);
        assert_eq!(find_free_slot(&d.project, 0, 5.0, 2.0), 5.0);
        let _ = tid;
    }

    #[test]
    fn timecode_is_smpte() {
        let d = MotionDoc::default();
        assert_eq!(d.timecode(1.5), "00:00:01:15");
    }

    #[test]
    fn doc_roundtrips_json() {
        let d = MotionDoc::default();
        let s = serde_json::to_string(&d).unwrap();
        let back: MotionDoc = serde_json::from_str(&s).unwrap();
        assert_eq!(back.project.tracks.len(), 3);
    }
}
