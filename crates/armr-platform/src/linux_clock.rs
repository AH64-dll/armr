use super::{Clock, ClockSource, Stamp, SystemClocks};
use std::io;

// These are host x86_64 glibc timespec fields, never written directly into guest memory.
#[repr(C)]
#[derive(Default)]
struct HostTimespec {
    sec: i64,
    nsec: i64,
}
extern "C" {
    fn clock_gettime(id: i32, value: *mut HostTimespec) -> i32;
    fn clock_getres(id: i32, value: *mut HostTimespec) -> i32;
}
fn query(clock: Clock, resolution: bool) -> io::Result<Stamp> {
    let mut value = HostTimespec::default();
    // SAFETY: exact x86-64 System V signatures and writable aligned output for the call.
    let rc = unsafe {
        if resolution {
            clock_getres(clock as i32, &mut value)
        } else {
            clock_gettime(clock as i32, &mut value)
        }
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Stamp::new(value.sec, value.nsec)
}
impl ClockSource for SystemClocks {
    fn now(&self, clock: Clock) -> io::Result<Stamp> {
        query(clock, false)
    }
    fn resolution(&self, clock: Clock) -> io::Result<Stamp> {
        query(clock, true)
    }
}
