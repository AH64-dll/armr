//! Registration is single-threaded. Once sealed, lookup and dispatch
//! borrow the registry concurrently, including nested guest calls.
use super::*;
use crate::registry::{Entry, Registry};

#[no_mangle]
extern "C" fn armr_registry_create(base: u64, n: usize, journal: i32) -> *mut Registry {
    catch_unwind(|| Box::into_raw(Box::new(Registry::new(base, n, journal != 0))))
        .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_registry_destroy(p: *mut Registry) {
    if !p.is_null() {
        // SAFETY: the registry owner has stopped all guest calls.
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { drop(Box::from_raw(p)) }));
    }
}
unsafe fn bytes<'a>(p: *const c_char, n: usize) -> &'a [u8] {
    if n == 0 {
        return &[];
    }
    // SAFETY: the native caller holds a string of n bytes for this call.
    unsafe { std::slice::from_raw_parts(p.cast(), n) }
}
#[no_mangle]
unsafe extern "C" fn armr_registry_add(
    r: &mut Registry,
    kind: u32,
    p: *const c_char,
    n: usize,
    a: u64,
    b: u32,
    err: *mut c_char,
    cap: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: input is a temporary native string view.
        let name = std::str::from_utf8(unsafe { bytes(p, n) }).unwrap_or_default();
        let result = match kind {
            0 => r.register(name, Entry::Handler),
            1 => r.register(name, Entry::Inline(a as u32, b)),
            2 => r.register(name, Entry::Data(a)),
            3 => r.seal(),
            _ => Err("invalid registration operation".into()),
        };
        if let Err(msg) = result {
            // SAFETY: the caller supplies cap writable bytes.
            unsafe { write_message(err, cap, &msg) }
            return 0;
        }
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_registry_lookup(
    r: &Registry,
    p: *const c_char,
    n: usize,
    mode: u32,
    out: *mut u64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: temporary input view and, for resolve, one output word.
        let name = std::str::from_utf8(unsafe { bytes(p, n) }).unwrap_or_default();
        if mode == 0 {
            return i32::from(r.contains(name));
        }
        let Some(address) = r.resolve(name, mode == 2) else {
            return 0;
        };
        unsafe { out.write(address) };
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_registry_read(r: &Registry, addr: u64, out: *mut u8, n: usize) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(data) = r.read(addr, n) else {
            return 0;
        };
        if n != 0 {
            if out.is_null() {
                return 0;
            }
            // SAFETY: native output has n bytes, disjoint from registry storage.
            unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), out, n) }
        }
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_registry_count(r: &Registry) -> usize {
    r.count()
}
#[no_mangle]
extern "C" fn armr_registry_begin(r: &Registry, n: u32, thread: u64, input: &Registers) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        let seq = r.begin(n, thread, input);
        r.enter(n, seq, input);
        seq
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_registry_finish(
    r: &Registry,
    seq: u64,
    immediate: u32,
    input: &[u64; 3],
    lr: u64,
    events: i32,
    ok: i32,
    result: u64,
    p: *const c_char,
    n: usize,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: native detail remains readable until return.
        let data = unsafe { bytes(p, n) };
        r.finish(seq, ok != 0, result, data);
        if ok != 0 {
            r.record(
                immediate,
                *input,
                result,
                lr,
                &String::from_utf8_lossy(data),
                events != 0,
            )
        }
    }));
}
#[no_mangle]
unsafe extern "C" fn armr_registry_recent(
    r: &Registry,
    kind: u32,
    n: usize,
    emit: Text,
    ctx: *mut c_void,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let line = r.history(kind, n);
        // SAFETY: synchronous native sink copies the text during the call.
        unsafe { emit(ctx, line.as_ptr().cast(), line.len()) }
    }));
}

#[no_mangle]
extern "C" fn armr_registry_last(r: &Registry, kind: u32) -> u64 {
    catch_unwind(AssertUnwindSafe(|| r.last(kind))).unwrap_or(0)
}
