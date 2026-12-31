//! End-to-end: compose a timeline and encode a real MP4.
//!
//! `solis-media` has no application consuming it yet, so this is the only
//! evidence that the timeline → compositor → FFmpeg path works on real files.
//! It is skipped (not failed) when FFmpeg is not installed, so the suite still
//! runs on machines without it.

use solis_media::compositor::{generator_frame, Compositor};
use solis_media::ffmpeg::Ffmpeg;
use solis_media::render::{export_mp4, ExportSettings};
use solis_media::timeline::{Clip, MediaRef, Project, Track, TrackKind};
use std::path::PathBuf;

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("solis-media-e2e-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A 2-second, 320x180 timeline with a colour-bars clip on V1.
fn sample_project() -> Project {
    let mut p = Project::new("e2e", 320, 180, 30.0);
    p.duration = 2.0;
    let mut v1 = Track::new(1, "V1", TrackKind::Video);
    v1.clips.push(Clip::new(
        1,
        "bars",
        MediaRef::Generator {
            kind: "color_bars".into(),
            seed: 1,
        },
        0.0,
        2.0,
    ));
    p.tracks.push(v1);
    p
}

#[test]
fn compositor_produces_a_non_black_frame() {
    let project = sample_project();
    let mut comp = Compositor::new(None);
    let frame = comp.render_frame(&project, 0.5);
    assert_eq!((frame.width, frame.height), (320, 180));
    // Colour bars must not be all black.
    let mut lit = 0usize;
    for y in (0..frame.height).step_by(4) {
        for x in (0..frame.width).step_by(4) {
            let p = frame.get(x, y);
            if p.r > 20 || p.g > 20 || p.b > 20 {
                lit += 1;
            }
        }
    }
    assert!(
        lit > 100,
        "the composited frame is almost entirely black ({lit} lit samples)"
    );
}

#[test]
fn the_generators_produce_non_empty_frames() {
    // Each built-in generator must fill the frame with something visible; a
    // typo in a generator name silently falls through to black.
    for kind in [
        "color_bars",
        "gradient",
        "checkerboard",
        "countdown",
        "noise",
    ] {
        let s = generator_frame(kind, 7, 64, 36, 0.0);
        let mut lit = 0usize;
        for y in 0..36 {
            for x in 0..64 {
                let p = s.get(x, y);
                if p.r > 20 || p.g > 20 || p.b > 20 {
                    lit += 1;
                }
            }
        }
        assert!(lit > 50, "generator {kind:?} produced a black frame");
    }
    // `countdown` is the animated one (a rotating sweep); it must actually move.
    let a = generator_frame("countdown", 1, 64, 36, 0.0);
    let b = generator_frame("countdown", 1, 64, 36, 0.5);
    let diff = (0..36)
        .flat_map(|y| (0..64).map(move |x| (x, y)))
        .filter(|&(x, y)| a.get(x, y) != b.get(x, y))
        .count();
    assert!(
        diff > 20,
        "the countdown generator did not animate ({diff} px changed)"
    );
}

#[test]
fn ffmpeg_encodes_a_real_mp4_that_ffprobe_can_read() {
    let ff = match Ffmpeg::detect() {
        Some(f) => f,
        None => {
            eprintln!("SKIP: FFmpeg is not installed on this machine");
            return;
        }
    };

    let dir = scratch("mp4");
    let out = dir.join("timeline.mp4");
    let project = sample_project();
    let mut settings = ExportSettings::default();
    settings.width = 320;
    settings.height = 180;
    settings.fps = 30.0;
    settings.crf = 28;
    settings.preset = "ultrafast".into();
    settings.end_secs = Some(1.0);

    let progress = solis_core::jobs::Progress::new();
    export_mp4(&project, &settings, &out, &progress).expect("export_mp4 failed");

    assert!(
        out.exists(),
        "export_mp4 reported success but wrote no file"
    );
    let size = std::fs::metadata(&out).unwrap().len();
    assert!(size > 1000, "the MP4 is only {size} bytes");
    // MP4 files start with an ftyp box after the 4-byte size.
    let head = std::fs::read(&out).unwrap();
    assert!(
        head.windows(4).any(|w| w == b"ftyp"),
        "the output has no MP4 ftyp box, so it is not an MP4"
    );

    // Independent verification through ffprobe.
    let probe = ff
        .probe(&out)
        .expect("ffprobe could not read the exported MP4");
    eprintln!("ffprobe: {probe:?}");
    assert!(
        probe.duration_secs > 0.5 && probe.duration_secs < 2.0,
        "unexpected duration {:?}",
        probe.duration_secs
    );
}

#[test]
fn a_png_sequence_export_writes_frames() {
    let dir = scratch("pngseq");
    let project = sample_project();
    let mut settings = ExportSettings::default();
    settings.width = 160;
    settings.height = 90;
    settings.fps = 10.0;
    settings.format = solis_media::render::ExportFormat::PngSequence;
    settings.end_secs = Some(0.4);
    let progress = solis_core::jobs::Progress::new();
    // The PNG sequence path does not need FFmpeg.
    let _ = solis_media::render::export_png_sequence(&project, &settings, &dir, &progress)
        .expect("export_png_sequence failed");
    let pngs: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map(|x| x == "png").unwrap_or(false))
        .collect();
    assert!(
        !pngs.is_empty(),
        "the PNG sequence export wrote no frames to {}",
        dir.display()
    );
    let bytes = std::fs::read(pngs[0].path()).unwrap();
    let img =
        solis_image::codec::decode(&bytes, None).expect("an exported frame is not a valid PNG");
    assert_eq!((img.width, img.height), (160, 90));
    // The frame must contain the bars, not just be a blank canvas.
    let mut lit = 0usize;
    for y in (0..img.height).step_by(3) {
        for x in (0..img.width).step_by(3) {
            let p = img.get(x, y);
            if p.r > 20 || p.g > 20 || p.b > 20 {
                lit += 1;
            }
        }
    }
    assert!(lit > 20, "the exported frame is black");
}
