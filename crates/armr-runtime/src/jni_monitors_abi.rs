use crate::jni::monitors::{Monitors, INVALID};
use std::panic::{catch_unwind, AssertUnwindSafe};

#[no_mangle]
extern "C" fn armr_monitors_create() -> *mut Monitors {
    Box::into_raw(Box::new(Monitors::default()))
}
#[no_mangle]
unsafe extern "C" fn armr_monitors_destroy(p: *mut Monitors) {
    if !p.is_null() {
        // SAFETY: caller owned the allocation and has joined all waiters.
        unsafe { drop(Box::from_raw(p)) };
    }
}
#[no_mangle]
extern "C" fn armr_monitor_enter(m: &Monitors, id: u64, thread: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| m.enter(id, thread))).unwrap_or(INVALID)
}
#[no_mangle]
extern "C" fn armr_monitor_wait(m: &Monitors, id: u64, thread: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| m.wait(id, thread))).unwrap_or(INVALID)
}
#[no_mangle]
extern "C" fn armr_monitor_exit(m: &Monitors, id: u64, thread: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| m.exit(id, thread))).unwrap_or(INVALID)
}
#[no_mangle]
extern "C" fn armr_monitor_abandon(m: &Monitors, id: u64, thread: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| m.abandon(id, thread) as i32)).unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_monitor_detach_one(m: &Monitors, thread: u64) -> u64 {
    catch_unwind(AssertUnwindSafe(|| m.detach_one(thread))).unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_monitor_retains(m: &Monitors, id: u64) -> i32 {
    // A damaged registry fails closed: never reclaim a possibly held identity.
    catch_unwind(AssertUnwindSafe(|| m.retains(id) as i32)).unwrap_or(1)
}
#[no_mangle]
extern "C" fn armr_monitors_empty(m: &Monitors) -> i32 {
    catch_unwind(AssertUnwindSafe(|| m.empty() as i32)).unwrap_or(0)
}
