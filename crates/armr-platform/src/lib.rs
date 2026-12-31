//! Process-local host services. Never return a host address or native handle to a guest.
#[cfg(windows)]
mod cli_pipes;
#[cfg(windows)]
pub use cli_pipes::prepare_detached_cli_pipes;
pub mod game_lease;
pub mod owned_process;
use std::io;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// Android/Linux clock numbers. The Windows adapter implements the baseline's mappings.
#[repr(i32)]
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum Clock {
    Realtime = 0,
    Monotonic,
    ProcessCpu,
    ThreadCpu,
    MonotonicRaw,
    RealtimeCoarse,
    MonotonicCoarse,
    Boottime,
    RealtimeAlarm,
    BoottimeAlarm,
}
impl TryFrom<i32> for Clock {
    type Error = ();
    fn try_from(n: i32) -> Result<Self, ()> {
        use Clock::*;
        [
            Realtime,
            Monotonic,
            ProcessCpu,
            ThreadCpu,
            MonotonicRaw,
            RealtimeCoarse,
            MonotonicCoarse,
            Boottime,
            RealtimeAlarm,
            BoottimeAlarm,
        ]
        .get(n as usize)
        .copied()
        .ok_or(())
    }
}

/// Normalized POSIX time. Separate from host and guest wire representations.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Ord, PartialOrd)]
pub struct Stamp {
    pub seconds: i64,
    pub nanoseconds: u32,
}
impl Stamp {
    pub fn new(seconds: i64, nanoseconds: i64) -> io::Result<Self> {
        if !(0..1_000_000_000).contains(&nanoseconds) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unnormalized clock result",
            ));
        }
        Ok(Self {
            seconds,
            nanoseconds: nanoseconds as u32,
        })
    }
}
pub trait ClockSource {
    fn now(&self, clock: Clock) -> io::Result<Stamp>;
    fn resolution(&self, clock: Clock) -> io::Result<Stamp>;
}
pub struct SystemClocks;

#[cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]
mod linux_clock;
#[cfg(all(windows, target_arch = "x86_64"))]
mod windows_clock;
#[cfg(not(any(
    all(
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ),
    all(windows, target_arch = "x86_64")
)))]
impl ClockSource for SystemClocks {
    fn now(&self, _: Clock) -> io::Result<Stamp> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn resolution(&self, _: Clock) -> io::Result<Stamp> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// One-way, per-session stop gate. Use a new gate on each launch; no reset race.
#[derive(Default)]
pub struct StopGate {
    stopped: Mutex<bool>,
    wake: Condvar,
}
#[derive(Debug, Eq, PartialEq)]
pub enum Wait {
    Elapsed,
    Interrupted(Duration),
}
impl StopGate {
    pub fn stop(&self) {
        *self.stopped.lock().unwrap_or_else(|p| p.into_inner()) = true;
        self.wake.notify_all();
    }
    pub fn wait(&self, requested: Duration) -> io::Result<Wait> {
        let end = Instant::now()
            .checked_add(requested)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let mut stopped = self.stopped.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            let remaining = end.saturating_duration_since(Instant::now());
            if *stopped {
                return Ok(Wait::Interrupted(remaining));
            }
            if remaining.is_zero() {
                return Ok(Wait::Elapsed);
            }
            // Bound each host call (Windows waits cannot represent arbitrary durations).
            let quantum = remaining.min(Duration::from_secs(86400));
            stopped = self
                .wake
                .wait_timeout(stopped, quantum)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }
}
pub mod contained;
pub mod entropy;
pub mod locks;
pub mod metadata;
pub mod positioned;

pub mod calendar;

pub mod host_files;
