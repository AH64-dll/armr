//! Stage GLES shader text without collapsing separately numbered GLSL strings.
//! Exactly one CPU byte arena is borrowed by the synchronous native GL call.
use std::ffi::{c_char, c_void};
const COUNT: u32 = 1;
const STRINGS: u32 = 2;
const LENGTHS: u32 = 3;
const NULL: u32 = 4;
const LIMIT: u32 = 5;
const READ: u32 = 6;
const OOM: u32 = 7;
const DRIVER: u32 = 8;
const SCAN: u32 = 9;
const PIECES: usize = 1024;
const BYTES: usize = 16 << 20;
type Read = unsafe extern "C" fn(*mut c_void, u64, *mut c_void, usize) -> i32;
type Length = unsafe extern "C" fn(*mut c_void, u64, usize, *mut u64) -> i32;
type Submit =
    unsafe extern "C" fn(*mut c_void, u32, i32, *const *const c_char, *const i32, usize) -> i32;
fn slots<T: Clone>(n: usize, empty: T) -> Result<Vec<T>, u32> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| OOM)?;
    v.resize(n, empty);
    Ok(v)
}
struct Bridge {
    ctx: *mut c_void,
    read: Read,
    length: Length,
    submit: Submit,
}
impl Bridge {
    fn copy<T>(&self, addr: u64, out: &mut [T]) -> bool {
        let n = std::mem::size_of_val(out);
        n == 0
            || (addr != 0
                && addr.checked_add((n - 1) as u64).is_some()
                && unsafe { (self.read)(self.ctx, addr, out.as_mut_ptr().cast(), n) } != 0)
    }
    fn stage(&self, shader: u32, count: i32, pieces: u64, sizes: u64) -> Result<(), u32> {
        let n = usize::try_from(count)
            .ok()
            .filter(|v| *v <= PIECES)
            .ok_or(COUNT)?;
        if n == 0 {
            return if unsafe {
                (self.submit)(self.ctx, shader, 0, std::ptr::null(), std::ptr::null(), 0)
            } != 0
            {
                Ok(())
            } else {
                Err(DRIVER)
            };
        }
        let mut addresses = slots(n, 0u64)?;
        if !self.copy(pieces, &mut addresses) {
            return Err(STRINGS);
        }
        let mut lengths = slots(n, -1i32)?;
        if sizes != 0 && !self.copy(sizes, &mut lengths) {
            return Err(LENGTHS);
        }
        let mut total = 0usize;
        for (addr, length) in addresses.iter_mut().zip(&mut lengths) {
            *addr = u64::from_le(*addr);
            if *addr == 0 {
                return Err(NULL);
            }
            let declared = i32::from_le(*length);
            let len = if declared < 0 {
                let mut out = 0;
                if unsafe { (self.length)(self.ctx, *addr, BYTES - total + 1, &mut out) } == 0 {
                    return Err(SCAN);
                }
                usize::try_from(out).map_err(|_| LIMIT)?
            } else {
                declared as usize
            };
            if len > BYTES - total {
                return Err(LIMIT);
            }
            *length = len as i32;
            total += len;
        }
        // The extra byte for each piece is initialized to zero, including
        // zero-length pieces. Explicitly counted embedded NULs are not removed.
        let mut arena = slots(total + n, 0u8)?;
        let mut ptrs = slots(n, std::ptr::null::<c_char>())?;
        let mut offset = 0;
        for ((addr, len), p) in addresses.iter().zip(&lengths).zip(&mut ptrs) {
            let end = offset + *len as usize;
            if !self.copy(*addr, &mut arena[offset..end]) {
                return Err(READ);
            }
            *p = arena[offset..].as_ptr().cast();
            offset = end + 1;
        }
        if unsafe {
            (self.submit)(
                self.ctx,
                shader,
                count,
                ptrs.as_ptr(),
                lengths.as_ptr(),
                total,
            )
        } == 0
        {
            return Err(DRIVER);
        }
        Ok(())
    }
}
/// # Safety
/// Native callbacks and their context must remain valid for this synchronous
/// dispatch. The read callback fills exactly the requested host slice only
/// after checking guest access. The driver must copy strings before returning.
#[no_mangle]
pub unsafe extern "C" fn armr_shader_source_v1(
    shader: u32,
    count: i32,
    pieces: u64,
    sizes: u64,
    ctx: *mut c_void,
    read: Option<Read>,
    length: Option<Length>,
    submit: Option<Submit>,
) -> u32 {
    let (Some(read), Some(length), Some(submit)) = (read, length, submit) else {
        return READ;
    };
    Bridge {
        ctx,
        read,
        length,
        submit,
    }
    .stage(shader, count, pieces, sizes)
    .err()
    .unwrap_or(0)
}

