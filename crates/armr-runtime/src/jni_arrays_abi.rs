//! JNI holds its reference mutex while calling the array store.
use super::{space::Space, *};
use crate::{heap::Heap, jni::arrays::Arrays};
#[no_mangle]
extern "C" fn armr_arrays_create() -> *mut Arrays {
    catch_unwind(|| Box::into_raw(Box::<Arrays>::default())).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_arrays_destroy(p: *mut Arrays) {
    if !p.is_null() {
        // SAFETY: released exactly once by the host after guest shutdown.
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { drop(Box::from_raw(p)) }));
    }
}
#[no_mangle]
extern "C" fn armr_arrays_length(arrays: &Arrays, id: u64, width: usize) -> usize {
    catch_unwind(|| arrays.len(id, width).unwrap_or(usize::MAX)).unwrap_or(usize::MAX)
}
#[no_mangle]
extern "C" fn armr_arrays_count(arrays: &Arrays, width: usize, loans: i32) -> usize {
    catch_unwind(|| arrays.count(width, loans != 0)).unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_arrays_copy(
    arrays: &Arrays,
    id: u64,
    width: usize,
    dst: *mut u8,
    len: usize,
) -> i32 {
    catch_unwind(|| {
        let Some(bytes) = arrays.bytes(id, width) else {
            return 0;
        };
        if bytes.len() != len {
            return 0;
        }
        if len != 0 {
            if dst.is_null() {
                return 0;
            }
            // SAFETY: host supplies a disjoint vector with exactly len bytes.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, len) };
        }
        1
    })
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_arrays_input(
    arrays: &mut Arrays,
    id: u64,
    width: usize,
    src: *const u8,
    len: usize,
    prefix: i32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let bytes = if len == 0 {
            &[][..]
        } else {
            if src.is_null() || len > 64 << 20 {
                return 0;
            }
            // SAFETY: this is a host vector of len initialized bytes.
            unsafe { std::slice::from_raw_parts(src, len) }
        };
        if prefix != 0 {
            arrays.prefix(id, width, bytes)
        } else {
            arrays.insert(id, width, bytes)
        }
        .is_ok()
        .into()
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_arrays_remove(arrays: &mut Arrays, heap: &Heap, id: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        arrays.remove(heap, (id != 0).then_some(id)).is_ok().into()
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_arrays_call(
    arrays: &mut Arrays,
    heap: &Heap,
    mem: &Space,
    op: u32,
    width: usize,
    id: u64,
    x: &[u64; 3],
    result: &mut u64,
    err: *mut c_char,
    cap: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let outcome = match op {
            0 => arrays.create(heap, width, x[0] as u32 as usize),
            1 => arrays.acquire(heap, mem, id, width, x[0]),
            2 => arrays
                .release(heap, id, width, x[0], x[1] as u32)
                .map(|_| 0),
            3 | 4 => arrays.transfer(mem, id, width, op == 4, *x).map(|_| 0),
            _ => Err("unknown array operation"),
        };
        match outcome {
            Ok(value) => {
                *result = value;
                1
            }
            Err(reason) => {
                // SAFETY: native error buffer has cap writable bytes.
                unsafe { write_message(err, cap, reason) };
                0
            }
        }
    }))
    .unwrap_or(0)
}
