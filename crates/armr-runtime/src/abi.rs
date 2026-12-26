//! The C boundary: every `unsafe` line of this crate is here. The matching C
//! header is `include/armr_runtime.h`.
use crate::{call::Call, inflate::Streams, Runtime, IMPORTS};
use std::ffi::{c_char, c_int, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Bumped whenever `Registers`, `Host` or a function signature changes.
pub const VERSION: u32 = 2;

/// First fields of the C++ `Aarch64ImportRegistry::Registers`; the C++ side
/// checks the offsets with static assertions.
#[repr(C)]
#[derive(Clone, Debug, Default)]
pub struct Registers {
    pub x: [u64; 8],
    pub v: [[u64; 2]; 8],
    pub platform: u64,
    /// x19-x30; the last one is the link register.
    pub saved: [u64; 12],
    pub saved_v: [[u64; 2]; 8],
    pub sp: u64,
}

type Text = unsafe extern "C" fn(*mut c_void, *const c_char, usize);

/// Services of the C++ runtime. Functions returning `c_int` give 1 for
/// success and 0 for failure. All are safe to call from any guest thread.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Host {
    pub context: *mut c_void,
    pub read: unsafe extern "C" fn(*mut c_void, u64, *mut u8, usize) -> c_int,
    pub write: unsafe extern "C" fn(*mut c_void, u64, *const u8, usize) -> c_int,
    pub writable: unsafe extern "C" fn(*mut c_void, u64, usize) -> c_int,
    /// memmove inside guest memory; an unreadable source counts as zeros.
    pub copy: unsafe extern "C" fn(*mut c_void, u64, u64, usize) -> c_int,
    pub fill: unsafe extern "C" fn(*mut c_void, u64, u8, usize) -> c_int,
    /// Guest heap; 0 when it is full. The last argument asks for zeros.
    pub allocate: unsafe extern "C" fn(*mut c_void, u64, c_int) -> u64,
    pub release: unsafe extern "C" fn(*mut c_void, u64) -> c_int,
    pub set_errno: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    pub thread_id: unsafe extern "C" fn(*mut c_void, *mut u32) -> c_int,
    /// Writes a description of a guest range through the callback.
    pub describe: unsafe extern "C" fn(*mut c_void, u64, usize, Text, *mut c_void),
    /// Guest file descriptors. Paths and buffers are guest addresses. A
    /// negative result is a failure that has set the guest's errno.
    pub file_open: unsafe extern "C" fn(*mut c_void, u64, u64, u64) -> c_int,
    pub file_close: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    pub file_read: unsafe extern "C" fn(*mut c_void, c_int, u64, u64) -> i64,
    pub file_write: unsafe extern "C" fn(*mut c_void, c_int, u64, u64) -> i64,
    pub file_seek: unsafe extern "C" fn(*mut c_void, c_int, i64, c_int) -> i64,
}
// SAFETY: the C++ side keeps the context alive while any handle uses it and
// its services are internally synchronized (see the header).
unsafe impl Send for Host {}
unsafe impl Sync for Host {}

