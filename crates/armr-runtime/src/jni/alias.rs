//! Local/global JNI aliases share object identity, never guest handle addresses.
//! Compatibility mode has no tracing collector. Its weak aliases retain payload
//! until deleted; the desktop bridge instead creates a real OpenJDK jweak.
use super::{handles::*, locals::Locals, payload::Store, reference};
use crate::heap::{Heap, Kind};
pub fn make(
    store: &mut Store,
    locals: &mut Locals,
    heap: &Heap,
    thread: u64,
    source: u64,
    target: u32,
    backend: u64,
) -> Option<u64> {
    if thread == 0 || !(1..=3).contains(&target) {
        return None;
    }
    let owned = locals.owner(source) == thread;
    let (k, old) = (if owned { 0 } else { 2 }..4)
        .find_map(|k| store.handles.get(k, source).map(|e| (k, e)))?;
    if (backend == 0) != (old.backend == 0) {
        return None;
    }
    let class = matches!(k, LOCAL_CLASS | GLOBAL_CLASS);
    let entry = Entry {
        identity: old.identity,
        payload: old.payload.clone(),
        backend,
    };
    let address = if backend == 0 {
        let name = std::str::from_utf8(&entry.payload.name).ok()?;
        let kind = if class {
            0
        } else if reference::normalize(name) == "java/lang/String" {
            2
        } else {
            1
        };
        reference::allocate(heap, kind, name, store.text(entry.identity))?
    } else {
        heap.write().alloc(8, 16, Kind::Zero, 0)
    };
    if address == 0 {
        return None;
    }
    let dest = match (target, class) {
        (1, true) => LOCAL_CLASS,
        (1, false) => LOCAL_OBJECT,
        (_, true) => GLOBAL_CLASS,
        (_, false) => GLOBAL_OBJECT,
    };
    // The payload lives under the old identity, so putting this alias never
    // copies the object's mutable data or loses its method/class provenance.
    if store.put(dest, address, entry, &[]).is_none() {
        let _ = heap.write().release(address, false);
        return None;
    }
    if target == 1 {
        locals.track(thread, address);
    }
    if target == 3 {
        store.handles.mark_weak(address);
    }
    Some(address)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jni::payload::Payload;
    fn entry(id: u64, backend: u64) -> Entry<Payload> {
        Entry {
            identity: id,
            backend,
            payload: Payload {
                name: b"Ljava/lang/String;".as_slice().into(),
                method: 4,
            },
        }
    }
    #[test]
    fn cross_thread_promotion_shares_java_state_but_not_handle_ownership() {
        let (mut s, mut l) = (Store::default(), Locals::default());
        let h = Heap::new(0x10000, 16_384, [0; 3]).unwrap();
        let a = 7;
        let b = 8;
        let original = 0x90000;
        s.put(LOCAL_OBJECT, original, entry(original, 0), b"first")
            .unwrap();
        l.track(a, original);
        assert_eq!(make(&mut s, &mut l, &h, b, original, 1, 0), None);
        let g = make(&mut s, &mut l, &h, a, original, 2, 0).unwrap();
        let w = make(&mut s, &mut l, &h, b, g, 3, 0).unwrap();
        let local = make(&mut s, &mut l, &h, b, w, 1, 0).unwrap();
        assert_eq!(
            [
                s.handles.ref_type(local, true),
                s.handles.ref_type(g, false),
                s.handles.ref_type(w, false)
            ],
            [1, 2, 3]
        );
        assert_eq!(s.handles.ref_type(local, false), 0);
        assert_eq!(l.owner(local), b);
        assert!(s.handles.remove(GLOBAL_OBJECT, w, false));
        assert_eq!(s.handles.ref_type(w, false), 0);
        assert!(s.write(local, 0, b"changed"));
        assert_eq!(
            s.text(s.handles.resolve(g, false).unwrap().identity),
            b"changed"
        );
        // Reusing the same numeric address later must not inherit weak provenance.
        s.put(GLOBAL_OBJECT, w, entry(original, 0), b"").unwrap();
        assert_eq!(s.handles.ref_type(w, false), 2);
    }
    #[test]
    fn bad_kind_guest_allocation_and_native_token_mismatch_are_transactional() {
        let (mut s, mut l) = (Store::default(), Locals::default());
        let h = Heap::new(0x10000, 256, [0; 3]).unwrap();
        s.put(GLOBAL_OBJECT, 9, entry(9, 7), b"").unwrap();
        assert_eq!(make(&mut s, &mut l, &h, 1, 9, 1, 0), None);
        assert_eq!(make(&mut s, &mut l, &h, 1, 9, 4, 8), None);
        assert_eq!(make(&mut s, &mut l, &h, 0, 9, 1, 8), None);
        // Deterministic real heap failure, before the guest alias is published.
        h.write().inject = Some(0);
        assert_eq!(make(&mut s, &mut l, &h, 1, 9, 1, 8), None);
        assert_eq!(s.handles.count(LOCAL_OBJECT), 0);
        assert_eq!(s.handles.count(GLOBAL_OBJECT), 1);
        assert_eq!(h.read().count(), 0);
    }
}
