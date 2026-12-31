//! C boundary and its file and platform adapters. The matching C
//! header is `include/armr_runtime.h`.
use crate::{call::Call, inflate::Streams, Runtime, IMPORTS};
use armr_bionic::atexit::Finalizer;
use std::ffi::{c_char, c_int, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};

#[path = "file_abi.rs"]
mod file_abi;
#[path = "platform.rs"]
mod platform;
pub(crate) use platform::{record_lock, volume_type};
/// Bumped whenever `Registers`, `Host` or a function signature changes.
pub const VERSION: u32 = 25;
#[path = "arena.rs"]
pub(crate) mod arena;
#[path = "bionic_lifecycle_abi.rs"]
mod bionic_lifecycle_abi;
#[path = "cpu_abi.rs"]
mod cpu_abi;
#[path = "desktop_abi.rs"]
mod desktop_abi;
#[path = "elf_abi.rs"]
pub(crate) mod elf_abi;
#[path = "gui_profile_abi.rs"]
mod gui_profile_abi;
#[path = "heap_abi.rs"]
mod heap_abi;
#[path = "host_file_abi.rs"]
mod host_file_abi;
#[path = "input_queue_abi.rs"]
pub(crate) mod input_queue_abi;
#[path = "jni_abi.rs"]
mod jni_abi;
#[path = "jni_arrays_abi.rs"]
mod jni_arrays_abi;
#[path = "jni_dispatch_abi.rs"]
mod jni_dispatch_abi;
#[path = "jni_handles_abi.rs"]
mod jni_handles_abi;
#[path = "jni_locals_abi.rs"]
mod jni_locals_abi;
#[path = "jni_members_abi.rs"]
mod jni_members_abi;
#[path = "jni_monitors_abi.rs"]
mod jni_monitors_abi;
#[path = "jni_natives_abi.rs"]
mod jni_natives_abi;
#[path = "jni_strings_abi.rs"]
mod jni_strings_abi;
#[path = "live_activity_abi.rs"]
mod live_activity_abi;
#[path = "profile_file_abi.rs"]
mod profile_file_abi;
#[path = "registry_abi.rs"]
mod registry_abi;
#[path = "space.rs"]
mod space;
#[path = "sync_abi.rs"]
mod sync_abi;
#[path = "thread_abi.rs"]
mod thread_abi;
#[path = "thread_platform.rs"]
pub(crate) mod thread_platform;
#[path = "time_abi.rs"]
pub(crate) mod time_abi;
#[path = "worker_abi.rs"]
pub(crate) mod worker_abi;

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
    pub heap: *const crate::heap::Heap,
    pub annotate: unsafe extern "C" fn(*mut c_void, u64, u64, u64, u64),
    pub threads: *const crate::threads::Threads,
    pub time: *const crate::time::Time,
    pub tls: *const crate::tls::Tls,
    pub context: *mut c_void,
    pub system: unsafe extern "C" fn(u32) -> u64,
    pub request_exit: unsafe extern "C" fn(*mut c_void, i32) -> i32,
    pub sync_domain: unsafe extern "C" fn(*mut c_void) -> *const crate::sync::Domain,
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
    pub files: *const crate::files::Files,
    pub stack_top: unsafe extern "C" fn() -> u64,
    pub stack_base: unsafe extern "C" fn() -> u64,
    pub workers: unsafe extern "C" fn(
        *mut c_void,
    )
        -> *const std::sync::Arc<crate::lifecycle::workers::Workers>,
    pub map_private_file: unsafe extern "C" fn(*mut c_void, u64, u64, u64, c_int) -> c_int,
    /// Address space for mappings, whole zeroed pages. Protections are the
    /// `PROT_*` bits. The last argument of `map_reserve` is where the guest
    /// would like it. It gives 0 when nothing fits.
    pub map_reserve: unsafe extern "C" fn(*mut c_void, u64, u64, u64) -> u64,
    pub map_release: unsafe extern "C" fn(*mut c_void, u64, u64) -> c_int,
    pub map_protect: unsafe extern "C" fn(*mut c_void, u64, u64, u64) -> c_int,
    /// Makes the pages read as zeros again.
    pub map_discard: unsafe extern "C" fn(*mut c_void, u64, u64) -> c_int,
    pub valid_asset_manager: unsafe extern "C" fn(*mut c_void, u64, u64) -> c_int,
    /// Writes the current thread's latest JNI calls through the callback.
    pub jni_notes: unsafe extern "C" fn(*mut c_void, usize, Text, *mut c_void),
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
    pub fn map_reserve(&self, size: u64, protection: u64, hint: u64) -> u64 {
        // SAFETY: plain values.
        unsafe { (self.map_reserve)(self.context, size, protection, hint) }
    }
    pub fn map_release(&self, address: u64, size: u64) -> bool {
        // SAFETY: plain values.
        unsafe { (self.map_release)(self.context, address, size) != 0 }
    }
    pub fn map_protect(&self, address: u64, size: u64, protection: u64) -> bool {
        // SAFETY: plain values.
        unsafe { (self.map_protect)(self.context, address, size, protection) != 0 }
    }
    pub fn map_discard(&self, address: u64, size: u64) -> bool {
        // SAFETY: plain values.
        unsafe { (self.map_discard)(self.context, address, size) != 0 }
    }
    pub fn describe(&self, address: u64, size: usize) -> String {
        // SAFETY: plain values and what `text` provides.
        text(|append, out| unsafe { (self.describe)(self.context, address, size, append, out) })
    }
    pub fn valid_asset_manager(&self, env: u64, object: u64) -> bool {
        // SAFETY: the host validates both opaque guest references.
        unsafe { (self.valid_asset_manager)(self.context, env, object) != 0 }
    }
    pub fn jni_notes(&self, limit: usize) -> String {
        // SAFETY: as above.
        text(|append, out| unsafe { (self.jni_notes)(self.context, limit, append, out) })
    }
}

