//! The host stages guest reads before taking the JNI lock. The locked
//! commit consumes the batch only after rechecking the class handle.
use super::{jni_abi::Name, space::Space, *};
use crate::files::Files;
use crate::jni::{
    dex_types,
    natives::{NativeProof, Registry},
    payload::Store,
};
use armr_jni::{
    abi::ReadGuest,
    native::{read_records, BindError},
};
use std::{collections::BTreeMap, sync::Arc};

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
#[repr(C)]
struct RegistrationView {
    descriptor: Descriptor,
    package: Name,
    // -1: legacy/unverified, 0: verified instance, 1: verified static.
    declared_static: i32,
}
type CodeCheck = unsafe extern "C" fn(*mut c_void, u64) -> i32;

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
/// Validate the entire decoded batch against real DEX declarations whenever
/// the selected mounted package proves this class. No Java invocation or new
/// native execution authority is introduced. The trusted ELF owner validates
/// each actual aligned guest native target; legacy native profiles keep their
/// previous unverified registration contract.
#[no_mangle]
unsafe extern "C" fn armr_natives_commit_package(
    registry: &mut Registry,
    store: &Store,
    files: *const Files,
    class: Name,
    batch: &mut Batch,
    code_context: *mut c_void,
    code_check: CodeCheck,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(bytes) = (unsafe { class.bytes() }) else {
            return 0;
        };
        let declaration = unsafe { class.text() }
            .and_then(|name| dex_types::registration_class(store, unsafe { files.as_ref() }, name));
        let Some((package, class)) = declaration else {
            return registry
                .commit(bytes, std::mem::take(&mut batch.0))
                .is_ok()
                .into();
        };
        let package: Arc<str> = package.into();
        // One bounded declaration index per batch, not a repeated linear
        // search across large DEX classes for every native method.
        let declarations: BTreeMap<_, _> = class
            .methods
            .iter()
            .filter(|method| method.is_native())
            .map(|method| {
                (
                    (method.name.as_str(), method.descriptor.as_str()),
                    method.is_static(),
                )
            })
            .collect();
        let mut proofs = Vec::with_capacity(batch.0.len());
        for (name, sig, pc) in &batch.0 {
            let Some(&is_static) = declarations.get(&(name.as_str(), sig.as_str())) else {
                return 0;
            };
            if unsafe { code_check(code_context, *pc) } == 0 {
                return 0;
            }
            proofs.push(NativeProof::Dex {
                package: package.clone(),
                is_static,
            });
        }
        // Actual declaring class spelling, exact method descriptors and proof
        // are fixed before any registration/old generation is changed.
        registry
            .commit_with_proof(class.name.as_bytes(), std::mem::take(&mut batch.0), proofs)
            .is_ok()
            .into()
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_natives_dex_proven(store: &Registry, id: u64, generation: u64) -> i32 {
    catch_unwind(|| matches!(store.proof(id, generation), Some(NativeProof::Dex { .. })).into())
        .unwrap_or(0)
}
#[repr(C)]
struct ProvenResolution {
    pc: u64,
    declared_static: i32,
}
/// Resolve only the selected live generation when its exact descriptor,
/// explicitly supplied DEX package and proof still match. Only numeric
/// outputs cross the boundary; no registry span survives this call.
#[no_mangle]
unsafe extern "C" fn armr_natives_resolve_proven(
    store: &Registry,
    id: u64,
    generation: u64,
    descriptor: Descriptor,
    package: Name,
    out: *mut ProvenResolution,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if out.is_null() {
            return 0;
        }
        // SAFETY: these four native spans are borrowed from the locked JNI
        // host for this call only; no guest pointer is dereferenced.
        let views = unsafe {
            (
                descriptor.class.bytes(),
                descriptor.name.bytes(),
                descriptor.signature.bytes(),
                package.bytes(),
            )
        };
        let (Some(class), Some(name), Some(signature), Some(package)) = views else {
            return 0;
        };
        let Some((pc, is_static)) =
            store.resolve_proven(id, generation, class, name, signature, package)
        else {
            return 0;
        };
        // SAFETY: checked non-null above; caller provides one writable result.
        unsafe {
            out.write(ProvenResolution {
                pc,
                declared_static: i32::from(is_static),
            })
        };
        1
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

/// Rich registry snapshot. Legacy entries retain no fabricated package or
/// staticness; DEX proof comes from the same atomic committed entry.
#[no_mangle]
unsafe extern "C" fn armr_natives_list_proven(
    store: &Registry,
    out: *mut RegistrationView,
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
        for (i, entry) in store.iter().enumerate() {
            let (package, declared_static) = match &entry.proof {
                NativeProof::Legacy => (span(&[]), -1),
                NativeProof::Dex { package, is_static } => {
                    (span(package.as_bytes()), i32::from(*is_static))
                }
            };
            let view = RegistrationView {
                descriptor: Descriptor {
                    class: span(&entry.class),
                    name: span(entry.name.as_bytes()),
                    signature: span(entry.signature.as_bytes()),
                },
                package,
                declared_static,
            };
            unsafe { out.add(i).write(view) };
        }
        store.len()
    })
    .unwrap_or(0)
}
