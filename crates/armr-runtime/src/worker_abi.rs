//! Native sessions and sampling hooks. The owner waits for every Rust
//! worker (including detached ones) before releasing the callback context.
use super::*;
use crate::lifecycle::{sort::Snapshot, workers::Workers};
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};
#[repr(C)]
pub struct Native {
    ctx: *mut c_void,
    host: *const Host,
    prepare: unsafe extern "C" fn(*mut c_void, u64, u64, u64, i32) -> u64,
    run: unsafe extern "C" fn(*mut c_void, u64, *mut u64) -> i32,
    mark: unsafe extern "C" fn(*mut c_void, u64, u32),
    open: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    invoke:
        unsafe extern "C" fn(*mut c_void, u64, u64, u64, u64, *mut u64, *mut c_char, usize) -> i32,
    close: unsafe extern "C" fn(*mut c_void),
}
// SAFETY: the native manager serializes access to its session map. Host
// services are thread safe. Individual executors never cross threads.
unsafe impl Send for Native {}
unsafe impl Sync for Native {}
impl Native {
    pub fn host(&self) -> &Host {
        // SAFETY: stable member of the manager through armr_workers_destroy.
        unsafe { &*self.host }
    }
    pub fn prepare(&self, id: u64, start: u64, arg: u64, detached: bool) -> u64 {
        // SAFETY: all arguments except the manager context are scalar.
        unsafe { (self.prepare)(self.ctx, id, start, arg, detached.into()) }
    }
    pub fn execute(&self, id: u64) -> (u64, bool, bool) {
        let mut value = 0;
        // SAFETY: the synchronous callback only writes to value during this call.
        let status = unsafe { (self.run)(self.ctx, id, &mut value) };
        (value, status != 0, status == 2)
    }
    fn mark(&self, id: u64, op: u32) {
        // SAFETY: live manager and scalar arguments.
        unsafe { (self.mark)(self.ctx, id, op) }
    }
    pub fn remove(&self, id: u64) {
        self.mark(id, 0)
    }
    pub fn claim(&self, id: u64, detach: bool) {
        self.mark(id, if detach { 1 } else { 2 })
    }
}
pub struct Executor<'a> {
    native: &'a Native,
    ptr: *mut c_void,
}
impl Drop for Executor<'_> {
    fn drop(&mut self) {
        // SAFETY: unique owner of the session returned by open.
        unsafe { (self.native.close)(self.ptr) }
    }
}
impl Executor<'_> {
    pub fn invoke(&mut self, f: u64, a: u64, b: u64) -> Result<u64, String> {
        self.invoke3(f, a, b, 0)
    }
    pub fn invoke3(&mut self, f: u64, a: u64, b: u64, c: u64) -> Result<u64, String> {
        let mut out = 0;
        let mut err = [0; 1024];
        // SAFETY: the session and both output buffers are live for the call.
        if unsafe {
            (self.native.invoke)(self.ptr, f, a, b, c, &mut out, err.as_mut_ptr(), err.len())
        } == 0
        {
            let bytes = err
                .iter()
                .take_while(|&&v| v != 0)
                .map(|&v| v as u8)
                .collect::<Vec<_>>();
            return Err(String::from_utf8_lossy(&bytes).into_owned());
        }
        Ok(out)
    }
}
impl Host {
    pub fn workers(&self) -> Result<&Arc<Workers>, String> {
        // SAFETY: the runtime owns the stable boxed Arc through shutdown.
        unsafe { (self.workers)(self.context).as_ref() }
            .ok_or_else(|| "guest worker manager unavailable".into())
    }
    pub fn executor(&self) -> Result<Executor<'_>, String> {
        let native = &self.workers()?.native;
        // SAFETY: the native manager creates an executor on this thread.
        let ptr = unsafe { (native.open)(native.ctx) };
        if ptr.is_null() {
            return Err("guest comparator or initializer executor unavailable".into());
        }
        Ok(Executor { native, ptr })
    }
    pub fn stack_bounds(&self) -> (u64, u64) {
        // SAFETY: these callbacks read current-thread stack metadata.
        let base = unsafe { (self.stack_base)() };
        (base, self.stack_top().saturating_sub(base))
    }
}
#[no_mangle]
extern "C" fn armr_workers_create(n: Native) -> *mut Arc<Workers> {
    catch_unwind(AssertUnwindSafe(|| {
        Box::into_raw(Box::new(Arc::new(Workers::new(n))))
    }))
    .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_workers_destroy(p: *mut Arc<Workers>) {
    if !p.is_null() {
        let done = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: unique native owner, no new calls after workers stop.
            let workers = unsafe { Box::from_raw(p) };
            workers.reap(None);
        }));
        // Returning while callbacks could still run would invalidate the host.
        if done.is_err() {
            std::process::abort()
        }
    }
}
#[no_mangle]
extern "C" fn armr_workers_call(w: &Arc<Workers>, op: u32, a: u64, b: u64, c: u64, d: u64) -> u64 {
    catch_unwind(AssertUnwindSafe(|| match op {
        0 => w.create(a, b, c, d),
        1 => w.join(a, b),
        2 => w.detach(a),
        3 | 4 => w.count(op == 4) as u64,
        5 => w.begin_exit().map_or(u64::MAX, |n| n as u64),
        6 => {
            w.sort.mode.store(a as u32, Ordering::Release);
            0
        }
        7 => {
            w.sort.algorithm.store(a as u32, Ordering::Release);
            0
        }
        _ => u64::MAX,
    }))
    .unwrap_or(if op < 3 { 5 } else { u64::MAX })
}
#[no_mangle]
extern "C" fn armr_workers_request_exit_v1(w: &Arc<Workers>, code: c_int) {
    w.request_exit(code);
}
#[no_mangle]
extern "C" fn armr_workers_cancellation_requested_v1(w: &Arc<Workers>) -> c_int {
    w.is_exiting().into()
}
#[no_mangle]
extern "C" fn armr_workers_exit_status_v1(w: &Arc<Workers>, out: Option<&mut c_int>) -> c_int {
    match w.exit_code() {
        Some(code) => {
            if let Some(out) = out {
                *out = code;
            }
            1
        }
        None => 0,
    }
}
#[no_mangle]
extern "C" fn armr_workers_reap(
    w: &Arc<Workers>,
    ms: u64,
    observed: &mut usize,
    reaped: &mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some((o, r)) = w.reap(Some(Duration::from_millis(ms))) else {
            return 0;
        };
        *observed = o;
        *reaped = r;
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_workers_snapshot(w: &Arc<Workers>, out: &mut Snapshot) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        *out = *w.sort.totals.lock().unwrap();
        1
    }))
    .unwrap_or(0)
}

