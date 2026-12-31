//! Solis Media Engine — video decoding/encoding through FFmpeg interoperability,
//! with all timeline/compositing/effects logic implemented in pure Rust.
//!
//! FFmpeg is an *optional* external runtime tool: Solis detects `ffmpeg`/`ffprobe` on
//! `PATH` (or via `SOLIS_FFMPEG_DIR`). When absent, still-image and audio-only workflows
//! continue to work and video features report a clear "FFmpeg not found" error. No
//! network access is ever required.

pub mod compositor;
pub mod ffmpeg;
pub mod keyframe;
pub mod proxy;
pub mod render;
pub mod subtitles;
pub mod timeline;

pub use ffmpeg::{Ffmpeg, VideoInfo};
pub use timeline::{Clip, MediaRef, Project, Track, TrackKind, Transition};
