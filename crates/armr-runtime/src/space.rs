//! Native address-space boundary. The ELF set is still owned by the host.
//! The heap wins for all addresses in its reservation, even on access errors.
use super::*;
use crate::heap::{Heap, WritePolicy};
#[repr(C)]
pub(super) struct Space {
    heap: *const Heap,
    context: *mut c_void,
    module: unsafe extern "C" fn(*mut c_void, u32, u64, *mut u8, usize) -> i32,
    transfer_limit: usize,
    string_limit: usize,
}
impl Space {
    /// The native address-space owner keeps its optional heap alive for the
    /// duration of this synchronized JNI call.
    pub(super) fn guest_heap(&self) -> Option<&Heap> {
        // SAFETY: creation borrows the heap from the live native owner.
        unsafe { self.heap.as_ref() }
    }

    fn access(&self, op: u32, a: u64, p: *mut u8, n: usize) -> bool {
        if n > isize::MAX as usize
            || (op < 2 && n != 0 && p.is_null())
            || a.checked_add(n as u64).is_none()
        {
            return false;
        }
        // SAFETY: only called with live native storage for n bytes (writable
        // for reads), or null for a permission query. ELF borrows it synchronously.
        unsafe {
            if let Some(h) = self.heap.as_ref().filter(|h| h.contains(a)) {
                if n > h.size {
                    return false;
                }
                match op {
                    0 => {
                        h.load(
                            a,
                            if n == 0 {
                                &mut []
                            } else {
                                std::slice::from_raw_parts_mut(p, n)
                            },
                            None,
                            true,
                            None,
                        ) != 0
                    }
                    1 => {
                        h.store(
                            a,
                            if n == 0 {
                                &[]
                            } else {
                                std::slice::from_raw_parts(p, n)
                            },
                            None,
                            WritePolicy::AddressSpace,
                            None,
                            None,
                        ) != 0
                    }
                    2 => {
                        let s = h.read();
                        s.span(a, n).is_some_and(|r| s.access(&r, true))
                    }
                    _ => false,
                }
            } else {
                op <= 2 && (self.module)(self.context, op, a, p, n) != 0
            }
        }
    }
    fn read(&self, a: u64, buf: &mut [u8]) -> bool {
        self.access(0, a, buf.as_mut_ptr(), buf.len())
    }
    fn length(&self, a: u64, n: u64, strict_start: bool) -> Result<u64, String> {
        let mut buf = [0; 4096];
        let mut done = 0;
        while done < n.min(64 << 20) && a != 0 {
            let Some(at) = a.checked_add(done) else { break };
            let mut len = (4096 - (at as usize & 4095)).min((n - done) as usize);
            while !self.read(at, &mut buf[..len]) {
                if len == 1 {
                    if strict_start && done == 0 {
                        return Err("guest bounded string touches an invalid range".into());
                    }
                    return Ok(done);
                }
                len /= 2;
            }
            if let Some(i) = buf[..len].iter().position(|&b| b == 0) {
                return Ok(done + i as u64);
            }
            done += len as u64;
        }
        Ok(done)
    }
    fn call(&self, op: u32, a: u64, b: u64, n: u64) -> Result<u64, String> {
        if op <= 3 && n > self.transfer_limit as u64 {
            return Err("guest memory operation exceeds its transfer bound".into());
        }
        let invalid = "guest memory operation touches an invalid range";
        match op {
            0 | 1 => {
                if n == 0 {
                    return Ok(0);
                }
                // Snapshot before writing for memmove overlap. A missing compatibility
                // service may provide no backing data, in which case copy zeros.
                let mut buf = Vec::new();
                buf.try_reserve_exact(n as usize)
                    .map_err(|_| "guest memory buffer allocation failed")?;
                buf.resize(n as usize, if op == 1 { b as u8 } else { 0 });
                if op == 0 && b != 0 && !self.read(b, &mut buf) {
                    buf.fill(0)
                }
                if !self.access(1, a, buf.as_mut_ptr(), buf.len()) {
                    return Err(invalid.into());
                }
                Ok(0)
            }
            2 | 3 => {
                let (mut x, mut y) = ([0; 4096], [0; 4096]);
                for off in (0..n).step_by(4096) {
                    let at = a.checked_add(off).ok_or(invalid)?;
                    let len = (n - off).min(4096) as usize;
                    if !self.read(at, &mut x[..len]) {
                        return Err(invalid.into());
                    }
                    if op == 3 {
                        if let Some(i) = x[..len].iter().position(|&v| v == b as u8) {
                            return Ok(at + i as u64);
                        }
                    } else {
                        if !self.read(b.checked_add(off).ok_or(invalid)?, &mut y[..len]) {
                            return Err(invalid.into());
                        }
                        if x[..len] != y[..len] {
                            return Ok(if x[..len] < y[..len] { 0 } else { 2 });
                        }
                    }
                }
                Ok(u64::from(op == 2))
            }
            4 if a != 0 && self.string_limit != 0 => self.length(a, 64 << 20, false),
            5 => self.length(a, n, true),
            6 | 7 => {
                let limit = self.string_limit as u64;
                let bound = if op == 6 { limit } else { n };
                if bound > limit {
                    return Err("guest bounded string compare exceeds its limit".into());
                }
                for i in 0..bound {
                    let (mut x, mut y) = ([0], [0]);
                    if !self.read(a.checked_add(i).ok_or(invalid)?, &mut x)
                        || !self.read(b.checked_add(i).ok_or(invalid)?, &mut y)
                    {
                        return Err(invalid.into());
                    }
                    // Native comparison results are biased by one to use the unsigned ABI.
                    if x != y {
                        return Ok(if x < y { 0 } else { 2 });
                    }
                    if x[0] == 0 {
                        return Ok(1);
                    }
                }
                if op == 6 {
                    return Err("guest string compare exceeds its length bound".into());
                }
                Ok(1)
            }
            _ => Err("invalid guest address-space request".into()),
        }
    }
}
#[no_mangle]
unsafe extern "C" fn armr_space_access(
    s: *const Space,
    op: u32,
    a: u64,
    p: *mut u8,
    n: usize,
) -> i32 {
    // SAFETY: native caller lends the space and transfer buffer for this call.
    catch_unwind(AssertUnwindSafe(|| unsafe {
        (*s).access(op, a, p, n) as i32
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_space_call(
    s: *const Space,
    op: u32,
    a: u64,
    b: u64,
    n: u64,
    out: *mut u64,
    error: *mut c_char,
    cap: usize,
) -> i32 {
    // SAFETY: the native owner provides distinct result and error buffers.
    unsafe {
        guarded(error, cap, || {
            *out = (*s).call(op, a, b, n)?;
            Ok(())
        })
    }
}

impl crate::jni::arrays::Memory for Space {
    fn read(&self, address: u64, out: &mut [u8]) -> bool {
        self.read(address, out)
    }
    fn write(&self, address: u64, bytes: &[u8]) -> bool {
        self.access(1, address, bytes.as_ptr().cast_mut(), bytes.len())
    }
}
