//! Copies, never pointers into host Java/Rust memory. Spec modes zero, COMMIT
//! and ABORT are deliberately distinct. Critical arrays are not supported.
use crate::Fault;
use armr_jni::{
    array::Element,
    vm::{ArrayLease, Env, Ref, ThreadKey, Vm},
};
use armr_memory::{heap::GuestHeap, AddressSpace};
use std::collections::HashMap;
#[derive(Clone, Copy)]
pub(super) enum Op {
    Get(Element),
    Release(Element),
}
pub(super) fn operation(slot: u16) -> Option<Op> {
    Some(match slot {
        184 => Op::Get(Element::Byte),
        187 => Op::Get(Element::Int),
        188 => Op::Get(Element::Long),
        192 => Op::Release(Element::Byte),
        195 => Op::Release(Element::Int),
        196 => Op::Release(Element::Long),
        _ => return None,
    })
}
struct Live {
    lease: ArrayLease,
    len: usize,
    allocation: u64,
}
#[derive(Default)]
pub(super) struct Elements {
    live: HashMap<u64, Live>,
}
const MAX_BYTES: usize = 1024 * 1024;
fn bad() -> Fault {
    Fault::Service("invalid guest JNI array elements lease")
}
impl Elements {
    /// Cancelling the process discards uncommitted guest copies. Never free a
    /// replacement mapping and never call guest code during this cleanup.
    pub(super) fn discard(&mut self, heap: &mut GuestHeap, mem: &mut AddressSpace) -> usize {
        let mut stale = 0;
        for (ptr, l) in self.live.drain() {
            if mem.allocation_id(ptr, l.len.max(1)) != Ok(l.allocation)
                || heap.unpin(mem, ptr).is_err()
            {
                stale += 1;
            }
        }
        stale
    }
    pub(super) fn count(&self) -> usize {
        self.live.len()
    }
    pub(super) fn call(
        &mut self,
        vm: &Vm,
        te: (ThreadKey, Env),
        op: Op,
        args: [u64; 3],
        heap: &mut GuestHeap,
        mem: &mut AddressSpace,
    ) -> Result<u64, Fault> {
        let (t, e) = te;
        let r = Ref::from_raw(args[0]);
        match op {
            Op::Get(kind) => {
                let flag = args[1];
                if self.live.len() >= 4096 || (flag != 0 && mem.check_write(flag, 1).is_err()) {
                    return Err(bad());
                }
                let (lease, bytes) = vm.array_copy(t, e, r, kind, MAX_BYTES).map_err(|_| bad())?;
                // C receives an addressable token even for a zero-length array.
                let size = bytes.len().max(1);
                let ptr = heap.pin(mem, size as u64).map_err(|_| bad())?;
                let result = (|| {
                    if self.live.contains_key(&ptr) {
                        return Err(bad());
                    }
                    if !bytes.is_empty() {
                        mem.write(ptr, &bytes).map_err(|_| bad())?
                    }
                    let allocation = mem.allocation_id(ptr, size).map_err(|_| bad())?;
                    if flag != 0 {
                        mem.write(flag, &[1]).map_err(|_| bad())?
                    }
                    self.live.insert(
                        ptr,
                        Live {
                            lease,
                            len: bytes.len(),
                            allocation,
                        },
                    );
                    Ok(ptr)
                })();
                if result.is_err() {
                    let _ = heap.unpin(mem, ptr);
                }
                result
            }
            Op::Release(kind) => {
                let ptr = args[1];
                let mode = args[2] as i32;
                if !(0..=2).contains(&mode) {
                    return Err(bad());
                }
                let active = self.live.get(&ptr).ok_or_else(bad)?;
                active
                    .lease
                    .validate(vm, t, e, r, kind)
                    .map_err(|_| bad())?;
                if mem.allocation_id(ptr, active.len.max(1)) != Ok(active.allocation) {
                    return Err(bad());
                }
                if mode != 2 {
                    let mut bytes = vec![0; active.len];
                    if !bytes.is_empty() {
                        mem.read(ptr, &mut bytes).map_err(|_| bad())?
                    }
                    active
                        .lease
                        .copy_back(vm, te, r, kind, &bytes)
                        .map_err(|_| bad())?;
                }
                if mode != 1 {
                    heap.unpin(mem, ptr).map_err(|_| bad())?;
                    self.live.remove(&ptr);
                }
                Ok(0)
            }
        }
    }
}
