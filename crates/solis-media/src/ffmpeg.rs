//! FFmpeg/FFprobe process wrappers (streaming pipes, cancellable via child kill).

use solis_core::{Result, SolisError};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_secs: f64,
    pub video_codec: String,
    pub audio_codec: String,
    pub has_audio: bool,
    pub bitrate_kbps: f64,
    pub rotation: i32,
}

#[derive(Debug, Clone)]
pub struct Ffmpeg {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Ffmpeg {
    /// Locate FFmpeg binaries: explicit dir, `SOLIS_FFMPEG_DIR`, then `PATH`.
    pub fn detect() -> Option<Self> {
        let exe = if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        };
        let probe = if cfg!(windows) {
            "ffprobe.exe"
        } else {
            "ffprobe"
        };
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Ok(d) = std::env::var("SOLIS_FFMPEG_DIR") {
            dirs.push(PathBuf::from(d));
        }
        if let Ok(path) = std::env::var("PATH") {
            for p in std::env::split_paths(&path) {
                dirs.push(p);
            }
        }
        for dir in dirs {
            let f = dir.join(exe);
            let p = dir.join(probe);
            if f.is_file() && p.is_file() {
                return Some(Self {
                    ffmpeg: f,
                    ffprobe: p,
                });
            }
        }
        None
    }

    pub fn require() -> Result<Self> {
        Self::detect().ok_or_else(|| {
            SolisError::NotFound(
                "FFmpeg was not found. Install FFmpeg and ensure ffmpeg/ffprobe are on PATH \
                 (or set SOLIS_FFMPEG_DIR). Video import/export is disabled until then; \
                 image, audio and design applications work without FFmpeg."
                    .into(),
            )
        })
    }

