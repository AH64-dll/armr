//! Runtime ownership of JavaVM/JNIEnv guest objects. Resolve import names once
//! against the immutable live registry. Each attachment gets its own pinned
//! table copy, so writes through one guest JNIEnv cannot modify other threads.
use super::table::{slot, Slot};
use crate::{
    heap::{Heap, Kind, WritePolicy},
    registry::Registry,
};
use armr_jni::table::SLOT_COUNT;
use std::{
    collections::HashMap,
    panic::{catch_unwind, AssertUnwindSafe},
    ptr,
};

const VM_SLOTS: usize = 8;
const HEADER: usize = 16; // functions pointer, then the inline ExceptionCheck flag
struct VmTables {
    vm: u64,
    image: Vec<u8>,
    envs: HashMap<u64, u64>,
}

fn image(registry: &Registry, vm: bool, count: usize) -> Option<Vec<u8>> {
    if !registry.sealed {
        return None;
    }
    let mut bytes = Vec::with_capacity(count * 8);
    for n in 0..count {
        let entry = slot(vm, n)?;
        let addr = match entry {
            Slot::Reserved => 0,
            _ => registry.resolve(&entry.name(), true)?,
        };
        bytes.extend_from_slice(&addr.to_le_bytes());
    }
    Some(bytes)
}

fn unpin(heap: &Heap, address: u64) -> bool {
    // A transient metadata allocation fault is retryable (and only metadata
    // that has not been removed yet can error). Keep ownership on failure.
    let mut state = heap.write();
    state.release(address, true).is_ok() || state.release(address, true).is_ok()
}

fn publish(heap: &Heap, data: &[u8]) -> Option<u64> {
    // Prepare all host memory before acquiring guest ownership.
    let mut bytes = vec![0; HEADER + data.len()];
    bytes[HEADER..].copy_from_slice(data);
    let address = heap.write().alloc(bytes.len() as u64, 16, Kind::Pinned, 0);
    if address == 0 {
        return None;
    }
    // Heap creation checked base+size; this allocation includes HEADER.
    bytes[..8].copy_from_slice(&(address + HEADER as u64).to_le_bytes());
    if heap.store(address, &bytes, None, WritePolicy::Checked, None, None) == 0 {
        let _ = unpin(heap, address);
        return None;
    }
    Some(address)
}

impl VmTables {
    fn new(heap: &Heap, registry: &Registry) -> Option<Self> {
        let vm_image = image(registry, true, VM_SLOTS)?;
        let image = image(registry, false, SLOT_COUNT)?;
        Some(Self {
            vm: publish(heap, &vm_image)?,
            image,
            envs: HashMap::new(),
        })
    }
    fn get(&self, thread: u64) -> u64 {
        self.envs.get(&thread).copied().unwrap_or(0)
    }
    fn attach(&mut self, heap: &Heap, thread: u64) -> Option<u64> {
        if thread == 0 || self.vm == 0 {
            return None;
        }
        if let Some(&env) = self.envs.get(&thread) {
            return Some(env);
        }
        self.envs.try_reserve(1).ok()?;
        let env = publish(heap, &self.image)?;
        self.envs.insert(thread, env);
        Some(env)
    }
    fn detach(&mut self, heap: &Heap, thread: u64) -> bool {
        let Some(&env) = self.envs.get(&thread) else {
            return false;
        };
        if !unpin(heap, env) {
            return false;
        }
        self.envs.remove(&thread);
        true
    }
    fn stop(&mut self, heap: &Heap) -> bool {
        if self.vm == 0 || !self.envs.is_empty() || !unpin(heap, self.vm) {
            return false;
        }
        self.vm = 0;
        true
    }
}

// The C++ GuestJni mutex serializes all calls on this handle; all guest
// workers stop before destroy. Heap is supplied per call, never retained.
#[no_mangle]
extern "C" fn armr_jni_vm_create(heap: Option<&Heap>, reg: Option<&Registry>) -> *mut VmTables {
    catch_unwind(AssertUnwindSafe(|| {
        VmTables::new(heap?, reg?).map(|t| Box::into_raw(Box::new(t)))
    }))
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}

#[no_mangle]
unsafe extern "C" fn armr_jni_vm_destroy(vm: *mut VmTables, heap: Option<&Heap>) {
    if vm.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the single native owner consumes its handle after all calls.
        let mut vm = unsafe { Box::from_raw(vm) };
        if let Some(heap) = heap {
            for (_, env) in vm.envs.drain() {
                let _ = unpin(heap, env);
            }
            let _ = unpin(heap, vm.vm);
        }
    }));
}

