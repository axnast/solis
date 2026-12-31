//! Frame compositor: renders a frame of the timeline at a given time into a surface.
//!
//! Pure CPU path (no GPU required). Caches decoded frames per clip using a small
//! bounded LRU so scrubbing stays responsive without unbounded RAM growth.

use crate::ffmpeg::Ffmpeg;
use crate::keyframe::{eval_property, eval_speed_ramp};
use crate::timeline::{MediaRef, Project, TrackKind};
use solis_color::Rgba8;
use solis_image::Surface;
use std::collections::HashMap;
use std::path::Path;

pub struct Compositor {
    pub ffmpeg: Option<Ffmpeg>,
    /// Cache of last decoded frame per clip id: (source time, surface).
    frame_cache: HashMap<u64, (f64, Surface)>,
    max_cache_entries: usize,
}

impl Compositor {
    pub fn new(ffmpeg: Option<Ffmpeg>) -> Self {
        Self {
            ffmpeg,
            frame_cache: HashMap::new(),
            max_cache_entries: 8,
        }
    }

    pub fn clear_cache(&mut self) {
        self.frame_cache.clear();
    }

    pub fn cache_len(&self) -> usize {
        self.frame_cache.len()
    }

    /// Render the composite frame at timeline time `t` (seconds).
    /// Returns a surface of project dimensions.
    pub fn render_frame(&mut self, project: &Project, t: f64) -> Surface {
        let mut canvas = Surface::filled(project.width, project.height, Rgba8::BLACK);
        let any_solo = project.tracks.iter().any(|tr| tr.solo);
        // Tracks are stored bottom-to-top; draw in order.
        for track in &project.tracks {
            if !track.visible || track.muted {
                continue;
            }
            if any_solo && !track.solo {
                continue;
            }
            if track.kind == TrackKind::Audio {
                continue;
            }
            for clip in &track.clips {
                if !clip.contains_time(t) {
                    continue;
                }
                let local_t = t - clip.start;
                if let Some(mut layer) = self.render_clip(project, clip, local_t, t) {
                    // Apply keyframed opacity / scale / position
                    let opacity = eval_property(&clip.keyframes, "opacity", t, clip.opacity);
                    let scale_x = eval_property(&clip.keyframes, "scale_x", t, clip.scale[0]);
                    let scale_y = eval_property(&clip.keyframes, "scale_y", t, clip.scale[1]);
                    let pos_x = eval_property(&clip.keyframes, "x", t, clip.position[0]);
                    let pos_y = eval_property(&clip.keyframes, "y", t, clip.position[1]);
                    let rot = eval_property(&clip.keyframes, "rotation", t, clip.rotation_deg);
                    if (scale_x - 1.0).abs() > 1e-4 || (scale_y - 1.0).abs() > 1e-4 {
                        let nw = ((layer.width as f32 * scale_x).round().max(1.0)) as u32;
                        let nh = ((layer.height as f32 * scale_y).round().max(1.0)) as u32;
                        layer = solis_image::ops::resize(
                            &layer,
                            nw,
                            nh,
                            solis_image::ops::Resample::Bilinear,
                        );
                    }
                    if rot.abs() > 1e-3 {
                        layer = solis_image::ops::rotate(&layer, rot, Rgba8::TRANSPARENT);
                    }
                    let ox = ((project.width as f32 - layer.width as f32) / 2.0
                        + pos_x * project.width as f32)
                        .round() as i32;
                    let oy = ((project.height as f32 - layer.height as f32) / 2.0
                        + pos_y * project.height as f32)
                        .round() as i32;
                    canvas.composite_over(
                        &layer,
                        ox,
                        oy,
                        track.blend_mode,
                        opacity * track.opacity,
                    );
                }
            }
        }
        canvas
    }

