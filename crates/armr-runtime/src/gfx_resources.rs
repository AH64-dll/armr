//! Framebuffer-layer/multisample and buffer/VAO query API glue. Rust owns
//! low register words and exact guest scalar outputs; actual driver
//! version, name, target and storage constraints remain native GLES.
use std::ffi::{c_char, c_void};
const INVALID_ENUM: u32 = 0x0500;
const BAD_MEMORY: u32 = u32::MAX;
const NAMES: [&[u8]; 5] = [
    b"glFramebufferTextureLayer\0",
    b"glRenderbufferStorageMultisample\0",
    b"glIsVertexArray\0",
    b"glGetBufferParameteriv\0",
    b"glGetBufferParameteri64v\0",
];
#[no_mangle]
pub extern "C" fn armr_resource_name_v1(op: u32) -> *const c_char {
    NAMES
        .get(op as usize)
        .map_or(std::ptr::null(), |s| s.as_ptr().cast())
}
type Driver = unsafe extern "C" fn(*mut c_void, u32, *const u32, *mut c_void) -> u32;
type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> i32;
/// # Safety
/// guest_args points to five readable u64 register words. Result and
/// synchronous callback/context remain valid until return; driver
/// does not retain the argument or temporary output pointers.
#[no_mangle]
pub unsafe extern "C" fn armr_resource_dispatch_v1(
    op: u32,
    guest_args: *const u64,
    result: *mut u64,
    ctx: *mut c_void,
    driver: Option<Driver>,
    write: Option<Write>,
) -> u32 {
    let (Some(driver), Some(write)) = (driver, write) else {
        return BAD_MEMORY;
    };
    if op >= NAMES.len() as u32 {
        return INVALID_ENUM;
    }
    if guest_args.is_null() || result.is_null() || ctx.is_null() {
        return BAD_MEMORY;
    }
    let regs = unsafe { std::slice::from_raw_parts(guest_args, 5) };
    let args = std::array::from_fn::<_, 5, _>(|i| regs[i] as u32);
    unsafe {
        result.write(0);
    }
    let call = |out: *mut c_void| unsafe { driver(ctx, op, args.as_ptr(), out) };
    let copy = |bytes: &[u8]| {
        let addr = regs[2];
        if addr == 0 || addr.checked_add((bytes.len() - 1) as u64).is_none() {
            return BAD_MEMORY;
        }
        if unsafe { write(ctx, addr, bytes.as_ptr().cast(), bytes.len()) } == 0 {
            BAD_MEMORY
        } else {
            0
        }
    };
    match op {
        0 | 1 => call(std::ptr::null_mut()),
        2 => {
            let mut v = 0u32;
            let e = call((&mut v as *mut u32).cast());
            if e == 0 {
                unsafe {
                    result.write(u64::from(v != 0));
                }
            }
            e
        }
        3 | 4 => {
            // Every standard supported buffer parameter is one scalar.
            // Unknown extension selectors must not write into a guessed
            // scalar scratch value.
            if !matches!(
                args[1],
                0x8764 | 0x8765 | 0x88bb | 0x88bc | 0x911f | 0x9120 | 0x9121 | 0x821f | 0x8220
            ) {
                return INVALID_ENUM;
            }
            if op == 3 {
                let mut value = 0i32;
                let e = call((&mut value as *mut i32).cast());
                if e != 0 {
                    e
                } else {
                    copy(&value.to_le_bytes())
                }
            } else {
                let mut value = 0i64;
                let e = call((&mut value as *mut i64).cast());
                if e != 0 {
                    e
                } else {
                    copy(&value.to_le_bytes())
                }
            }
        }
        _ => INVALID_ENUM,
    }
}
