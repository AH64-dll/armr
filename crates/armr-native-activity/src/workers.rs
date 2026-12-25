//! Opt-in shared JavaVM for guest pthreads. A checked host thread receipt,
//! not a guest register value, identifies the caller. No ART/JVM is implied.
use armr_bionic::workers::{HookError, ThreadHooks};
use armr_cpu::owned::{shared::Machine, Registers};
use armr_jni::{
    abi::ReadGuest,
    dispatch::{call, WriteGuest},
    invocation::{Invocation, JVM_TRAP},
    table::{GuestTable, SLOT_COUNT, TRAP},
    vm::{Env, Ref, RefKind, ThreadKey, Vm, JNI_VERSION, THROWABLE_CLASSES},
};
use armr_memory::{batch::Batch, AddressSpace, MappingKey, Permissions};
use std::{collections::BTreeMap, sync::Mutex};
const P: u64 = 4096;
const MAX_THREADS: usize = 64;
const MAX_BINDINGS: usize = 4096;
const E_BYTES: usize = 8 + 8 * SLOT_COUNT;
struct Mem<'a>(&'a mut AddressSpace);
impl ReadGuest for Mem<'_> {
    fn read(&self, a: u64, out: &mut [u8]) -> bool {
        self.0.read(a, out).is_ok()
    }
}
impl WriteGuest for Mem<'_> {
    fn write(&mut self, a: u64, b: &[u8]) -> bool {
        self.0.write(a, b).is_ok()
    }
}
struct EnvBinding {
    addr: u64,
    e: Env,
    table: GuestTable,
    image: Batch,
}
struct Owner {
    tp: u64,
    key: MappingKey,
    bind: Option<EnvBinding>,
    root: bool,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observed {
    pub workers_admitted: usize,
    pub worker_attaches: usize,
    pub guest_detaches: usize,
    pub worker_finishes: usize,
    pub implicit_detaches: usize,
    pub active: usize,
    pub references: usize,
}
struct Inner {
    vm: Vm,
    closed: bool,
    activity: Option<(u32, Ref)>,
    owners: BTreeMap<u32, Owner>,
    serial: usize,
    obs: Observed,
}
pub struct WorkerVm {
    ptr: u64,
    stubs: u64,
    arena: u64,
    inv: Invocation,
    image: Batch,
    s: Mutex<Inner>,
}
impl WorkerVm {
    pub fn install(mem: &mut AddressSpace, ptr: u64, arena: u64) -> Result<Self, HookError> {
        let end = ptr.checked_add(3 * P).ok_or(HookError::Memory)?;
        let max = arena
            .checked_add(MAX_BINDINGS as u64 * P)
            .ok_or(HookError::Memory)?;
        if ptr == 0 || arena == 0 || ptr % P != 0 || arena % P != 0 || !(end <= arena || max <= ptr)
        {
            return Err(HookError::Memory);
        }
        let inv = Invocation::new(ptr, ptr + P).map_err(|_| HookError::State)?;
        let mut tmp = AddressSpace::new(3 * P as usize, 3);
        for (a, per, b) in [
            (ptr, Permissions::R, inv.data()),
            (ptr + P, Permissions::RX, inv.stubs()),
            (ptr + 2 * P, Permissions::RX, GuestTable::stub_image()),
        ] {
            tmp.map(a, b.len(), per, &b)
                .map_err(|_| HookError::Memory)?;
        }
        let mut vm = Vm::new();
        for c in [
            "[B",
            "[I",
            "[J",
            "java/lang/Class",
            "java/lang/Object",
            "java/lang/String",
            "android/app/NativeActivity",
        ]
        .into_iter()
        .chain(THROWABLE_CLASSES.iter().copied())
        {
            vm.register_class(c).map_err(|_| HookError::State)?;
        }
        let image = mem.install_batch(tmp).map_err(|_| HookError::Memory)?;
        Ok(Self {
            ptr,
            stubs: ptr + 2 * P,
            arena,
            inv,
            image,
            s: Mutex::new(Inner {
                vm,
                closed: false,
                activity: None,
                owners: BTreeMap::new(),
                serial: 0,
                obs: Observed::default(),
            }),
        })
    }
    pub fn pointer(&self) -> u64 {
        self.ptr
    }
    pub fn observed(&self) -> Result<Observed, HookError> {
        let s = self.s.lock().map_err(|_| HookError::State)?;
        let mut o = s.obs;
        o.active = s.owners.len();
        o.references = s.vm.reference_count();
        Ok(o)
    }
    fn image_ok(&self, m: &AddressSpace) -> bool {
        m.validate_batch(&self.image).is_ok()
            && m.permissions(self.ptr, 72) == Ok(Permissions::R)
            && m.permissions(self.ptr + P, 64) == Ok(Permissions::RX)
            && m.permissions(self.stubs, 8 * SLOT_COUNT) == Ok(Permissions::RX)
    }
    fn admit_kind(&self, tid: u32, tp: u64, m: &Machine, root: bool) -> Result<(), HookError> {
        let mut s = self.s.lock().map_err(|_| HookError::State)?;
        if s.closed
            || tid == 0
            || tp == 0
            || s.owners.len() >= MAX_THREADS
            || s.owners.contains_key(&tid)
            || s.owners.values().any(|v| v.tp == tp || root && v.root)
        {
            return Err(HookError::State);
        }
        let key = m
            .inspect(|a| {
                if self.image_ok(a) && a.check_write(tp, 64).is_ok() {
                    a.mapping_key(tp, 64).ok()
                } else {
                    None
                }
            })
            .map_err(|_| HookError::Memory)?
            .ok_or(HookError::Memory)?;
        s.owners.insert(
            tid,
            Owner {
                tp,
                key,
                bind: None,
                root,
            },
        );
        if !root {
            s.obs.workers_admitted += 1
        }
        Ok(())
    }
    pub fn admit_primary(&self, tid: u32, tp: u64, m: &Machine) -> Result<(), HookError> {
        self.admit_kind(tid, tp, m, true)?;
        let mut s = self.s.lock().map_err(|_| HookError::State)?;
        let result = m
            .edit(|mem| self.attach(&mut s, tid, mem))
            .map_err(|_| HookError::Memory)
            .and_then(|r| r);
        if let Err(e) = result {
            s.owners.remove(&tid);
            return Err(e);
        }
        Ok(())
    }
    fn attach(&self, s: &mut Inner, tid: u32, m: &mut AddressSpace) -> Result<u64, HookError> {
        if let Some(b) = s.owners.get(&tid).ok_or(HookError::State)?.bind.as_ref() {
            Self::validate_env(b, m)?;
            return Ok(b.addr);
        }
        if s.serial >= MAX_BINDINGS {
            return Err(HookError::State);
        }
        let addr = self.arena + s.serial as u64 * P;
        let t = ThreadKey(u64::from(tid));
        let e = s.vm.attach(t).map_err(|_| HookError::State)?;
        let r = (|| {
            let table = GuestTable::new(addr, self.stubs, t, e).map_err(|_| HookError::State)?;
            let data = table.object_and_table();
            let mut v = AddressSpace::new(data.len(), 1);
            v.map(addr, data.len(), Permissions::R, &data)
                .map_err(|_| HookError::Memory)?;
            let image = m.install_batch(v).map_err(|_| HookError::Memory)?;
            Ok::<_, HookError>(EnvBinding {
                addr,
                e,
                table,
                image,
            })
        })();
        match r {
            Ok(b) => {
                let o = s.owners.get_mut(&tid).ok_or(HookError::State)?;
                o.bind = Some(b);
                s.serial += 1;
                if !o.root {
                    s.obs.worker_attaches += 1
                }
                Ok(addr)
            }
            Err(err) => {
                s.vm.detach(t, e).map_err(|_| HookError::State)?;
                Err(err)
            }
        }
    }
    fn validate_env(b: &EnvBinding, m: &AddressSpace) -> Result<(), HookError> {
        m.validate_batch(&b.image).map_err(|_| HookError::Memory)?;
        if m.permissions(b.addr, E_BYTES) != Ok(Permissions::R) {
            return Err(HookError::Memory);
        }
        Ok(())
    }
    fn detach(s: &mut Inner, tid: u32, m: &mut AddressSpace) -> Result<bool, HookError> {
        let o = s.owners.get_mut(&tid).ok_or(HookError::State)?;
        let Some(b) = o.bind.as_ref() else {
            return Ok(false);
        };
        Self::validate_env(b, m)?;
        m.remove_batch(&b.image).map_err(|_| HookError::Memory)?;
        s.vm.detach(ThreadKey(u64::from(tid)), b.e)
            .map_err(|_| HookError::State)?;
        o.bind = None;
        Ok(true)
    }
    fn release(&self, tid: u32, tp: u64, m: &Machine, root: bool) -> Result<(), HookError> {
        let mut s = self.s.lock().map_err(|_| HookError::State)?;
        let o = s.owners.get(&tid).ok_or(HookError::State)?;
        if o.root != root || o.tp != tp || (root && (s.owners.len() != 1 || s.activity.is_some())) {
            return Err(HookError::State);
        }
        let had = m
            .edit(|mem| {
                if !s.owners[&tid].key.matches(mem, tp, 64) {
                    return Err(HookError::Memory);
                }
                Self::detach(&mut s, tid, mem)
            })
            .map_err(|_| HookError::Memory)??;
        s.owners.remove(&tid);
        if !root {
            s.obs.worker_finishes += 1;
            if had {
                s.obs.implicit_detaches += 1
            }
        }
        Ok(())
    }
    pub fn retire_primary(&self, tid: u32, tp: u64, m: &Machine) -> Result<(), HookError> {
        self.release(tid, tp, m, true)
    }
    /// The ANativeActivity receives a VM-owned borrowed global. The guest may
    /// make its own refs but cannot delete this one out from under the owner.
    pub fn activity(&self, tid: u32) -> Result<(u64, u64), HookError> {
        let mut s = self.s.lock().map_err(|_| HookError::State)?;
        let o = s
            .owners
            .get(&tid)
            .filter(|o| o.root)
            .ok_or(HookError::State)?;
        let b = o.bind.as_ref().ok_or(HookError::State)?;
        let e = b.e;
        let addr = b.addr;
        if s.activity.is_some() {
            return Err(HookError::State);
        }
        let t = ThreadKey(u64::from(tid));
        let local =
            s.vm.create_instance(t, e, "android/app/NativeActivity")
                .map_err(|_| HookError::State)?;
        let global = s.vm.new_global(t, e, local);
        s.vm.delete(t, e, local, RefKind::Local)
            .map_err(|_| HookError::State)?;
        let global = global.map_err(|_| HookError::State)?;
        s.activity = Some((tid, global));
        Ok((addr, global.raw()))
    }
    /// No guest CPU may still be using the Activity. Refuse while any worker
    /// owns an admission, even if it currently has no JavaVM attachment.
    pub fn retire_activity(&self, tid: u32) -> Result<(), HookError> {
        let mut s = self.s.lock().map_err(|_| HookError::State)?;
        let (owner, r) = s.activity.ok_or(HookError::State)?;
        if owner != tid || s.owners.len() != 1 {
            return Err(HookError::State);
        }
        let e = s
            .owners
            .get(&tid)
            .filter(|o| o.root)
            .and_then(|o| o.bind.as_ref())
            .ok_or(HookError::State)?
            .e;
        s.vm.delete(ThreadKey(u64::from(tid)), e, r, RefKind::Global)
            .map_err(|_| HookError::State)?;
        s.activity = None;
        Ok(())
    }
    pub fn primary_frame(&self, tid: u32, open: bool) -> Result<(), HookError> {
        let mut s = self.s.lock().map_err(|_| HookError::State)?;
        let e = s
            .owners
            .get(&tid)
            .filter(|o| o.root)
            .and_then(|o| o.bind.as_ref())
            .ok_or(HookError::State)?
            .e;
        let t = ThreadKey(u64::from(tid));
        if open {
            s.vm.begin_native(t, e).map_err(|_| HookError::State)
        } else {
            s.vm.end_native(t, e).map_err(|_| HookError::State)?;
            if s.vm
                .exception(t, e)
                .map_err(|_| HookError::State)?
                .is_some()
            {
                return Err(HookError::InvalidCall);
            }
            Ok(())
        }
    }
    /// After every worker and primary are retired, release this VM's own
    /// immutable mappings and globals. Return forgotten global-ref count
    /// separately, rather than silently calling the guest or losing evidence.
    pub fn close(&self, m: &Machine) -> Result<usize, HookError> {
        let mut s = self.s.lock().map_err(|_| HookError::State)?;
        if s.closed || !s.owners.is_empty() {
            return Err(HookError::State);
        }
        m.edit(|mem| mem.remove_batch(&self.image))
            .map_err(|_| HookError::Memory)?
            .map_err(|_| HookError::Memory)?;
        let left = s.vm.reference_count();
        s.vm = Vm::new();
        s.closed = true;
        Ok(left)
    }
    fn service(
        &self,
        s: &mut Inner,
        tid: u32,
        imm: u32,
        r: &Registers,
        mem: &mut AddressSpace,
    ) -> Result<u64, HookError> {
        let o = s.owners.get(&tid).ok_or(HookError::InvalidCall)?;
        if !self.image_ok(mem) || o.tp != r.thread_pointer || !o.key.matches(mem, o.tp, 64) {
            return Err(HookError::InvalidCall);
        }
        if let Some(b) = o.bind.as_ref() {
            Self::validate_env(b, mem)?
        }
        let t = ThreadKey(u64::from(tid));
        let neg = |n: i32| u64::from(n as u32);
        if imm == u32::from(JVM_TRAP) {
            let slot = self
                .inv
                .slot(JVM_TRAP, r.pc, r.x[0])
                .map_err(|_| HookError::InvalidCall)?;
            match slot {
                4 => {
                    let out = r.x[1];
                    if out == 0 || out % 8 != 0 || mem.check_write(out, 8).is_err() {
                        return Err(HookError::InvalidCall);
                    }
                    if o.bind.is_none() && r.x[2] != 0 {
                        let mut a = [0; 24];
                        if r.x[2] % 8 != 0 || mem.read(r.x[2], &mut a).is_err() {
                            return Err(HookError::InvalidCall);
                        }
                        let v = u32::from_le_bytes(a[..4].try_into().unwrap());
                        if !matches!(v, 0x10001 | 0x10002 | 0x10004 | JNI_VERSION)
                            || a[8..24].iter().any(|x| *x != 0)
                        {
                            mem.write(out, &0u64.to_le_bytes())
                                .map_err(|_| HookError::Memory)?;
                            return Ok(neg(
                                if matches!(v, 0x10001 | 0x10002 | 0x10004 | JNI_VERSION) {
                                    -1
                                } else {
                                    -3
                                },
                            ));
                        }
                    }
                    let addr = self.attach(s, tid, mem)?;
                    mem.write(out, &addr.to_le_bytes())
                        .map_err(|_| HookError::Memory)?;
                    Ok(0)
                }
                5 => {
                    if o.root {
                        return Ok(neg(-1));
                    }
                    // Detaching an already unattached native thread is a no-op.
                    if Self::detach(s, tid, mem)? {
                        s.obs.guest_detaches += 1
                    }
                    Ok(0)
                }
                6 => self
                    .inv
                    .call(
                        &s.vm,
                        t,
                        o.bind.as_ref().map(|b| &b.table),
                        slot,
                        [r.x[1], r.x[2]],
                        &mut Mem(mem),
                    )
                    .map_err(|_| HookError::InvalidCall),
                _ => Err(HookError::Unsupported),
            }
        } else {
            let b = o.bind.as_ref().ok_or(HookError::InvalidCall)?;
            let slot = b
                .table
                .resume_slot(TRAP, r.pc, r.x[0], t, b.e)
                .map_err(|_| HookError::InvalidCall)?;
            if slot == 22 && s.activity.is_some_and(|(_, a)| a.raw() == r.x[1]) {
                return Err(HookError::InvalidCall);
            }
            if slot == 219 {
                let p = r.x[1];
                if p == 0 || p % 8 != 0 {
                    return Err(HookError::InvalidCall);
                }
                mem.write(p, &self.ptr.to_le_bytes())
                    .map_err(|_| HookError::Memory)?;
                return Ok(0);
            }
            // Do not advertise the serial driver's loans, desktop Probe,
            // native registration or VM-borrowed global Activity on this separate route.
            match slot {
                4
                | 6
                | 13..=15
                | 17
                | 19..=25
                | 31
                | 32
                | 163
                | 164
                | 167
                | 168
                | 171..=174
                | 228 => call(
                    &mut s.vm,
                    t,
                    b.e,
                    slot,
                    r.x[1..4].try_into().unwrap(),
                    &Mem(mem),
                )
                .map_err(|_| HookError::InvalidCall),
                _ => Err(HookError::Unsupported),
            }
        }
    }
}
impl ThreadHooks for WorkerVm {
    fn admit(&self, tid: u32, tp: u64, machine: &Machine) -> Result<(), HookError> {
        self.admit_kind(tid, tp, machine, false)
    }
    fn dispatch(
        &self,
        tid: u32,
        imm: u32,
        paused: &Registers,
        machine: &Machine,
    ) -> Result<Option<u64>, HookError> {
        if imm != u32::from(TRAP) && imm != u32::from(JVM_TRAP) {
            return Ok(None);
        }
        let mut s = self.s.lock().map_err(|_| HookError::State)?;
        machine
            .edit(|m| self.service(&mut s, tid, imm, paused, m))
            .map_err(|_| HookError::Memory)?
            .map(Some)
    }
    fn finish(&self, tid: u32, tp: u64, machine: &Machine) -> Result<(), HookError> {
        self.release(tid, tp, machine, false)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_live_environment_is_bound_to_one_admission_and_its_generation() {
        const V: u64 = 0x10000;
        const AR: u64 = 0x20000;
        const T: u64 = 0x1800000;
        const OUT: u64 = T + 0x2000;
        let mut m = AddressSpace::new(1 << 20, 64);
        for a in [T, T + P, OUT] {
            m.map(a, 64, Permissions::RW, &[]).unwrap();
        }
        let h = WorkerVm::install(&mut m, V, AR).unwrap();
        let m = Machine::new(m, 2).unwrap();
        h.admit_primary(1, T, &m).unwrap();
        h.admit(2, T + P, &m).unwrap();
        let call = |tid: u32, tp: u64, slot: u64, env: Option<u64>, a: u64, vm_arg: u64| {
            let mut r = Registers::at(0, 0);
            r.thread_pointer = tp;
            r.x[1] = a;
            r.x[2] = vm_arg;
            let trap = if let Some(e) = env {
                r.x[0] = e;
                r.pc = V + 2 * P + slot * 8 + 4;
                TRAP
            } else {
                r.x[0] = V;
                r.pc = V + P + slot * 8 + 4;
                JVM_TRAP
            };
            h.dispatch(tid, u32::from(trap), &r, &m)
        };
        let read = || {
            m.inspect(|m| {
                let mut b = [0; 8];
                m.read(OUT, &mut b).unwrap();
                u64::from_le_bytes(b)
            })
            .unwrap()
        };
        assert_eq!(
            call(1, T, 6, None, OUT, u64::from(JNI_VERSION)).unwrap(),
            Some(0)
        );
        let root = read();
        assert!(call(2, T + P, 4, Some(root), 0, 0).is_err());
        assert!(call(2, T, 4, None, OUT, 0).is_err());
        assert!(call(2, T + P, 4, None, 0, 0).is_err());
        assert_eq!(h.observed().unwrap().worker_attaches, 0);
        assert_eq!(call(2, T + P, 4, None, OUT, 0).unwrap(), Some(0));
        let old = read();
        assert_ne!(old, root);
        let r = call(2, T + P, 167, Some(old), OUT + 32, 0)
            .unwrap()
            .unwrap();
        assert!(call(1, T, 164, Some(root), r, 0).is_err());
        assert_eq!(call(2, T + P, 5, None, 0, 0).unwrap(), Some(0));
        assert!(m.inspect(|m| m.check_read(old, 8).is_err()).unwrap());
        call(2, T + P, 4, None, OUT, 0).unwrap();
        let new = read();
        assert_ne!(new, old);
        assert!(call(2, T + P, 4, Some(old), 0, 0).is_err());
        assert!(call(2, T + P, 164, Some(new), r, 0).is_err());
        assert!(h.retire_primary(1, T, &m).is_err());
        assert!(h.close(&m).is_err());
        h.finish(2, T + P, &m).unwrap();
        assert_eq!(h.observed().unwrap().implicit_detaches, 1);
        assert!(h.finish(2, T + P, &m).is_err());
        h.retire_primary(1, T, &m).unwrap();
        assert_eq!(h.close(&m).unwrap(), 0);
    }
}