impl Host {
    pub fn read(&self, address: u64, out: &mut [u8]) -> bool {
        // SAFETY: `out` is valid for `out.len()` writes.
        out.is_empty()
            || unsafe { (self.read)(self.context, address, out.as_mut_ptr(), out.len()) != 0 }
    }
    pub fn write(&self, address: u64, bytes: &[u8]) -> bool {
        // SAFETY: `bytes` is valid for `bytes.len()` reads.
        bytes.is_empty()
            || unsafe { (self.write)(self.context, address, bytes.as_ptr(), bytes.len()) != 0 }
    }
    pub fn writable(&self, address: u64, size: usize) -> bool {
        // SAFETY: plain values.
        unsafe { (self.writable)(self.context, address, size) != 0 }
    }
    pub fn copy(&self, to: u64, from: u64, size: usize) -> bool {
        // SAFETY: plain values.
        unsafe { (self.copy)(self.context, to, from, size) != 0 }
    }
    pub fn fill(&self, to: u64, value: u8, size: usize) -> bool {
        // SAFETY: plain values.
        unsafe { (self.fill)(self.context, to, value, size) != 0 }
    }
    pub fn allocate(&self, size: u64, zeroed: bool) -> Option<u64> {
        // SAFETY: plain values.
        let address = unsafe { (self.allocate)(self.context, size, c_int::from(zeroed)) };
        (address != 0).then_some(address)
    }
    pub fn release(&self, address: u64) -> bool {
        // SAFETY: plain values.
        unsafe { (self.release)(self.context, address) != 0 }
    }
    pub fn set_errno(&self, value: i32) {
        // SAFETY: plain values. A thread without errno storage is not an
        // error of the libc call that wanted to report one.
        unsafe { (self.set_errno)(self.context, value) };
    }
    pub fn thread_id(&self) -> Option<u32> {
        let mut id = 0;
        // SAFETY: `id` is valid for one write.
        (unsafe { (self.thread_id)(self.context, &mut id) } != 0).then_some(id)
    }
    pub fn file_open(&self, path: u64, flags: u64, mode: u64) -> i32 {
        // SAFETY: plain values.
        unsafe { (self.file_open)(self.context, path, flags, mode) }
    }
    pub fn file_close(&self, descriptor: i32) -> i32 {
        // SAFETY: plain values.
        unsafe { (self.file_close)(self.context, descriptor) }
    }
    pub fn file_read(&self, descriptor: i32, to: u64, size: u64) -> i64 {
        // SAFETY: plain values.
        unsafe { (self.file_read)(self.context, descriptor, to, size) }
    }
    pub fn file_write(&self, descriptor: i32, from: u64, size: u64) -> i64 {
        // SAFETY: plain values.
        unsafe { (self.file_write)(self.context, descriptor, from, size) }
    }
    pub fn file_seek(&self, descriptor: i32, offset: i64, origin: i32) -> i64 {
        // SAFETY: plain values.
        unsafe { (self.file_seek)(self.context, descriptor, offset, origin) }
    }
    pub fn describe(&self, address: u64, size: usize) -> String {
        unsafe extern "C" fn append(out: *mut c_void, text: *const c_char, size: usize) {
            // SAFETY: `out` is the String below; `text` holds `size` bytes.
            unsafe {
                let bytes = std::slice::from_raw_parts(text.cast::<u8>(), size);
                (*out.cast::<String>()).push_str(&String::from_utf8_lossy(bytes));
            }
        }
        let mut text = String::new();
        // SAFETY: `text` outlives the call and is not used during it.
        unsafe { (self.describe)(self.context, address, size, append, (&raw mut text).cast()) };
        text
    }
}

/// Runs `body`, turning an error or a panic into a message in `error` (a
/// buffer of `capacity` bytes, always terminated) and the result 0.
///
/// # Safety
/// `error` is null or valid for `capacity` writes.
unsafe fn guarded(
    error: *mut c_char,
    capacity: usize,
    body: impl FnOnce() -> Result<(), String>,
) -> c_int {
    let message = match catch_unwind(AssertUnwindSafe(body)) {
        Ok(Ok(())) => return 1,
        Ok(Err(message)) => message,
        Err(_) => "internal error in a Rust runtime module".into(),
    };
    if !error.is_null() && capacity > 0 {
        let size = message.len().min(capacity - 1);
        // SAFETY: `size + 1 <= capacity`.
        unsafe {
            std::ptr::copy_nonoverlapping(message.as_ptr(), error.cast::<u8>(), size);
            *error.add(size) = 0;
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn armr_rt_version() -> u32 {
    VERSION
}

/// Number of guest imports these modules implement.
#[no_mangle]
pub extern "C" fn armr_rt_import_count() -> usize {
    IMPORTS.len()
}

/// Name of an import (not terminated); its length goes to `size`.
///
/// # Safety
/// `size` is valid for one write.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_import_name(index: usize, size: *mut usize) -> *const u8 {
    let name = IMPORTS.get(index).map_or("", |import| import.name);
    // SAFETY: by the caller.
    unsafe { *size = name.len() };
    name.as_ptr()
}

/// # Safety
/// `host` points at a `Host` whose context outlives the returned handle.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_create(host: *const Host) -> *mut Runtime {
    // SAFETY: by the caller.
    Box::into_raw(Box::new(Runtime::new(unsafe { *host })))
}

/// # Safety
/// `runtime` came from `armr_rt_create` and is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_destroy(runtime: *mut Runtime) {
    if !runtime.is_null() {
        // SAFETY: by the caller.
        drop(unsafe { Box::from_raw(runtime) });
    }
}

