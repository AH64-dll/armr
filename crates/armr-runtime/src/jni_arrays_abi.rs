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

use super::jni_abi::{Name, Receive};
use crate::jni::objects::Element;
#[repr(C)]
struct Snapshot {
    identity: u64,
    method: u64,
    class: i32,
    ty: Name,
    value: Name,
}
impl Snapshot {
    unsafe fn read(&self) -> Option<Option<Element>> {
        if self.identity == 0 {
            return Some(None);
        }
        // SAFETY: input views borrow the native snapshot until this call returns.
        let (ty, value) = unsafe { (self.ty.text()?, self.value.bytes()?) };
        Some(Some(Element {
            identity: self.identity,
            method: self.method,
            class: self.class != 0,
            ty: ty.into(),
            value: value.to_vec(),
        }))
    }
}
/// Check only the class metadata; do not copy an element payload merely to
/// decide whether the target array can hold it.
#[no_mangle]
unsafe extern "C" fn armr_objects_accepts(a: &Arrays, id: u64, ty: Name, v: &Snapshot) -> i32 {
    catch_unwind(|| {
        let candidate = if v.identity == 0 {
            None
        } else {
            Some((unsafe { v.ty.text() }?, v.class != 0))
        };
        let result = if id == 0 {
            crate::jni::objects::compatibility(unsafe { ty.text() }?, candidate)
        } else {
            a.objects.accepts(id, candidate)
        };
        result.map(i32::from)
    })
    .ok()
    .flatten()
    .unwrap_or(-1)
}
#[no_mangle]
unsafe extern "C" fn armr_objects_create(
    a: &mut Arrays,
    id: u64,
    ty: Name,
    n: usize,
    v: &Snapshot,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: both descriptor and element are borrowed for the call.
        let Some((ty, value)) = (unsafe { ty.text().zip(v.read()) }) else {
            return 0;
        };
        a.objects.create(id, ty, n, value) as i32
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_objects_set(a: &mut Arrays, id: u64, index: usize, v: &Snapshot) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: input snapshot and its views are live until return.
        unsafe { v.read() }.is_some_and(|value| a.objects.set(id, index, value)) as i32
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_objects_get(
    a: &Arrays,
    id: u64,
    index: usize,
    out: &mut Snapshot,
    ty: *mut c_void,
    value: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(slot) = a.objects.get(id, index) else {
            return 0;
        };
        out.identity = 0;
        let Some(v) = slot else { return 1 };
        // SAFETY: native callback synchronously copies both byte spans.
        if unsafe {
            receive(ty, v.ty.as_ptr().cast(), v.ty.len()) == 0
                || receive(value, v.value.as_ptr().cast(), v.value.len()) == 0
        } {
            return 0;
        }
        out.identity = v.identity;
        out.method = v.method;
        out.class = v.class as i32;
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_objects_length(a: &Arrays, id: u64, ty: Name) -> usize {
    catch_unwind(|| {
        // SAFETY: optional descriptor view is borrowed for this lookup.
        let t = if ty.len == 0 {
            None
        } else {
            Some(unsafe { ty.text() }?)
        };
        a.objects.length(id, t)
    })
    .ok()
    .flatten()
    .unwrap_or(usize::MAX)
}
#[no_mangle]
extern "C" fn armr_objects_count(a: &Arrays) -> usize {
    catch_unwind(|| a.objects.count()).unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_objects_retained(a: &Arrays, id: u64) -> i32 {
    catch_unwind(|| a.objects.retained(id) as i32).unwrap_or(1)
}
#[no_mangle]
extern "C" fn armr_objects_remove(a: &mut Arrays, id: u64) {
    let _ = catch_unwind(AssertUnwindSafe(|| a.objects.remove(id)));
}
#[no_mangle]
extern "C" fn armr_objects_next(a: &mut Arrays) -> u64 {
    catch_unwind(AssertUnwindSafe(|| a.objects.next_release())).unwrap_or(0)
}
