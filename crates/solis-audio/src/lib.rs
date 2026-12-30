//! Solis Audio Engine — offline PCM processing, effects, analysis and multitrack mixing.
//!
//! All buffers are `f32` de-interleaved per channel, which keeps memory predictable and
//! makes block processing trivial. Nothing here opens an audio device implicitly; the
//! player is behind [`playback::Player`] and only starts when explicitly opened.

pub mod analysis;
pub mod buffer;
pub mod codec;
pub mod effects;
pub mod mixer;
pub mod playback;
pub mod resample;

pub use buffer::AudioBuffer;
pub use effects::Effect;
pub use mixer::Mixer;