/// Runs import `index` with the guest registers of one call. May be called
/// from several threads at once.
///
/// # Safety
/// `runtime` is live, `registers` is exclusive to this call, and `error` is
/// valid for `capacity` writes.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_call(
    runtime: *const Runtime,
    index: usize,
    registers: *mut Registers,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: by the caller.
    unsafe {
        guarded(error, capacity, || {
            let runtime = &*runtime;
            let import = IMPORTS.get(index).ok_or("unknown Rust import index")?;
            (import.run)(&mut Call {
                registers: &mut *registers,
                host: &runtime.host,
                runtime,
            })
        })
    }
}

/// Closes the open streams and frees the guest memory the modules hold.
///
/// # Safety
/// `runtime` is live and `error` is valid for `capacity` writes.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_shutdown(
    runtime: *const Runtime,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: by the caller.
    unsafe {
        guarded(error, capacity, || {
            let runtime = &*runtime;
            runtime.stdio.shutdown(&runtime.host)?;
            runtime.locales.shutdown(&runtime.host)
        })
    }
}

/// Number of guest `locale_t` objects now alive.
///
/// # Safety
/// `runtime` is live.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_locale_count(runtime: *const Runtime) -> usize {
    // SAFETY: by the caller.
    unsafe { (*runtime).locales.count() }
}

/// Number of open guest `FILE` streams, without the three standard ones.
///
/// # Safety
/// `runtime` is live.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_stream_count(runtime: *const Runtime) -> usize {
    // SAFETY: by the caller.
    unsafe { (*runtime).stdio.count() }
}

/// Data symbol `index` of the modules: its name (not terminated), the
/// length of the name, and its guest address. The name is null past the last
/// symbol. Gives 0 when the guest memory for them can't be allocated.
///
/// # Safety
/// `runtime` is live and the outputs are valid for one write each.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_data_symbol(
    runtime: *const Runtime,
    index: usize,
    name: *mut *const u8,
    size: *mut usize,
    address: *mut u64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: by the caller.
    unsafe {
        guarded(error, capacity, || {
            let runtime = &*runtime;
            *name = std::ptr::null();
            if let Some((text, guest)) = runtime.stdio.symbol(&runtime.host, index)? {
                *name = text.as_ptr();
                *size = text.len();
                *address = guest;
            }
            Ok(())
        })
    }
}

/// Formats a guest `printf`-style call and hands the text to `text`.
/// `va_list` is the guest va_list address, or 0 when the arguments follow
/// `named` general-register arguments of the call in `registers`.
///
/// # Safety
/// The pointers are valid for the call; `error` for `capacity` writes.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn armr_rt_format(
    host: *const Host,
    registers: *const Registers,
    named: usize,
    va_list: u64,
    format: u64,
    text: Text,
    text_context: *mut c_void,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: by the caller.
    unsafe {
        guarded(error, capacity, || {
            let host = &*host;
            let output = if va_list == 0 {
                crate::format::variadic(host, &*registers, named, format)?
            } else {
                crate::format::va_list(host, format, va_list)?
            };
            text(text_context, output.as_ptr().cast(), output.len());
            Ok(())
        })
    }
}

/// State of the host side of a guest zlib `inflate`.
#[no_mangle]
pub extern "C" fn armr_rt_inflate_create() -> *mut Streams {
    Box::into_raw(Box::default())
}

/// # Safety
/// `streams` came from `armr_rt_inflate_create` and is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_inflate_destroy(streams: *mut Streams) {
    if !streams.is_null() {
        // SAFETY: by the caller.
        drop(unsafe { Box::from_raw(streams) });
    }
}

/// Runs guest `inflate(z_stream*, flush)`; returns the zlib status.
///
/// # Safety
/// `streams` and `host` are live.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_inflate(
    streams: *const Streams,
    host: *const Host,
    stream: u64,
) -> c_int {
    // SAFETY: by the caller.
    let (streams, host) = unsafe { (&*streams, &*host) };
    catch_unwind(AssertUnwindSafe(|| streams.inflate(host, stream)))
        .unwrap_or(crate::inflate::STREAM_ERROR)
}
