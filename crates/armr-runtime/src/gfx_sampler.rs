//! GLES sampler object ABI. Rust owns shared guest names and exact typed
//! argument extents. Actual GL owns context-local bindings, filter behavior,
//! parameter validation and deferred native object references.
use std::collections::HashSet;
use std::ffi::{c_char, c_void};
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;
const OUT_OF_MEMORY: u32 = 0x0505;
const BAD_MEMORY: u32 = u32::MAX;
const MAX_NAMES: usize = 4096;
const NAMES: [&[u8]; 14] = [
    b"glGenSamplers\0",
    b"glDeleteSamplers\0",
    b"glBindSampler\0",
    b"glIsSampler\0",
    b"glSamplerParameteri\0",
    b"glSamplerParameterf\0",
    b"glSamplerParameteriv\0",
    b"glSamplerParameterfv\0",
    b"glGetSamplerParameteriv\0",
    b"glGetSamplerParameterfv\0",
    b"glSamplerParameterIiv\0",
    b"glSamplerParameterIuiv\0",
    b"glGetSamplerParameterIiv\0",
    b"glGetSamplerParameterIuiv\0",
];
// All guest EGL contexts are in the renderer's share group by default.
// Deleting a name retires it immediately; old bindings in other contexts
// remain native GL references, never synthetic guest-owned names.
#[derive(Default)]
pub struct ArmrSamplers(HashSet<u32>);
type Driver = unsafe extern "C" fn(u32, *const u32, *mut c_void) -> u32;
type Read = unsafe extern "C" fn(*mut c_void, u64, *mut c_void, usize) -> i32;
type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> i32;

#[no_mangle]
pub extern "C" fn armr_sampler_name_v1(op: u32) -> *const c_char {
    NAMES
        .get(op as usize)
        .map_or(std::ptr::null(), |s| s.as_ptr().cast())
}
#[no_mangle]
pub extern "C" fn armr_samplers_new_v1() -> *mut ArmrSamplers {
    Box::into_raw(Box::new(ArmrSamplers::default()))
}
/// # Safety
/// Null or an exclusively owned table after all native dispatches stopped.
#[no_mangle]
pub unsafe extern "C" fn armr_samplers_drop_v1(table: *mut ArmrSamplers) {
    if !table.is_null() {
        drop(unsafe { Box::from_raw(table) });
    }
}
/// # Safety
/// Null or an exclusively borrowed table after native share-group teardown.
#[no_mangle]
pub unsafe extern "C" fn armr_samplers_forget_v1(table: *mut ArmrSamplers) {
    if let Some(t) = unsafe { table.as_mut() } {
        t.0.clear();
    }
}

