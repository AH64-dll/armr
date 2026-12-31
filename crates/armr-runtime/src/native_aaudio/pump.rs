//! AAudio callback tickets and PCM scratch belong to Rust. The native adapter
//! only obtains an attached guest executor, allocates guest memory, and calls
//! the existing helper API. All callback addresses are emulated guest values.
use super::{armr_aaudio_guest_plan_v1, CALL_DATA, CALL_ERROR, IGNORE_ERROR};
use std::{
    ffi::c_void,
    panic::{catch_unwind, AssertUnwindSafe},
    ptr,
};

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Work {
    stream: u64,
    function: u64,
    user: u64,
    generation: u64,
    frames: u32,
    bytes: u32,
}

#[repr(C)]
pub struct Host {
    ctx: *mut c_void,
    next: unsafe extern "C" fn(*mut c_void, u64, *mut Work) -> i32,
    finish: unsafe extern "C" fn(*mut c_void, *const Work, i64, *const u8, usize),
    allocate: unsafe extern "C" fn(*mut c_void, usize) -> u64,
    release: unsafe extern "C" fn(*mut c_void, u64),
    clear: unsafe extern "C" fn(*mut c_void, u64, usize) -> i32,
    read: unsafe extern "C" fn(*mut c_void, u64, *mut u8, usize) -> i32,
    invoke: unsafe extern "C" fn(*mut c_void, u64, *const u64, *mut u64, i32) -> i32,
}

struct Ticket<'a> {
    host: &'a Host,
    work: Work,
    done: bool,
}
impl Ticket<'_> {
    fn finish(&mut self, value: i64, pcm: &[u8]) {
        self.done = true;
        let data = if pcm.is_empty() {
            ptr::null()
        } else {
            pcm.as_ptr()
        };
        // SAFETY: immutable data and original acquired work are live throughout this synchronous call.
        unsafe { (self.host.finish)(self.host.ctx, &self.work, value, data, pcm.len()) };
    }
}
impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.finish(-1, &[]);
        }
    }
}

struct Scratch<'a> {
    host: &'a Host,
    guest: u64,
    guest_capacity: usize,
    pcm: Vec<u8>,
}
impl Scratch<'_> {
    fn prepare(&mut self, size: usize) -> bool {
        // The caller has capped size to one valid AAudio buffer. Failure to
        // reserve or map a replacement fails this ticket without guest execution.
        if self.pcm.len() < size {
            if self.pcm.try_reserve_exact(size - self.pcm.len()).is_err() {
                return false;
            }
            self.pcm.resize(size, 0);
        }
        if self.guest_capacity < size {
            self.release();
            self.guest = unsafe { (self.host.allocate)(self.host.ctx, size) };
            if self.guest == 0 {
                return false;
            }
            self.guest_capacity = size;
        }
        unsafe { (self.host.clear)(self.host.ctx, self.guest, size) == 1 }
    }
    fn release(&mut self) {
        if self.guest != 0 {
            unsafe { (self.host.release)(self.host.ctx, self.guest) };
            self.guest = 0;
            self.guest_capacity = 0;
        }
    }
}
impl Drop for Scratch<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

fn pump(host: &Host, session: *const c_void) -> bool {
    let mut scratch = Scratch {
        host,
        guest: 0,
        guest_capacity: 0,
        pcm: Vec::new(),
    };
    let mut last = 0;
    loop {
        let mut work = Work::default();
        // SAFETY: host callbacks/context belong to this synchronous attached worker only.
        let rc = unsafe { (host.next)(host.ctx, last, &mut work) };
        if rc <= 0 {
            return rc == 0;
        }
        last = work.stream;
        let mut ticket = Ticket {
            host,
            work,
            done: false,
        };
        let plan = armr_aaudio_guest_plan_v1(
            work.stream,
            work.function,
            work.user,
            work.frames,
            work.bytes,
        );
        let mut args = [0_u64; 8];
        args[..4].copy_from_slice(&plan.args);
        let mut result = 0;
        if plan.kind == CALL_ERROR || plan.kind == IGNORE_ERROR {
            if plan.kind == CALL_ERROR
                && super::callback_scope::during(session, true, || unsafe {
                    (host.invoke)(host.ctx, work.function, args.as_ptr(), &mut result, 1)
                }) != 1
            {
                continue;
            }
            ticket.finish(0, &[]);
            continue;
        }
        let n = plan.pcm_bytes as usize;
        if plan.kind != CALL_DATA || !scratch.prepare(n) {
            continue;
        }
        args[2] = scratch.guest;
        if super::callback_scope::during(session, false, || unsafe {
            (host.invoke)(host.ctx, work.function, args.as_ptr(), &mut result, 0)
        }) != 1
        {
            continue;
        }
        if unsafe { (host.read)(host.ctx, scratch.guest, scratch.pcm.as_mut_ptr(), n) } != 1 {
            continue;
        }
        ticket.finish(i64::from(result as i32), &scratch.pcm[..n]);
    }
}

/// # Safety
/// A valid, complete v1 host vtable and context remain alive until return.
/// No callback may throw/re-enter this pump; reads and completion borrow their
/// buffers only during the call. The caller joins this thread before teardown.
#[no_mangle]
pub unsafe extern "C" fn armr_aaudio_pump_run_v1(host: *const Host) -> i32 {
    unsafe { armr_aaudio_pump_run_v2(host, ptr::null()) }
}

/// # Safety
/// As v1. A non-null session token must uniquely identify the owning live native
/// session until this worker has joined. Its address is never dereferenced.
#[no_mangle]
pub unsafe extern "C" fn armr_aaudio_pump_run_v2(host: *const Host, session: *const c_void) -> i32 {
    let Some(h) = (unsafe { host.as_ref() }) else {
        return 0;
    };
    if h.ctx.is_null() {
        return 0;
    }
    i32::from(catch_unwind(AssertUnwindSafe(|| pump(h, session))).unwrap_or(false))
}
