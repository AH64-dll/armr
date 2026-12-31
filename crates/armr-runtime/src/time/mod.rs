//! Android LP64 time functions. The selected native sleep backend is shared
//! with the timer fixtures, including their injected failure paths.
mod calendar;
pub(crate) mod telemetry;
use crate::{abi::time_abi::Backend, Call, Host, Outcome};
use armr_platform::{Clock, ClockSource, SystemClocks};
use std::{collections::HashMap, sync::Mutex};
#[derive(Default)]
struct Results {
    slots: HashMap<u32, u64>,
    closed: bool,
}
pub struct Time {
    results: Mutex<Results>,
    pub telemetry: telemetry::Telemetry,
    pub backend: Backend,
}
impl Time {
    pub fn new(backend: Backend) -> Self {
        Self {
            results: Mutex::default(),
            telemetry: Default::default(),
            backend,
        }
    }
    pub fn lifecycle(&self, h: &Host, op: u32) -> Result<usize, String> {
        let mut r = self.results.lock().unwrap_or_else(|e| e.into_inner());
        if op == 3 {
            return Ok(r.slots.len());
        }
        if r.closed {
            return Err("bionic time is already shut down".into());
        }
        if op == 2 {
            if !r.slots.is_empty() {
                return Err("bionic time has attached result storage".into());
            }
            r.closed = true;
            return Ok(0);
        }
        let tid = h
            .thread_id()
            .ok_or("current thread is not attached to bionic time")?;
        match op {
            0 => {
                if let std::collections::hash_map::Entry::Vacant(slot) = r.slots.entry(tid) {
                    slot.insert(
                        h.allocate(56, true)
                            .ok_or("guest localtime result allocation failed")?,
                    );
                }
            }
            1 => {
                let address = *r
                    .slots
                    .get(&tid)
                    .ok_or("current thread has no guest localtime result")?;
                if !h.release(address) {
                    return Err("guest localtime result release failed".into());
                }
                r.slots.remove(&tid);
            }
            _ => return Err("unknown clock lifecycle operation".into()),
        }
        Ok(0)
    }
}
fn fail(c: &mut Call, e: i32) -> Outcome {
    c.errno_failure(e)
}
fn sleep(c: &mut Call, micros: bool) -> Outcome {
    let (ns, rem) = if micros {
        (u64::from(c.x(0) as u32) * 1000, 0)
    } else {
        let mut requested = [0; 16];
        if c.x(0) == 0 || !c.host.read(c.x(0), &mut requested) {
            return fail(c, 14);
        }
        let secs = i64::from_le_bytes(requested[..8].try_into().unwrap());
        let nanos = i64::from_le_bytes(requested[8..].try_into().unwrap());
        if secs < 0 || !(0..1_000_000_000).contains(&nanos) {
            return fail(c, 22);
        }
        let remainder = c.x(1);
        if remainder != 0 && !c.host.writable(remainder, 16) {
            return fail(c, 14);
        }
        let Some(ns) = secs
            .checked_mul(1_000_000_000)
            .and_then(|s| s.checked_add(nanos))
        else {
            return fail(c, 75);
        };
        (ns as u64, remainder)
    };
    let time = c.host.time().ok_or("sleep backend unavailable")?;
    let mut sample = if !micros && ns == 500000 && time.backend.enabled {
        time.telemetry.admit(c, &time.backend)
    } else {
        None
    };
    let cap = std::env::var("ARMR_NANOSLEEP_CAP_NS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&x| x != 0);
    time.backend.sleep(ns.min(cap.unwrap_or(ns)))?;
    if rem != 0 && !c.host.write(rem, &[0; 16]) {
        return fail(c, 14);
    }
    if !micros {
        c.sleep_ns = Some(ns)
    }
    if let Some(a) = sample.as_mut() {
        a.success = true
    }
    c.ret(0)
}
// The dispatch contract distinguishes an invalid clock number (guest
// EINVAL) from a broken output pointer (diagnostic plus guest EFAULT).
fn bad_output(c: &Call, kind: &str) -> Outcome {
    if !c.raw_kernel {
        c.host.set_errno(14);
    }
    Err(format!("bionic {kind} output is invalid"))
}
pub fn dispatch(c: &mut Call, name: &str) -> Outcome {
    let (a, b) = (c.x(0), c.x(1));
    let clock = match name {
        "nanosleep" | "usleep" => return sleep(c, name == "usleep"),
        "difftime" => return c.ret_d((i128::from(a as i64) - i128::from(b as i64)) as f64),
        "clock_gettime" | "clock_getres" => match Clock::try_from(a as i32) {
            Ok(id) => id,
            Err(_) => return fail(c, 22),
        },
        "clock" => Clock::ProcessCpu,
        "time" | "gettimeofday" => Clock::Realtime,
        _ => return calendar::dispatch(c, name),
    };
    let Ok(now) = SystemClocks.now(clock) else {
        return fail(c, 22);
    };
    let mut bytes = [0; 16];
    bytes[..8].copy_from_slice(&now.seconds.to_le_bytes());
    let ns = i64::from(now.nanoseconds);
    bytes[8..].copy_from_slice(&ns.to_le_bytes());
    match name {
        "clock" => return c.ret((now.seconds * 1_000_000 + ns / 1000) as u64),
        "time" => {
            if a != 0 && !c.host.write(a, &bytes[..8]) {
                return bad_output(c, "time");
            }
            return c.ret(now.seconds as u64);
        }
        "gettimeofday" => {
            bytes[8..].copy_from_slice(&(ns / 1000).to_le_bytes());
            if a != 0 && !c.host.write(a, &bytes) {
                return bad_output(c, "timeval");
            }
            if b != 0 && !c.host.write(b, &[0; 8]) {
                return bad_output(c, "timezone");
            }
        }
        _ => {
            if name == "clock_getres" {
                if b == 0 {
                    return c.ret(0);
                }
                bytes[..8].fill(0);
                bytes[8..].copy_from_slice(&1000i64.to_le_bytes());
            }
            if b == 0 || !c.host.write(b, &bytes) {
                return bad_output(c, "timespec");
            }
        }
    }
    c.ret(0)
}

#[cfg(all(test, unix))]
#[test]
fn invalid_clock_destinations_keep_the_dispatch_diagnostic() {
    let g = crate::testing::Guest::new();
    for (name, args) in [
        ("clock_gettime", [1, 0]),
        ("clock_getres", [0, 1]),
        ("time", [1, 0]),
        ("gettimeofday", [0, 1]),
    ] {
        assert!(g
            .try_call(name, &args)
            .unwrap_err()
            .contains("output is invalid"));
        assert_eq!(g.errno(), 14);
    }
    assert_eq!(g.call("clock_getres", &[1, 0]), 0);
}
