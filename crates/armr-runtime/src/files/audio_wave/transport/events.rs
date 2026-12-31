//! OpenSL file-player notification state, driven only by consumed source
//! frames. A slow guest callback cannot create an unbounded event queue.
//! No wall-clock guesses, prefetch events or guest execution occur here.
pub(super) const HEADATEND: u32 = 1;
pub(super) const HEADATMARKER: u32 = 2;
pub(super) const HEADATNEWPOS: u32 = 4;
pub(super) const SUPPORTED: u32 = HEADATEND | HEADATMARKER | HEADATNEWPOS;
pub(super) const UNKNOWN: u32 = u32::MAX;

#[derive(Clone, Copy)]
pub(super) struct Timeline {
    pub rate: u64,
    pub total: u64,
    pub looping: bool,
}
impl Timeline {
    fn marker_frame(self, position: u32) -> u64 {
        (u64::from(position) * self.rate).div_ceil(1000)
    }
    fn next_marker(self, progress: u64, position: u32) -> Option<u64> {
        let marker = self.marker_frame(position);
        if marker > self.total {
            return None;
        }
        let pos = if self.looping {
            progress % self.total
        } else {
            progress
        };
        if marker >= pos {
            progress.checked_add(marker - pos)
        } else if self.looping {
            progress.checked_add(self.total - pos)?.checked_add(marker)
        } else {
            None
        }
    }
    fn period_frames(self, requested: u32) -> u64 {
        // Android's file-backed GenericPlayer limits position update rate
        // to a 100 ms minimum. The getter retains the requested period.
        (u64::from(requested.max(100)) * self.rate).div_ceil(1000)
    }
}

pub(super) struct Clock {
    pub mask: u32,
    pub marker: u32,
    pub period: u32,
    callback: [u64; 2],
    progress: u64,
    marker_next: Option<u64>,
    position_next: Option<u64>,
    pending: u32,
    end_reported: bool,
}
impl Default for Clock {
    fn default() -> Self {
        Self {
            mask: 0,
            marker: UNKNOWN,
            period: 1000,
            callback: [0; 2],
            progress: 0,
            marker_next: None,
            position_next: None,
            pending: 0,
            end_reported: false,
        }
    }
}
impl Clock {
    fn arm_marker(&mut self, t: Timeline) {
        self.marker_next = if self.mask & HEADATMARKER != 0 && self.marker != UNKNOWN {
            t.next_marker(self.progress, self.marker)
        } else {
            None
        };
    }
    fn arm_period(&mut self, t: Timeline) {
        self.position_next = if self.mask & HEADATNEWPOS != 0 {
            self.progress.checked_add(t.period_frames(self.period))
        } else {
            None
        };
    }
    pub fn reset(&mut self, t: Timeline, progress: u64) {
        self.progress = progress;
        self.pending = 0;
        self.end_reported = false;
        self.arm_marker(t);
        self.arm_period(t);
    }
    pub fn set_callback(&mut self, t: Timeline, callback: [u64; 2]) {
        self.callback = callback;
        // The next subscription must not inherit already-earned events.
        self.pending = 0;
        self.arm_marker(t);
        self.arm_period(t);
    }
    pub fn set_mask(&mut self, t: Timeline, mask: u32) {
        let changed = self.mask ^ mask;
        self.mask = mask;
        self.pending &= mask;
        if changed & HEADATMARKER != 0 {
            self.arm_marker(t);
        }
        if changed & HEADATNEWPOS != 0 {
            self.arm_period(t);
        }
    }
    pub fn set_marker(&mut self, t: Timeline, marker: u32) {
        if marker != self.marker {
            self.marker = marker;
            self.pending &= !HEADATMARKER;
            self.arm_marker(t);
        }
    }
    pub fn set_period(&mut self, t: Timeline, period: u32) {
        if period != self.period {
            self.period = period;
            self.pending &= !HEADATNEWPOS;
            self.arm_period(t);
        }
    }
    pub fn advance(&mut self, t: Timeline, progress: u64) -> bool {
        if progress <= self.progress {
            return false;
        }
        let previous = self.pending;
        if let Some(next) = self.marker_next {
            if progress >= next {
                self.pending |= HEADATMARKER;
                // Each loop may cross the marker again. Skip fully missed
                // laps rather than enqueueing a burst of stale callbacks.
                self.marker_next = if t.looping {
                    ((progress - next) / t.total)
                        .checked_add(1)
                        .and_then(|laps| laps.checked_mul(t.total))
                        .and_then(|span| next.checked_add(span))
                } else {
                    None
                };
            }
        }
        if let Some(next) = self.position_next {
            if progress >= next {
                self.pending |= HEADATNEWPOS;
                let period = t.period_frames(self.period);
                self.position_next = next.checked_add(period).and_then(|goal| {
                    if goal <= progress {
                        progress.checked_add(period)
                    } else {
                        Some(goal)
                    }
                });
            }
        }
        self.progress = progress;
        if self.callback[0] == 0 {
            self.pending = 0;
        }
        self.pending != previous
    }
    pub fn end(&mut self) -> bool {
        if self.end_reported {
            return false;
        }
        self.end_reported = true;
        if self.mask & HEADATEND != 0 && self.callback[0] != 0 {
            self.pending |= HEADATEND;
            true
        } else {
            false
        }
    }
    pub fn clear_pending(&mut self) {
        self.pending = 0;
    }
    #[cfg(test)]
    pub fn pending(&self) -> bool {
        self.pending != 0
    }
    pub fn take(&mut self) -> Option<[u64; 3]> {
        // Deliver position crossings before natural EOF when the mixer
        // reaches them in one output period.
        let event = [HEADATMARKER, HEADATNEWPOS, HEADATEND]
            .into_iter()
            .find(|flag| self.pending & flag != 0)?;
        self.pending &= !event;
        Some([self.callback[0], self.callback[1], u64::from(event)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn consumed_position_only_seek_and_wrapping_marker() {
        let t = Timeline {
            rate: 1000,
            total: 350,
            looping: false,
        };
        let mut c = Clock::default();
        c.set_callback(t, [4, 8]);
        c.set_marker(t, 150);
        c.set_period(t, 40);
        c.set_mask(t, SUPPORTED);
        assert!(!c.advance(t, 99));
        assert!(c.advance(t, 100));
        assert_eq!(c.take(), Some([4, 8, 4]));
        c.advance(t, 150);
        assert_eq!(c.take(), Some([4, 8, 2]));
        c.advance(t, 200);
        assert_eq!(c.take(), Some([4, 8, 4]));
        c.advance(t, 350);
        c.end();
        assert_eq!(c.take(), Some([4, 8, 4]));
        assert_eq!(c.take(), Some([4, 8, 1]));
        // Seek beyond marker does not pretend to have crossed it.
        c.reset(t, 200);
        c.advance(t, 350);
        assert_eq!(c.take(), Some([4, 8, 4]));
        assert_eq!(c.take(), None);
        let looped = Timeline { looping: true, ..t };
        c.reset(looped, 0);
        c.advance(looped, 150);
        assert_eq!(c.take(), Some([4, 8, 2]));
        assert_eq!(c.take(), Some([4, 8, 4]));
        // 150 + 350 is the next marker; a slow consumer coalesces.
        c.advance(looped, 851);
        assert_eq!(c.take(), Some([4, 8, 2]));
        assert_eq!(c.take(), Some([4, 8, 4]));
        assert_eq!(c.take(), None);
    }
}
