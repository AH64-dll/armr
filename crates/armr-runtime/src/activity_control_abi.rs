//! Live NativeActivity control requests. The NDK exposes a raw guest Activity
//! pointer, so bind only an exact pinned allocation and never rebind a retired
//! numeric address within this process. The requesting guest does not run
//! owner lifecycle callbacks; the real owner observes the pending flag and
//! performs the actual Activity close/recreation protocol outside guest calls.
use crate::{
    call::{Call, Outcome},
    Runtime,
};
use armr_android::native::{GuestWindowDecor, ACTIVITY_BYTES};
use std::{
    collections::BTreeSet,
    sync::{Mutex, MutexGuard},
};

const MAX_ACTIVITY_IDENTITIES: usize = 1024;

#[derive(Clone, Copy)]
struct Binding {
    address: u64,
    allocation: u64,
    owner: u32,
    requested: bool,
    decor: GuestWindowDecor,
    resource_orientation: Option<(u64, u8)>,
}
#[derive(Default)]
struct State {
    live: Option<Binding>,
    // An ABI pointer is only an address. Even a different allocator lifetime
    // at that same address could otherwise make an old guest ref valid again.
    retired: BTreeSet<u64>,
    closed: bool,
}
#[derive(Default)]
pub(crate) struct ActivityControl(Mutex<State>);
impl ActivityControl {
    fn lock(&self) -> Result<MutexGuard<'_, State>, String> {
        let state = self
            .0
            .lock()
            .map_err(|_| "native Activity control state poisoned")?;
        if state.closed {
            return Err("native Activity control already shut down".into());
        }
        Ok(state)
    }
    pub(crate) fn resource_orientation(&self, manager: u64) -> Result<Option<u8>, String> {
        Ok(self
            .lock()?
            .live
            .and_then(|binding| binding.resource_orientation)
            .and_then(|(token, value)| (manager == token).then_some(value)))
    }
    pub(crate) fn shutdown(&self) -> Outcome {
        let mut state = self
            .0
            .lock()
            .map_err(|_| "native Activity control state poisoned")?;
        state.live = None;
        state.retired.clear();
        state.closed = true;
        Ok(())
    }
}
fn thread(runtime: &Runtime) -> Result<u32, String> {
    // The host callback obtains the current *attached guest thread ID*, not
    // a caller-provided pointer or a guessed native thread identifier.
    runtime
        .host
        .thread_id()
        .filter(|&id| id != 0)
        .ok_or_else(|| "NativeActivity control requires an attached guest thread".into())
}
fn allocation(runtime: &Runtime, address: u64) -> Result<u64, String> {
    if address == 0 || address & 7 != 0 {
        return Err("invalid NativeActivity pointer alignment".into());
    }
    // SAFETY: the native host owns the actual pinned guest heap through the
    // runtime lifetime. The checked accessor verifies exact block base, kind,
    // logical extent, permissions, and that allocation's unique lifetime.
    let heap = unsafe { runtime.host.heap.as_ref() }.ok_or("missing NativeActivity guest heap")?;
    heap.read()
        .pinned_activity_id(address, ACTIVITY_BYTES)
        .ok_or_else(|| "NativeActivity pointer is not a live pinned ABI allocation".into())
}
fn same_binding(state: &mut State, address: u64, allocation: u64) -> Result<&mut Binding, String> {
    state
        .live
        .as_mut()
        .filter(|b| b.address == address && b.allocation == allocation)
        .ok_or_else(|| {
            "NativeActivity pointer is stale, unknown, or belongs to a different live instance"
                .into()
        })
}

/// The trusted Activity owner binds before the real onCreate. A second bind
/// requires true old Activity destruction/unbind and a fresh pinned address.
pub(crate) fn bind_activity(
    runtime: &Runtime,
    address: u64,
    viewport: Option<(u64, u32, u32)>,
) -> Result<(), String> {
    let resource_orientation = match viewport {
        Some((manager, width, height)) if manager != 0 => Some((
            manager,
            crate::configuration_abi::orientation(width, height)
                .ok_or("invalid NativeActivity resource viewport")?,
        )),
        None => None,
        _ => return Err("missing NativeActivity resource manager".into()),
    };
    let owner = thread(runtime)?;
    let allocation = allocation(runtime, address)?;
    let mut state = runtime.activity_control.lock()?;
    if state.live.is_some() {
        return Err("a NativeActivity is already bound in this runtime".into());
    }
    if state.retired.contains(&address) {
        return Err(
            "NativeActivity address was already retired; allocate a fresh ABI region".into(),
        );
    }
    if state.retired.len() >= MAX_ACTIVITY_IDENTITIES {
        return Err("NativeActivity recreation identity bound exceeded".into());
    }
    state.live = Some(Binding {
        address,
        allocation,
        owner,
        requested: false,
        decor: GuestWindowDecor::default(),
        resource_orientation,
    });
    Ok(())
}

/// Owner-only pending query. The flag remains true until unbind, including
/// finish from inside entry/onCreate. Repeated queries never invoke callbacks.
pub(crate) fn finish_requested(runtime: &Runtime, address: u64) -> Result<bool, String> {
    let owner = thread(runtime)?;
    let allocation = allocation(runtime, address)?;
    let mut state = runtime.activity_control.lock()?;
    let binding = same_binding(&mut state, address, allocation)?;
    if binding.owner != owner {
        return Err("only the NativeActivity owner can observe lifecycle finish".into());
    }
    Ok(binding.requested)
}

