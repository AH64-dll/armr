//! The host stages guest reads before taking the JNI lock. The locked
//! commit consumes the batch only after rechecking the class handle.
use super::{jni_abi::Name, space::Space, *};
use crate::jni::natives::Registry;
use armr_jni::{
    abi::ReadGuest,
    native::{read_records, BindError},
};

struct Batch(Vec<(String, String, u64)>);
impl ReadGuest for Space {
    fn read(&self, address: u64, bytes: &mut [u8]) -> bool {
        crate::jni::arrays::Memory::read(self, address, bytes)
    }
}
#[repr(C)]
struct Descriptor {
    class: Name,
    name: Name,
    signature: Name,
}

#[no_mangle]
extern "C" fn armr_natives_create() -> *mut Registry {
    catch_unwind(|| Box::into_raw(Box::<Registry>::default())).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_natives_destroy(store: *mut Registry) {
    if !store.is_null() {
        // SAFETY: unique VM-owned registry returned by create.
        let _ = catch_unwind(|| unsafe { drop(Box::from_raw(store)) });
    }
}
#[no_mangle]
extern "C" fn armr_natives_stage(mem: &Space, base: u64, count: i32, out: &mut *mut Batch) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        match read_records((base, count), mem) {
            Ok(records) => {
                *out = Box::into_raw(Box::new(Batch(records)));
                1
            }
            Err(BindError::Memory(_)) => -1,
            Err(_) => 0,
        }
    }))
    .unwrap_or(-1)
}
#[no_mangle]
unsafe extern "C" fn armr_natives_discard(batch: *mut Batch) {
    if !batch.is_null() {
        // SAFETY: host releases the batch once, including failed class checks.
        let _ = catch_unwind(|| unsafe { drop(Box::from_raw(batch)) });
    }
}
#[no_mangle]
unsafe extern "C" fn armr_natives_commit(
    store: &mut Registry,
    class: Name,
    batch: &mut Batch,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: class bytes are stable under the caller's JNI lock.
        let Some(class) = (unsafe { class.bytes() }) else {
            return 0;
        };
        store
            .commit(class, std::mem::take(&mut batch.0))
            .is_ok()
            .into()
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_natives_remove(store: &mut Registry, class: Name) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: null requests a VM reset, otherwise a locked class view.
        if class.data.is_null() {
            store.remove(None);
        } else if let Some(c) = unsafe { class.bytes() } {
            store.remove(Some(c));
        } else {
            return 0;
        }
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_natives_find(
    store: &Registry,
    key: Descriptor,
    generation: &mut u64,
) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: all three spans are borrowed for this call.
        let (class, name, sig) = unsafe {
            (
                key.class.bytes()?,
                key.name.bytes()?,
                key.signature.bytes()?,
            )
        };
        let (id, g) = store.find(class, name, sig)?;
        *generation = g;
        Some(id)
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_natives_resolve(store: &Registry, id: u64, generation: u64) -> u64 {
    catch_unwind(|| store.resolve(id, generation))
        .ok()
        .flatten()
        .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_natives_list(
    store: &Registry,
    out: *mut Descriptor,
    capacity: usize,
) -> usize {
    catch_unwind(|| {
        if out.is_null() || capacity < store.len() {
            return store.len();
        }
        let span = |b: &[u8]| Name {
            data: b.as_ptr().cast(),
            len: b.len(),
        };
        for (i, e) in store.iter().enumerate() {
            let d = Descriptor {
                class: span(&e.class),
                name: span(e.name.as_bytes()),
                signature: span(e.signature.as_bytes()),
            };
            // SAFETY: host reserves capacity descriptors, copying all spans before unlock.
            unsafe { out.add(i).write(d) };
        }
        store.len()
    })
    .unwrap_or(0)
}
