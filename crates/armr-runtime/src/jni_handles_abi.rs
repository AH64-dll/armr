//! The remaining C++ dispatchers borrow stable native records, including
//! std::string pointers. Rust owns each record and calls its typed destructor
//! once on erase, rejected insertion or runtime destruction.
use super::{jni_abi::Name, *};
use crate::jni::handles::{Entry, Handles};
type Delete = unsafe extern "C" fn(*mut c_void);
struct Native {
    ptr: *mut c_void,
    delete: Delete,
}
impl Drop for Native {
    fn drop(&mut self) {
        // SAFETY: put transfers one non-null allocation and its matching
        // noexcept deleter. It is never cloned or returned to the host.
        unsafe { (self.delete)(self.ptr) }
    }
}
type Store = Handles<Native>;
#[no_mangle]
extern "C" fn armr_refs_create() -> *mut Store {
    catch_unwind(|| Box::into_raw(Box::<Store>::default())).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_refs_destroy(p: *mut Store) {
    if !p.is_null() {
        // SAFETY: unique host owner after final guest shutdown.
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { drop(Box::from_raw(p)) }));
    }
}
#[repr(C)]
struct Input {
    address: u64,
    identity: u64,
    backend: u64,
    name: Name,
    ptr: *mut c_void,
    delete: Delete,
}
#[no_mangle]
unsafe extern "C" fn armr_refs_put(p: &mut Store, kind: u32, v: Input) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        if v.ptr.is_null() {
            return 0;
        }
        let payload = Native {
            ptr: v.ptr,
            delete: v.delete,
        };
        // SAFETY: name borrows bytes of the stable native record.
        let Some(bytes) = (unsafe { v.name.bytes() }) else {
            return 0;
        };
        p.insert(
            kind as usize,
            v.address,
            bytes,
            Entry {
                identity: v.identity,
                backend: v.backend,
                payload,
            },
        )
        .unwrap_or(0)
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_refs_get(p: &Store, kind: u32, address: u64) -> *mut c_void {
    catch_unwind(AssertUnwindSafe(|| {
        p.get(kind as usize, address).map(|e| e.payload.ptr)
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_refs_object(
    p: &Store,
    predicate: unsafe extern "C" fn(*const c_void) -> i32,
) -> *mut c_void {
    catch_unwind(AssertUnwindSafe(|| {
        p.find_object(|v| {
            // SAFETY: only object records reach this synchronous read-only predicate.
            unsafe { predicate(v.ptr) != 0 }
        })
        .map(|v| v.ptr)
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
extern "C" fn armr_refs_query(p: &Store, op: u32, kind: u32, address: u64) -> u64 {
    catch_unwind(AssertUnwindSafe(|| match op {
        0 => p.count(kind as usize) as u64,
        1 => p.first(kind as usize),
        2 => p.live(address).into(),
        3 => p.deleted(address).into(),
        4 => p.pinned(),
        _ => 0,
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_refs_resolve(
    p: &Store,
    address: u64,
    owned: i32,
    backend: i32,
    out: &mut u64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(entry) = p.resolve(address, owned != 0) else {
            return 0;
        };
        *out = if backend != 0 {
            entry.backend
        } else {
            entry.identity
        };
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_refs_remove(p: &mut Store, kind: u32, address: u64, pin: i32) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        (match kind {
            4 => p.unpin(address),
            5 => p.reset(),
            _ => p.remove(kind as usize, address, pin != 0),
        }) as i32
    }))
    .unwrap_or(0)
}
