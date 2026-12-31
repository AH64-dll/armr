//! Shared texture object names and exact GLenum-dependent parameter extents.
//! The native GL driver is the authority for realization, filters and
//! completeness. Guest names never authorize private host texture names.
use super::gfx_sampler::{count, words, Guest};
use std::{
    collections::HashSet,
    ffi::{c_char, c_void},
};
const INVALID_ENUM: u32 = 0x0500;
const INVALID_OPERATION: u32 = 0x0502;
const OUT_OF_MEMORY: u32 = 0x0505;
const BAD_MEMORY: u32 = u32::MAX;
const MAX_TOTAL: usize = 65_536;
const NAMES: [&[u8]; 14] = [
    b"glGenTextures\0",
    b"glDeleteTextures\0",
    b"glBindTexture\0",
    b"glIsTexture\0",
    b"glTexParameteri\0",
    b"glTexParameterf\0",
    b"glTexParameteriv\0",
    b"glTexParameterfv\0",
    b"glGetTexParameteriv\0",
    b"glGetTexParameterfv\0",
    b"glTexParameterIiv\0",
    b"glTexParameterIuiv\0",
    b"glGetTexParameterIiv\0",
    b"glGetTexParameterIuiv\0",
];
#[derive(Default)]
pub struct ArmrTextures(HashSet<u32>);
type Driver = unsafe extern "C" fn(*mut c_void, u32, *const u32, *mut c_void) -> u32;
type Read = unsafe extern "C" fn(*mut c_void, u64, *mut c_void, usize) -> i32;
type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> i32;
#[no_mangle]
pub extern "C" fn armr_texture_name_v1(op: u32) -> *const c_char {
    NAMES
        .get(op as usize)
        .map_or(std::ptr::null(), |s| s.as_ptr().cast())
}
#[no_mangle]
pub extern "C" fn armr_textures_new_v1() -> *mut ArmrTextures {
    Box::into_raw(Box::new(ArmrTextures::default()))
}
/// # Safety
/// Sole live owner after native dispatches cease, or null.
#[no_mangle]
pub unsafe extern "C" fn armr_textures_drop_v1(t: *mut ArmrTextures) {
    if !t.is_null() {
        drop(unsafe { Box::from_raw(t) });
    }
}
/// # Safety
/// Native owns synchronized shared table; null refused.
#[no_mangle]
pub unsafe extern "C" fn armr_texture_has_v1(t: *const ArmrTextures, name: u32) -> i32 {
    i32::from(unsafe { t.as_ref() }.is_some_and(|s| s.0.contains(&name)))
}
/// # Safety
/// Live synchronized table.
#[no_mangle]
pub unsafe extern "C" fn armr_texture_count_v1(t: *const ArmrTextures) -> usize {
    unsafe { t.as_ref() }.map_or(0, |s| s.0.len())
}
/// # Safety
/// Native-owned writable array of capacity elements; synchronized table.
#[no_mangle]
pub unsafe extern "C" fn armr_texture_copy_v1(
    t: *const ArmrTextures,
    out: *mut u32,
    capacity: usize,
) -> usize {
    let Some(t) = (unsafe { t.as_ref() }) else {
        return 0;
    };
    if out.is_null() {
        return 0;
    }
    let n = capacity.min(t.0.len());
    for (i, &name) in t.0.iter().take(n).enumerate() {
        unsafe { out.add(i).write(name) };
    }
    n
}
/// # Safety
/// After actual native texture deletion or share-group teardown.
#[no_mangle]
pub unsafe extern "C" fn armr_texture_forget_v1(t: *mut ArmrTextures) {
    if let Some(t) = unsafe { t.as_mut() } {
        t.0.clear();
    }
}
fn parameter_width(pname: u32) -> Option<usize> {
    match pname {
        // A driver query for any of these can write four values.
        0x1004 | 0x8b9d | 0x8e46 => Some(4), // border/OES crop/swizzle RGBA
        // Additional texture-specific scalar core and recognized extension
        // pnames. The actual driver validates target/profile and values.
        0x813c
        | 0x813d
        | 0x8e42..=0x8e45
        | 0x912f
        | 0x82df
        | 0x90ea
        | 0x8d68
        | 0x9106
        | 0x9107
        | 0x8501
        | 0x8066
        | 0x8067
        | 0x8191 => Some(1),
        _ => super::gfx_sampler::width(pname),
    }
}
struct Host {
    ctx: *mut c_void,
    driver: Driver,
    guest: Guest,
}
impl Host {
    fn call(&self, op: u32, args: &[u32; 3], data: *mut c_void) -> u32 {
        unsafe { (self.driver)(self.ctx, op, args.as_ptr(), data) }
    }
}
impl ArmrTextures {
    fn gen(&mut self, n: usize, output: u64, host: &Host) -> u32 {
        if n == 0 {
            return 0;
        }
        if !host.guest.probe(output, n * 4) {
            return BAD_MEMORY;
        }
        if self.0.len().checked_add(n).is_none_or(|n| n > MAX_TOTAL)
            || self.0.try_reserve(n).is_err()
        {
            return OUT_OF_MEMORY;
        }
        let mut uniq = HashSet::new();
        if uniq.try_reserve(n).is_err() {
            return OUT_OF_MEMORY;
        }
        let mut names = match words(n) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let args = [n as u32, 0, 0];
        let error = host.call(0, &args, names.as_mut_ptr().cast());
        let valid = error == 0
            && names
                .iter()
                .all(|x| *x != 0 && !self.0.contains(x) && uniq.insert(*x));
        if !valid {
            // A surprising driver result never deletes an already-owned
            // name. Retire only distinct newly returned native names.
            uniq.clear();
            names.retain(|x| *x != 0 && !self.0.contains(x) && uniq.insert(*x));
            if !names.is_empty() {
                let _ = host.call(1, &[names.len() as u32, 0, 0], names.as_mut_ptr().cast());
            }
            return if error != 0 { error } else { INVALID_OPERATION };
        }
        self.0.extend(names.iter().copied());
        if !host.guest.write_words(output, &mut names) {
            if host.call(1, &args, names.as_mut_ptr().cast()) == 0 {
                for name in names {
                    self.0.remove(&name);
                }
            }
            return BAD_MEMORY;
        }
        0
    }
    fn delete(&mut self, n: usize, input: u64, host: &Host) -> u32 {
        if n == 0 {
            return 0;
        }
        let mut names = match words(n) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if !host.guest.read_words(input, &mut names) {
            return BAD_MEMORY;
        }
        let mut uniq = HashSet::new();
        if uniq.try_reserve(n).is_err() {
            return OUT_OF_MEMORY;
        }
        names.retain(|x| self.0.contains(x) && uniq.insert(*x));
        if names.is_empty() {
            return 0;
        }
        let error = host.call(1, &[names.len() as u32, 0, 0], names.as_mut_ptr().cast());
        if error == 0 {
            for name in names {
                self.0.remove(&name);
            }
        }
        error
    }
}
/// # Safety
/// Serialized live texture table, three readable u64 register words, writable
/// result, synchronous driver and memory callbacks that retain no scratch.
#[no_mangle]
pub unsafe extern "C" fn armr_texture_dispatch_v1(
    table: *mut ArmrTextures,
    op: u32,
    gpr: *const u64,
    v0: u64,
    result: *mut u64,
    ctx: *mut c_void,
    driver: Driver,
    read: Read,
    write: Write,
) -> u32 {
    let Some(table) = (unsafe { table.as_mut() }) else {
        return BAD_MEMORY;
    };
    if gpr.is_null() || result.is_null() || ctx.is_null() {
        return BAD_MEMORY;
    }
    let regs = unsafe { std::slice::from_raw_parts(gpr, 3) };
    let args = std::array::from_fn::<_, 3, _>(|i| regs[i] as u32);
    unsafe {
        result.write(0);
    }
    let host = Host {
        ctx,
        driver,
        guest: Guest { ctx, read, write },
    };
    match op {
        0 | 1 => {
            let n = match count(regs[0]) {
                Ok(n) => n,
                Err(e) => return e,
            };
            if op == 0 {
                table.gen(n, regs[1], &host)
            } else {
                table.delete(n, regs[1], &host)
            }
        }
        2 => {
            if args[1] != 0 && !table.0.contains(&args[1]) {
                return INVALID_OPERATION;
            }
            host.call(op, &args, std::ptr::null_mut())
        }
        3 => {
            if !table.0.contains(&args[0]) {
                return 0;
            }
            let mut value = 0u32;
            let error = host.call(op, &args, (&mut value as *mut u32).cast());
            if error == 0 {
                unsafe {
                    result.write(u64::from(value != 0));
                }
            }
            error
        }
        4..=13 => {
            let Some(n) = parameter_width(args[1]) else {
                return INVALID_ENUM;
            };
            let mut scratch = [0u32; 4];
            if op <= 5 {
                if n != 1 {
                    return INVALID_ENUM;
                }
                scratch[0] = if op == 5 { v0 as u32 } else { args[2] };
            } else if matches!(op, 6 | 7 | 10 | 11) {
                if !host.guest.read_words(regs[2], &mut scratch[..n]) {
                    return BAD_MEMORY;
                }
            } else if !host.guest.probe(regs[2], n * 4) {
                return BAD_MEMORY;
            }
            let error = host.call(op, &args, scratch.as_mut_ptr().cast());
            if error == 0
                && matches!(op, 8 | 9 | 12 | 13)
                && !host.guest.write_words(regs[2], &mut scratch[..n])
            {
                return BAD_MEMORY;
            }
            error
        }
        _ => INVALID_ENUM,
    }
}
