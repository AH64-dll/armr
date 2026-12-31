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

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Mock {
        next_calls: u32,
        invoke_rc: i32,
        invokes: u32,
        error_flag: i32,
        completions: u32,
        outcome: i64,
        saw_pcm: bool,
    }
    unsafe extern "C" fn next(ctx: *mut c_void, _last: u64, work: *mut Work) -> i32 {
        let m = unsafe { &mut *ctx.cast::<Mock>() };
        m.next_calls += 1;
        if m.next_calls != 1 {
            return 0;
        }
        unsafe {
            *work = Work {
                stream: 2,
                function: 4,
                user: 9,
                generation: 7,
                frames: 0,
                bytes: 899,
            };
        }
        1
    }
    unsafe extern "C" fn finish(
        ctx: *mut c_void,
        _work: *const Work,
        outcome: i64,
        pcm: *const u8,
        len: usize,
    ) {
        let m = unsafe { &mut *ctx.cast::<Mock>() };
        m.completions += 1;
        m.outcome = outcome;
        m.saw_pcm |= !pcm.is_null() || len != 0;
    }
    unsafe extern "C" fn allocate(_: *mut c_void, _: usize) -> u64 {
        0
    }
    unsafe extern "C" fn release(_: *mut c_void, _: u64) {}
    unsafe extern "C" fn clear(_: *mut c_void, _: u64, _: usize) -> i32 {
        0
    }
    unsafe extern "C" fn read(_: *mut c_void, _: u64, _: *mut u8, _: usize) -> i32 {
        0
    }
    unsafe extern "C" fn invoke(
        ctx: *mut c_void,
        _function: u64,
        _args: *const u64,
        _result: *mut u64,
        error: i32,
    ) -> i32 {
        let m = unsafe { &mut *ctx.cast::<Mock>() };
        m.invokes += 1;
        m.error_flag = error;
        m.invoke_rc
    }

    fn run(invoke_rc: i32) -> Mock {
        let mut mock = Mock {
            invoke_rc,
            ..Mock::default()
        };
        let host = Host {
            ctx: (&mut mock as *mut Mock).cast(),
            next,
            finish,
            allocate,
            release,
            clear,
            read,
            invoke,
        };
        assert_eq!(unsafe { armr_aaudio_pump_run_v1(&host) }, 1);
        mock
    }

    #[test]
    fn error_ticket_completes_once_with_invocation_outcome() {
        for (rc, outcome) in [(0, -1), (1, 0)] {
            let m = run(rc);
            assert_eq!(m.next_calls, 2);
            assert_eq!((m.invokes, m.error_flag), (1, 1));
            assert_eq!(m.completions, 1);
            assert_eq!(m.outcome, outcome);
            assert!(!m.saw_pcm);
        }
    }
}
