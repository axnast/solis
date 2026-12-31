//! Real-time playback and recording through the system audio device (`cpal`).
//!
//! Streams are only opened when [`Player::play`] or [`Recorder::start`] is called;
//! nothing runs in the background otherwise.

use crate::buffer::AudioBuffer;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use solis_core::{Result, SolisError};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// A playback source shared with the audio callback thread.
struct PlaybackState {
    buffer: AudioBuffer,
    position: usize,
    playing: bool,
}

pub struct Player {
    state: Arc<Mutex<PlaybackState>>,
    _stream: Option<cpal::Stream>,
    sample_rate: u32,
}

// `cpal::Stream` is not `Send` on all platforms; the wrapper is used on the UI thread only.
impl Player {
    /// Create an idle player (no device opened yet).
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(PlaybackState {
                buffer: AudioBuffer::new(2, 0, 48000),
                position: 0,
                playing: false,
            })),
            _stream: None,
            sample_rate: 48000,
        }
    }

    pub fn load(&mut self, buffer: AudioBuffer) {
        if let Ok(mut s) = self.state.lock() {
            s.buffer = buffer;
            s.position = 0;
            s.playing = false;
        }
    }

    pub fn position(&self) -> usize {
        self.state.lock().map(|s| s.position).unwrap_or(0)
    }

    pub fn duration_frames(&self) -> usize {
        self.state.lock().map(|s| s.buffer.frames()).unwrap_or(0)
    }

    pub fn seek(&mut self, frame: usize) {
        if let Ok(mut s) = self.state.lock() {
            s.position = frame.min(s.buffer.frames());
        }
    }

    /// Open the default output device and start/resume playback.
    pub fn play(&mut self) -> Result<()> {
        {
            let mut s = self
                .state
                .lock()
                .map_err(|_| SolisError::other("player lock poisoned"))?;
            s.playing = true;
        }
        if self._stream.is_some() {
            return Ok(());
        }
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| SolisError::other("no audio output device available"))?;
        let config = device
            .default_output_config()
            .map_err(|e| SolisError::other(format!("output config: {e}")))?;
        let out_rate = config.sample_rate();
        self.sample_rate = out_rate;
        let channels = config.channels() as usize;
        let state = self.state.clone();
        let stream = device
            .build_output_stream(
                config.config(),
                move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
                    let mut s = match state.lock() {
                        Ok(s) => s,
                        Err(_) => return,
                    };
                    let frames = data.len() / channels;
                    for f in 0..frames {
                        for c in 0..channels {
                            let v = if s.playing {
                                let idx = s.position;
                                let nch = s.buffer.num_channels();
                                let src_c = c.min(nch.saturating_sub(1));
                                s.buffer
                                    .channels
                                    .get(src_c)
                                    .and_then(|ch| ch.get(idx))
                                    .copied()
                                    .unwrap_or(0.0)
                            } else {
                                0.0
                            };
                            data[f * channels + c] = v;
                        }
                        if s.playing {
                            s.position += 1;
                            if s.position >= s.buffer.frames() {
                                s.position = s.buffer.frames();
                                s.playing = false;
                            }
                        }
                    }
                },
                |err| {
                    log::warn!("audio output stream error: {err}");
                },
                None,
            )
            .map_err(|e| SolisError::other(format!("build output stream: {e}")))?;
        stream
            .play()
            .map_err(|e| SolisError::other(format!("play stream: {e}")))?;
        self._stream = Some(stream);
        Ok(())
    }

    pub fn pause(&mut self) {
        if let Ok(mut s) = self.state.lock() {
            s.playing = false;
        }
    }

    pub fn stop(&mut self) {
        if let Ok(mut s) = self.state.lock() {
            s.playing = false;
            s.position = 0;
        }
        self._stream = None;
    }

    pub fn is_playing(&self) -> bool {
        self.state.lock().map(|s| s.playing).unwrap_or(false)
    }
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

/// Microphone / input recorder. Captures f32 frames until stopped.
pub struct Recorder {
    captured: Arc<Mutex<Vec<f32>>>,
    channels: Arc<AtomicU64>,
    sample_rate: Arc<AtomicU64>,
    active: Arc<AtomicBool>,
    _stream: Option<cpal::Stream>,
}

impl Recorder {
    pub fn new() -> Self {
        Self {
            captured: Arc::new(Mutex::new(Vec::new())),
            channels: Arc::new(AtomicU64::new(1)),
            sample_rate: Arc::new(AtomicU64::new(48000)),
            active: Arc::new(AtomicBool::new(false)),
            _stream: None,
        }
    }

    pub fn start(&mut self) -> Result<()> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| SolisError::other("no audio input device available"))?;
        let config = device
            .default_input_config()
            .map_err(|e| SolisError::other(format!("input config: {e}")))?;
        self.channels
            .store(config.channels() as u64, Ordering::Relaxed);
        self.sample_rate
            .store(config.sample_rate() as u64, Ordering::Relaxed);
        let captured = self.captured.clone();
        let active = self.active.clone();
        active.store(true, Ordering::Relaxed);
        let stream = device
            .build_input_stream(
                config.config(),
                move |data: &[f32], _info: &cpal::InputCallbackInfo| {
                    if active.load(Ordering::Relaxed) {
                        if let Ok(mut buf) = captured.lock() {
                            buf.extend_from_slice(data);
                        }
                    }
                },
                |err| {
                    log::warn!("audio input stream error: {err}");
                },
                None,
            )
            .map_err(|e| SolisError::other(format!("build input stream: {e}")))?;
        stream
            .play()
            .map_err(|e| SolisError::other(format!("start input stream: {e}")))?;
        self._stream = Some(stream);
        Ok(())
    }

    pub fn stop(&mut self) -> AudioBuffer {
        self.active.store(false, Ordering::Relaxed);
        self._stream = None;
        let nch = self.channels.load(Ordering::Relaxed).max(1) as usize;
        let sr = self.sample_rate.load(Ordering::Relaxed) as u32;
        let interleaved = self.captured.lock().map(|g| g.clone()).unwrap_or_default();
        let frames = interleaved.len() / nch;
        let mut out = AudioBuffer::new(nch, frames, sr);
        for f in 0..frames {
            for c in 0..nch {
                out.channels[c][f] = interleaved[f * nch + c];
            }
        }
        if let Ok(mut g) = self.captured.lock() {
            g.clear();
        }
        out
    }

    pub fn is_recording(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_player_state() {
        let p = Player::new();
        assert!(!p.is_playing());
        assert_eq!(p.duration_frames(), 0);
    }
}
