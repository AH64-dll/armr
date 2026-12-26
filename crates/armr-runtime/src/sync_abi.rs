//! Native owners of synchronization domains and direct test calls.
use super::*;
use crate::sync::Domain;
impl Host {
    pub(crate) fn domain(&self) -> Option<&Domain> {
        // SAFETY: the native owner keeps its synchronization domain live through shutdown.
        unsafe { (self.sync_domain)(self.context).as_ref() }
    }
}
#[no_mangle]
extern "C" fn armr_sync_create() -> *mut Domain {
    catch_unwind(|| Box::into_raw(Box::new(Domain::default()))).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_sync_destroy(d: *mut Domain) {
    // SAFETY: native owner has stopped all guest workers.
    if !d.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { drop(Box::from_raw(d)) }));
    }
}
#[no_mangle]
extern "C" fn armr_sync_query(d: &Domain, op: u32) -> usize {
    catch_unwind(AssertUnwindSafe(|| d.query(op))).unwrap_or_default()
}
#[no_mangle]
unsafe extern "C" fn armr_sync_text(d: &Domain, h: &Host, futex: i32, out: *mut c_char, n: usize) {
    // SAFETY: native diagnostic buffer has n writable bytes.
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        write_message(out, n, &d.describe(h, futex != 0))
    }));
}
#[no_mangle]
unsafe extern "C" fn armr_sync_call(
    d: &Domain,
    h: &Host,
    op: *const c_char,
    a: u64,
    b: u64,
    c: u64,
    out: *mut u32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the caller supplies a terminated operation name.
        let name = unsafe { std::ffi::CStr::from_ptr(op) }
            .to_str()
            .unwrap_or("");
        let status = match name {
            "wait" | "wake" => d.futex(h, a, name == "wake", b as u32, c),
            _ => d.call(h, name, a, b, c),
        };
        match status {
            Ok(value) => {
                // SAFETY: optional caller-owned output slot.
                if !out.is_null() {
                    unsafe { *out = value as u32 }
                }
                0
            }
            Err(e) => e,
        }
    }))
    .unwrap_or(22)
}