/// Collects what `body` writes through the callback it is given.
fn text(body: impl FnOnce(Text, *mut c_void)) -> String {
    unsafe extern "C" fn append(out: *mut c_void, text: *const c_char, size: usize) {
        // SAFETY: `out` is the String below; `text` holds `size` bytes.
        unsafe {
            let bytes = std::slice::from_raw_parts(text.cast::<u8>(), size);
            (*out.cast::<String>()).push_str(&String::from_utf8_lossy(bytes));
        }
    }
    let mut out = String::new();
    body(append, (&raw mut out).cast());
    out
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
    // SAFETY: the caller supplies the error buffer.
    unsafe { write_message(error, capacity, &message) };
    0
}

unsafe fn write_message(error: *mut c_char, capacity: usize, message: &str) {
    if !error.is_null() && capacity > 0 {
        let size = message.len().min(capacity - 1);
        // SAFETY: `size + 1 <= capacity`.
        unsafe {
            std::ptr::copy_nonoverlapping(message.as_ptr(), error.cast::<u8>(), size);
            *error.add(size) = 0;
        }
    }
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
        let runtime = unsafe { Box::from_raw(runtime) };
        let _ = catch_unwind(AssertUnwindSafe(|| runtime.parcels.shutdown(&runtime.host)));
        let _ = catch_unwind(AssertUnwindSafe(|| runtime.images.shutdown(&runtime.host)));
        let _ = catch_unwind(AssertUnwindSafe(|| runtime.assets.shutdown(&runtime.host)));
        let _ = catch_unwind(AssertUnwindSafe(|| runtime.process.shutdown(&runtime.host)));
        let _ = catch_unwind(AssertUnwindSafe(|| {
            runtime.process.release_symbols(&runtime.host)
        }));
    }
}

