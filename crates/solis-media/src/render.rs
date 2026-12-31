//! Export pipeline: render timeline to MP4 (via FFmpeg) or image sequence (pure Rust).

use crate::compositor::Compositor;
use crate::ffmpeg::{drain_stderr, write_frame, Ffmpeg};
use crate::timeline::Project;
use solis_core::jobs::Progress;
use solis_core::{Result, SolisError};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ExportSettings {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub crf: u8,
    pub preset: String,
    pub start_secs: f64,
    pub end_secs: Option<f64>,
    pub audio_wav: Option<String>,
    pub format: ExportFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Mp4,
    PngSequence,
    Gif,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 30.0,
            crf: 20,
            preset: "veryfast".into(),
            start_secs: 0.0,
            end_secs: None,
            audio_wav: None,
            format: ExportFormat::Mp4,
        }
    }
}

/// Render the project to an MP4 file using FFmpeg as the encoder.
/// Progress is reported in permille; cancellation stops the encoder cleanly.
pub fn export_mp4(
    project: &Project,
    settings: &ExportSettings,
    out: &Path,
    progress: &Progress,
) -> Result<()> {
    let ff = Ffmpeg::require()?;
    let end = settings
        .end_secs
        .unwrap_or(project.duration)
        .min(project.duration.max(settings.end_secs.unwrap_or(0.0)));
    let end = if end <= 0.0 { project.duration } else { end };
    let total_frames = (((end - settings.start_secs) * settings.fps).round() as i64).max(1);
    let audio = settings.audio_wav.as_deref().map(Path::new);
    let mut child =
        ff.spawn_rgba_encoder(out, settings.width, settings.height, settings.fps, audio)?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| SolisError::other("encoder stdin unavailable"))?;
    let mut comp = Compositor::new(Some(ff.clone()));
    for i in 0..total_frames {
        if progress.is_cancelled() {
            drop(stdin);
            let _ = child.kill();
            let _ = child.wait();
            return Err(SolisError::Cancelled);
        }
        let t = settings.start_secs + i as f64 / settings.fps;
        let mut frame = comp.render_frame(project, t);
        if frame.width != settings.width || frame.height != settings.height {
            frame = crate::compositor::fit_letterbox(&frame, settings.width, settings.height);
        }
        if let Err(e) = write_frame(&mut stdin, &frame) {
            // Encoder may have exited early; capture its error.
            let err = drain_stderr(child.stderr.take());
            let _ = child.wait();
            return Err(SolisError::other(format!("{e}\n{err}")));
        }
        progress.set_permille(((i + 1) as u32 * 1000) / total_frames.max(1) as u32);
    }
    drop(stdin);
    let status = child
        .wait()
        .map_err(|e| SolisError::other(format!("encoder wait: {e}")))?;
    if !status.success() {
        let err = drain_stderr(child.stderr.take());
        return Err(SolisError::other(format!("ffmpeg encode failed:\n{err}")));
    }
    Ok(())
}

/// Render a PNG image sequence (pure Rust, no FFmpeg needed).
pub fn export_png_sequence(
    project: &Project,
    settings: &ExportSettings,
    dir: &Path,
    progress: &Progress,
) -> Result<usize> {
    std::fs::create_dir_all(dir).map_err(|e| solis_core::error::io_err(dir, e))?;
    let end = settings.end_secs.unwrap_or(project.duration);
    let total_frames = (((end - settings.start_secs) * settings.fps).round() as i64).max(1);
    let mut comp = Compositor::new(Ffmpeg::detect());
    for i in 0..total_frames {
        if progress.is_cancelled() {
            return Err(SolisError::Cancelled);
        }
        let t = settings.start_secs + i as f64 / settings.fps;
        let mut frame = comp.render_frame(project, t);
        if frame.width != settings.width || frame.height != settings.height {
            frame = crate::compositor::fit_letterbox(&frame, settings.width, settings.height);
        }
        let path = dir.join(format!("frame_{:06}.png", i));
        solis_image::codec::save(&frame, &path, 100)?;
        progress.set_permille(((i + 1) as u32 * 1000) / total_frames.max(1) as u32);
    }
    Ok(total_frames as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{MediaRef, TrackKind};

    #[test]
    fn png_sequence_exports_frames() {
        let mut p = Project::new("t", 32, 32, 10.0);
        let ti = p.add_track(TrackKind::Video, "V1");
        let id = p.alloc_id();
        p.tracks[ti].clips.push(crate::timeline::Clip::new(
            id,
            "red",
            MediaRef::SolidColor {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
            0.0,
            0.3,
        ));
        let dir = std::env::temp_dir().join(format!("solis-seq-{}", std::process::id()));
        let settings = ExportSettings {
            width: 32,
            height: 32,
            fps: 10.0,
            start_secs: 0.0,
            end_secs: Some(0.3),
            ..Default::default()
        };
        let n = export_png_sequence(&p, &settings, &dir, &Progress::new()).unwrap();
        assert_eq!(n, 3);
        assert!(dir.join("frame_000000.png").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