type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> i32;
type Fetch = unsafe extern "C" fn(*mut c_void, i32, *mut c_char, *mut i32) -> i32;

/// Return the bytes a GLES text query actually wrote, including the terminator,
/// never padding the rest of the guest's capacity or exposing host pointers.
/// # Safety
/// Caller must keep the context and both callbacks valid for this call. The
/// driver callback accepts at most its declared buffer length, the write
/// callback performs a checked guest copy. 'available' includes the terminator.
#[no_mangle]
pub unsafe extern "C" fn armr_shader_text_v1(
    size: i32,
    available: i32,
    limit: u32,
    length_out: u64,
    text_out: u64,
    ctx: *mut c_void,
    write: Option<Write>,
    fetch: Option<Fetch>,
) -> u32 {
    let (Some(write), Some(fetch)) = (write, fetch) else {
        return READ;
    };
    if size < 0 || available < 0 || (size > 0 && text_out == 0) {
        return NULL;
    }
    let room = size.min(available.max(1));
    if room as u32 > limit {
        return LIMIT;
    }
    let mut actual = 0i32;
    if room > 0 {
        let mut storage = match slots(room as usize, 0u8) {
            Ok(v) => v,
            Err(e) => return e,
        };
        // SAFETY: storage covers exactly room bytes; actual lives through the call.
        if unsafe { fetch(ctx, room, storage.as_mut_ptr().cast(), &mut actual) } == 0 {
            return DRIVER;
        }
        if actual < 0 || actual >= room {
            return DRIVER;
        }
        let n = actual as usize;
        storage[n] = 0;
        if text_out.checked_add(n as u64).is_none()
            || unsafe { write(ctx, text_out, storage.as_ptr().cast(), n + 1) } == 0
        {
            return READ;
        }
    }
    if length_out != 0 {
        let len = actual.to_le_bytes();
        if length_out.checked_add(3).is_none()
            || unsafe { write(ctx, length_out, len.as_ptr().cast(), len.len()) } == 0
        {
            return READ;
        }
    }
    0
}

type FetchNames = unsafe extern "C" fn(*mut c_void, i32, *mut u32, *mut i32) -> i32;

/// Return only the shader names actually attached to the real, owned program.
/// This input is a capacity, not a demand to allocate guest-requested storage.
/// # Safety
/// The caller holds its GL shader-object lock. The callback supplies the live
/// driver count, writes at most room names and does not retain any pointers.
/// The writer copies into checked guest memory synchronously.
#[no_mangle]
pub unsafe extern "C" fn armr_attached_shader_names_v1(
    capacity: i32,
    attached: i32,
    count_out: u64,
    names_out: u64,
    ctx: *mut c_void,
    write: Option<Write>,
    fetch: Option<FetchNames>,
) -> u32 {
    let (Some(write), Some(fetch)) = (write, fetch) else {
        return READ;
    };
    if capacity < 0 || attached < 0 {
        return COUNT;
    }
    let room = capacity.min(attached) as usize;
    if room > 4096 {
        return LIMIT;
    }
    let mut actual = 0;
    if room != 0 {
        if names_out == 0 {
            return NULL;
        }
        // Every current GLES stage fits inline; retain a bounded general path
        // without guessing how many attachment stages a later driver supports.
        let mut small = [0u32; 8];
        let mut extra;
        let names = if room <= small.len() {
            &mut small[..room]
        } else {
            extra = match slots(room, 0u32) {
                Ok(x) => x,
                Err(e) => return e,
            };
            &mut extra[..]
        };
        if unsafe { fetch(ctx, room as i32, names.as_mut_ptr(), &mut actual) } == 0
            || actual < 0
            || actual as usize > room
        {
            return DRIVER;
        }
        let len = actual as usize * std::mem::size_of::<u32>();
        if len != 0
            && (names_out.checked_add(len as u64 - 1).is_none()
                || unsafe { write(ctx, names_out, names.as_ptr().cast(), len) } == 0)
        {
            return READ;
        }
    }
    if count_out != 0 {
        let bytes = actual.to_le_bytes();
        if count_out.checked_add(3).is_none()
            || unsafe { write(ctx, count_out, bytes.as_ptr().cast(), 4) } == 0
        {
            return READ;
        }
    }
    0
}
