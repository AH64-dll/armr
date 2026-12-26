//! Native owners keep the opaque objects alive until all guest calls finish.
//! Borrowed buffers are used only during a call and never retained.
use super::*;
use crate::{threads::Threads, tls::Tls};

impl Host {
    pub(crate) fn threads(&self) -> Option<&Threads> {
        // SAFETY: the host owns this optional handle for the runtime lifetime.
        unsafe { self.threads.as_ref() }
    }
    pub(crate) fn tls(&self) -> Option<&Tls> {
        // SAFETY: as above.
        unsafe { self.tls.as_ref() }
    }
    pub(crate) fn signals(&self) -> Option<&crate::signals::State> {
        self.threads().map(|t| &t.signals)
    }
}

#[no_mangle]
extern "C" fn armr_threads_create() -> *mut Threads {
    Box::into_raw(Box::default())
}
#[no_mangle]
unsafe extern "C" fn armr_threads_destroy(t: *mut Threads) {
    // SAFETY: sole owner returns its live handle once.
    unsafe { drop(Box::from_raw(t)) }
}
#[no_mangle]
extern "C" fn armr_tls_create(limit: usize, trace: i32) -> *mut Tls {
    Box::into_raw(Box::new(Tls::new(limit, trace != 0)))
}
#[no_mangle]
unsafe extern "C" fn armr_tls_destroy(t: *mut Tls) {
    // SAFETY: sole owner returns its live handle once.
    unsafe { drop(Box::from_raw(t)) }
}
#[no_mangle]
unsafe extern "C" fn armr_threads_call(
    t: *const Threads,
    host: *const Host,
    op: u32,
    a: u64,
    b: u64,
    out: *mut u64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: live handles, writable result and error buffers per C contract.
    unsafe {
        guarded(error, capacity, || {
            let t = &*t;
            let h = &*host;
            *out = match op {
                0 | 1 => {
                    t.attach(h, (op == 1).then_some(a))?;
                    0
                }
                2 => t.detach(h, a != 0)?,
                3 => t.storage().unwrap_or(0),
                4 => t.id().unwrap_or(0).into(),
                5 => t.guard(),
                6 => t.attached(a).into(),
                7 | 8 => t.nice(a as u32, (op == 8).then_some(b as i32))? as u64,
                9 | 10 => t.affinity(a as u32, (op == 10).then_some(b))?,
                11 | 12 => {
                    let addr = t
                        .storage()
                        .ok_or("current thread guest errno is unavailable")?;
                    let mut bytes = (a as i32).to_le_bytes();
                    if !(if op == 11 {
                        h.read(addr, &mut bytes)
                    } else {
                        h.write(addr, &bytes)
                    }) {
                        return Err("current thread guest errno is unavailable".into());
                    }
                    i32::from_le_bytes(bytes) as u64
                }
                _ => return Err("invalid thread operation".into()),
            };
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_thread_rename(
    t: *const Threads,
    bytes: *const u8,
    size: usize,
    java: c_int,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: name is readable for size bytes, possibly null when empty.
        let name = if size == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(bytes, size) }
        };
        // SAFETY: live thread table.
        unsafe { &*t }.rename(name, java != 0)
    }))
    .unwrap_or(5)
}
#[no_mangle]
unsafe extern "C" fn armr_thread_name(t: *const Threads, buf: *mut u8, size: usize) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: live thread table, optional output buffer of size bytes.
        let Some(name) = unsafe { &*t }.name() else {
            return usize::MAX;
        };
        if !buf.is_null() && size >= name.len() {
            unsafe { std::ptr::copy_nonoverlapping(name.as_ptr(), buf, name.len()) }
        }
        name.len()
    }))
    .unwrap_or(usize::MAX)
}
#[no_mangle]
unsafe extern "C" fn armr_tls_call(t: *const Tls, h: *const Host, op: u32, a: u64, b: u64) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: both handles live for the call.
        let (t, h) = unsafe { (&*t, &*h) };
        let id = h.threads().and_then(|v| v.storage()).unwrap_or(0);
        match op {
            0 => t.create(h, a, b),
            1 => t.delete(a as u32),
            2 => t.get(id, a as u32),
            3 => t.set(id, a as u32, b),
            4 => t.destructors(id, true) as u64,
            5 => t.complete(id).into(),
            6 => t.destructors(id, false) as u64,
            7 | 8 => t.count(op == 7) as u64,
            10 => t.cpp_ready(id).into(),
            9 if id != 0 => {
                t.destructors(id, true);
                1
            }
            _ => 0,
        }
    }))
    .unwrap_or(if matches!(op, 0 | 1 | 3) { 22 } else { 0 })
}
#[repr(C)]
struct Destructor {
    function: u64,
    value: u64,
}
#[no_mangle]
unsafe extern "C" fn armr_tls_pass(
    t: *const Tls,
    h: *const Host,
    out: *mut Destructor,
    capacity: usize,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: live handles and output array of capacity entries.
        let (t, h) = unsafe { (&*t, &*h) };
        let Some(id) = h.threads().and_then(|v| v.storage()) else {
            return 0;
        };
        let pass = t.pass(id);
        if !out.is_null() && capacity >= pass.len() {
            for (i, &(function, value)) in pass.iter().enumerate() {
                unsafe { out.add(i).write(Destructor { function, value }) }
            }
        }
        pass.len()
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_rt_signal_count(r: *const Runtime, stacks: c_int) -> usize {
    // SAFETY: live runtime.
    unsafe { &*r }.host.signals().map_or(0, |s| {
        s.lock()
            .unwrap_or_else(|e| e.into_inner())
            .count(stacks != 0)
    })
}
