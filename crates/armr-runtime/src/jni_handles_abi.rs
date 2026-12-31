//! Borrowed spans are valid under the host JNI mutex until mutation.
use super::{jni_abi::Name, *};
use crate::jni::{
    handles::Entry,
    payload::{Payload, Store},
};
#[no_mangle]
extern "C" fn armr_jni_direct_buffer(
    store: &mut Store,
    locals: &std::sync::Mutex<crate::jni::locals::Locals>,
    heap: &crate::heap::Heap,
    thread: u64,
    slot: u32,
    source: u64,
    capacity: u64,
) -> u64 {
    let invalid = if slot == 231 { u64::MAX } else { 0 };
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut locals) = locals.lock() else {
            return invalid;
        };
        crate::jni::direct::invoke(store, &mut locals, heap, thread, slot, source, capacity)
    }))
    .unwrap_or(invalid)
}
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
struct View {
    identity: u64,
    backend: u64,
    method: u64,
    name: Name,
    value: Name,
}
impl View {
    fn set(&mut self, p: &Store, e: &Entry<Payload>) {
        let span = |b: &[u8]| Name {
            data: b.as_ptr().cast(),
            len: b.len(),
        };
        self.identity = e.identity;
        self.backend = e.backend;
        self.method = e.payload.method;
        self.name = span(&e.payload.name);
        self.value = span(p.text(e.identity));
    }
}
#[no_mangle]
unsafe extern "C" fn armr_refs_put(p: &mut Store, kind: u32, address: u64, v: View) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: both spans borrow the input record for this call only.
        let (name, value) = unsafe { (v.name.bytes()?, v.value.bytes()?) };
        p.put(
            kind as usize,
            address,
            Entry {
                identity: v.identity,
                backend: v.backend,
                payload: Payload {
                    method: v.method,
                    name: name.into(),
                },
            },
            value,
        )
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_jni_ref_type(
    p: &Store,
    locals: &std::sync::Mutex<crate::jni::locals::Locals>,
    thread: u64,
    source: u64,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if thread == 0 {
            return 0;
        }
        p.handles
            .ref_type(source, locals.lock().unwrap().owner(source) == thread)
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_jni_alias(
    p: &mut Store,
    locals: &std::sync::Mutex<crate::jni::locals::Locals>,
    heap: &crate::heap::Heap,
    thread: u64,
    source: u64,
    target: u32,
    backend: u64,
) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        crate::jni::alias::make(
            p,
            &mut locals.lock().unwrap(),
            heap,
            thread,
            source,
            target,
            backend,
        )
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_refs_get(p: &Store, kind: u32, address: u64, out: &mut View) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(entry) = p.handles.get(kind as usize, address) else {
            return 0;
        };
        out.set(p, entry);
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_refs_object(p: &Store, name: Name, out: &mut View) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the caller holds the class name for this lookup.
        let Some(name) = (unsafe { name.bytes() }) else {
            return 0;
        };
        let Some(e) = p.handles.find_object(|v| {
            let n = &v.name[..];
            n == name || n.strip_prefix(b"L").and_then(|x| x.strip_suffix(b";")) == Some(name)
        }) else {
            return 0;
        };
        out.set(p, e);
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_refs_write(p: &mut Store, address: u64, op: u32, text: Name) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: text borrows a native copy independent of the Rust store.
        unsafe { text.bytes() }.is_some_and(|b| p.write(address, op, b)) as i32
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_refs_clear_backend(p: &mut Store, kind: u32, address: u64) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        p.handles.clear_backend(kind as usize, address)
    }));
}
#[no_mangle]
extern "C" fn armr_refs_query(p: &Store, op: u32, kind: u32, address: u64) -> u64 {
    catch_unwind(AssertUnwindSafe(|| match op {
        0 => p.handles.count(kind as usize) as u64,
        1 => p.handles.first(kind as usize),
        2 => p.handles.live(address).into(),
        3 => p.handles.deleted(address).into(),
        4 => p.handles.pinned(),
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
        let Some(entry) = p.handles.resolve(address, owned != 0) else {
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
            4 => p.handles.unpin(address),
            5 => p.reset(),
            6 => p.reclaim(address),
            _ => p.handles.remove(kind as usize, address, pin != 0),
        }) as i32
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_refs_next_retained(p: &mut Store) -> u64 {
    catch_unwind(AssertUnwindSafe(|| p.intent_data.next_release())).unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_refs_append(
    p: &mut Store,
    receiver: u64,
    signature: Name,
    raw: u64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: signature borrows the dispatcher's member snapshot.
        unsafe { signature.text() }
            .is_some_and(|s| crate::jni::string_builder::append(p, receiver, s, raw)) as i32
    }))
    .unwrap_or(0)
}