#[no_mangle]
unsafe extern "C" fn armr_workers_finalize(
    w: &Arc<Workers>,
    session: *mut c_void,
    error: *mut c_char,
    n: usize,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let h = w.native.host();
        let id = h
            .threads()
            .and_then(|t| t.storage())
            .ok_or("guest thread not attached")?;
        let tls = h.tls().ok_or("guest TLS unavailable")?;
        // Borrow the worker's already attached session. Its owner on the
        // native stack closes it after the detach hooks have run.
        let mut borrowed = std::mem::ManuallyDrop::new(Executor {
            native: &w.native,
            ptr: session,
        });
        tls.finalize(id, |f, v| borrowed.invoke(f, v, 0).map(|_| ()))
    }));
    match result {
        Ok(Ok(())) => 1,
        Ok(Err(message)) => {
            // SAFETY: caller provides a buffer of n bytes.
            unsafe { write_message(error, n, &message) }
            0
        }
        Err(_) => 0,
    }
}

/// Use the same buffered C stdout as the native CPU session. Rust stdout
/// can otherwise insert a line into a partially flushed native record.
pub(crate) fn operation_line(line: String) {
    extern "C" {
        fn puts(line: *const c_char) -> c_int;
    }
    if let Ok(text) = std::ffi::CString::new(line) {
        // SAFETY: puts reads the terminated string synchronously.
        unsafe { puts(text.as_ptr()) };
    }
}
