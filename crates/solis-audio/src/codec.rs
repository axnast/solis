//! Decoding (WAV/FLAC/MP3/OGG/AAC) via Symphonia + WAV encoding via `hound`.

use crate::buffer::AudioBuffer;
use solis_core::{Result, SolisError};
use std::io::Cursor;
use symphonia::core::audio::Audio;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub fn decode_bytes(bytes: Vec<u8>, ext_hint: Option<&str>) -> Result<AudioBuffer> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = ext_hint {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| SolisError::invalid(format!("audio probe failed: {e}")))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| SolisError::invalid("no audio track"))?;
    let track_id = track.id;
    let codec_params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| SolisError::invalid("missing audio codec parameters"))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(codec_params, &AudioDecoderOptions::default())
        .map_err(|e| SolisError::invalid(format!("codec init: {e}")))?;

    let mut out: Option<AudioBuffer> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) => break,
            Err(e) => return Err(SolisError::invalid(format!("read packet: {e}"))),
        };
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymError::DecodeError(_)) => continue,
            Err(SymError::IoError(_)) => continue,
            Err(e) => return Err(SolisError::invalid(format!("decode: {e}"))),
        };
        let spec = decoded.spec().clone();
        let rate = spec.rate();
        let nch = spec.channels().count();
        let frames = decoded.frames();
        let mut samples: Vec<f32> = vec![0.0; decoded.samples_interleaved()];
        decoded.copy_to_slice_interleaved(&mut samples);
        if out.is_none() {
            out = Some(AudioBuffer::new(nch, 0, rate));
        }
        let buf = out.as_mut().unwrap();
        if buf.sample_rate != rate {
            return Err(SolisError::unsupported("sample-rate changes mid-stream"));
        }
        for c in 0..nch.min(buf.channels.len()) {
            let dst = &mut buf.channels[c];
            dst.reserve(frames);
            for f in 0..frames {
                dst.push(samples[f * nch + c]);
            }
        }
    }
    out.ok_or_else(|| SolisError::invalid("no audio frames decoded"))
}

pub fn decode_file(path: &std::path::Path) -> Result<AudioBuffer> {
    let bytes = std::fs::read(path).map_err(|e| solis_core::error::io_err(path, e))?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_lowercase());
    decode_bytes(bytes, ext.as_deref())
}

/// Encode to PCM WAV (16-bit int or 32-bit float).
pub fn encode_wav(buf: &AudioBuffer, bits: u16) -> Result<Vec<u8>> {
    let spec = hound::WavSpec {
        channels: buf.num_channels() as u16,
        sample_rate: buf.sample_rate,
        bits_per_sample: bits,
        sample_format: if bits == 32 {
            hound::SampleFormat::Float
        } else {
            hound::SampleFormat::Int
        },
    };
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut w = hound::WavWriter::new(&mut cursor, spec)
            .map_err(|e| SolisError::other(format!("wav writer: {e}")))?;
        let frames = buf.frames();
        for i in 0..frames {
            for c in 0..buf.num_channels() {
                let v = buf.channels[c][i].clamp(-1.0, 1.0);
                if bits == 32 {
                    w.write_sample(v)
                        .map_err(|e| SolisError::other(format!("wav: {e}")))?;
                } else {
                    let q = (v * i16::MAX as f32) as i16;
                    w.write_sample(q)
                        .map_err(|e| SolisError::other(format!("wav: {e}")))?;
                }
            }
        }
        w.finalize()
            .map_err(|e| SolisError::other(format!("wav finalize: {e}")))?;
    }
    Ok(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wav_roundtrip() {
        let mut b = AudioBuffer::new(2, 1000, 44100);
        for i in 0..1000 {
            b.channels[0][i] = (i as f32 / 1000.0 * std::f32::consts::TAU).sin() * 0.5;
            b.channels[1][i] = -b.channels[0][i];
        }
        let wav = encode_wav(&b, 16).unwrap();
        let back = decode_bytes(wav, Some("wav")).unwrap();
        assert_eq!(back.sample_rate, 44100);
        assert_eq!(back.num_channels(), 2);
        assert!((back.frames() as i32 - 1000).abs() <= 2);
        assert!((back.channels[0][100] - b.channels[0][100]).abs() < 0.01);
    }
}
