//! The software mixer: one ring of decoded samples per guest player, linear
//! resampling to the device rate, channel mapping and summing.
//!
//! The mixer holds no locks itself; [`crate::engine`] wraps it in a mutex that
//! the device callback and the guest-facing writers share for short critical
//! sections only (no allocation in the render path once warmed up, no I/O).

use crate::format::PcmLayout;
use std::collections::VecDeque;

/// Default ring length when the writer gives no hint: 80 ms of audio.
const DEFAULT_RING_MS: u64 = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceId {
    slot: u32,
    generation: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOutcome {
    /// The whole buffer was copied into the ring.
    Accepted,
    /// The ring has no room for the whole buffer yet; nothing was copied.
    Full,
    /// The source id is stale (closed).
    Closed,
    /// The buffer is not a whole number of frames.
    Misaligned,
}

struct Source {
    generation: u32,
    layout: PcmLayout,
    ring: VecDeque<f32>,
    capacity_frames: usize,
    playing: bool,
    watch_starvation: bool,
    starved: bool,
    underruns: i32,
    gain: f32,
    stereo_position: Option<[f32; 2]>,
    /// Next source-frame position relative to the ring front. Its integer
    /// part can remain nonzero when a downsampling step outspans the ring.
    pos: f64,
    played_frames: u64,
    scratch: Vec<f32>,
}

impl Source {
    fn ring_frames(&self) -> usize {
        self.ring.len() / self.layout.channels as usize
    }

    /// Consume the available integer part of the next sample position.
    /// Unavailable frames remain owed and are skipped after the next refill.
    fn advance_ring(&mut self) -> u64 {
        let advance = (self.pos as usize).min(self.ring_frames());
        if advance != 0 {
            self.ring.drain(..advance * self.layout.channels as usize);
            self.pos -= advance as f64;
            self.played_frames += advance as u64;
        }
        advance as u64
    }
}

#[derive(Default)]
pub struct Mixer {
    slots: Vec<Option<Source>>,
    next_generation: u32,
}

impl Mixer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open(&mut self, layout: PcmLayout, ring_frames_hint: usize) -> SourceId {
        let default_frames = (layout.sample_rate as u64 * DEFAULT_RING_MS / 1000) as usize;
        let capacity_frames = ring_frames_hint.max(default_frames).max(64);
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        let source = Source {
            generation: self.next_generation,
            layout,
            ring: VecDeque::with_capacity(capacity_frames * layout.channels as usize),
            capacity_frames,
            playing: false,
            watch_starvation: false,
            starved: false,
            underruns: 0,
            gain: 1.0,
            stereo_position: None,
            pos: 0.0,
            played_frames: 0,
            scratch: Vec::new(),
        };
        let slot = match self.slots.iter().position(Option::is_none) {
            Some(i) => {
                self.slots[i] = Some(source);
                i
            }
            None => {
                self.slots.push(Some(source));
                self.slots.len() - 1
            }
        };
        SourceId {
            slot: slot as u32,
            generation: self.next_generation,
        }
    }

    fn get(&mut self, id: SourceId) -> Option<&mut Source> {
        self.slots
            .get_mut(id.slot as usize)
            .and_then(Option::as_mut)
            .filter(|s| s.generation == id.generation)
    }

    pub fn close(&mut self, id: SourceId) -> bool {
        if self.get(id).is_some() {
            self.slots[id.slot as usize] = None;
            true
        } else {
            false
        }
    }

    pub fn active_sources(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    /// Copies a whole guest buffer into the source ring, or nothing.
    /// A buffer larger than the ring grows the ring to twice its size so that
    /// a large first buffer can never block forever.
    pub fn write(&mut self, id: SourceId, bytes: &[u8]) -> WriteOutcome {
        let Some(src) = self.get(id) else {
            return WriteOutcome::Closed;
        };
        let bpf = src.layout.bytes_per_frame();
        if bytes.is_empty() || bytes.len() % bpf != 0 {
            return WriteOutcome::Misaligned;
        }
        let frames = bytes.len() / bpf;
        if frames > src.capacity_frames {
            src.capacity_frames = frames.saturating_mul(2);
        }
        if src.ring_frames() + frames > src.capacity_frames {
            return WriteOutcome::Full;
        }
        let mut scratch = std::mem::take(&mut src.scratch);
        scratch.clear();
        src.layout.decode_into(bytes, &mut scratch);
        src.ring.extend(scratch.iter().copied());
        src.scratch = scratch;
        WriteOutcome::Accepted
    }

    pub fn set_playing(&mut self, id: SourceId, playing: bool) -> bool {
        self.run(id, playing, false)
    }

    /// Track contiguous shortages at this stream boundary only when a guest
    /// is expected to keep supplying PCM, never during an explicit drain.
    pub fn run(&mut self, id: SourceId, playing: bool, watch: bool) -> bool {
        match self.get(id) {
            Some(s) => {
                s.playing = playing;
                s.watch_starvation = playing && watch;
                if !s.watch_starvation {
                    s.starved = false;
                }
                true
            }
            None => false,
        }
    }

    /// Sets this player's pre-mix gain. Muting does not stop its playback clock.
    pub fn set_volume(&mut self, id: SourceId, millibels: i32, muted: bool) -> bool {
        if !(i32::from(i16::MIN)..=0).contains(&millibels) {
            return false;
        }
        let Some(src) = self.get(id) else {
            return false;
        };
        src.gain = if muted || millibels == i32::from(i16::MIN) {
            0.0
        } else {
            10.0f32.powf(millibels as f32 / 2000.0)
        };
        true
    }

    /// Atomic linear channel gains for a Java mono/stereo AudioTrack.
    /// The source owner selects either Java gains or OpenSL positioning.
    /// Both map into the same output-coefficient slot; they are not composed.
    pub fn set_channel_gains(&mut self, id: SourceId, left: f32, right: f32) -> bool {
        if ![left, right].iter().all(|v| (0.0..=1.0).contains(v)) {
            return false;
        }
        let Some(src) = self.get(id) else {
            return false;
        };
        if src.layout.channels > 2 {
            return false;
        }
        src.gain = 1.0;
        src.stereo_position = Some([left, right]);
        true
    }

    /// Position uses OpenSL's -1000 (left) to +1000 (right) scale.
    /// Mono uses equal-power panning; stereo uses balance without boosting
    /// either side. Disabled positioning is the unmodified channel mapping.
    pub fn set_stereo_position(&mut self, id: SourceId, enabled: bool, position: i32) -> bool {
        if !(-1000..=1000).contains(&position) {
            return false;
        }
        let Some(src) = self.get(id) else {
            return false;
        };
        if src.layout.channels > 2 {
            return false;
        }
        src.stereo_position = enabled.then(|| {
            let pan = position as f32 / 1000.0;
            if src.layout.channels == 1 {
                // Guarantee exact silence on the muted side at the endpoints.
                match position {
                    -1000 => [1.0, 0.0],
                    1000 => [0.0, 1.0],
                    _ => {
                        let (right, left) = ((pan + 1.0) * std::f32::consts::FRAC_PI_4).sin_cos();
                        [left, right]
                    }
                }
            } else {
                [1.0 - pan.max(0.0), 1.0 + pan.min(0.0)]
            }
        });
        true
    }

    /// Drops queued audio (OpenSL `Clear`, or a stop).
    pub fn clear(&mut self, id: SourceId) -> bool {
        match self.get(id) {
            Some(s) => {
                s.ring.clear();
                s.pos = 0.0;
                true
            }
            None => false,
        }
    }

    pub fn played_frames(&mut self, id: SourceId) -> Option<u64> {
        self.get(id).map(|s| s.played_frames)
    }

    pub fn queued_frames(&mut self, id: SourceId) -> Option<usize> {
        self.get(id).map(|s| s.ring_frames())
    }

    pub fn underruns(&mut self, id: SourceId) -> Option<i32> {
        self.get(id).map(|s| s.underruns)
    }

    /// Renders interleaved `out` at the device format. Returns how many
    /// source frames were consumed in total, so the caller can wake writers.
    pub fn render(&mut self, out: &mut [f32], out_channels: usize, out_rate: u32) -> u64 {
        out.iter_mut().for_each(|s| *s = 0.0);
        if out_channels == 0 || out_rate == 0 {
            return 0;
        }
        let out_frames = out.len() / out_channels;
        let mut consumed = 0u64;
        for src in self.slots.iter_mut().flatten() {
            if !src.playing || out_frames == 0 {
                continue;
            }
            let ch = src.layout.channels as usize;
            let step = src.layout.sample_rate as f64 / out_rate as f64;
            // A previous downsampling step may have advanced beyond the
            // then-available input. Settle its integer part before mixing.
            consumed += src.advance_ring();
            let mut filled = out_frames;
            for frame in 0..out_frames {
                if src.ring.is_empty() {
                    filled = frame;
                    break; // underrun: leave silence, don't advance on silence
                }
                let t = src.pos as f32;
                let dst = &mut out[frame * out_channels..(frame + 1) * out_channels];
                mix_frame(&src.ring, ch, t, src.gain, src.stereo_position, dst);
                src.pos += step;
                consumed += src.advance_ring();
            }
            if src.watch_starvation {
                if filled < out_frames {
                    // Multiple empty device periods are the same starvation.
                    // A refill consumed within a period ends the prior gap.
                    if !src.starved || filled != 0 {
                        src.underruns = src.underruns.saturating_add(1);
                    }
                    src.starved = true;
                } else {
                    src.starved = false;
                }
            }
        }
        for s in out.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
        consumed
    }
}

/// Interpolates between ring frames 0 and 1 at `t` and adds the result into
/// `dst`, mapping `ch` source channels onto `dst.len()` device channels.
fn mix_frame(
    ring: &VecDeque<f32>,
    ch: usize,
    t: f32,
    gain: f32,
    stereo_position: Option<[f32; 2]>,
    dst: &mut [f32],
) {
    let sample = |c: usize| {
        let a = ring[c];
        // At the buffered boundary, hold the final frame for its own sample
        // interval. Requiring a lookahead here would strand one-frame clips.
        let b = ring.get(ch + c).copied().unwrap_or(a);
        gain * (a + (b - a) * t)
    };
    let out_ch = dst.len();
    if let Some([left, right]) = stereo_position {
        let l = sample(0) * left;
        let r = sample(usize::from(ch == 2)) * right;
        if out_ch == 1 {
            dst[0] += (l + r) * 0.5;
        } else {
            dst[0] += l;
            dst[1] += r;
        }
        return;
    }
    if ch == out_ch {
        for (c, d) in dst.iter_mut().enumerate() {
            *d += sample(c);
        }
    } else if ch == 1 {
        let v = sample(0);
        // Mono goes to front left/right; extra device channels stay silent
        // unless the device itself is mono.
        for d in dst.iter_mut().take(out_ch.min(2)) {
            *d += v;
        }
    } else if out_ch == 1 {
        let mut sum = 0.0;
        for c in 0..ch {
            sum += sample(c);
        }
        dst[0] += sum / ch as f32;
    } else {
        for (c, d) in dst.iter_mut().enumerate().take(ch.min(out_ch)) {
            *d += sample(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::SampleKind;

    fn s16(rate: u32, channels: u32) -> PcmLayout {
        PcmLayout::new(rate, channels, 16, 16, SampleKind::Signed, false).unwrap()
    }

    fn pcm16(values: &[i16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn volume_and_mute_affect_only_one_source_without_pausing_the_clock() {
        let mut m = Mixer::new();
        let a = m.open(s16(48_000, 1), 0);
        let b = m.open(s16(48_000, 1), 0);
        for (id, value) in [(a, 16384), (b, 4096)] {
            assert_eq!(m.write(id, &pcm16(&[value; 6])), WriteOutcome::Accepted);
            m.set_playing(id, true);
        }
        for (i, (level, muted, expected)) in [
            (0, false, 0.625),
            (-600, false, 0.375_593_6),
            (-600, true, 0.125),
            (-2000, true, 0.125),
            (-2000, false, 0.175),
            (i32::from(i16::MIN), false, 0.125),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(m.set_volume(a, level, muted));
            assert!(!m.set_volume(a, 1, false)); // must not change the prior gain
            let mut frame = [f32::NAN; 2];
            assert_eq!(m.render(&mut frame, 2, 48_000), 2);
            assert!((frame[0] - expected).abs() < 1e-6 && frame[0] == frame[1]);
            assert_eq!(m.played_frames(a), Some(i as u64 + 1));
        }
        assert!(!m.set_volume(a, -32769, false));
        m.close(a);
        assert!(!m.set_volume(a, 0, false));
    }

    #[test]
    fn linear_channel_gains_change_buffered_mono_without_equal_power_panning() {
        let mut m = Mixer::new();
        let id = m.open(s16(48_000, 1), 0);
        assert_eq!(m.write(id, &pcm16(&[16384; 3])), WriteOutcome::Accepted);
        assert!(m.set_channel_gains(id, 0.625, 0.25));
        assert!(!m.set_channel_gains(id, 1.0, f32::NAN));
        m.set_playing(id, true);
        let mut stereo = [0.; 2];
        m.render(&mut stereo, 2, 48_000);
        assert_eq!(stereo, [0.3125, 0.125]);
        let mut mono = [0.];
        m.render(&mut mono, 1, 48_000);
        assert_eq!(mono, [(0.3125 + 0.125) * 0.5]);
        assert!(m.set_channel_gains(id, 1.0, 1.0));
        m.render(&mut stereo, 2, 48_000);
        assert_eq!(stereo, [0.5, 0.5]);
        m.close(id);
        assert!(!m.set_channel_gains(id, 1.0, 1.0));
    }

    #[test]
    fn stereo_placement_uses_mono_equal_power_and_stereo_balance() {
        let mut m = Mixer::new();
        let mono = m.open(s16(48_000, 1), 0);
        let stereo = m.open(s16(48_000, 2), 0);
        m.write(mono, &pcm16(&[16384; 4]));
        m.write(stereo, &pcm16(&[16384, -8192].repeat(2)));
        m.set_playing(mono, true);
        let mut out = [0.; 2];
        assert!(m.set_stereo_position(mono, true, -1000));
        m.render(&mut out, 2, 48_000);
        assert_eq!(out, [0.5, 0.]);
        assert!(m.set_stereo_position(mono, true, 1000));
        assert!(!m.set_stereo_position(mono, true, 1001));
        m.render(&mut out, 2, 48_000);
        assert_eq!(out, [0., 0.5]);
        assert!(m.set_stereo_position(mono, true, 0));
        m.render(&mut out, 2, 48_000);
        assert!(out
            .into_iter()
            .all(|v| (v - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6));
        assert!(m.set_stereo_position(mono, false, -1000));
        m.render(&mut out, 2, 48_000);
        assert_eq!(out, [0.5, 0.5]);
        assert_eq!(m.played_frames(mono), Some(4));
        m.set_playing(stereo, true);
        assert!(m.set_stereo_position(stereo, true, 500));
        m.render(&mut out, 2, 48_000);
        assert_eq!(out, [0.25, -0.25]);
        assert!(m.set_stereo_position(stereo, true, -1000));
        assert!(m.set_volume(stereo, 0, true));
        m.render(&mut out, 2, 48_000);
        assert_eq!(out, [0., 0.]);
    }

    #[test]
    fn same_rate_passthrough_and_position() {
        let mut m = Mixer::new();
        let id = m.open(s16(48_000, 2), 0);
        assert_eq!(
            m.write(id, &pcm16(&[16384, -16384, 8192, -8192, 0, 0])),
            WriteOutcome::Accepted
        );
        m.set_playing(id, true);
        let mut out = vec![0.0; 4];
        let consumed = m.render(&mut out, 2, 48_000);
        assert_eq!(out, vec![0.5, -0.5, 0.25, -0.25]);
        assert_eq!(consumed, 2);
        assert_eq!(m.played_frames(id), Some(2));
        assert_eq!(m.queued_frames(id), Some(1));
    }

    #[test]
    fn single_stereo_frame_reaches_output_and_drains_at_device_rate() {
        let mut m = Mixer::new();
        let id = m.open(s16(48_000, 2), 0);
        m.write(id, &pcm16(&[-8192, 24576]));
        m.set_playing(id, true);
        let mut out = [1.0; 6];
        assert_eq!(m.render(&mut out, 2, 48_000), 1);
        assert_eq!(out, [-0.25, 0.75, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(m.queued_frames(id), Some(0));
        assert_eq!(m.played_frames(id), Some(1));
    }

    #[test]
    fn upsampled_tail_holds_last_frame_only_for_its_duration() {
        let mut m = Mixer::new();
        let id = m.open(s16(24_000, 1), 0);
        m.write(id, &pcm16(&[0, 16384]));
        m.set_playing(id, true);
        let mut out = [1.0; 6];
        assert_eq!(m.render(&mut out, 1, 48_000), 2);
        assert_eq!(out, [0.0, 0.25, 0.5, 0.5, 0.0, 0.0]);
        assert_eq!(m.queued_frames(id), Some(0));
    }

    #[test]
    fn downsample_after_refill_skips_debt_instead_of_extrapolating() {
        let mut m = Mixer::new();
        let id = m.open(s16(12_000, 1), 0);
        m.set_playing(id, true);
        m.write(id, &pcm16(&[8192, 16384]));
        let mut out = [1.0; 2];
        assert_eq!(m.render(&mut out, 1, 4_000), 2);
        assert_eq!(out, [0.25, 0.0]);
        assert_eq!(m.render(&mut out, 1, 4_000), 0);
        assert_eq!(out, [0.0, 0.0]);
        // Frame 2 wasn't present when the 3:1 advance was scheduled. The
        // next device sample is source frame 3, not a blend at t >= 1.
        m.write(id, &pcm16(&[-16384, 24576, 4096, 4096]));
        assert_eq!(m.render(&mut out, 1, 4_000), 4);
        assert_eq!(out, [0.75, 0.0]);
        assert_eq!(m.played_frames(id), Some(6));
    }

    #[test]
    fn clear_discards_downsampling_debt_and_restarts_at_new_frame_zero() {
        let mut m = Mixer::new();
        let id = m.open(s16(12_000, 1), 0);
        m.set_playing(id, true);
        m.write(id, &pcm16(&[8192]));
        let mut out = [0.0; 1];
        assert_eq!(m.render(&mut out, 1, 4_000), 1);
        m.clear(id);
        m.write(id, &pcm16(&[-16384, 0, 8192]));
        assert_eq!(m.render(&mut out, 1, 4_000), 3);
        assert_eq!(out, [-0.5]);
    }

    #[test]
    fn paused_source_is_silent_and_keeps_data() {
        let mut m = Mixer::new();
        let id = m.open(s16(48_000, 1), 0);
        m.write(id, &pcm16(&[16384; 10]));
        let mut out = vec![1.0; 8];
        assert_eq!(m.render(&mut out, 2, 48_000), 0);
        assert!(out.iter().all(|&s| s == 0.0));
        assert_eq!(m.queued_frames(id), Some(10));
    }

    #[test]
    fn mono_duplicates_to_stereo() {
        let mut m = Mixer::new();
        let id = m.open(s16(44_100, 1), 0);
        m.write(id, &pcm16(&[16384, 16384, 16384]));
        m.set_playing(id, true);
        let mut out = vec![0.0; 4];
        m.render(&mut out, 2, 44_100);
        assert_eq!(out, vec![0.5, 0.5, 0.5, 0.5]);
    }

    #[test]
    fn upsampling_interpolates_and_consumes_at_source_rate() {
        let mut m = Mixer::new();
        let id = m.open(s16(24_000, 1), 0);
        m.write(id, &pcm16(&[0, 16384, 0, 0, 0]));
        m.set_playing(id, true);
        let mut out = vec![0.0; 4]; // 4 mono frames at 48 kHz = 2 source frames
        let consumed = m.render(&mut out, 1, 48_000);
        assert_eq!(out, vec![0.0, 0.25, 0.5, 0.25]);
        assert_eq!(consumed, 2);
    }

    #[test]
    fn full_ring_refuses_whole_buffer_then_accepts_after_render() {
        let mut m = Mixer::new();
        let id = m.open(s16(1000, 1), 0); // 80 ms default ring = 80 frames
        assert_eq!(m.write(id, &pcm16(&[1; 75])), WriteOutcome::Accepted);
        assert_eq!(m.write(id, &pcm16(&[1; 10])), WriteOutcome::Full);
        assert_eq!(m.queued_frames(id), Some(75));
        m.set_playing(id, true);
        let mut out = vec![0.0; 20];
        m.render(&mut out, 1, 1000);
        assert_eq!(m.write(id, &pcm16(&[1; 10])), WriteOutcome::Accepted);
    }

    #[test]
    fn oversized_buffer_grows_ring_instead_of_blocking_forever() {
        let mut m = Mixer::new();
        let id = m.open(s16(1000, 1), 0);
        assert_eq!(m.write(id, &pcm16(&[1; 500])), WriteOutcome::Accepted);
    }

    #[test]
    fn clear_and_close_and_stale_ids() {
        let mut m = Mixer::new();
        let a = m.open(s16(8000, 1), 0);
        m.write(a, &pcm16(&[1; 8]));
        assert!(m.clear(a));
        assert_eq!(m.queued_frames(a), Some(0));
        assert!(m.close(a));
        assert_eq!(m.write(a, &pcm16(&[1])), WriteOutcome::Closed);
        let b = m.open(s16(8000, 1), 0);
        assert_ne!(a, b, "a reused slot must get a new generation");
        assert_eq!(m.active_sources(), 1);
        assert_eq!(m.write(b, &[0u8; 3]), WriteOutcome::Misaligned);
    }

    #[test]
    fn two_sources_sum_and_clip() {
        let mut m = Mixer::new();
        let a = m.open(s16(8000, 1), 0);
        let b = m.open(s16(8000, 1), 0);
        for id in [a, b] {
            m.write(id, &pcm16(&[24576, 24576, 24576]));
            m.set_playing(id, true);
        }
        let mut out = vec![0.0; 2];
        m.render(&mut out, 1, 8000);
        assert_eq!(out, vec![1.0, 1.0]);
    }
}
