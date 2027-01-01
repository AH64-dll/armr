//! OpenSL ES timed-discard parity. This is a SILENT sink, never an audio device.
//! The owner worker supplies monotonic time and dispatches returned completions;
//! the UI thread does not sleep and guest code is not called during a mutation.
#![forbid(unsafe_code)]
use std::collections::VecDeque;
pub mod iid;
pub mod opensl;
pub mod worker;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioError {
    InvalidFormat,
    InvalidCapacity,
    InvalidBuffer,
    QueueFull,
    Closed,
    ClockRegressed,
    Overflow,
}

/// Ordinary and Android-simple queues have identical locator payloads.
pub fn queue_capacity(locator: u32, slots: u32) -> Option<u32> {
    (matches!(locator, 6 | 0x800007bd) && (1..=64).contains(&slots)).then_some(slots)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum PcmKind {
    Signed = 0,
    Unsigned = 1,
    Float = 2,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmFormat {
    rate_hz: u32,
    bytes_per_frame: u32,
    pub channels: u32,
    pub container_bits: u32,
    pub valid_bits: u32,
    pub big_endian: bool,
    pub kind: PcmKind,
}
impl PcmFormat {
    /// Bounded little-endian guest wire read. The plain descriptor has seven
    /// 32-bit fields; only Android PCM_EX owns an eighth representation word.
    pub fn read_opensl(
        address: u64,
        mut read: impl FnMut(u64, &mut [u8]) -> bool,
    ) -> Result<Self, AudioError> {
        let mut bytes = [0u8; 32];
        if address == 0 || address.checked_add(27).is_none() || !read(address, &mut bytes[..28]) {
            return Err(AudioError::InvalidFormat);
        }
        let mut words = [0u32; 8];
        for (word, part) in words.iter_mut().zip(bytes[..28].chunks_exact(4)) {
            *word = u32::from_le_bytes([part[0], part[1], part[2], part[3]]);
        }
        if words[0] == 4 {
            if address.checked_add(31).is_none() || !read(address + 28, &mut bytes[28..]) {
                return Err(AudioError::InvalidFormat);
            }
            words[7] = u32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]);
            Self::from_opensl(&words)
        } else {
            Self::from_opensl(&words[..7])
        }
    }
    /// OpenSL rates are millihertz. Retain the legacy 44.1-kHz fallback and
    /// compact descriptor variant used by ARMR's existing game profiles.
    pub fn from_opensl(words: &[u32]) -> Result<Self, AudioError> {
        if words.len() < 7 {
            return Err(AudioError::InvalidFormat);
        }
        let channels = if (1..=30).contains(&words[1]) {
            if !matches!(words[0], 2 | 4) {
                return Err(AudioError::InvalidFormat);
            }
            words[1]
        } else if words[0] == 4 {
            // Android PCM_EX has an explicit channel count and representation.
            // Its format tag is never a legacy compact channel count.
            return Err(AudioError::InvalidFormat);
        } else {
            words[0]
        };
        let container = words[4];
        let valid = words[3];
        if !(1..=30).contains(&channels)
            || valid == 0
            || valid > container
            || !matches!(container, 8 | 16 | 24 | 32)
            || !matches!(words[6], 1 | 2)
        {
            return Err(AudioError::InvalidFormat);
        }
        let kind = if words[0] == 4 {
            match words.get(7) {
                Some(1) => PcmKind::Signed,
                Some(2) => PcmKind::Unsigned,
                Some(3) if valid == 32 && container == 32 => PcmKind::Float,
                _ => return Err(AudioError::InvalidFormat),
            }
        } else if container == 8 {
            PcmKind::Unsigned
        } else {
            PcmKind::Signed
        };
        let rate = words[2];
        Ok(Self {
            rate_hz: if (8_000_000..=384_000_000).contains(&rate) && rate % 1000 == 0 {
                rate / 1000
            } else {
                44100
            },
            bytes_per_frame: channels * (container / 8),
            channels,
            container_bits: container,
            valid_bits: valid,
            big_endian: words[6] == 1,
            kind,
        })
    }
    pub fn rate_hz(self) -> u32 {
        self.rate_hz
    }
    pub fn bytes_per_frame(self) -> u32 {
        self.bytes_per_frame
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PlayState {
    Stopped = 1,
    Paused = 2,
    Playing = 3,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completion {
    pub frames: u32,
    pub queue_index: u32,
}
#[derive(Debug)]
pub struct SilentSink {
    format: PcmFormat,
    capacity: usize,
    queue: VecDeque<u32>,
    state: PlayState,
    due_ns: Option<u64>,
    dispatching: bool,
    last_ns: u64,
    completed: u64,
    queue_index: u32,
    closed: bool,
}
impl SilentSink {
    pub fn new(format: PcmFormat, capacity: u32) -> Result<Self, AudioError> {
        if !(1..=64).contains(&capacity) {
            return Err(AudioError::InvalidCapacity);
        }
        Ok(Self {
            format,
            capacity: capacity as usize,
            queue: VecDeque::with_capacity(capacity as usize),
            state: PlayState::Stopped,
            due_ns: None,
            dispatching: false,
            last_ns: 0,
            completed: 0,
            queue_index: 0,
            closed: false,
        })
    }
    /// Caller has already validated guest address range and read permission.
    /// Retains only the integral PCM frame count, never a pointer into guest memory.
    pub fn enqueue(&mut self, pcm_bytes: u32, now_ns: u64) -> Result<(), AudioError> {
        self.check(now_ns)?;
        if pcm_bytes == 0 || pcm_bytes % self.format.bytes_per_frame != 0 {
            return Err(AudioError::InvalidBuffer);
        }
        if self.queue.len() == self.capacity {
            return Err(AudioError::QueueFull);
        }
        let frames = pcm_bytes / self.format.bytes_per_frame;
        let due = if !self.dispatching && self.queue.is_empty() && self.state == PlayState::Playing
        {
            Some(self.deadline(now_ns, frames)?)
        } else {
            self.due_ns
        };
        self.queue.push_back(frames);
        self.due_ns = due;
        self.last_ns = now_ns;
        Ok(())
    }
    fn deadline(&self, now: u64, frames: u32) -> Result<u64, AudioError> {
        now.checked_add((u64::from(frames) * 1_000_000_000 / u64::from(self.format.rate_hz)).max(1))
            .ok_or(AudioError::Overflow)
    }
    fn check(&self, now: u64) -> Result<(), AudioError> {
        if self.closed {
            Err(AudioError::Closed)
        } else if now < self.last_ns {
            Err(AudioError::ClockRegressed)
        } else {
            Ok(())
        }
    }
    /// Like the reference worker, an interrupted front buffer waits its full
    /// duration on resume. Stopping resets position, not the pending queue.
    pub fn set_state(&mut self, state: PlayState, now: u64) -> Result<(), AudioError> {
        self.check(now)?;
        if state != self.state {
            self.due_ns = if !self.dispatching && state == PlayState::Playing {
                self.queue
                    .front()
                    .map(|n| self.deadline(now, *n))
                    .transpose()?
            } else {
                None
            };
        }
        if state == PlayState::Stopped {
            self.completed = 0;
        }
        self.state = state;
        self.last_ns = now;
        Ok(())
    }
    pub fn clear(&mut self, now: u64) -> Result<(), AudioError> {
        self.check(now)?;
        self.queue.clear();
        self.due_ns = None;
        self.last_ns = now;
        Ok(())
    }
    pub fn deadline_ns(&self) -> Option<u64> {
        self.due_ns
    }
    pub fn queue_state(&self) -> (usize, u32) {
        (self.queue.len(), self.queue_index)
    }
    pub fn play_state(&self) -> PlayState {
        self.state
    }
    pub fn position_ms(&self) -> u32 {
        ((u128::from(self.completed) * 1000) / u128::from(self.format.rate_hz)) as u32
    }
    /// Complete at most one buffer per call: reference worker invokes each guest
    /// callback before beginning the following wait; no catch-up burst on stall.
    pub fn poll(&mut self, now: u64) -> Result<Option<Completion>, AudioError> {
        self.check(now)?;
        if !matches!(self.due_ns,Some(end) if now>=end) {
            self.last_ns = now;
            return Ok(None);
        }
        let frames = *self.queue.front().ok_or(AudioError::InvalidBuffer)?;
        let completed = self
            .completed
            .checked_add(u64::from(frames))
            .ok_or(AudioError::Overflow)?;
        self.queue.pop_front();
        self.completed = completed;
        self.queue_index = self.queue_index.wrapping_add(1);
        self.due_ns = None;
        self.dispatching = true;
        self.last_ns = now;
        Ok(Some(Completion {
            frames,
            queue_index: self.queue_index,
        }))
    }
    /// Signal return from the guest callback (or immediately if none registered).
    /// Never count callback execution time as duration of the next buffer.
    pub fn dispatch_complete(&mut self, now: u64) -> Result<(), AudioError> {
        self.check(now)?;
        if self.dispatching && self.state == PlayState::Playing {
            self.due_ns = self
                .queue
                .front()
                .map(|n| self.deadline(now, *n))
                .transpose()?;
        }
        self.dispatching = false;
        self.last_ns = now;
        Ok(())
    }
    pub fn close(&mut self) {
        self.closed = true;
        self.queue.clear();
        self.due_ns = None;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fmt() -> PcmFormat {
        PcmFormat::from_opensl(&[2, 2, 48_000_000, 16, 16, 3, 2]).unwrap()
    }
    #[test]
    fn format_contract() {
        assert_eq!((fmt().rate_hz(), fmt().bytes_per_frame()), (48_000, 4));
        assert_eq!(
            PcmFormat::from_opensl(&[1, 99, 0, 8, 8, 0, 1])
                .unwrap()
                .rate_hz(),
            44_100
        );
        for x in [
            &[4, 2, 48_000_000, 16, 16, 3, 2][..],
            &[2, 2, 0, 32, 16, 0, 1],
            &[2, 2, 0, 8, 8, 0, 0],
        ] {
            assert_eq!(PcmFormat::from_opensl(x), Err(AudioError::InvalidFormat));
        }
    }
    #[test]
    fn pacing_pause_position_and_clear() {
        let mut s = SilentSink::new(fmt(), 2).unwrap();
        s.enqueue(1920, 0).unwrap();
        s.enqueue(1920, 0).unwrap();
        assert_eq!(s.enqueue(4, 0), Err(AudioError::QueueFull));
        s.set_state(PlayState::Playing, 0).unwrap();
        assert_eq!(s.deadline_ns(), Some(10_000_000));
        s.set_state(PlayState::Paused, 5_000_000).unwrap();
        assert_eq!(s.poll(50_000_000), Ok(None));
        s.set_state(PlayState::Playing, 50_000_000).unwrap();
        assert_eq!(s.poll(59_999_999), Ok(None));
        assert_eq!(s.poll(60_000_000).unwrap().unwrap().frames, 480);
        assert_eq!(s.position_ms(), 10);
        s.clear(60_000_001).unwrap();
        assert_eq!(s.queue_state(), (0, 1));
        assert_eq!(s.poll(90_000_000), Ok(None));
        s.set_state(PlayState::Stopped, 90_000_000).unwrap();
        assert_eq!(s.position_ms(), 0);
    }
    #[test]
    fn buffers_enqueued_in_callback_wait_for_callback_return() {
        let mut s = SilentSink::new(fmt(), 1).unwrap();
        s.set_state(PlayState::Playing, 0).unwrap();
        s.enqueue(1920, 0).unwrap();
        s.poll(10_000_000).unwrap().unwrap();
        s.enqueue(1920, 20_000_000).unwrap();
        assert_eq!(s.deadline_ns(), None);
        assert!(s.poll(80_000_000).unwrap().is_none());
        s.dispatch_complete(90_000_000).unwrap();
        assert_eq!(s.deadline_ns(), Some(100_000_000));
        assert!(s.poll(99_999_999).unwrap().is_none());
        assert!(s.poll(100_000_000).unwrap().is_some());
    }
    #[test]
    fn overflow_stop_and_close_fail_closed() {
        let mut s = SilentSink::new(fmt(), 1).unwrap();
        assert_eq!(s.enqueue(1, 0), Err(AudioError::InvalidBuffer));
        s.enqueue(4, 0).unwrap();
        assert_eq!(
            s.set_state(PlayState::Playing, u64::MAX),
            Err(AudioError::Overflow)
        );
        assert_eq!(s.play_state(), PlayState::Stopped);
        s.set_state(PlayState::Playing, 10).unwrap();
        assert_eq!(s.poll(9), Err(AudioError::ClockRegressed));
        s.close();
        assert_eq!(s.poll(1_000_000), Err(AudioError::Closed));
        assert_eq!(s.deadline_ns(), None);
    }
}

#[cfg(test)]
mod pcm_wire {
    use super::*;
    fn wire(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }
    #[test]
    fn matches_wire_width_endian_kind_and_bounded_reads() {
        for (words, kind, big, bpf) in [
            (vec![2, 2, 48000000, 24, 32, 3, 1], PcmKind::Signed, true, 8),
            (
                vec![2, 1, 22050000, 8, 8, 4, 2],
                PcmKind::Unsigned,
                false,
                1,
            ),
            (
                vec![4, 2, 96000000, 32, 32, 3, 2, 3],
                PcmKind::Float,
                false,
                8,
            ),
            (
                vec![4, 1, 8000000, 16, 16, 4, 1, 2],
                PcmKind::Unsigned,
                true,
                2,
            ),
            (vec![1, 99, 0, 16, 16, 0, 2], PcmKind::Signed, false, 2),
        ] {
            let bytes = wire(&words);
            let mut reads = Vec::new();
            let f = PcmFormat::read_opensl(128, |a, b| {
                let i = (a - 128) as usize;
                reads.push((i, b.len()));
                b.copy_from_slice(&bytes[i..i + b.len()]);
                true
            })
            .unwrap();
            assert_eq!(
                (f.kind, f.big_endian, f.bytes_per_frame()),
                (kind, big, bpf)
            );
            let mut expected = vec![(0, 28)];
            if words[0] == 4 {
                expected.push((28, 4));
            }
            assert_eq!(reads, expected);
        }
    }
    #[test]
    fn invalid_descriptors_do_not_turn_into_silent_success() {
        for w in [
            vec![4, 0, 44100000, 16, 16, 3, 2, 1],
            vec![4, 31, 44100000, 16, 16, 3, 2, 1],
            vec![4, 2, 44100000, 16, 16, 3, 2, 3],
            vec![4, 2, 44100000, 24, 32, 3, 2, 3],
            vec![4, 2, 44100000, 32, 32, 3, 2],
            vec![99, 2, 44100000, 16, 16, 3, 2],
        ] {
            assert_eq!(PcmFormat::from_opensl(&w), Err(AudioError::InvalidFormat));
        }
        let ext = wire(&[4, 1, 48000000, 16, 16, 4, 2]);
        assert_eq!(
            PcmFormat::read_opensl(8, |a, b| {
                if a != 8 {
                    return false;
                }
                b.copy_from_slice(&ext);
                true
            }),
            Err(AudioError::InvalidFormat)
        );
        assert_eq!(
            PcmFormat::read_opensl(u64::MAX - 26, |_, _| panic!("invalid read")),
            Err(AudioError::InvalidFormat)
        );
        for l in [6, 0x800007bd] {
            assert_eq!(queue_capacity(l, 64), Some(64));
            assert_eq!(queue_capacity(l, 65), None);
        }
        assert_eq!(queue_capacity(7, 1), None);
    }
}