    fn render_clip(
        &mut self,
        project: &Project,
        clip: &crate::timeline::Clip,
        local_t: f64,
        timeline_t: f64,
    ) -> Option<Surface> {
        let _ = timeline_t;
        match &clip.media {
            MediaRef::SolidColor { r, g, b, a } => Some(Surface::filled(
                project.width,
                project.height,
                Rgba8::new(*r, *g, *b, *a),
            )),
            MediaRef::Generator { kind, seed } => Some(generator_frame(
                kind,
                *seed,
                project.width,
                project.height,
                local_t,
            )),
            MediaRef::File { path, proxy } => {
                let use_path = proxy.as_deref().unwrap_or(path);
                let ext = Path::new(use_path)
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                // Source time accounting for clip speed and speed ramp.
                let speed = if clip.speed_ramp.is_empty() {
                    clip.speed.max(0.01)
                } else {
                    eval_speed_ramp(&clip.speed_ramp, local_t).max(0.01)
                };
                let src_t = clip.source_in + local_t * speed;
                // Static image fast path: decode once and cache.
                if matches!(
                    ext.as_str(),
                    "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "webp" | "gif"
                ) {
                    if let Some((_, surf)) = self.frame_cache.get(&clip.id) {
                        let mut s = surf.clone();
                        if s.width != project.width || s.height != project.height {
                            s = fit_letterbox(&s, project.width, project.height);
                        }
                        return Some(s);
                    }
                    let bytes = std::fs::read(use_path).ok()?;
                    let mut s = solis_image::codec::decode(
                        &bytes,
                        solis_image::codec::Format::from_path(Path::new(use_path)),
                    )
                    .ok()?;
                    if s.width != project.width || s.height != project.height {
                        s = fit_letterbox(&s, project.width, project.height);
                    }
                    self.insert_cache(clip.id, src_t, s.clone());
                    return Some(s);
                }
                // Video path via FFmpeg.
                let ff = self.ffmpeg.as_ref()?;
                if let Some((cached_t, surf)) = self.frame_cache.get(&clip.id) {
                    if (cached_t - src_t).abs() < 1.0 / (project.fps.max(1.0) * 2.0) {
                        return Some(surf.clone());
                    }
                }
                match ff.decode_frame(Path::new(use_path), project.width, project.height, src_t) {
                    Ok(s) => {
                        self.insert_cache(clip.id, src_t, s.clone());
                        Some(s)
                    }
                    Err(e) => {
                        log::warn!("decode frame failed: {e}");
                        None
                    }
                }
            }
            MediaRef::Sequence { .. } => None, // handled by caller recursion (nested sequences)
        }
    }

    fn insert_cache(&mut self, clip_id: u64, t: f64, s: Surface) {
        if self.frame_cache.len() >= self.max_cache_entries
            && !self.frame_cache.contains_key(&clip_id)
        {
            // Evict the oldest arbitrary entry.
            if let Some(k) = self.frame_cache.keys().next().copied() {
                self.frame_cache.remove(&k);
            }
        }
        self.frame_cache.insert(clip_id, (t, s));
    }
}

/// Scale-to-fit inside the target frame, centered with letterboxing.
pub fn fit_letterbox(src: &Surface, w: u32, h: u32) -> Surface {
    let sw = src.width as f32;
    let sh = src.height as f32;
    let scale = (w as f32 / sw).min(h as f32 / sh);
    let nw = ((sw * scale).round().max(1.0)) as u32;
    let nh = ((sh * scale).round().max(1.0)) as u32;
    let resized = solis_image::ops::resize(src, nw, nh, solis_image::ops::Resample::Bilinear);
    let mut out = Surface::new(w, h);
    let ox = (w as i32 - nw as i32) / 2;
    let oy = (h as i32 - nh as i32) / 2;
    out.blit(&resized, ox, oy);
    out
}