pub(crate) struct Guest {
    pub(crate) ctx: *mut c_void,
    pub(crate) read: Read,
    pub(crate) write: Write,
}
impl Guest {
    fn valid(addr: u64, n: usize) -> bool {
        n == 0 || (addr != 0 && addr.checked_add((n - 1) as u64).is_some())
    }
    pub(crate) fn probe(&self, addr: u64, n: usize) -> bool {
        n == 0
            || (Self::valid(addr, n)
                && unsafe { (self.write)(self.ctx, addr, std::ptr::null(), n) } != 0)
    }
    pub(crate) fn read_words(&self, addr: u64, words: &mut [u32]) -> bool {
        let n = words.len() * 4;
        if n == 0 {
            return true;
        }
        if !Self::valid(addr, n)
            || unsafe { (self.read)(self.ctx, addr, words.as_mut_ptr().cast(), n) } == 0
        {
            return false;
        }
        for v in words {
            *v = u32::from_le(*v);
        }
        true
    }
    pub(crate) fn write_words(&self, addr: u64, words: &mut [u32]) -> bool {
        let n = words.len() * 4;
        if n == 0 {
            return true;
        }
        for v in words.iter_mut() {
            *v = v.to_le();
        }
        let ok = Self::valid(addr, n)
            && unsafe { (self.write)(self.ctx, addr, words.as_ptr().cast(), n) } != 0;
        for v in words {
            *v = u32::from_le(*v);
        }
        ok
    }
}
pub(crate) fn width(pname: u32) -> Option<usize> {
    Some(match pname {
        0x1004 => 4, // TEXTURE_BORDER_COLOR (ES3.2, EXT/OES)
        // Scalar ES3 core and common extension pnames. GL validates actual
        // extension availability and legal values, not a guessed shadow.
        0x2800 | 0x2801 | 0x2802 | 0x2803 | 0x8072 | 0x813a | 0x813b | 0x884c | 0x884d | 0x84fe
        | 0x8a48 => 1,
        _ => return None,
    })
}
pub(crate) fn count(word: u64) -> Result<usize, u32> {
    let n = word as u32 as i32;
    if n < 0 || n as usize > MAX_NAMES {
        Err(INVALID_VALUE)
    } else {
        Ok(n as usize)
    }
}
pub(crate) fn words(n: usize) -> Result<Vec<u32>, u32> {
    let mut out = Vec::new();
    out.try_reserve_exact(n).map_err(|_| OUT_OF_MEMORY)?;
    out.resize(n, 0);
    Ok(out)
}
impl ArmrSamplers {
    fn gen(&mut self, n: usize, output: u64, guest: &Guest, driver: Driver) -> u32 {
        if n == 0 {
            return 0;
        }
        if !guest.probe(output, n * 4) {
            return BAD_MEMORY;
        }
        let mut names = match words(n) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if self.0.try_reserve(n).is_err() {
            return OUT_OF_MEMORY;
        }
        let args = [n as u32, 0, 0];
        let e = unsafe { driver(0, args.as_ptr(), names.as_mut_ptr().cast()) };
        // Never erase an already-owned object if an unexpected driver
        // failure leaves partial or inconsistent names in the output.
        if e != 0
            || names
                .iter()
                .enumerate()
                .any(|(i, v)| *v == 0 || self.0.contains(v) || names[..i].contains(v))
        {
            names.retain(|v| *v != 0 && !self.0.contains(v));
            if !names.is_empty() {
                let a = [names.len() as u32, 0, 0];
                unsafe { driver(1, a.as_ptr(), names.as_mut_ptr().cast()) };
            }
            return if e != 0 { e } else { INVALID_OPERATION };
        }
        self.0.extend(names.iter().copied());
        if !guest.write_words(output, &mut names) {
            // A failed guest copy after preflight must not leak a live name.
            let e = unsafe { driver(1, args.as_ptr(), names.as_mut_ptr().cast()) };
            if e == 0 {
                for name in names {
                    self.0.remove(&name);
                }
            }
            return BAD_MEMORY;
        }
        0
    }
    fn delete(&mut self, n: usize, input: u64, guest: &Guest, driver: Driver) -> u32 {
        let mut names = match words(n) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if !guest.read_words(input, &mut names) {
            return BAD_MEMORY;
        }
        // GL ignores zero/unused deletion names. Restrict even a coincident
        // host-native name to the guest-generated namespace.
        names.retain(|v| self.0.contains(v));
        if names.is_empty() {
            return 0;
        }
        let args = [names.len() as u32, 0, 0];
        let e = unsafe { driver(1, args.as_ptr(), names.as_mut_ptr().cast()) };
        if e == 0 {
            for name in names {
                self.0.remove(&name);
            }
        }
        e
    }
}
/// # Safety
/// Live exclusively borrowed table; 3 readable GPR words and writable result.
/// Callbacks are synchronous and cannot retain any Rust scratch pointer.
#[no_mangle]
pub unsafe extern "C" fn armr_sampler_dispatch_v1(
    table: *mut ArmrSamplers,
    op: u32,
    gpr: *const u64,
    v0: u64,
    result: *mut u64,
    ctx: *mut c_void,
    driver: Option<Driver>,
    read: Option<Read>,
    write: Option<Write>,
) -> u32 {
    let (Some(table), Some(driver), Some(read), Some(write)) =
        (unsafe { table.as_mut() }, driver, read, write)
    else {
        return BAD_MEMORY;
    };
    if gpr.is_null() || result.is_null() || ctx.is_null() {
        return BAD_MEMORY;
    }
    unsafe { result.write(0) };
    let regs = unsafe { std::slice::from_raw_parts(gpr, 3) };
    let args = std::array::from_fn::<_, 3, _>(|i| regs[i] as u32);
    let guest = Guest { ctx, read, write };
    let issue = |data: *mut c_void| unsafe { driver(op, args.as_ptr(), data) };
    match op {
        0 | 1 => {
            let n = match count(regs[0]) {
                Ok(n) => n,
                Err(e) => return e,
            };
            if op == 0 {
                table.gen(n, regs[1], &guest, driver)
            } else {
                table.delete(n, regs[1], &guest, driver)
            }
        }
        2 => {
            if args[1] != 0 && !table.0.contains(&args[1]) {
                return INVALID_OPERATION;
            }
            issue(std::ptr::null_mut())
        }
        3 => {
            if !table.0.contains(&args[0]) {
                return 0;
            }
            let mut value = 0u32;
            let e = issue((&mut value as *mut u32).cast());
            if e == 0 {
                unsafe { result.write(u64::from(value != 0)) };
            }
            e
        }
        4..=13 => {
            if !table.0.contains(&args[0]) {
                return INVALID_OPERATION;
            }
            let Some(n) = width(args[1]) else {
                return INVALID_ENUM;
            };
            if op <= 5 {
                if n != 1 {
                    return INVALID_ENUM;
                }
                // AAPCS64 GLfloat is in V0/S0, not next GPR X2.
                let mut value = if op == 5 { v0 as u32 } else { args[2] };
                return issue((&mut value as *mut u32).cast());
            }
            let set = matches!(op, 6 | 7 | 10 | 11);
            let mut bits = [0u32; 4];
            if set {
                if !guest.read_words(regs[2], &mut bits[..n]) {
                    return BAD_MEMORY;
                }
            } else if !guest.probe(regs[2], n * 4) {
                return BAD_MEMORY;
            }
            // Actual typed native scratch; guest scalar copies are exactly
            // four bytes, while a legal border-color vector is 16 bytes.
            let e = match op {
                7 | 9 => {
                    let mut v = bits.map(f32::from_bits);
                    let e = issue(v.as_mut_ptr().cast());
                    bits = v.map(f32::to_bits);
                    e
                }
                11 | 13 => issue(bits.as_mut_ptr().cast()),
                _ => {
                    let mut v = bits.map(|v| v as i32);
                    let e = issue(v.as_mut_ptr().cast());
                    bits = v.map(|v| v as u32);
                    e
                }
            };
            if e != 0 || set {
                return e;
            }
            if guest.write_words(regs[2], &mut bits[..n]) {
                0
            } else {
                BAD_MEMORY
            }
        }
        _ => INVALID_ENUM,
    }
}
