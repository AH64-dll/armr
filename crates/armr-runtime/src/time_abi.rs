//! Timer backend owned by the native host. Callbacks are synchronous and
//! non-throwing. The owner keeps the context alive until destruction.
use super::*;
use crate::time::{
    telemetry::{Bucket, Overflow, Snapshot},
    Time,
};
use std::sync::atomic::Ordering;
type Sleep = unsafe extern "C" fn(*mut c_void, u64, *mut c_char, usize) -> i32;
type Now = unsafe extern "C" fn(*mut c_void, *mut i64) -> i32;
type Parent = unsafe extern "C" fn(*mut c_void, u64, *mut u64) -> i32;
pub struct Backend {
    context: *mut c_void,
    sleep: Sleep,
    now: Now,
    parent: Parent,
    pub enabled: bool,
}
impl Backend {
    pub fn sleep(&self, ns: u64) -> crate::Outcome {
        let mut error = [0; 512];
        // SAFETY: live callback context, writable message buffer.
        if unsafe { (self.sleep)(self.context, ns, error.as_mut_ptr().cast(), error.len()) } == 0 {
            let n = error.iter().position(|&b| b == 0).unwrap_or(error.len());
            return Err(String::from_utf8_lossy(&error[..n]).into_owned());
        }
        Ok(())
    }
    pub fn now(&self) -> Option<i64> {
        let mut n = 0;
        // SAFETY: live callback context and writable timestamp.
        (unsafe { (self.now)(self.context, &mut n) } != 0).then_some(n)
    }
    pub fn parent(&self, fp: u64) -> Option<u64> {
        let mut parent = 0;
        // SAFETY: live callback context and writable return address.
        (unsafe { (self.parent)(self.context, fp, &mut parent) } != 0).then_some(parent)
    }
}
impl Host {
    pub(crate) fn time(&self) -> Option<&Time> {
        // SAFETY: optional handle outlives the guest runtime.
        unsafe { self.time.as_ref() }
    }
}
#[no_mangle]
extern "C" fn armr_time_create(
    context: *mut c_void,
    sleep: Sleep,
    now: Now,
    parent: Parent,
    enabled: i32,
) -> *mut Time {
    Box::into_raw(Box::new(Time::new(Backend {
        context,
        sleep,
        now,
        parent,
        enabled: enabled != 0,
    })))
}
#[no_mangle]
unsafe extern "C" fn armr_time_destroy(t: *mut Time) {
    // SAFETY: owner returns its live handle once.
    unsafe { drop(Box::from_raw(t)) }
}
#[no_mangle]
unsafe extern "C" fn armr_time_lifecycle(
    t: *const Time,
    h: *const Host,
    op: u32,
    out: *mut usize,
    error: *mut c_char,
    capacity: usize,
) -> i32 {
    // SAFETY: live handles, writable result and error buffers.
    unsafe {
        guarded(error, capacity, || {
            *out = (*t).lifecycle(&*h, op)?;
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_time_begin(t: *const Time) -> u64 {
    // SAFETY: live handle.
    let t = unsafe { &*t };
    if !t.backend.enabled {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| t.telemetry.begin())).unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_time_end(t: *const Time, generation: u64, out: *mut Snapshot) {
    // SAFETY: live handle and writable matching native snapshot.
    unsafe {
        out.write(
            catch_unwind(AssertUnwindSafe(|| (*t).telemetry.end(generation))).unwrap_or_default(),
        )
    }
}
#[no_mangle]
unsafe extern "C" fn armr_time_reads(t: *const Time) -> usize {
    // SAFETY: live handle.
    unsafe { &*t }.telemetry.reads.load(Ordering::Relaxed)
}
#[no_mangle]
unsafe extern "C" fn armr_time_add(
    b: *mut Bucket,
    ns: u64,
    body: u64,
    overflow: *mut Overflow,
) -> i32 {
    // SAFETY: distinct writable native structures.
    unsafe { (*b).add(ns, body, &mut *overflow).into() }
}
const _: () =
    assert!(std::mem::size_of::<Snapshot>() == 8352 && std::mem::size_of::<Bucket>() == 64);