/// Runs import `index` with the guest registers of one call. May be called
/// from several threads at once.
///
/// # Safety
/// `runtime` is live, `registers` is exclusive to this call, and `error` is
/// valid for `capacity` writes. `sleep_ns` is null or a distinct writable u64.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_call(
    runtime: *const Runtime,
    index: usize,
    registers: *mut Registers,
    sleep_ns: *mut u64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: by the caller.
    unsafe {
        guarded(error, capacity, || {
            let runtime = &*runtime;
            let import = IMPORTS.get(index).ok_or("unknown Rust import index")?;
            let mut call = Call {
                trace: None,
                sleep_ns: None,
                registers: &mut *registers,
                host: &runtime.host,
                runtime,
                raw_kernel: false,
            };
            (import.run)(&mut call)?;
            if let (Some(out), Some(ns)) = (sleep_ns.as_mut(), call.sleep_ns) {
                *out = ns
            }
            if let Some(trace) = call.trace {
                write_message(error, capacity, &trace);
            }
            Ok(())
        })
    }
}

/// Direct native bridge for an actual AArch64 SVC #0. No guest import slot
/// or public guest pointer can select this path; the native executor supplies
/// the syscall number and six arguments in the same borrowed register view.
/// # Safety
/// Same live runtime, exclusive register and output contracts as armr_rt_call.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_raw_syscall(
    runtime: *const Runtime,
    registers: *mut Registers,
    sleep_ns: *mut u64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let runtime = &*runtime;
            let mut call = Call {
                trace: None,
                sleep_ns: None,
                registers: &mut *registers,
                host: &runtime.host,
                runtime,
                raw_kernel: true,
            };
            crate::process::raw_syscall(&mut call)?;
            if let (Some(out), Some(ns)) = (sleep_ns.as_mut(), call.sleep_ns) {
                *out = ns;
            }
            if let Some(trace) = call.trace {
                write_message(error, capacity, &trace);
            }
            Ok(())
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
            if let Some(s) = runtime.host.signals() {
                *s.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
            }
            runtime.activity_control.shutdown()?;
            runtime.input_queues.shutdown()?;
            runtime.configurations.shutdown()?;
            runtime.parcels.shutdown(&runtime.host);
            runtime.images.shutdown(&runtime.host);
            runtime.assets.shutdown(&runtime.host)?;
            runtime.process.shutdown(&runtime.host)?;
            runtime.stdio.shutdown(&runtime.host)?;
            runtime.mappings.shutdown(&runtime.host)?;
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

// The full Android process opts into this catalog before sealing; standalone
// module embeddings retain their original stdio-only symbol contract.
#[no_mangle]
unsafe extern "C" fn armr_rt_process_data_symbol_v1(
    runtime: *const Runtime,
    index: usize,
    name: *mut *const u8,
    size: *mut usize,
    address: *mut u64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let runtime = runtime.as_ref().ok_or("guest process unavailable")?;
            if name.is_null() || size.is_null() || address.is_null() {
                return Err("missing process symbol output".into());
            }
            *name = std::ptr::null();
            *size = 0;
            *address = 0;
            if let Some((text, guest)) = runtime.process.symbol(&runtime.host, index)? {
                *name = text.as_ptr();
                *size = text.len();
                *address = guest;
            }
            Ok(())
        })
    }
}
// All native users have stopped before the final teardown stage.
#[no_mangle]
unsafe extern "C" fn armr_rt_release_process_symbols_v1(
    runtime: *const Runtime,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let runtime = runtime.as_ref().ok_or("guest process unavailable")?;
            runtime.process.release_symbols(&runtime.host)
        })
    }
}

/// Number of registered finalizers that have not run.
///
/// # Safety
/// `runtime` is live.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_finalizer_count(runtime: *const Runtime) -> usize {
    // SAFETY: by the caller.
    unsafe { (*runtime).at_exit.lock().count() }
}

