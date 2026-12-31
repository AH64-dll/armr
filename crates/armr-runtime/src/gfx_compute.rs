//! GLES3.1 compute and program-resource reflection dispatch. Rust decodes
//! AArch64 scalar arguments, bounds guest strings/properties/results, and
//! marshals the actual driver's returned lengths. Native GL remains the
//! authority for resource names, formats, group limits and availability.
use std::ffi::{c_char, c_void};

const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const OUT_OF_MEMORY: u32 = 0x0505;
const BAD_MEMORY: u32 = u32::MAX;
const MAX_NAME_IN: usize = 4096;
const MAX_NAME_OUT: usize = 1 << 20;
const MAX_PROPERTIES: usize = 4096;
const MAX_RESULTS: usize = 16384;
const NAMES: [&[u8]; 10] = [
    b"glDispatchCompute\0",
    b"glDispatchComputeIndirect\0",
    b"glBindImageTexture\0",
    b"glMemoryBarrier\0",
    b"glMemoryBarrierByRegion\0",
    b"glGetProgramInterfaceiv\0",
    b"glGetProgramResourceIndex\0",
    b"glGetProgramResourceLocation\0",
    b"glGetProgramResourceName\0",
    b"glGetProgramResourceiv\0",
];

#[no_mangle]
pub extern "C" fn armr_compute_name_v1(op: u32) -> *const c_char {
    NAMES
        .get(op as usize)
        .map_or(std::ptr::null(), |n| n.as_ptr().cast())
}

#[repr(C)]
pub struct ArmrComputeCallV1 {
    args: [u64; 8],
    name: *const c_char,
    properties: *const u32,
    output: *mut c_void,
    written: *mut i32,
}

type Driver = unsafe extern "C" fn(*mut c_void, u32, *const ArmrComputeCallV1) -> u32;
type Read = unsafe extern "C" fn(*mut c_void, u64, *mut c_void, usize) -> i32;
type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> i32;

