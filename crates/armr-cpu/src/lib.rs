//! A1: native-call boundary. The portable marshalling code does not run a JIT.
#![deny(unsafe_op_in_unsafe_fn)]
use std::{ffi::c_void, marker::PhantomData, ptr::NonNull, rc::Rc};

pub const MAX_ARGS: usize = 4096;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arg {
    Gpr(u64),
    F32Bits(u32),
    F64Bits(u64),
    V128([u64; 2]),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Invalid,
    UnsupportedAbi,
    Guest(String),
    Host(String),
    StackLimit,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Returned {
    pub x0: u64,
    pub v0: [u64; 2],
}
pub trait CpuBackend {
    fn call(&mut self, pc: u64, budget: u64, args: &[Arg]) -> Result<Returned, Error>;
}

#[repr(C)]
pub struct RawArg {
    kind: u32,
    reserved: u32,
    lo: u64,
    hi: u64,
}
impl From<Arg> for RawArg {
    fn from(a: Arg) -> Self {
        let (kind, lo, hi) = match a {
            Arg::Gpr(v) => (0, v, 0),
            Arg::F32Bits(v) => (1, u64::from(v), 0),
            Arg::F64Bits(v) => (2, v, 0),
            Arg::V128([lo, hi]) => (3, lo, hi),
        };
        Self {
            kind,
            reserved: 0,
            lo,
            hi,
        }
    }
}
#[repr(C)]
pub struct RawResult {
    x0: u64,
    v0_lo: u64,
    v0_hi: u64,
    diagnostic: [u8; 256],
}
#[repr(C)]
pub struct Api {
    version: u32,
    size: u32,
    call: Option<
        unsafe extern "C" fn(*mut c_void, u64, u64, *const RawArg, u32, *mut RawResult) -> u32,
    >,
    request_halt: Option<unsafe extern "C" fn(*mut c_void) -> u32>,
}
/// Thread-bound, exclusive *borrow*. The native owner destroys the session.
pub struct BorrowedCpu<'a> {
    session: NonNull<c_void>,
    api: &'a Api,
    _exclusive_and_thread_bound: PhantomData<(&'a mut c_void, Rc<()>)>,
}
impl<'a> BorrowedCpu<'a> {
    /// # Safety
    /// `api` must be the complete, aligned, initialized v1 table returned by
    /// armr_cpu_get_api(1), immutable and alive for 'a. The native owner must keep
    /// the borrowed session and its memory/imports/modules alive for 'a and
    /// prevent concurrent/reentrant access (except native request_halt).
    /// No foreign function or callback may unwind over the boundary.
    pub unsafe fn from_native(session: NonNull<c_void>, api: &'a Api) -> Result<Self, Error> {
        if api.version != 1
            || (api.size as usize) < std::mem::size_of::<Api>()
            || api.call.is_none()
            || api.request_halt.is_none()
        {
            return Err(Error::UnsupportedAbi);
        }
        Ok(Self {
            session,
            api,
            _exclusive_and_thread_bound: PhantomData,
        })
    }
}
impl CpuBackend for BorrowedCpu<'_> {
    fn call(&mut self, pc: u64, budget: u64, args: &[Arg]) -> Result<Returned, Error> {
        if pc == 0 || pc % 4 != 0 || budget == 0 || args.len() > MAX_ARGS {
            return Err(Error::Invalid);
        }
        let encoded: Vec<_> = args.iter().copied().map(RawArg::from).collect();
        let mut out = RawResult {
            x0: 0,
            v0_lo: 0,
            v0_hi: 0,
            diagnostic: [0; 256],
        };
        let call = self.api.call.ok_or(Error::UnsupportedAbi)?;
        // SAFETY: constructor establishes session/table validity and exclusivity;
        // our aligned input and output buffers remain alive throughout the call.
        let status = unsafe {
            call(
                self.session.as_ptr(),
                pc,
                budget,
                encoded.as_ptr(),
                args.len() as u32,
                &mut out,
            )
        };
        let message = || {
            String::from_utf8_lossy(
                &out.diagnostic[..out.diagnostic.iter().position(|&b| b == 0).unwrap_or(256)],
            )
            .into_owned()
        };
        match status {
            0 => Ok(Returned {
                x0: out.x0,
                v0: [out.v0_lo, out.v0_hi],
            }),
            1 => Err(Error::Invalid),
            2 => Err(Error::Guest(message())),
            _ => Err(Error::Host(message())),
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct CallFrame {
    pub x: [u64; 8],
    pub v: [[u64; 2]; 8],
    pub stack: Vec<u8>,
}
/// AAPCS64 scalar/FP/SIMD guest calls, matching the named argument kinds
/// supported by the C++ host. Stack bytes are relative to the aligned entry SP.
pub fn marshal(args: &[Arg], stack_limit: usize) -> Result<CallFrame, Error> {
    if args.len() > MAX_ARGS {
        return Err(Error::Invalid);
    }
    let mut frame = CallFrame::default();
    let (mut nx, mut nv) = (0, 0);
    for &arg in args {
        let raw = RawArg::from(arg);
        if raw.kind == 0 && nx < 8 {
            frame.x[nx] = raw.lo;
            nx += 1;
            continue;
        }
        if raw.kind != 0 && nv < 8 {
            frame.v[nv] = [raw.lo, raw.hi];
            nv += 1;
            continue;
        }
        let slot = if raw.kind == 3 { 16 } else { 8 };
        let at = frame.stack.len().next_multiple_of(slot);
        if at + slot > stack_limit {
            return Err(Error::StackLimit);
        }
        frame.stack.resize(at + slot, 0);
        frame.stack[at..at + 8].copy_from_slice(&raw.lo.to_le_bytes());
        if slot == 16 {
            frame.stack[at + 8..at + 16].copy_from_slice(&raw.hi.to_le_bytes());
        }
    }
    let n = frame.stack.len().next_multiple_of(16);
    if n > stack_limit {
        return Err(Error::StackLimit);
    }
    frame.stack.resize(n, 0);
    Ok(frame)
}
#[cfg(test)]
mod tests;

/// Requires an explicitly built and linked armr_dynarmic_owned native library.
#[cfg(feature = "native-jit")]
pub mod owned;
