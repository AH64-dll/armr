//! Session-scoped callback admission. Guest import policy must not block an
//! unrelated runtime or leave a stale identity after a nested callback.
use std::{
    cell::Cell,
    ffi::{c_char, c_void, CStr},
};

const START: u32 = 1;
const OPEN: u32 = 2;
const CLOSE: u32 = 4;
const ERROR_BLOCKED: u32 = 8;
const FLUSH: u32 = 16;

fn flags(name: &[u8]) -> u32 {
    match name {
        b"AAudioStream_requestStart" => START,
        b"AAudioStreamBuilder_openStream" => OPEN | ERROR_BLOCKED,
        b"AAudioStream_close" => CLOSE | ERROR_BLOCKED,
        b"AAudioStream_requestFlush" => FLUSH,
        b"AAudioStream_requestStop"
        | b"AAudioStream_requestPause"
        | b"AAudioStream_waitForStateChange"
        | b"AAudioStream_read"
        | b"AAudioStream_write" => ERROR_BLOCKED,
        _ => 0,
    }
}

/// # Safety
/// A non-null name must be a valid, NUL-terminated host helper import name.
/// Called at registration; getters perform no string lookup during playback.
#[no_mangle]
pub unsafe extern "C" fn armr_aaudio_import_flags_v1(name: *const c_char) -> u32 {
    if name.is_null() {
        return 0;
    }
    flags(unsafe { CStr::from_ptr(name) }.to_bytes())
}

thread_local! {
    static ACTIVE: Cell<(usize, bool)> = const { Cell::new((0, false)) };
}
struct Restore<'a>(&'a Cell<(usize, bool)>, (usize, bool));
impl Drop for Restore<'_> {
    fn drop(&mut self) {
        self.0.set(self.1);
    }
}

/// A null token is the legacy unscoped v1 pump; the old caller guarded its
/// own re-entry. A v2 token is compared by identity only, never dereferenced.
pub(super) fn during<T>(session: *const c_void, error: bool, call: impl FnOnce() -> T) -> T {
    if session.is_null() {
        return call();
    }
    ACTIVE.with(|active| {
        let _restore = Restore(active, active.replace((session as usize, error)));
        call()
    })
}

#[no_mangle]
pub extern "C" fn armr_aaudio_callback_blocked_v1(session: *const c_void, operation: u32) -> i32 {
    if session.is_null() || operation & (CLOSE | FLUSH | ERROR_BLOCKED) == 0 {
        return 0;
    }
    ACTIVE.with(|active| {
        let (owner, error) = active.get();
        i32::from(
            owner == session as usize
                && (operation & (CLOSE | FLUSH) != 0 || (error && operation & ERROR_BLOCKED != 0)),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_distinct_data_error_sessions_and_threads() {
        let first = 1u8;
        let other = 2u8;
        let a = std::ptr::from_ref(&first).cast::<c_void>();
        let b = std::ptr::from_ref(&other).cast::<c_void>();
        let close = flags(b"AAudioStream_close");
        let stop = flags(b"AAudioStream_requestStop");
        let flush = flags(b"AAudioStream_requestFlush");
        let getter = flags(b"AAudioStream_getFormat");
        assert_eq!(armr_aaudio_callback_blocked_v1(a, close), 0);
        assert_eq!(armr_aaudio_callback_blocked_v1(a, flush), 0);
        during(a, false, || {
            assert_eq!(armr_aaudio_callback_blocked_v1(a, close), 1);
            assert_eq!(armr_aaudio_callback_blocked_v1(a, flush), 1);
            assert_eq!(armr_aaudio_callback_blocked_v1(a, stop), 0);
            assert_eq!(armr_aaudio_callback_blocked_v1(a, getter), 0);
            assert_eq!(armr_aaudio_callback_blocked_v1(b, close), 0);
            assert_eq!(armr_aaudio_callback_blocked_v1(b, flush), 0);
            std::thread::scope(|s| {
                s.spawn(|| {
                    let ptr = std::ptr::from_ref(&first).cast::<c_void>();
                    assert_eq!(armr_aaudio_callback_blocked_v1(ptr, close), 0);
                    assert_eq!(armr_aaudio_callback_blocked_v1(ptr, flush), 0);
                })
                .join()
                .unwrap();
            });
            during(b, true, || {
                assert_eq!(armr_aaudio_callback_blocked_v1(b, stop), 1);
                assert_eq!(armr_aaudio_callback_blocked_v1(b, flush), 1);
                assert_eq!(armr_aaudio_callback_blocked_v1(b, getter), 0);
                assert_eq!(armr_aaudio_callback_blocked_v1(a, close), 0);
                assert_eq!(armr_aaudio_callback_blocked_v1(a, flush), 0);
            });
            assert_eq!(armr_aaudio_callback_blocked_v1(a, close), 1);
            assert_eq!(armr_aaudio_callback_blocked_v1(a, flush), 1);
        });
        assert_eq!(armr_aaudio_callback_blocked_v1(a, close), 0);
        assert_eq!(armr_aaudio_callback_blocked_v1(a, flush), 0);
    }
}
