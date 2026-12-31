//! Shared GL fence identities. Native driver handles never reach guest
//! registers; monotonic tokens cannot resurrect a retired native address.
use std::{
    collections::{HashMap, HashSet},
    ffi::{c_char, c_void},
};
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;
const OUT_OF_MEMORY: u32 = 0x0505;
const BAD_MEMORY: u32 = u32::MAX;
const WAIT_FAILED: u64 = 0x911d;
const MAX_LIVE: usize = 65536;
const FIRST: u64 = 0x5359_0000_0000_0001;
const LIMIT: u64 = 0x535a_0000_0000_0000;
const NAMES: [&[u8]; 6] = [
    b"glFenceSync\0",
    b"glClientWaitSync\0",
    b"glWaitSync\0",
    b"glDeleteSync\0",
    b"glIsSync\0",
    b"glGetSynciv\0",
];
pub struct ArmrSyncs {
    next: u64,
    live: HashMap<u64, u64>,
    native: HashSet<u64>,
}
impl Default for ArmrSyncs {
    fn default() -> Self {
        Self {
            next: FIRST,
            live: HashMap::new(),
            native: HashSet::new(),
        }
    }
}
type Driver =
    unsafe extern "C" fn(*mut c_void, u32, u64, *const u64, *mut u64, *mut i32, *mut i32) -> u32;
type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> i32;
#[no_mangle]
pub extern "C" fn armr_sync_name_v1(op: u32) -> *const c_char {
    NAMES
        .get(op as usize)
        .map_or(std::ptr::null(), |s| s.as_ptr().cast())
}
#[no_mangle]
pub extern "C" fn armr_syncs_new_v1() -> *mut ArmrSyncs {
    Box::into_raw(Box::new(ArmrSyncs::default()))
}
/// # Safety
/// Null or sole owner after native dispatches cease.
#[no_mangle]
pub unsafe extern "C" fn armr_syncs_drop_v1(t: *mut ArmrSyncs) {
    if !t.is_null() {
        drop(unsafe { Box::from_raw(t) });
    }
}
struct Host {
    ctx: *mut c_void,
    driver: Driver,
    write: Write,
}
impl Host {
    fn call(
        &self,
        op: u32,
        native: u64,
        a: &[u64; 5],
        result: &mut u64,
        length: &mut i32,
        value: &mut i32,
    ) -> u32 {
        unsafe { (self.driver)(self.ctx, op, native, a.as_ptr(), result, length, value) }
    }
    fn probe(&self, addr: u64) -> bool {
        addr != 0
            && addr.checked_add(3).is_some()
            && unsafe { (self.write)(self.ctx, addr, std::ptr::null(), 4) } != 0
    }
    fn publish(&self, addr: u64, value: i32) -> bool {
        let bytes = value.to_le_bytes();
        (unsafe { (self.write)(self.ctx, addr, bytes.as_ptr().cast(), bytes.len()) }) != 0
    }
}
/// # Safety
/// Exclusive synchronized table, five readable registers, writable result,
/// actual current shared driver context and synchronous callbacks. Driver
/// receives only a previously validated private native identity.
#[no_mangle]
pub unsafe extern "C" fn armr_sync_dispatch_v1(
    t: *mut ArmrSyncs,
    op: u32,
    regs: *const [u64; 5],
    result: *mut u64,
    ctx: *mut c_void,
    driver: Driver,
    write: Write,
) -> u32 {
    let Some(t) = (unsafe { t.as_mut() }) else {
        return BAD_MEMORY;
    };
    if regs.is_null() || result.is_null() || ctx.is_null() {
        return BAD_MEMORY;
    }
    let mut a = unsafe { *regs };
    let host = Host { ctx, driver, write };
    unsafe {
        result.write(if op == 1 { WAIT_FAILED } else { 0 });
    }
    let mut raw = 0;
    let mut length = 0;
    let mut value = 0;
    if op == 0 {
        a[0] = u64::from(a[0] as u32);
        a[1] = u64::from(a[1] as u32);
        a[2..].fill(0);
        if t.next >= LIMIT
            || t.live.len() >= MAX_LIVE
            || t.live.try_reserve(1).is_err()
            || t.native.try_reserve(1).is_err()
        {
            return OUT_OF_MEMORY;
        }
        let e = host.call(op, 0, &a, &mut raw, &mut length, &mut value);
        if e != 0 || raw == 0 {
            return if e != 0 { e } else { OUT_OF_MEMORY };
        }
        if !t.native.insert(raw) {
            return INVALID_OPERATION;
        }
        let token = t.next;
        t.next += 1;
        t.live.insert(token, raw);
        unsafe {
            result.write(token);
        }
        return 0;
    }
    if op > 5 {
        return INVALID_ENUM;
    }
    let token = a[0];
    let Some(&native) = t.live.get(&token) else {
        // IsSync tests names without an error; zero deletion is a no-op.
        return if op == 4 || (op == 3 && token == 0) {
            0
        } else {
            INVALID_VALUE
        };
    };
    // The driver never consumes the guest token itself.
    a[0] = 0;
    a[1] = u64::from(a[1] as u32);
    let (length_out, values_out) = (a[3], a[4]);
    a[3..].fill(0);
    if op == 5 {
        let count = a[2] as u32 as i32;
        if count < 0 {
            return INVALID_VALUE;
        }
        if !matches!(a[1], 0x9112..=0x9115) {
            return INVALID_ENUM;
        }
        // Each allowed pname returns exactly one integer. Preserve the
        // actual empty-buffer query and optional length output semantics.
        let capacity = i32::from(count > 0);
        if (length_out != 0 && !host.probe(length_out)) || (capacity > 0 && !host.probe(values_out))
        {
            return BAD_MEMORY;
        }
        a[2] = capacity as u64;
        let e = host.call(op, native, &a, &mut raw, &mut length, &mut value);
        if e != 0 {
            return e;
        }
        // Some real drivers (Mesa) report the available scalar length
        // even with capacity zero. Preserve that reported length, but
        // never publish a value unless the caller provided capacity.
        if !(0..=1).contains(&length) {
            return INVALID_OPERATION;
        }
        if (length_out != 0 && !host.publish(length_out, length))
            || (capacity != 0 && length == 1 && !host.publish(values_out, value))
        {
            return BAD_MEMORY;
        }
        return 0;
    }
    let e = host.call(op, native, &a, &mut raw, &mut length, &mut value);
    if e != 0 {
        return e;
    }
    if op == 3 {
        t.live.remove(&token);
        t.native.remove(&native);
    }
    if op == 1 || op == 4 {
        unsafe {
            result.write(raw);
        }
    }
    0
}
/// # Safety
/// Exclusive synchronized table and actual current driver context after
/// guest workers finish. Driver must not retain any supplied pointers.
#[no_mangle]
pub unsafe extern "C" fn armr_sync_shutdown_v1(
    t: *mut ArmrSyncs,
    ctx: *mut c_void,
    driver: Driver,
) -> u32 {
    let Some(t) = (unsafe { t.as_mut() }) else {
        return BAD_MEMORY;
    };
    if ctx.is_null() {
        return BAD_MEMORY;
    }
    while let Some((&token, &native)) = t.live.iter().next() {
        let a = [0u64; 5];
        let mut raw = 0;
        let mut length = 0;
        let mut value = 0;
        let e = unsafe {
            driver(
                ctx,
                3,
                native,
                a.as_ptr(),
                &mut raw,
                &mut length,
                &mut value,
            )
        };
        if e != 0 {
            return e;
        }
        t.live.remove(&token);
        t.native.remove(&native);
    }
    0
}
