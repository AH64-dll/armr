//! # armr-audio-host
//!
//! Real sound for ARMR. Guest OpenSL ES players hand their PCM buffers to
//! this library, which mixes every player, resamples to the output device's
//! rate and plays it through the system's default output device:
//!
//! * Windows: WASAPI shared mode (through cpal).
//! * Linux: ALSA, which also reaches PulseAudio and PipeWire through their
//!   ALSA plugins (through cpal).
//!
//! The C++ runtime loads this as `armr_audio_host.dll` / `libarmr_audio_host.so`
//! at run time. If the library or a device is missing, the runtime keeps its
//! old silent, timed playback, so a missing sound card never stops a game.
//!
//! Pacing: a write blocks until the device has played enough to make room,
//! so guest buffer-completion callbacks follow the sound card's clock.

mod aaudio;
pub mod engine;
pub mod ffi;
pub mod format;
pub mod mixer;

#[cfg(feature = "device")]
mod device;

pub use engine::{BlockingWrite, DeviceInfo, Engine};
pub use format::{FormatError, PcmLayout, SampleKind};
pub use mixer::{Mixer, SourceId, WriteOutcome};
