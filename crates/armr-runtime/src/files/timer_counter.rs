//! Android MONOTONIC timerfd open descriptions. Time comes from the same
//! real OS clock as guest clock_gettime, including absolute timer values.
//! No per-timer host thread or raw OS descriptor is exposed.
use super::*;
use armr_platform::{Clock, ClockSource, SystemClocks};
use std::{sync::Condvar, time::Duration};

const NONBLOCK: u32 = 0x800;
const CLOEXEC: u32 = 0x80000;
const NS: u128 = 1_000_000_000;
const MAX_TIME: u128 = i64::MAX as u128 * NS + NS - 1;
const SLICE: Duration = Duration::from_millis(4);

fn now() -> Result<u128> {
    let stamp = SystemClocks.now(Clock::Monotonic).map_err(errno)?;
    let seconds = u128::try_from(stamp.seconds).map_err(|_| 5)?;
    Ok(seconds * NS + u128::from(stamp.nanoseconds))
}
fn parse_time(raw: &[u8]) -> Result<u128> {
    let seconds = i64::from_le_bytes(raw[..8].try_into().unwrap());
    let nanos = i64::from_le_bytes(raw[8..16].try_into().unwrap());
    if seconds < 0 || !(0..1_000_000_000).contains(&nanos) {
        return Err(22);
    }
    Ok(seconds as u128 * NS + nanos as u128)
}
fn encode_time(raw: &mut [u8], value: u128) {
    raw[..8].copy_from_slice(&((value / NS) as i64).to_le_bytes());
    raw[8..16].copy_from_slice(&((value % NS) as i64).to_le_bytes());
}
struct State {
    interval: u128,
    next: Option<u128>,
    pending: u64,
    nonblock: bool,
}
impl State {
    fn refresh(&mut self, time: u128) {
        let Some(at) = self.next else { return };
        if at > time {
            return;
        }
        let expired = if self.interval == 0 {
            self.next = None;
            1
        } else {
            let count = (time - at) / self.interval + 1;
            self.next = at
                .checked_add(count.saturating_mul(self.interval))
                .filter(|&value| value <= MAX_TIME);
            count
        };
        self.pending = self
            .pending
            .saturating_add(u64::try_from(expired).unwrap_or(u64::MAX));
    }
    fn spec(&self, time: u128) -> [u8; 32] {
        let mut result = [0; 32];
        encode_time(&mut result[..16], self.interval);
        encode_time(
            &mut result[16..],
            self.next.map_or(0, |t| t.saturating_sub(time)),
        );
        result
    }
}
pub(super) struct TimerCounter {
    state: Mutex<State>,
    changed: Condvar,
}
impl TimerCounter {
    fn new(clock: i32, flags: u32) -> Result<Self> {
        // No realtime/suspend/alarm clock or clock-change cancellation claim.
        if clock != Clock::Monotonic as i32 || flags & !(NONBLOCK | CLOEXEC) != 0 {
            return Err(22);
        }
        now()?;
        Ok(Self {
            state: Mutex::new(State {
                interval: 0,
                next: None,
                pending: 0,
                nonblock: flags & NONBLOCK != 0,
            }),
            changed: Condvar::new(),
        })
    }
    pub(super) fn ready(&self) -> Result<i32> {
        let mut state = lock(&self.state);
        state.refresh(now()?);
        Ok(i32::from(state.pending != 0))
    }
    pub(super) fn flags(&self) -> u64 {
        2 | if lock(&self.state).nonblock {
            u64::from(NONBLOCK)
        } else {
            0
        }
    }
    pub(super) fn set_flags(&self, flags: u32) -> Result<u64> {
        if flags & !(NONBLOCK | 3) != 0 {
            return Err(22);
        }
        lock(&self.state).nonblock = flags & NONBLOCK != 0;
        self.changed.notify_all();
        Ok(0)
    }
    pub(super) fn set(&self, host: &Host, flags: u32, input: u64, old: u64) -> Result<u64> {
        if flags & !1 != 0 {
            return Err(22);
        }
        let mut raw = [0; 32];
        if input == 0 || !host.read(input, &mut raw) || (old != 0 && !host.writable(old, raw.len()))
        {
            return Err(14);
        }
        let interval = parse_time(&raw[..16])?;
        let value = parse_time(&raw[16..])?;
        let mut state = lock(&self.state);
        let time = now()?;
        // Preflight the actual deadline and publish old state before changing
        // the arm/disarm transaction. A zero value disarms and clears count.
        let next = if value == 0 {
            None
        } else if flags & 1 != 0 {
            Some(value)
        } else {
            Some(
                time.checked_add(value)
                    .filter(|&t| t <= MAX_TIME)
                    .ok_or(75)?,
            )
        };
        state.refresh(time);
        if old != 0 {
            write(host, old, &state.spec(time))?;
        }
        state.interval = interval;
        state.next = next;
        state.pending = 0;
        self.changed.notify_all();
        Ok(0)
    }
    pub(super) fn get(&self, host: &Host, address: u64) -> Result<u64> {
        if address == 0 || !host.writable(address, 32) {
            return Err(14);
        }
        let mut state = lock(&self.state);
        let time = now()?;
        state.refresh(time);
        write(host, address, &state.spec(time))?;
        Ok(0)
    }
    pub(super) fn transfer(
        &self,
        host: &Host,
        address: u64,
        size: u64,
        writing: bool,
        positional: bool,
    ) -> Result<u64> {
        if positional {
            return Err(29);
        }
        if size < 8 || writing {
            return Err(22);
        }
        if address == 0 || !host.writable(address, 8) {
            return Err(14);
        }
        let workers = host.workers().ok();
        loop {
            if workers.is_some_and(|w| w.is_exiting()) {
                return Err(4);
            }
            {
                let mut state = lock(&self.state);
                state.refresh(now()?);
                if state.pending != 0 {
                    write(host, address, &state.pending.to_le_bytes())?;
                    state.pending = 0;
                    return Ok(8);
                }
                if state.nonblock {
                    return Err(11);
                }
            }
            if !workers.is_some_and(|w| w.is_current_worker()) {
                return Err(95);
            }
            let state = lock(&self.state);
            let time = now()?;
            let remaining = state.next.map_or(SLICE, |next| {
                Duration::from_nanos(next.saturating_sub(time).min(SLICE.as_nanos()) as u64)
            });
            let _guard = self
                .changed
                .wait_timeout(state, remaining)
                .unwrap_or_else(|e| e.into_inner());
        }
    }
}
impl Files {
    pub(super) fn open_timer(&self, clock: i32, flags: u32) -> Result<u64> {
        let timer = TimerCounter::new(clock, flags)?;
        let mut table = lock(&self.table);
        if table.fds.len() >= 4096 {
            return Err(24);
        }
        let fd = table.add(Open::new(Source::Timer(Arc::new(timer)), true, true))?;
        if flags & CLOEXEC != 0 {
            table.cloexec.insert(fd as i32);
        }
        Ok(fd)
    }
    pub(super) fn timer(&self, fd: i32) -> Result<Arc<TimerCounter>> {
        let record = self.record(fd)?;
        let file = lock(&record);
        match &file.source {
            Source::Timer(timer) => Ok(Arc::clone(timer)),
            _ => Err(22),
        }
    }
}
