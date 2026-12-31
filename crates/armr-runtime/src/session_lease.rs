//! One process-owned lease per native game host. These are host functions,
//! never registered as Android imports or made callable by the guest.
use armr_platform::game_lease::GameLease;
use std::{path::Path, sync::Mutex};
static SESSION: Mutex<Option<GameLease>> = Mutex::new(None);

/// # Safety
/// Both inputs are borrowed readable UTF-8 paths of exactly the supplied
/// lengths for this call. No pointer or string is retained.
#[no_mangle]
pub unsafe extern "C" fn armr_game_session_begin(
    payload: *const u8,
    pn: usize,
    data: *const u8,
    dn: usize,
) -> i32 {
    if payload.is_null() || data.is_null() || pn == 0 || dn == 0 || pn > 131072 || dn > 131072 {
        return -1;
    }
    // SAFETY: callers own readable ranges for this call; no mutation or alias escapes.
    let (p, d) = unsafe {
        (
            std::slice::from_raw_parts(payload, pn),
            std::slice::from_raw_parts(data, dn),
        )
    };
    let (Ok(p), Ok(d)) = (std::str::from_utf8(p), std::str::from_utf8(d)) else {
        return -1;
    };
    let Ok(mut lease) = SESSION.lock() else {
        return -1;
    };
    if lease.is_some() {
        return -1;
    };
    match GameLease::acquire(Path::new(p), Path::new(d)) {
        Ok(value) => {
            *lease = Some(value);
            0
        }
        Err(error) => {
            eprintln!("Cannot reserve game files: {error}");
            -1
        }
    }
}
#[no_mangle]
pub extern "C" fn armr_game_session_end() {
    if let Ok(mut lease) = SESSION.lock() {
        lease.take();
    }
}
