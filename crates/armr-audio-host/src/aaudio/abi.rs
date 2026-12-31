//! Optional v1 extension. The native host owns session lifetime and keeps
//! the guest-memory callbacks and context alive until all invocations return.
use super::*;
use std::ffi::{c_char, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};

#[repr(C)]
#[derive(Clone, Copy)]
struct Guest {
    ctx: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u64, *mut u8, usize) -> i32,
    write: unsafe extern "C" fn(*mut c_void, u64, *const u8, usize) -> i32,
}
impl Memory for Guest {
    fn read(&self, p: u64, b: &mut [u8]) -> bool {
        // SAFETY: native host validates the guest range; b is writable for len.
        unsafe { (self.read)(self.ctx, p, b.as_mut_ptr(), b.len()) == 1 }
    }
    fn write(&self, p: u64, b: &[u8]) -> bool {
        // SAFETY: native host validates the guest range; b is readable for len.
        unsafe { (self.write)(self.ctx, p, b.as_ptr(), b.len()) == 1 }
    }
}
#[repr(C)]
pub struct Api {
    size: usize,
    count: usize,
    name: extern "C" fn(usize) -> *const c_char,
    open: extern "C" fn() -> *mut Session,
    cancel: unsafe extern "C" fn(*const Session),
    close: unsafe extern "C" fn(*mut Session),
    dispatch: unsafe extern "C" fn(*const Session, usize, *const u64, *const Guest) -> i64,
    enable_callbacks: unsafe extern "C" fn(*const Session),
    is_callback: unsafe extern "C" fn(*const Session, u64) -> i32,
    next_callback: unsafe extern "C" fn(*const Session, u64, *mut callbacks::Work) -> i32,
    finish_callback:
        unsafe extern "C" fn(*const Session, *const callbacks::Work, i64, *const u8, usize),
    enable_errors: unsafe extern "C" fn(*const Session),
    builder_needs_monitor: unsafe extern "C" fn(*const Session, u64) -> i32,
}
extern "C" fn name(index: usize) -> *const c_char {
    IMPORTS
        .get(index)
        .map_or(std::ptr::null(), |e| e.1.as_ptr())
}
extern "C" fn open() -> *mut Session {
    catch_unwind(|| {
        Box::into_raw(Box::new(Session::new(|| {
            crate::ffi::engine().map_err(|_| UNAVAILABLE)
        })))
    })
    .unwrap_or(std::ptr::null_mut())
}
unsafe extern "C" fn cancel(session: *const Session) {
    // SAFETY: caller serializes destruction and permits in-flight dispatch only.
    if let Some(session) = unsafe { session.as_ref() } {
        let _ = catch_unwind(AssertUnwindSafe(|| session.cancel()));
    }
}
unsafe extern "C" fn close(session: *mut Session) {
    if !session.is_null() {
        // SAFETY: the host closes exactly once, after all invocations have returned.
        let _ = catch_unwind(AssertUnwindSafe(|| {
            unsafe { Box::from_raw(session) }.cancel()
        }));
    }
}
unsafe extern "C" fn dispatch(
    session: *const Session,
    index: usize,
    args: *const u64,
    guest: *const Guest,
) -> i64 {
    if session.is_null() || args.is_null() || guest.is_null() {
        return NULL;
    }
    let Some((op, _)) = IMPORTS.get(index) else {
        return UNIMPLEMENTED;
    };
    // SAFETY: host supplies four live registers and a guest-memory adapter.
    let (session, args, guest) = unsafe { (&*session, *(args.cast::<[u64; 4]>()), &*guest) };
    catch_unwind(AssertUnwindSafe(|| {
        session.call(*op, args, guest).unwrap_or_else(|e| e)
    }))
    .unwrap_or(INTERNAL)
}
unsafe extern "C" fn enable_callbacks(session: *const Session) {
    if let Some(s) = unsafe { session.as_ref() } {
        s.managed.store(true, Ordering::Release);
    }
}
unsafe extern "C" fn enable_errors(session: *const Session) {
    if let Some(s) = unsafe { session.as_ref() } {
        s.errors.store(true, Ordering::Release);
    }
}
unsafe extern "C" fn builder_needs_monitor(session: *const Session, h: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { session.as_ref() }.is_some_and(|s| {
            lock(&s.entries)
                .builders
                .get(&h)
                .is_some_and(|b| b.error_callback[0] != 0)
        }) as i32
    }))
    .unwrap_or(0)
}
unsafe extern "C" fn is_callback(session: *const Session, h: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { session.as_ref() }.is_some_and(|s| s.is_callback(h)) as i32
    }))
    .unwrap_or(0)
}
unsafe extern "C" fn next_callback(
    session: *const Session,
    last: u64,
    out: *mut callbacks::Work,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(s), Some(out)) = (unsafe { session.as_ref() }, unsafe { out.as_mut() }) else {
            return -1;
        };
        if let Some(w) = s.next_work(last) {
            *out = w;
            1
        } else {
            0
        }
    }))
    .unwrap_or(-1)
}
unsafe extern "C" fn finish_callback(
    session: *const Session,
    w: *const callbacks::Work,
    outcome: i64,
    data: *const u8,
    n: usize,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let (Some(s), Some(w)) = (unsafe { session.as_ref() }, unsafe { w.as_ref() }) else {
            return;
        };
        let bytes = if data.is_null() || n == 0 || n > 4096 * 8 * 4 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(data, n) }
        };
        s.finish_work(*w, outcome, bytes);
    }));
}
static API: Api = Api {
    size: std::mem::size_of::<Api>(),
    count: IMPORTS.len(),
    name,
    open,
    cancel,
    close,
    dispatch,
    enable_callbacks,
    is_callback,
    next_callback,
    finish_callback,
    enable_errors,
    builder_needs_monitor,
};
/// Returns the read-only AAudio extension table, or null for a different version.
#[no_mangle]
pub extern "C" fn armr_aaudio_get_api(version: u32) -> *const Api {
    if version == 1 {
        &API
    } else {
        std::ptr::null()
    }
}