/// Called by the trusted owner after actual destroy, or on terminal failure
/// dropping a partially created Activity. It must not retire a replacement.
/// Even if failure invalidated the heap, clear the matching live identity.
pub(crate) fn unbind_activity(runtime: &Runtime, address: u64) {
    let mut state = match runtime.activity_control.0.lock() {
        Ok(state) => state,
        Err(poisoned) => {
            let mut state = poisoned.into_inner();
            state.live = None;
            state.closed = true;
            return;
        }
    };
    if state.live.as_ref().is_some_and(|b| b.address == address) {
        state.live = None;
        state.retired.insert(address);
    }
}

/// Android NDK ANativeActivity_finish(ANativeActivity*): the caller may be a
/// real attached worker. Post one idempotent request, not synthetic teardown
/// or process exit. The original guest stack must return before owner work.
pub(crate) fn finish(c: &mut Call) -> Outcome {
    let _ = thread(c.runtime)?;
    let address = c.x(0);
    let allocation = allocation(c.runtime, address)?;
    let mut state = c.runtime.activity_control.lock()?;
    same_binding(&mut state, address, allocation)?.requested = true;
    Ok(())
}

/// Any attached guest thread may change decor on the currently live Activity.
pub(crate) fn set_window_flags(c: &mut Call) -> Outcome {
    let _ = thread(c.runtime)?;
    let address = c.x(0);
    let allocation = allocation(c.runtime, address)?;
    let mut state = c.runtime.activity_control.lock()?;
    let binding = same_binding(&mut state, address, allocation)?;
    binding.decor.update(c.x(1) as u32, c.x(2) as u32)?;
    c.trace = Some(format!(
        "activity-window-decor-0x{:x}",
        binding.decor.bits()
    ));
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{
        heap::{Heap, Kind},
        testing::Guest,
        Registers,
    };

    #[test]
    fn actual_pinned_identity_finish_is_pending_and_recreation_refuses_old_refs() {
        let heap = Heap::new(0x4000_0000, 65536, [0; 3]).unwrap();
        let mut guest = Guest::new();
        guest.runtime.host.heap = &heap;
        let runtime = &guest.runtime;
        let old = heap
            .write()
            .alloc(ACTIVITY_BYTES as u64, 16, Kind::Pinned, 0);
        let ordinary = heap
            .write()
            .alloc(ACTIVITY_BYTES as u64, 16, Kind::Normal, 0);
        assert!(bind_activity(runtime, ordinary, None).is_err());
        bind_activity(runtime, old, Some((501, 800, 1200))).unwrap();
        assert_eq!(
            runtime.activity_control.resource_orientation(501).unwrap(),
            Some(1)
        );
        assert_eq!(
            runtime.activity_control.resource_orientation(502).unwrap(),
            None
        );
        assert!(!finish_requested(runtime, old).unwrap());
        let request = |address| {
            let mut regs = Registers::default();
            regs.x[0] = address;
            guest.run("ANativeActivity_finish", &mut regs)
        };
        let decor = |address, add, clear| {
            let mut regs = Registers::default();
            regs.x[..3].copy_from_slice(&[address, add, clear]);
            guest.run("ANativeActivity_setWindowFlags", &mut regs)
        };
        let flags = || {
            runtime
                .activity_control
                .lock()
                .unwrap()
                .live
                .unwrap()
                .decor
                .bits()
        };
        assert_eq!(flags(), 0);
        decor(old, 0x400, 0x400).unwrap();
        assert_eq!(flags(), 0x400);
        assert!(decor(old, 0, 0x2400).is_err()); // no partial application
        assert!(decor(ordinary, 0, 0x400).is_err());
        assert_eq!(flags(), 0x400);
        decor(old, 0, 0x400).unwrap();
        assert_eq!(flags(), 0);
        decor(old, 0x400, 0).unwrap();
        assert!(request(old + 8).is_err());
        assert!(request(ordinary).is_err());
        request(old).unwrap();
        request(old).unwrap();
        assert!(finish_requested(runtime, old).unwrap());
        assert!(finish_requested(runtime, old).unwrap());
        // Preserve old pointer identity while a newly allocated Activity is
        // registered, as the real recreation host does until quiescence.
        unbind_activity(runtime, old);
        assert!(request(old).is_err());
        assert!(bind_activity(runtime, old, None).is_err());
        let new = heap
            .write()
            .alloc(ACTIVITY_BYTES as u64, 16, Kind::Pinned, 0);
        assert_ne!(old, new);
        bind_activity(runtime, new, Some((502, 1200, 800))).unwrap();
        assert_eq!(
            runtime.activity_control.resource_orientation(501).unwrap(),
            None
        );
        assert_eq!(
            runtime.activity_control.resource_orientation(502).unwrap(),
            Some(2)
        );
        assert!(!finish_requested(runtime, new).unwrap());
        assert_eq!(flags(), 0);
        assert!(decor(old, 0x400, 0).is_err());
        assert!(request(old).is_err());
        unbind_activity(runtime, old); // must not clear the replacement
        request(new).unwrap();
        assert!(finish_requested(runtime, new).unwrap());
        heap.write().release(new, true).unwrap(); // host invalidated allocation
        assert!(request(new).is_err());
        unbind_activity(runtime, new);
        runtime.activity_control.shutdown().unwrap();
        assert!(request(old).is_err());
        assert!(bind_activity(runtime, old, None).is_err());
    }
}