/// Gives the finalizer to run next; it stays registered until it is
/// completed. Gives 0 when there is none.
///
/// # Safety
/// `runtime` is live and `next` is valid for one write.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_finalizer_next(
    runtime: *const Runtime,
    next: *mut Finalizer,
) -> c_int {
    // SAFETY: by the caller.
    unsafe {
        let finalizer = (*runtime).at_exit.lock().next_pending();
        finalizer
            .map(|finalizer| *next = finalizer)
            .is_some()
            .into()
    }
}

/// Removes a finalizer that has run; 0 when it is not the next one.
///
/// # Safety
/// `runtime` and `done` are live.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_finalizer_complete(
    runtime: *const Runtime,
    done: *const Finalizer,
) -> c_int {
    // SAFETY: by the caller.
    unsafe { (*runtime).at_exit.lock().complete(*done).into() }
}

/// Drops all finalizers without running them, and returns how many.
///
/// # Safety
/// `runtime` is live.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_finalizer_discard(runtime: *const Runtime) -> usize {
    // SAFETY: by the caller.
    unsafe { (*runtime).at_exit.lock().discard_for_process_exit() }
}

/// Number of separate guest memory mappings.
///
/// # Safety
/// `runtime` is live.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_mapping_count(runtime: *const Runtime) -> usize {
    // SAFETY: by the caller.
    unsafe { (*runtime).mappings.count() }
}

/// Number of lines the guest has logged.
///
/// # Safety
/// `runtime` is live.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_log_count(runtime: *const Runtime) -> usize {
    // SAFETY: by the caller.
    unsafe { (*runtime).log.count() }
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

/// # Safety
/// The runtime is live.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_asset_count(runtime: *const Runtime, managers: c_int) -> usize {
    // SAFETY: by the caller.
    unsafe { &*runtime }.assets.count(managers != 0)
}

/// # Safety
/// The runtime is live. The callback must synchronously copy the guest range
/// without reentering the asset manager. The error buffer holds capacity bytes.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_copy_asset(
    runtime: *const Runtime,
    handle: u64,
    limit: usize,
    receive: unsafe extern "C" fn(*mut c_void, u64, usize) -> c_int,
    out: *mut c_void,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: the caller keeps the runtime, output and callback live.
    unsafe {
        guarded(error, capacity, || {
            let rt = &*runtime;
            rt.assets.copy(&rt.host, handle, limit, |addr, len| {
                receive(out, addr, len) != 0
            })
        })
    }
}
impl Host {
    pub(crate) fn system(&self, key: u32) -> u64 {
        // SAFETY: scalar query.
        unsafe { (self.system)(key) }
    }
    pub(crate) fn request_exit(&self, code: i32) -> crate::Outcome {
        // Standalone embedding hosts without a worker manager retain the
        // original callback. The production registry owns the outcome.
        if let Ok(workers) = self.workers() {
            workers.request_exit(code);
            return Ok(());
        }
        // SAFETY: callback context lives with the guest.
        if unsafe { (self.request_exit)(self.context, code) } == 0 {
            return Err("guest exit service unavailable".into());
        }
        Ok(())
    }
    pub(crate) fn futex(
        &self,
        addr: u64,
        wake: bool,
        value: u32,
        timeout: u64,
    ) -> Result<u64, i32> {
        self.domain()
            .ok_or(38)?
            .futex(self, addr, wake, value, timeout)
    }
}
#[no_mangle]
unsafe extern "C" fn armr_rt_env_set(
    r: *const Runtime,
    key: *const c_char,
    value: *const c_char,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: live runtime and terminated strings from the host script.
        let (r, key, value) = unsafe {
            (
                &*r,
                std::ffi::CStr::from_ptr(key),
                std::ffi::CStr::from_ptr(value),
            )
        };
        r.process
            .set(&r.host, key.to_bytes(), value.to_bytes(), true)
            .err()
            .unwrap_or(0)
    }))
    .unwrap_or(5)
}