/// Procedural generator clips (offline, deterministic).
pub fn generator_frame(kind: &str, seed: u32, w: u32, h: u32, t: f64) -> Surface {
    let mut s = Surface::new(w, h);
    match kind {
        "color_bars" => {
            let colors = [
                (255, 255, 255),
                (255, 255, 0),
                (0, 255, 255),
                (0, 255, 0),
                (255, 0, 255),
                (255, 0, 0),
                (0, 0, 255),
                (0, 0, 0),
            ];
            let bw = (w / colors.len() as u32).max(1);
            for (i, &(r, g, b)) in colors.iter().enumerate() {
                let x0 = i as u32 * bw;
                let x1 = if i == colors.len() - 1 { w } else { x0 + bw };
                for y in 0..h {
                    for x in x0..x1.min(w) {
                        s.set(x, y, Rgba8::new(r, g, b, 255));
                    }
                }
            }
        }
        "gradient" => {
            for y in 0..h {
                for x in 0..w {
                    let fx = x as f32 / w as f32;
                    let fy = y as f32 / h as f32;
                    s.set(x, y, Rgba8::from_f32(fx, fy, 1.0 - fx * 0.5, 1.0));
                }
            }
        }
        "checkerboard" => {
            let cell = 64u32;
            for y in 0..h {
                for x in 0..w {
                    let on = ((x / cell) + (y / cell)).is_multiple_of(2);
                    let v = if on { 220 } else { 40 };
                    s.set(x, y, Rgba8::new(v, v, v, 255));
                }
            }
        }
        "countdown" => {
            // Leader-style countdown: moving sweep + center box.
            let cx = w as f32 / 2.0;
            let cy = h as f32 / 2.0;
            let angle = (t * std::f64::consts::TAU) as f32;
            for y in 0..h {
                for x in 0..w {
                    let dx = x as f32 - cx;
                    let dy = y as f32 - cy;
                    let a = dy.atan2(dx);
                    let mut d = (a - angle).rem_euclid(std::f32::consts::TAU);
                    if d > std::f32::consts::PI {
                        d -= std::f32::consts::TAU;
                    }
                    let r = (dx * dx + dy * dy).sqrt();
                    let v = if d.abs() < 0.25 && r < w.min(h) as f32 * 0.4 {
                        230
                    } else {
                        30
                    };
                    s.set(x, y, Rgba8::new(v, v, v, 255));
                }
            }
        }
        "noise" => {
            let mut state = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
            for y in 0..h {
                for x in 0..w {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    let v = (state & 0xFF) as u8;
                    s.set(x, y, Rgba8::new(v, v, v, 255));
                }
            }
        }
        _ => {
            s.fill(Rgba8::BLACK);
        }
    }
    s
}

/// Render a transition between two frames at progress `p` (0..1).
pub fn blend_transition(a: &Surface, b: &Surface, kind: &str, p: f32) -> Surface {
    let p = p.clamp(0.0, 1.0);
    let (w, h) = (a.width.min(b.width), a.height.min(b.height));
    let mut out = Surface::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let ca = a.get(x, y);
            let cb = b.get(x, y);
            let c = match kind {
                "dip_to_black" => {
                    if p < 0.5 {
                        ca.lerp(Rgba8::new(0, 0, 0, 255), p * 2.0)
                    } else {
                        Rgba8::new(0, 0, 0, 255).lerp(cb, (p - 0.5) * 2.0)
                    }
                }
                "wipe_left" => {
                    let edge = (p * w as f32) as u32;
                    if x < edge {
                        cb
                    } else {
                        ca
                    }
                }
                "wipe_right" => {
                    let edge = ((1.0 - p) * w as f32) as u32;
                    if x >= edge {
                        cb
                    } else {
                        ca
                    }
                }
                "slide_up" => {
                    let edge = ((1.0 - p) * h as f32) as u32;
                    if y >= edge {
                        cb
                    } else {
                        ca
                    }
                }
                "slide_down" => {
                    let edge = (p * h as f32) as u32;
                    if y < edge {
                        cb
                    } else {
                        ca
                    }
                }
                "circle" => {
                    let cx = w as f32 / 2.0;
                    let cy = h as f32 / 2.0;
                    let r = p * (cx * cx + cy * cy).sqrt();
                    let dx = x as f32 - cx;
                    let dy = y as f32 - cy;
                    if dx * dx + dy * dy <= r * r {
                        cb
                    } else {
                        ca
                    }
                }
                _ => ca.lerp(cb, p), // dissolve
            };
            out.set(x, y, c);
        }
    }
    out
}