struct Guest {
    ctx: *mut c_void,
    read: Read,
    write: Write,
}
impl Guest {
    fn readable_addr(addr: u64, n: usize) -> bool {
        n == 0 || (addr != 0 && addr.checked_add((n - 1) as u64).is_some())
    }
    fn probe(&self, addr: u64, n: usize) -> bool {
        n == 0
            || (Self::readable_addr(addr, n)
                && unsafe { (self.write)(self.ctx, addr, std::ptr::null(), n) } != 0)
    }
    fn write_bytes(&self, addr: u64, bytes: &[u8]) -> bool {
        bytes.is_empty()
            || (Self::readable_addr(addr, bytes.len())
                && unsafe { (self.write)(self.ctx, addr, bytes.as_ptr().cast(), bytes.len()) } != 0)
    }
    fn write_pair(&self, output: u64, bytes: &[u8], length: u64, written: i32) -> u32 {
        // Refuse either invalid range before touching the other guest output.
        if !self.probe(output, bytes.len()) || (length != 0 && !self.probe(length, 4)) {
            return BAD_MEMORY;
        }
        if !self.write_bytes(output, bytes)
            || (length != 0 && !self.write_bytes(length, &written.to_le_bytes()))
        {
            return BAD_MEMORY;
        }
        0
    }
    fn c_name(&self, addr: u64) -> Result<Vec<u8>, u32> {
        if addr == 0 {
            return Err(BAD_MEMORY);
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(MAX_NAME_IN)
            .map_err(|_| OUT_OF_MEMORY)?;
        for i in 0..MAX_NAME_IN {
            let p = addr.checked_add(i as u64).ok_or(BAD_MEMORY)?;
            let mut byte = 0u8;
            if unsafe { (self.read)(self.ctx, p, (&mut byte as *mut u8).cast(), 1) } == 0 {
                return Err(BAD_MEMORY);
            }
            bytes.push(byte);
            if byte == 0 {
                return Ok(bytes);
            }
        }
        Err(BAD_MEMORY)
    }
    fn props(&self, addr: u64, count: usize) -> Result<Vec<u32>, u32> {
        let n = count.checked_mul(4).ok_or(OUT_OF_MEMORY)?;
        if !Self::readable_addr(addr, n) {
            return Err(BAD_MEMORY);
        }
        let mut values = zero_vec(count, 0u32)?;
        if n != 0 && unsafe { (self.read)(self.ctx, addr, values.as_mut_ptr().cast(), n) } == 0 {
            return Err(BAD_MEMORY);
        }
        for value in &mut values {
            *value = u32::from_le(*value);
        }
        Ok(values)
    }
}

fn zero_vec<T: Clone>(len: usize, value: T) -> Result<Vec<T>, u32> {
    let mut values = Vec::new();
    values.try_reserve_exact(len).map_err(|_| OUT_OF_MEMORY)?;
    values.resize(len, value);
    Ok(values)
}

fn bounded_count(word: u64, limit: usize) -> Result<usize, u32> {
    let signed = word as u32 as i32;
    if signed < 0 {
        return Err(INVALID_VALUE);
    }
    let n = signed as usize;
    if n > limit {
        return Err(OUT_OF_MEMORY);
    }
    Ok(n)
}

fn result_bytes(values: &[i32]) -> Result<Vec<u8>, u32> {
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(values.len() * 4)
        .map_err(|_| OUT_OF_MEMORY)?;
    for v in values {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    Ok(bytes)
}

fn nonempty_ptr<T>(values: &mut [T]) -> *mut T {
    if values.is_empty() {
        std::ptr::null_mut()
    } else {
        values.as_mut_ptr()
    }
}

/// # Safety
/// guest_args points to eight readable AArch64 register words. result is
/// separately writable. Driver and guest callbacks execute synchronously
/// and may not retain Rust scratch pointers or unwind across this ABI.
#[no_mangle]
pub unsafe extern "C" fn armr_compute_dispatch_v1(
    op: u32,
    guest_args: *const u64,
    result: *mut u64,
    ctx: *mut c_void,
    driver: Option<Driver>,
    read: Option<Read>,
    write: Option<Write>,
) -> u32 {
    let (Some(driver), Some(read), Some(write)) = (driver, read, write) else {
        return BAD_MEMORY;
    };
    if guest_args.is_null() || result.is_null() || ctx.is_null() {
        return BAD_MEMORY;
    }
    // Index/location have distinct spec sentinels, including on a backend
    // where the entry point is registered but not actually supported.
    unsafe {
        result.write(match op {
            6 => u64::from(u32::MAX),
            7 => u64::MAX,
            _ => 0,
        });
    }
    let regs = unsafe { std::slice::from_raw_parts(guest_args, 8) };
    let guest = Guest { ctx, read, write };
    let mut call = ArmrComputeCallV1 {
        args: [0; 8],
        name: std::ptr::null(),
        properties: std::ptr::null(),
        output: std::ptr::null_mut(),
        written: std::ptr::null_mut(),
    };
    let count = match op {
        0 => 3,
        1 => 1,
        2 => 7,
        3 | 4 => 1,
        5 => 3,
        6 | 7 => 2,
        8 => 4,
        9 => 4,
        _ => return INVALID_ENUM,
    };
    for (arg, register) in call.args.iter_mut().zip(regs.iter()).take(count) {
        *arg = u64::from(*register as u32);
    }
    if op == 1 {
        let offset = regs[0] as i64;
        // The offset names three consecutive uint32 group counts in the
        // bound driver buffer, never a guest address. Preserve its full
        // signed width and reject invalid arithmetic/alignment before GL.
        if offset < 0 || offset & 3 != 0 || offset.checked_add(12).is_none() {
            return INVALID_VALUE;
        }
        call.args[0] = regs[0];
    } // signed GLintptr has full AArch64 width
    if op == 2 {
        call.args[3] = u64::from(regs[3] as u8);
    } // GLboolean
    let issue = |call: &ArmrComputeCallV1| unsafe { driver(ctx, op, call) };
    let mut finish = || -> Result<u32, u32> {
        match op {
            0..=4 => Ok(issue(&call)),
            5 => {
                let mut value = 0i32;
                call.output = (&mut value as *mut i32).cast();
                let e = issue(&call);
                if e != 0 {
                    return Ok(e);
                }
                Ok(guest.write_pair(regs[3], &value.to_le_bytes(), 0, 0))
            }
            6 | 7 => {
                let text = guest.c_name(regs[2])?;
                call.name = text.as_ptr().cast();
                // GLuint index and GLint location are both exact 32-bit driver
                // words; location is sign-extended to the guest return word.
                let mut value = u32::MAX;
                call.output = (&mut value as *mut u32).cast();
                let e = issue(&call);
                if e == 0 {
                    unsafe {
                        result.write(if op == 6 {
                            u64::from(value)
                        } else {
                            value as i32 as i64 as u64
                        });
                    }
                }
                Ok(e)
            }
            8 => {
                let capacity = bounded_count(regs[3], MAX_NAME_OUT)?;
                let mut name = zero_vec(capacity, 0u8)?;
                let mut written = 0i32;
                call.output = nonempty_ptr(&mut name).cast();
                call.written = &mut written;
                let e = issue(&call);
                if e != 0 {
                    return Ok(e);
                }
                if written < 0
                    || (capacity == 0 && written != 0)
                    || (capacity != 0 && written as usize >= capacity)
                {
                    return Ok(INVALID_VALUE);
                }
                let bytes = if capacity == 0 {
                    &[][..]
                } else {
                    let n = written as usize;
                    if name[n] != 0 {
                        return Ok(INVALID_VALUE);
                    }
                    &name[..=n]
                };
                Ok(guest.write_pair(regs[5], bytes, regs[4], written))
            }
            9 => {
                let property_count = bounded_count(regs[3], MAX_PROPERTIES)?;
                let capacity = bounded_count(regs[5], MAX_RESULTS)?;
                let properties = guest.props(regs[4], property_count)?;
                let mut output = zero_vec(capacity, 0i32)?;
                let mut written = 0i32;
                call.args[5] = u64::from(regs[5] as u32);
                call.properties = if properties.is_empty() {
                    std::ptr::null()
                } else {
                    properties.as_ptr()
                };
                call.output = nonempty_ptr(&mut output).cast();
                call.written = &mut written;
                let e = issue(&call);
                if e != 0 {
                    return Ok(e);
                }
                if written < 0 || written as usize > capacity {
                    return Ok(INVALID_VALUE);
                }
                let bytes = result_bytes(&output[..written as usize])?;
                Ok(guest.write_pair(regs[7], &bytes, regs[6], written))
            }
            _ => Ok(INVALID_ENUM),
        }
    };
    match finish() {
        Ok(e) | Err(e) => e,
    }
}
