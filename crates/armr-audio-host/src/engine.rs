//! The audio engine: a shared [`Mixer`] driven either by a real output device
//! (feature `device`, through cpal) or by a caller-driven clock (tests and
//! headless runs).
//!
//! Writers block on a condition variable until the device callback has made
//! room, so the guest is paced by the sound card's clock rather than by a
//! sleep. A lost device wakes every writer with [`BlockingWrite::DeviceLost`]
//! so callers can fall back to silent, timed playback instead of hanging.

use crate::format::PcmLayout;
use crate::mixer::{Mixer, SourceId, WriteOutcome};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockingWrite {
    Accepted,
    TimedOut,
    Closed,
    Misaligned,
    DeviceLost,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub name: String,
    pub sample_rate: u32,
    pub channels: u16,
}

pub struct Shared {
    mixer: Mutex<Mixer>,
    space: Condvar,
    device_lost: AtomicBool,
    period: AtomicU32,
    info: DeviceInfo,
}

impl Shared {
    pub(crate) fn new(info: DeviceInfo) -> Arc<Self> {
        Arc::new(Self {
            mixer: Mutex::new(Mixer::new()),
            space: Condvar::new(),
            device_lost: AtomicBool::new(false),
            period: AtomicU32::new(0),
            info,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Mixer> {
        // A panic while holding the lock cannot leave the mixer in a state
        // that is unsafe to read; keep the audio path alive.
        self.mixer.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Renders one device period. Called from the device callback.
    pub fn render(&self, out: &mut [f32]) {
        let channels = usize::from(self.info.channels);
        if let Some(frames) = out
            .len()
            .checked_div(channels)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0)
        {
            self.period.store(frames, Ordering::Relaxed);
        }
        let consumed = self
            .lock()
            .render(out, self.info.channels as usize, self.info.sample_rate);
        if consumed > 0 {
            self.space.notify_all();
        }
    }

    pub fn mark_device_lost(&self) {
        self.device_lost.store(true, Ordering::SeqCst);
        self.space.notify_all();
    }

    pub fn device_lost(&self) -> bool {
        self.device_lost.load(Ordering::SeqCst)
    }
}

pub struct Engine {
    shared: Arc<Shared>,
    #[cfg(feature = "device")]
    _device: Option<crate::device::DeviceThread>,
}

impl Engine {
    /// Opens the system's default output device.
    #[cfg(feature = "device")]
    pub fn open_default_device() -> Result<Self, String> {
        let device = crate::device::DeviceThread::start(Shared::new)?;
        Ok(Self {
            shared: device.shared().clone(),
            _device: Some(device),
        })
    }

    #[cfg(not(feature = "device"))]
    pub fn open_default_device() -> Result<Self, String> {
        Err("this build of armr_audio_host has no audio device backend".into())
    }

    /// An engine with no device: the caller drives it with [`Engine::pump`].
    pub fn manual(sample_rate: u32, channels: u16) -> Self {
        Self {
            shared: Shared::new(DeviceInfo {
                name: "manual".into(),
                sample_rate,
                channels,
            }),
            #[cfg(feature = "device")]
            _device: None,
        }
    }

    pub fn info(&self) -> &DeviceInfo {
        &self.shared.info
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// Renders `frames` device frames as the device callback would.
    pub fn pump(&self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * self.shared.info.channels as usize];
        self.shared.render(&mut out);
        out
    }

    pub fn open_source(&self, layout: PcmLayout, ring_frames_hint: usize) -> SourceId {
        self.shared.lock().open(layout, ring_frames_hint)
    }

    pub fn close_source(&self, id: SourceId) {
        self.shared.lock().close(id);
        self.shared.space.notify_all();
    }

    pub fn set_playing(&self, id: SourceId, playing: bool) {
        self.shared.lock().set_playing(id, playing);
    }

    pub fn run_aaudio(&self, id: SourceId, playing: bool, expect_pcm: bool) {
        self.shared.lock().run(id, playing, expect_pcm);
    }

    pub fn underruns(&self, id: SourceId) -> i32 {
        self.shared.lock().underruns(id).unwrap_or(0)
    }

    /// Observed software output callback period, in device frames; unknown
    /// before the first callback. This is not a hardware latency measurement.
    pub(crate) fn observed_output_period(&self) -> u32 {
        self.shared.period.load(Ordering::Relaxed)
    }

    /// Recommended source frames per write, based on the last software device
    /// callback period. THIS is not a hardware period or a latency estimate.
    pub fn write_burst(
        &self,
        source_rate: u32,
        before_first_period: usize,
        capacity: usize,
    ) -> usize {
        let frames = self.shared.period.load(Ordering::Relaxed);
        let rate = self.info().sample_rate;
        let scaled = if frames == 0 || rate == 0 {
            before_first_period
        } else {
            (u64::from(frames) * u64::from(source_rate))
                .div_ceil(u64::from(rate))
                .min(usize::MAX as u64) as usize
        };
        scaled.clamp(1, capacity.max(1))
    }

    pub fn set_volume(&self, id: SourceId, millibels: i32, muted: bool) -> bool {
        self.shared.lock().set_volume(id, millibels, muted)
    }
    pub fn set_channel_gains(&self, id: SourceId, left: f32, right: f32) -> bool {
        !self.device_lost() && self.shared.lock().set_channel_gains(id, left, right)
    }
    pub fn set_stereo_position(&self, id: SourceId, enabled: bool, position: i32) -> bool {
        !self.device_lost()
            && self
                .shared
                .lock()
                .set_stereo_position(id, enabled, position)
    }

    pub fn clear(&self, id: SourceId) {
        self.shared.lock().clear(id);
        self.shared.space.notify_all();
    }

    pub fn played_frames(&self, id: SourceId) -> u64 {
        self.shared.lock().played_frames(id).unwrap_or(0)
    }

    pub fn queued_frames(&self, id: SourceId) -> usize {
        self.shared.lock().queued_frames(id).unwrap_or(0)
    }

    pub fn device_lost(&self) -> bool {
        self.shared.device_lost()
    }

    /// Copies the whole buffer into the source's ring, waiting up to
    /// `timeout` for room.
    pub fn write(&self, id: SourceId, bytes: &[u8], timeout: Duration) -> BlockingWrite {
        let deadline = Instant::now() + timeout;
        let mut mixer = self.shared.lock();
        loop {
            if self.shared.device_lost() {
                return BlockingWrite::DeviceLost;
            }
            match mixer.write(id, bytes) {
                WriteOutcome::Accepted => return BlockingWrite::Accepted,
                WriteOutcome::Closed => return BlockingWrite::Closed,
                WriteOutcome::Misaligned => return BlockingWrite::Misaligned,
                WriteOutcome::Full => {}
            }
            let now = Instant::now();
            if now >= deadline {
                return BlockingWrite::TimedOut;
            }
            mixer = self
                .shared
                .space
                .wait_timeout(mixer, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::SampleKind;
    use std::thread;

    fn s16_mono(rate: u32) -> PcmLayout {
        PcmLayout::new(rate, 1, 16, 16, SampleKind::Signed, false).unwrap()
    }

    #[test]
    fn output_clock_counts_source_frames_not_queue_writes_or_device_samples() {
        let engine = Engine::manual(44_100, 1);
        let layout = PcmLayout::new(22_050, 1, 16, 16, crate::SampleKind::Signed, false).unwrap();
        let id = engine.open_source(layout, 0);
        let block = [0x40u8; 200];
        assert_eq!(
            engine.write(id, &block, Duration::ZERO),
            BlockingWrite::Accepted
        );
        assert_eq!(engine.played_frames(id), 0);
        engine.set_playing(id, true);
        assert!(engine.pump(30).iter().all(|s| *s > 0.0));
        assert_eq!(engine.played_frames(id), 15);
        engine.set_playing(id, false);
        assert!(engine.pump(20).iter().all(|s| *s == 0.0));
        engine.clear(id);
        engine.set_playing(id, true);
        assert!(engine.pump(20).iter().all(|s| *s == 0.0));
        assert_eq!(engine.played_frames(id), 15);
        assert_eq!(
            engine.write(id, &block[..4], Duration::ZERO),
            BlockingWrite::Accepted
        );
        assert_eq!(engine.pump(8).iter().filter(|s| **s > 0.0).count(), 4);
        assert_eq!(engine.played_frames(id), 17);
    }

    #[test]
    fn blocked_writer_wakes_when_device_consumes() {
        let engine = Arc::new(Engine::manual(1000, 1));
        let id = engine.open_source(s16_mono(1000), 0); // 80-frame ring
        engine.set_playing(id, true);
        let buf = vec![0u8; 2 * 60];
        assert_eq!(
            engine.write(id, &buf, Duration::ZERO),
            BlockingWrite::Accepted
        );
        assert_eq!(
            engine.write(id, &buf, Duration::from_millis(10)),
            BlockingWrite::TimedOut
        );
        let writer = {
            let engine = engine.clone();
            let buf = buf.clone();
            thread::spawn(move || engine.write(id, &buf, Duration::from_secs(5)))
        };
        thread::sleep(Duration::from_millis(30));
        engine.pump(50);
        assert_eq!(writer.join().unwrap(), BlockingWrite::Accepted);
    }

    #[test]
    fn device_loss_releases_writers() {
        let engine = Arc::new(Engine::manual(1000, 1));
        let id = engine.open_source(s16_mono(1000), 0);
        engine.write(id, &[0u8; 2 * 80], Duration::ZERO);
        let writer = {
            let engine = engine.clone();
            thread::spawn(move || engine.write(id, &[0u8; 20], Duration::from_secs(5)))
        };
        thread::sleep(Duration::from_millis(30));
        engine.shared().mark_device_lost();
        assert_eq!(writer.join().unwrap(), BlockingWrite::DeviceLost);
    }

    #[test]
    fn closing_a_source_releases_its_writer() {
        let engine = Arc::new(Engine::manual(1000, 1));
        let id = engine.open_source(s16_mono(1000), 0);
        engine.write(id, &[0u8; 2 * 80], Duration::ZERO);
        let writer = {
            let engine = engine.clone();
            thread::spawn(move || engine.write(id, &[0u8; 20], Duration::from_secs(5)))
        };
        thread::sleep(Duration::from_millis(30));
        engine.close_source(id);
        assert_eq!(writer.join().unwrap(), BlockingWrite::Closed);
    }
}