#[no_mangle]
extern "C" fn armr_jni_env_get(vm: Option<&VmTables>, thread: u64) -> u64 {
    vm.map_or(0, |v| if thread == 0 { v.vm } else { v.get(thread) })
}
#[no_mangle]
extern "C" fn armr_jni_env_count(vm: Option<&VmTables>) -> usize {
    vm.map_or(0, |v| v.envs.len())
}
#[no_mangle]
extern "C" fn armr_jni_env_attach(vm: Option<&mut VmTables>, heap: &Heap, thread: u64) -> u64 {
    catch_unwind(AssertUnwindSafe(|| vm?.attach(heap, thread)))
        .ok()
        .flatten()
        .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_jni_env_detach(vm: Option<&mut VmTables>, heap: &Heap, thread: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        vm.is_some_and(|v| v.detach(heap, thread))
    }))
    .unwrap_or(false)
    .into()
}
#[no_mangle]
extern "C" fn armr_jni_vm_stop(vm: Option<&mut VmTables>, heap: &Heap) -> i32 {
    catch_unwind(AssertUnwindSafe(|| vm.is_some_and(|v| v.stop(heap))))
        .unwrap_or(false)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Entry;
    fn registry(skip: Option<&str>) -> Registry {
        let mut reg = Registry::new(0x700000, 1024, false);
        for (vm, count) in [(true, VM_SLOTS), (false, SLOT_COUNT)] {
            for i in 0..count {
                let s = slot(vm, i).unwrap();
                if matches!(s, Slot::Reserved) {
                    continue;
                }
                let name = s.name();
                if skip != Some(name.as_ref()) && !reg.contains(&name) {
                    reg.register(&name, Entry::Handler).unwrap();
                }
            }
        }
        reg.seal().unwrap();
        reg
    }
    fn read(heap: &Heap, addr: u64) -> u64 {
        let mut bytes = [0; 8];
        assert_ne!(heap.load(addr, &mut bytes, None, false, None), 0);
        u64::from_le_bytes(bytes)
    }
    #[test]
    fn live_slot_images_are_isolated_and_guest_tables_stay_pinned() {
        let heap = Heap::new(0x10000, 65536, [0; 3]).unwrap();
        let reg = registry(None);
        let mut t = VmTables::new(&heap, &reg).unwrap();
        let vm = read(&heap, t.vm);
        assert_eq!(read(&heap, vm), 0);
        assert_eq!(
            read(&heap, vm + 7 * 8),
            reg.resolve("__isomr_jvm_attach_daemon", true).unwrap()
        );
        assert_eq!(t.attach(&heap, 0), None);
        let a = t.attach(&heap, 10).unwrap();
        let b = t.attach(&heap, 20).unwrap();
        assert_eq!(t.attach(&heap, 10), Some(a));
        assert_ne!(a, b);
        assert_eq!(heap.read().count(), 3);
        let at = read(&heap, a);
        let bt = read(&heap, b);
        assert_ne!(at, bt);
        for i in 0..SLOT_COUNT {
            let s = slot(false, i).unwrap();
            let want = if matches!(s, Slot::Reserved) {
                0
            } else {
                reg.resolve(&s.name(), true).unwrap()
            };
            assert_eq!(read(&heap, at + i as u64 * 8), want);
            assert_eq!(read(&heap, bt + i as u64 * 8), want);
        }
        assert_ne!(
            heap.store(a + 8, &[1], None, WritePolicy::Checked, None, None),
            0
        );
        assert_eq!(read(&heap, b + 8), 0);
        assert!(heap.write().release(a, false).is_err());
        assert!(!t.stop(&heap));
        assert!(t.detach(&heap, 20));
        assert!(!t.detach(&heap, 20));
        assert_eq!(t.get(20), 0);
        heap.write().inject = Some(0);
        assert!(t.detach(&heap, 10));
        assert!(t.stop(&heap));
        assert_eq!(heap.read().count(), 0);
        assert_eq!(t.attach(&heap, 10), None);
    }
    #[test]
    fn incomplete_registry_and_out_of_memory_do_not_publish_partial_bindings() {
        let tiny = Heap::new(0x10000, 256, [0; 3]).unwrap();
        let empty = Registry::new(0x700000, 1024, false);
        assert!(VmTables::new(&tiny, &empty).is_none());
        assert!(VmTables::new(&tiny, &registry(Some("__isomr_jni_get_version"))).is_none());
        assert_eq!(tiny.read().count(), 0);
        let mut vm = VmTables::new(&tiny, &registry(None)).unwrap();
        assert_eq!(vm.attach(&tiny, 9), None);
        assert_eq!(vm.get(9), 0);
        assert_eq!(tiny.read().count(), 1);
        assert!(vm.stop(&tiny));
        assert_eq!(tiny.read().count(), 0);
    }
}