    pub fn version(&self) -> String {
        Command::new(&self.ffmpeg)
            .arg("-version")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| s.lines().next().map(|l| l.to_string()))
            .unwrap_or_else(|| "unknown".into())
    }

    /// Probe a media file using ffprobe JSON output.
    pub fn probe(&self, path: &Path) -> Result<VideoInfo> {
        let out = Command::new(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-print_format",
                "json",
                "-show_format",
                "-show_streams",
            ])
            .arg(path)
            .output()
            .map_err(|e| SolisError::other(format!("ffprobe failed to start: {e}")))?;
        if !out.status.success() {
            return Err(SolisError::invalid(format!(
                "ffprobe error: {}",
                String::from_utf8_lossy(&out.stderr)
            )));
        }
        let json: serde_json::Value = serde_json::from_slice(&out.stdout)?;
        let mut info = VideoInfo::default();
        if let Some(dur) = json["format"]["duration"].as_str() {
            info.duration_secs = dur.parse().unwrap_or(0.0);
        }
        if let Some(br) = json["format"]["bit_rate"].as_str() {
            info.bitrate_kbps = br.parse::<f64>().unwrap_or(0.0) / 1000.0;
        }
        if let Some(streams) = json["streams"].as_array() {
            for s in streams {
                match s["codec_type"].as_str() {
                    Some("video") if info.width == 0 => {
                        info.width = s["width"].as_u64().unwrap_or(0) as u32;
                        info.height = s["height"].as_u64().unwrap_or(0) as u32;
                        info.video_codec = s["codec_name"].as_str().unwrap_or("").to_string();
                        if let Some(r) = s["avg_frame_rate"].as_str().or(s["r_frame_rate"].as_str())
                        {
                            info.fps = parse_fraction(r);
                        }
                        if let Some(rot) = s["side_data_list"][0]["rotation"].as_i64() {
                            info.rotation = rot as i32;
                        }
                    }
                    Some("audio") if !info.has_audio => {
                        info.has_audio = true;
                        info.audio_codec = s["codec_name"].as_str().unwrap_or("").to_string();
                    }
                    _ => {}
                }
            }
        }
        Ok(info)
    }

    /// Spawn a decoder producing raw RGBA frames of `w`×`h` at `fps` on stdout.
    /// If `start_secs` is given decoding seeks there first.
    pub fn spawn_rgba_decoder(
        &self,
        path: &Path,
        w: u32,
        h: u32,
        fps: f64,
        start_secs: f64,
    ) -> Result<Child> {
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.arg("-hide_banner").arg("-loglevel").arg("error");
        if start_secs > 0.0 {
            cmd.arg("-ss").arg(format!("{:.6}", start_secs));
        }
        cmd.arg("-i").arg(path);
        cmd.arg("-vf")
            .arg(format!("fps={:.6},scale={}:{}:flags=bilinear", fps, w, h))
            .arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd.spawn()
            .map_err(|e| SolisError::other(format!("ffmpeg decode spawn: {e}")))
    }

    /// Decode exactly one frame at `time_secs` into a surface.
    pub fn decode_frame(
        &self,
        path: &Path,
        w: u32,
        h: u32,
        time_secs: f64,
    ) -> Result<solis_image::Surface> {
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.arg("-hide_banner")
            .arg("-loglevel")
            .arg("error")
            .arg("-ss")
            .arg(format!("{:.6}", time_secs.max(0.0)))
            .arg("-i")
            .arg(path)
            .arg("-frames:v")
            .arg("1")
            .arg("-vf")
            .arg(format!("scale={}:{}:flags=bilinear", w, h))
            .arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let out = cmd
            .output()
            .map_err(|e| SolisError::other(format!("ffmpeg frame: {e}")))?;
        if !out.status.success() {
            return Err(SolisError::invalid(format!(
                "ffmpeg decode failed: {}",
                String::from_utf8_lossy(&out.stderr)
            )));
        }
        let expect = (w * h * 4) as usize;
        if out.stdout.len() < expect {
            return Err(SolisError::invalid("ffmpeg returned a short frame"));
        }
        Ok(solis_image::Surface::from_rgba(
            w,
            h,
            out.stdout[..expect].to_vec(),
        ))
    }

    /// Encode a sequence of RGBA frames piped to stdin into an MP4 (H.264/AAC if available).
    pub fn spawn_rgba_encoder(
        &self,
        out_path: &Path,
        w: u32,
        h: u32,
        fps: f64,
        audio_input: Option<&Path>,
    ) -> Result<Child> {
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.arg("-hide_banner")
            .arg("-loglevel")
            .arg("error")
            .arg("-y")
            .arg("-f")
            .arg("rawvideo")
            .arg("-pix_fmt")
            .arg("rgba")
            .arg("-s")
            .arg(format!("{}x{}", w, h))
            .arg("-r")
            .arg(format!("{:.6}", fps))
            .arg("-i")
            .arg("-");
        if let Some(a) = audio_input {
            cmd.arg("-i").arg(a);
        }
        cmd.arg("-c:v")
            .arg("libx264")
            .arg("-preset")
            .arg("veryfast")
            .arg("-crf")
            .arg("20")
            .arg("-pix_fmt")
            .arg("yuv420p");
        if audio_input.is_some() {
            cmd.arg("-c:a")
                .arg("aac")
                .arg("-b:a")
                .arg("160k")
                .arg("-shortest");
        }
        cmd.arg("-movflags").arg("+faststart").arg(out_path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        cmd.spawn()
            .map_err(|e| SolisError::other(format!("ffmpeg encode spawn: {e}")))
    }

    /// Extract an audio track to 16-bit WAV for waveform/audio processing.
    pub fn extract_audio(&self, path: &Path, out_wav: &Path) -> Result<()> {
        let out = Command::new(&self.ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(path)
            .args(["-vn", "-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le"])
            .arg(out_wav)
            .output()
            .map_err(|e| SolisError::other(format!("ffmpeg audio: {e}")))?;
        if !out.status.success() {
            return Err(SolisError::invalid(format!(
                "audio extract failed: {}",
                String::from_utf8_lossy(&out.stderr)
            )));
        }
        Ok(())
    }

    /// Generate a small proxy transcode (for low-RAM editing).
    pub fn make_proxy(&self, src: &Path, dst: &Path, max_dim: u32, fps: f64) -> Result<()> {
        let scale = format!(
            "scale='if(gt(iw,ih),min({m},iw),-2)':'if(gt(iw,ih),-2,min({m},ih))'",
            m = max_dim
        );
        let status = Command::new(&self.ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(src)
            .args(["-vf", &format!("{scale},fps={fps}")])
            .args([
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "28", "-pix_fmt", "yuv420p",
                "-c:a", "aac", "-b:a", "96k",
            ])
            .arg(dst)
            .status()
            .map_err(|e| SolisError::other(format!("proxy ffmpeg: {e}")))?;
        if !status.success() {
            return Err(SolisError::other("proxy generation failed"));
        }
        Ok(())
    }
}

/// Parse "30000/1001" style frame-rate fractions.
pub fn parse_fraction(s: &str) -> f64 {
    if let Some((a, b)) = s.split_once('/') {
        let n: f64 = a.parse().unwrap_or(0.0);
        let d: f64 = b.parse().unwrap_or(1.0);
        if d > 0.0 && n > 0.0 {
            return n / d;
        }
    }
    s.parse().unwrap_or(0.0)
}

/// Read exactly one frame from a raw RGBA stream; returns None on EOF.
pub fn read_frame(reader: &mut impl Read, w: u32, h: u32) -> Option<solis_image::Surface> {
    let n = (w as usize) * (h as usize) * 4;
    let mut buf = vec![0u8; n];
    let mut filled = 0;
    while filled < n {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => return None,
            Ok(k) => filled += k,
            Err(_) => return None,
        }
    }
    Some(solis_image::Surface::from_rgba(w, h, buf))
}

/// Write a frame to an encoder stdin pipe.
pub fn write_frame(writer: &mut impl Write, frame: &solis_image::Surface) -> Result<()> {
    writer
        .write_all(&frame.data)
        .map_err(|e| SolisError::other(format!("frame pipe write: {e}")))
}

/// Read stderr lines from a child into a log string (bounded to 16 KB).
pub fn drain_stderr(stderr: Option<std::process::ChildStderr>) -> String {
    let mut out = String::new();
    if let Some(se) = stderr {
        let reader = BufReader::new(se);
        for l in reader.lines().take(200).flatten() {
            out.push_str(&l);
            out.push('\n');
        }
    }
    out.chars().take(16 * 1024).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fraction_parsing() {
        assert!((parse_fraction("30000/1001") - 29.97).abs() < 0.01);
        assert!((parse_fraction("25") - 25.0).abs() < 1e-9);
    }
    #[test]
    fn detect_does_not_panic() {
        let _ = Ffmpeg::detect();
    }
}
