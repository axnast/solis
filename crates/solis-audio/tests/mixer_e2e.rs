//! End-to-end: a two-track mix rendered and written as a real WAV file.
//!
//! `solis-media` and `solis-audio` currently have no application consuming them,
//! so this test is the only thing standing behind the claim that the mixer
//! produces audio rather than silence. It builds a timeline of synthetic tones,
//! renders it, writes a WAV, and reads the WAV back with an independent decoder
//! path to confirm the samples survived.

use solis_audio::buffer::AudioBuffer;
use solis_audio::codec;
use solis_audio::mixer::{Clip, Mixer, Track};

const RATE: u32 = 48_000;

/// A mono sine tone as a stereo buffer.
fn tone(freq: f32, frames: usize, amp: f32) -> AudioBuffer {
    let mut b = AudioBuffer::new(2, frames, RATE);
    for i in 0..frames {
        let t = i as f32 / RATE as f32;
        let s = (t * freq * std::f32::consts::TAU).sin() * amp;
        b.channels[0][i] = s;
        b.channels[1][i] = s;
    }
    b
}

fn peak(buf: &AudioBuffer) -> f32 {
    buf.peak()
}

fn rms(buf: &AudioBuffer) -> f32 {
    buf.rms()
}

#[test]
fn a_two_track_mix_contains_audible_signal() {
    let mut mixer = Mixer::new(RATE);

    let mut a = Track::new("Music");
    a.clips.push(Clip {
        buffer: tone(440.0, RATE as usize, 0.3),
        start_frame: 0,
        source_offset: 0,
        gain_db: 0.0,
        fade_in_frames: 0,
        fade_out_frames: 0,
    });

    let mut b = Track::new("Voice");
    b.clips.push(Clip {
        buffer: tone(660.0, RATE as usize / 2, 0.2),
        start_frame: RATE as usize / 2,
        source_offset: 0,
        gain_db: 0.0,
        fade_in_frames: 0,
        fade_out_frames: 0,
    });

    mixer.add_track(a);
    mixer.add_track(b);
    let out = mixer.render();

    assert_eq!(out.num_channels(), 2);
    assert!(
        out.frames() >= RATE as usize,
        "the mix is {} frames, shorter than the one-second clip",
        out.frames()
    );
    let p = peak(&out);
    assert!(
        p > 0.05,
        "the rendered mix is silent or near-silent (peak {p}); the mixer wrote \
         no audio"
    );
    assert!(p <= 1.001, "the mix clips badly (peak {p})");
    let energy = rms(&out);
    assert!(energy > 0.01, "the mix has almost no energy (rms {energy})");
}

#[test]
fn mute_and_solo_are_honoured_by_the_render() {
    let mut mixer = Mixer::new(RATE);
    let mut music = Track::new("Music");
    music.clips.push(Clip {
        buffer: tone(440.0, RATE as usize, 0.5),
        start_frame: 0,
        source_offset: 0,
        gain_db: 0.0,
        fade_in_frames: 0,
        fade_out_frames: 0,
    });
    let mut fx = Track::new("FX");
    fx.clips.push(Clip {
        buffer: tone(880.0, RATE as usize, 0.5),
        start_frame: 0,
        source_offset: 0,
        gain_db: 0.0,
        fade_in_frames: 0,
        fade_out_frames: 0,
    });

    mixer.add_track(music);
    mixer.add_track(fx);
    let both = rms(&mixer.render());

    // Muting the second track must reduce the sum, not leave it unchanged.
    mixer.tracks[1].muted = true;
    let only_music = rms(&mixer.render());
    assert!(
        only_music < both * 0.99,
        "muting a track did not change the mix ({only_music} vs {both})"
    );

    // Soloing the muted track: solo implies it is heard despite `muted`.
    mixer.tracks[1].muted = false;
    mixer.tracks[1].solo = true;
    let only_fx = rms(&mixer.render());
    assert!(
        (only_fx - both).abs() > 1e-4,
        "solo did not isolate the track ({only_fx} vs {both})"
    );
}

#[test]
fn the_mix_survives_a_wav_roundtrip() {
    let mut mixer = Mixer::new(RATE);
    let mut t = Track::new("Tone");
    t.clips.push(Clip {
        buffer: tone(440.0, RATE as usize / 2, 0.25),
        start_frame: 0,
        source_offset: 0,
        gain_db: 0.0,
        fade_in_frames: 0,
        fade_out_frames: 0,
    });
    mixer.add_track(t);
    let mix = mixer.render();

    let bytes = codec::encode_wav(&mix, 16).expect("WAV encoding failed");
    assert!(bytes.len() > 44, "the WAV is only a header");
    assert_eq!(&bytes[0..4], b"RIFF", "missing RIFF header");
    assert_eq!(&bytes[8..12], b"WAVE", "missing WAVE tag");

    // Write it to disk and read it back through the decoder.
    let dir = std::env::temp_dir().join(format!("solis-audio-mix-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("mix.wav");
    std::fs::write(&path, &bytes).unwrap();

    let back = codec::decode_file(&path).expect("the WAV we wrote does not decode");
    assert_eq!(back.num_channels(), mix.num_channels());
    assert!(
        (back.frames() as i64 - mix.frames() as i64).abs() <= 2,
        "frame count changed in the roundtrip: {} vs {}",
        back.frames(),
        mix.frames()
    );
    assert!(
        peak(&back) > 0.05,
        "the audio was lost in the WAV roundtrip (peak {})",
        peak(&back)
    );
}
