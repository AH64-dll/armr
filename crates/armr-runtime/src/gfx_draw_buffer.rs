//! Indexed draw-buffer state and typed framebuffer clears. The real driver
//! owns context-local GL state. Rust decodes exact AAPCS64 words and reads
//! only the defined number of guest values, preserving ordinary GL errors.
use std::ffi::{c_char, c_void};
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const BAD_MEMORY: u32 = u32::MAX;
const COLOR: u32 = 0x1800;
const DEPTH: u32 = 0x1801;
const STENCIL: u32 = 0x1802;
const DEPTH_STENCIL: u32 = 0x84f9;
const BLEND: u32 = 0x0be2;

const NAMES: [&[u8]; 14] = [
    b"glColorMaski\0",
    b"glEnablei\0",
    b"glDisablei\0",
    b"glIsEnabledi\0",
    b"glBlendEquationi\0",
    b"glBlendEquationSeparatei\0",
    b"glBlendFunci\0",
    b"glBlendFuncSeparatei\0",
    b"glClearBufferfv\0",
    b"glClearBufferiv\0",
    b"glClearBufferuiv\0",
    b"glClearBufferfi\0",
    b"glDrawBuffers\0",
    b"glReadBuffer\0",
];

type Read = unsafe extern "C" fn(*mut c_void, u64, *mut c_void, usize) -> i32;
// Actual typed synchronous native GL invocation; no guest addresses here.
type Driver = unsafe extern "C" fn(u32, *const u32, *const u32, *mut u32) -> u32;
#[no_mangle]
pub extern "C" fn armr_draw_buffer_name_v1(op: u32) -> *const c_char {
    NAMES
        .get(op as usize)
        .map_or(std::ptr::null(), |s| s.as_ptr().cast())
}
/// Exact minimum GL core minor for the current ES3 context.
#[no_mangle]
pub extern "C" fn armr_draw_buffer_minor_v1(op: u32) -> u32 {
    match op {
        0..=7 => 2,
        8..=13 => 0,
        _ => u32::MAX,
    }
}

/// # Safety
/// Native caller lends five raw guest GP registers, low V0 bits, output
/// storage and active context callback for one operation. Only the read
/// callback receives guest addresses; all driver pointers reference local
/// fixed-size typed staging. Invalid GL arguments are not dereferenced.
#[no_mangle]
pub unsafe extern "C" fn armr_draw_buffer_dispatch_v1(
    op: u32,
    gp: *const u64,
    v0: u64,
    max_draw_buffers: u32,
    out: *mut u64,
    ctx: *mut c_void,
    read: Read,
    driver: Driver,
) -> u32 {
    if gp.is_null() || out.is_null() {
        return BAD_MEMORY;
    }
    // SAFETY: fixed host register and output references are caller-owned.
    let regs = unsafe { &*(gp as *const [u64; 5]) };
    unsafe {
        *out = 0;
    }
    // Distinct word truncation for GLenum, GLuint, GLint and GLboolean.
    let mut args = regs.map(|v| v as u32);
    let mut values = [0u32; 64];
    match op {
        0 => {
            if args[0] >= max_draw_buffers {
                return INVALID_VALUE;
            }
            for a in &mut args[1..] {
                *a = u32::from(*a as u8 != 0);
            }
        }
        1..=3 => {
            if args[0] != BLEND {
                return INVALID_ENUM;
            }
            if args[1] >= max_draw_buffers {
                return INVALID_VALUE;
            }
        }
        4..=7 => {
            if args[0] >= max_draw_buffers {
                return INVALID_VALUE;
            }
            // Driver is authoritative for profile-supported blend factors
            // and equations; the index has already been bounded.
        }
        8..=11 => {
            let buffer = args[0];
            let index = args[1] as i32;
            let count = match (op, buffer) {
                (8..=10, COLOR) => 4,
                (8, DEPTH) | (9, STENCIL) => 1,
                (11, DEPTH_STENCIL) => 0,
                _ => return INVALID_ENUM,
            };
            if index < 0
                || (buffer == COLOR && index as u32 >= max_draw_buffers)
                || (buffer != COLOR && index != 0)
            {
                return INVALID_VALUE;
            }
            if count > 0 {
                let bytes = count * 4;
                let address = regs[2];
                if address == 0
                    || address.checked_add((bytes - 1) as u64).is_none()
                    || unsafe { read(ctx, address, values.as_mut_ptr().cast(), bytes) } == 0
                {
                    return BAD_MEMORY;
                }
                for value in &mut values[..count] {
                    *value = u32::from_le(*value);
                }
            } else {
                // glClearBufferfi's float is in S0, while its GLint stencil
                // is the third GP argument (x2), not the fourth.
                values[0] = v0 as u32;
                values[1] = args[2];
            }
        }
        12 => {
            let count = args[0] as i32;
            if count < 0 || count as u32 > max_draw_buffers || count as usize > values.len() {
                return INVALID_VALUE;
            }
            if count > 0 {
                let n = count as usize;
                let bytes = n * 4;
                let address = regs[1];
                if address == 0
                    || address.checked_add((bytes - 1) as u64).is_none()
                    || unsafe { read(ctx, address, values.as_mut_ptr().cast(), bytes) } == 0
                {
                    return BAD_MEMORY;
                }
                for value in &mut values[..n] {
                    *value = u32::from_le(*value);
                }
            }
        }
        13 => {} // glReadBuffer: actual driver validates source and current FBO
        _ => return INVALID_ENUM,
    }
    let mut result = 0;
    // SAFETY: all pointer arguments are host fixed staging arrays.
    let status = unsafe { driver(op, args.as_ptr(), values.as_ptr(), &mut result) };
    if status == 0 && op == 3 {
        unsafe {
            *out = u64::from(result != 0);
        }
    }
    status
}
