//! Windows 10+ x64. Windows time is in 100 ns ticks; no host structs cross the guest ABI.
use super::{Clock, ClockSource, Stamp, SystemClocks};
use std::{ffi::c_void, io};
type Handle = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct Filetime {
    lo: u32,
    hi: u32,
}
impl Filetime {
    fn ticks(&self) -> u64 {
        u64::from(self.lo) | (u64::from(self.hi) << 32)
    }
}
#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimePreciseAsFileTime(time: *mut Filetime);
    fn GetCurrentProcess() -> Handle;
    fn GetCurrentThread() -> Handle;
    fn GetProcessTimes(
        handle: Handle,
        created: *mut Filetime,
        exit: *mut Filetime,
        kernel: *mut Filetime,
        user: *mut Filetime,
    ) -> i32;
    fn GetThreadTimes(
        handle: Handle,
        created: *mut Filetime,
        exit: *mut Filetime,
        kernel: *mut Filetime,
        user: *mut Filetime,
    ) -> i32;
}
// Both APIs are exported by Kernel32.dll at runtime, but the Windows SDK
// documents their import symbols in Mincore.lib (not Kernel32.lib). The
// native x64 MSVC release link must name that library explicitly.
// https://learn.microsoft.com/en-us/windows/win32/api/realtimeapiset/nf-realtimeapiset-queryunbiasedinterrupttimeprecise
// https://learn.microsoft.com/en-us/windows/win32/api/realtimeapiset/nf-realtimeapiset-queryinterrupttimeprecise
#[link(name = "mincore")]
extern "system" {
    fn QueryUnbiasedInterruptTimePrecise(time: *mut u64);
    fn QueryInterruptTimePrecise(time: *mut u64);
}
impl ClockSource for SystemClocks {
    fn now(&self, clock: Clock) -> io::Result<Stamp> {
        use Clock::*;
        let ticks: i128 = match clock {
            Realtime | RealtimeCoarse | RealtimeAlarm => {
                let mut t = Filetime::default();
                // SAFETY: kernel32 fills one initialized, aligned FILETIME; always succeeds.
                unsafe {
                    GetSystemTimePreciseAsFileTime(&mut t);
                }
                i128::from(t.ticks()) - 116444736000000000i128
            }
            Monotonic | MonotonicRaw | MonotonicCoarse | Boottime | BoottimeAlarm => {
                let mut n = 0u64;
                // SAFETY: kernel32 writes a single ULONGLONG into the aligned output.
                unsafe {
                    if matches!(clock, Boottime | BoottimeAlarm) {
                        QueryInterruptTimePrecise(&mut n)
                    } else {
                        QueryUnbiasedInterruptTimePrecise(&mut n)
                    }
                }
                i128::from(n)
            }
            ProcessCpu | ThreadCpu => {
                let (mut c, mut e, mut k, mut u) = (
                    Filetime::default(),
                    Filetime::default(),
                    Filetime::default(),
                    Filetime::default(),
                );
                // SAFETY: current pseudo-handles remain valid during call; each out-param
                // is a distinct initialized FILETIME. No owned handles are created.
                let rc = unsafe {
                    if clock == ThreadCpu {
                        GetThreadTimes(GetCurrentThread(), &mut c, &mut e, &mut k, &mut u)
                    } else {
                        GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u)
                    }
                };
                if rc == 0 {
                    return Err(io::Error::last_os_error());
                }
                i128::from(k.ticks()) + i128::from(u.ticks())
            }
        };
        Stamp::new(
            ticks.div_euclid(10_000_000) as i64,
            (ticks.rem_euclid(10_000_000) * 100) as i64,
        )
    }
    fn resolution(&self, clock: Clock) -> io::Result<Stamp> {
        // Baseline reports a uniform microsecond; not a precision/latency guarantee.
        self.now(clock)?;
        Stamp::new(0, 1000)
    }
}
