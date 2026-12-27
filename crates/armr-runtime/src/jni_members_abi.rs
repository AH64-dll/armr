//! Member names and descriptors cross as byte spans (JNI modified UTF-8).
use super::{jni_abi::Name, *};
use crate::{
    heap::Heap,
    jni::members::{Key, Members},
};
#[repr(C)]
struct MemberView {
    class: u64,
    backend: u64,
    is_static: i32,
    ty: Name,
    name: Name,
    sig: Name,
}
#[no_mangle]
extern "C" fn armr_members_create() -> *mut Members {
    catch_unwind(|| Box::into_raw(Box::<Members>::default())).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_members_destroy(store: *mut Members) {
    if !store.is_null() {
        // SAFETY: the VM owns this table and calls destroy exactly once.
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { drop(Box::from_raw(store)) }));
    }
}
#[no_mangle]
unsafe extern "C" fn armr_member_id(
    store: &mut Members,
    heap: *const Heap,
    input: MemberView,
) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: host views and optional VM heap live throughout the locked call.
        let (ty, name, sig, heap) = unsafe {
            (
                input.ty.bytes()?,
                input.name.bytes()?,
                input.sig.bytes()?,
                heap.as_ref(),
            )
        };
        let key = Key {
            class: input.class,
            is_static: input.is_static != 0,
            name: name.into(),
            signature: sig.into(),
        };
        match heap {
            Some(heap) => store.intern(heap, key, ty, input.backend),
            None => store.find(&key),
        }
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_member_get(store: &Members, id: u64, out: &mut MemberView) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(m) = store.get(id) else { return 0 };
        // Boxed spans remain stable until this member is removed. C++ copies
        // them under the same JNI lock before calling any backend.
        let view = |b: &[u8]| Name {
            data: b.as_ptr().cast(),
            len: b.len(),
        };
        *out = MemberView {
            class: m.key.class,
            backend: m.backend,
            is_static: m.key.is_static.into(),
            ty: view(&m.class_name),
            name: view(&m.key.name),
            sig: view(&m.key.signature),
        };
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_member_remove(store: &mut Members, heap: &Heap, id: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| store.remove(heap, id) as i32)).unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_member_count(store: &Members) -> usize {
    catch_unwind(|| store.count()).unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_member_first(store: &Members) -> u64 {
    catch_unwind(|| store.first()).unwrap_or(0)
}