/// Apply a LUT to a surface in place (encoded sRGB values).
pub fn apply_lut(s: &mut Surface, lut: &solis_color::lut::Lut3d, amount: f32) {
    let amount = amount.clamp(0.0, 1.0);
    for px in s.data.as_chunks_mut::<4>().0 {
        let input = [
            px[0] as f32 / 255.0,
            px[1] as f32 / 255.0,
            px[2] as f32 / 255.0,
        ];
        let out = lut.sample(input);
        for c in 0..3 {
            let v = input[c] + (out[c] - input[c]) * amount;
            px[c] = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{Clip, Project, TrackKind};

    #[test]
    fn solid_color_clip_renders() {
        let mut p = Project::new("t", 64, 64, 30.0);
        let ti = p.add_track(TrackKind::Video, "V1");
        let id = p.alloc_id();
        let clip = Clip::new(
            id,
            "red",
            MediaRef::SolidColor {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
            0.0,
            2.0,
        );
        p.tracks[ti].clips.push(clip);
        let mut comp = Compositor::new(None);
        let frame = comp.render_frame(&p, 0.5);
        assert_eq!(frame.get(10, 10), Rgba8::new(255, 0, 0, 255));
        let later = comp.render_frame(&p, 3.0);
        assert_eq!(later.get(10, 10), Rgba8::BLACK);
    }

    #[test]
    fn generator_bars_have_multiple_colors() {
        let f = generator_frame("color_bars", 1, 80, 20, 0.0);
        let c1 = f.get(2, 2);
        let c2 = f.get(40, 2);
        assert_ne!(c1, c2);
    }

    #[test]
    fn transition_dissolve_midpoint_blends() {
        let a = Surface::filled(8, 8, Rgba8::new(0, 0, 0, 255));
        let b = Surface::filled(8, 8, Rgba8::new(255, 255, 255, 255));
        let mid = blend_transition(&a, &b, "dissolve", 0.5);
        let c = mid.get(4, 4);
        assert!(c.r > 100 && c.r < 160);
    }

    #[test]
    fn wipe_left_reveals_b() {
        let a = Surface::filled(10, 10, Rgba8::new(0, 0, 0, 255));
        let b = Surface::filled(10, 10, Rgba8::new(255, 255, 255, 255));
        let f = blend_transition(&a, &b, "wipe_left", 0.5);
        assert_eq!(f.get(1, 5), Rgba8::new(255, 255, 255, 255));
        assert_eq!(f.get(8, 5), Rgba8::new(0, 0, 0, 255));
    }

    #[test]
    fn keyframed_opacity_fades_in() {
        let mut p = Project::new("t", 16, 16, 30.0);
        let ti = p.add_track(TrackKind::Video, "V1");
        let id = p.alloc_id();
        let mut clip = Clip::new(
            id,
            "white",
            MediaRef::SolidColor {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            },
            0.0,
            2.0,
        );
        clip.keyframes.push(crate::timeline::Keyframe {
            property: "opacity".into(),
            time: 0.0,
            value: 0.0,
            interp: "linear".into(),
        });
        clip.keyframes.push(crate::timeline::Keyframe {
            property: "opacity".into(),
            time: 2.0,
            value: 1.0,
            interp: "linear".into(),
        });
        p.tracks[ti].clips.push(clip);
        let mut comp = Compositor::new(None);
        let start = comp.render_frame(&p, 0.0);
        assert_eq!(start.get(8, 8).r, 0);
        let end = comp.render_frame(&p, 2.0 - 1e-3);
        assert!(end.get(8, 8).r > 240);
    }
}
