//! Actual readonly guest JavaVM/JNIEnv function tables, backed by the
//! explicitly modelled Stage A JNI subset (not desktop Java/ART).
use crate::Fault;
use armr_cpu::owned::Registers;
use armr_elf::modules::catalog::CodeMap;
use armr_jni::native::{CodeMap as NativeCode, Natives};
use armr_jni::{
    abi::ReadGuest,
    dispatch::{array_region, call, WriteGuest},
    invocation::{Invocation, JVM_TRAP},
    table::{GuestTable, TRAP},
    vm::{Env, Ref, RefKind, ThreadKey, Vm},
};
use armr_memory::{AddressSpace, Permissions};
struct Code<'a>(&'a AddressSpace, &'a CodeMap);
impl ReadGuest for Code<'_> {
    fn read(&self, at: u64, dst: &mut [u8]) -> bool {
        self.0.read(at, dst).is_ok()
    }
}
impl NativeCode for Code<'_> {
    fn executable_identity(&self, pc: u64) -> Option<u64> {
        if !self.1.accepts(self.0, pc) {
            return None;
        }
        self.0.allocation_id(pc, 4).ok()
    }
}
pub(crate) const VM: u64 = 0x3500_0000;
pub(crate) const ENV: u64 = VM + 0x2000;
struct Mem<'a>(&'a mut AddressSpace);
impl ReadGuest for Mem<'_> {
    fn read(&self, at: u64, dst: &mut [u8]) -> bool {
        self.0.read(at, dst).is_ok()
    }
}
impl WriteGuest for Mem<'_> {
    fn write(&mut self, at: u64, src: &[u8]) -> bool {
        self.0.write(at, src).is_ok()
    }
}
pub(crate) struct Jni {
    vm: Vm,
    natives: Natives,
    #[cfg(feature = "desktop-probe")]
    probe: Option<crate::desktop::Probe>,
    t: ThreadKey,
    e: Env,
    table: GuestTable,
    inv: Invocation,
    activity: Option<Ref>,
    pub(crate) calls: u64,
}
fn fault() -> Fault {
    Fault::Service("JNI contract or unsupported slot")
}
impl Jni {
    pub(crate) fn install(tid: u32, m: &mut AddressSpace) -> Result<Self, Fault> {
        let mut vm = Vm::new();
        let t = ThreadKey(u64::from(tid));
        let e = vm.attach(t).map_err(|_| fault())?;
        for c in [
            "android/app/NativeActivity",
            "java/lang/String",
            "java/lang/Class",
            "java/lang/Object",
            "java/lang/NoClassDefFoundError",
        ] {
            vm.register_class(c).map_err(|_| fault())?;
        }
        let inv = Invocation::new(VM, VM + 4096).map_err(|_| fault())?;
        let table = GuestTable::new(ENV, ENV + 4096, t, e).map_err(|_| fault())?;
        for (a, p, bytes) in [
            (VM, Permissions::R, inv.data()),
            (VM + 4096, Permissions::RX, inv.stubs()),
            (ENV, Permissions::R, table.object_and_table()),
            (ENV + 4096, Permissions::RX, table.trampolines()),
        ] {
            m.map(a, bytes.len(), p, &bytes)
                .map_err(|_| Fault::Memory)?;
        }
        Ok(Self {
            #[cfg(feature = "desktop-probe")]
            probe: None,
            vm,
            natives: Natives::default(),
            t,
            e,
            table,
            inv,
            activity: None,
            calls: 0,
        })
    }
    pub(crate) fn activity(&mut self) -> Result<u64, Fault> {
        if self.activity.is_some() {
            return Err(fault());
        }
        let local = self
            .vm
            .create_instance(self.t, self.e, "android/app/NativeActivity")
            .map_err(|_| fault())?;
        let global = self
            .vm
            .new_global(self.t, self.e, local)
            .map_err(|_| fault())?;
        self.vm
            .delete(self.t, self.e, local, RefKind::Local)
            .map_err(|_| fault())?;
        self.activity = Some(global);
        Ok(global.raw())
    }
    pub(crate) fn retire_activity(&mut self) -> Result<(), Fault> {
        let g = self.activity.take().ok_or_else(fault)?;
        self.vm
            .delete(self.t, self.e, g, RefKind::Global)
            .map_err(|_| fault())
    }
    pub(crate) fn begin(&mut self) -> Result<(), Fault> {
        self.vm.begin_native(self.t, self.e).map_err(|_| fault())
    }
    pub(crate) fn end(&mut self) -> Result<(), Fault> {
        self.vm.end_native(self.t, self.e).map_err(|_| fault())?;
        if self
            .vm
            .exception(self.t, self.e)
            .map_err(|_| fault())?
            .is_some()
        {
            return Err(Fault::Service("uncaught guest Java exception"));
        }
        Ok(())
    }
    pub(crate) fn accepts(n: u32) -> bool {
        n == u32::from(TRAP) || n == u32::from(JVM_TRAP)
    }
    pub(crate) fn dispatch(
        &mut self,
        n: u32,
        r: &mut Registers,
        mem: &mut AddressSpace,
        code_map: &CodeMap,
    ) -> Result<(), Fault> {
        let mut m = Mem(mem);
        if n == u32::from(JVM_TRAP) {
            let slot = self.inv.slot(JVM_TRAP, r.pc, r.x[0]).map_err(|_| fault())?;
            r.x[0] = self
                .inv
                .call(
                    &self.vm,
                    self.t,
                    Some(&self.table),
                    slot,
                    [r.x[1], r.x[2]],
                    &mut m,
                )
                .map_err(|_| fault())?;
        } else if n == u32::from(TRAP) {
            let slot = self
                .table
                .resume_slot(TRAP, r.pc, r.x[0], self.t, self.e)
                .map_err(|_| fault())?;
            if matches!(slot, 215 | 216) {
                let class = Ref::from_raw(r.x[1]);
                let caller = (self.t, self.e);
                if slot == 215 {
                    let code = Code(m.0, code_map);
                    self.natives
                        .register(
                            &self.vm,
                            caller,
                            class,
                            (r.x[2], r.x[3] as i32),
                            &code,
                            &code,
                        )
                        .map_err(|_| Fault::Service("invalid guest RegisterNatives"))?;
                } else {
                    self.natives
                        .unregister(&self.vm, caller, class)
                        .map_err(|_| fault())?
                }
                r.x[0] = 0;
                self.calls = self.calls.saturating_add(1);
                return Ok(());
            }
            #[cfg(feature = "desktop-probe")]
            if crate::desktop::Probe::handles(slot) {
                let p = self
                    .probe
                    .as_mut()
                    .ok_or(Fault::Service("desktop Probe is not enabled"))?;
                r.x[0] = p.call(
                    &mut self.vm,
                    (self.t, self.e),
                    slot,
                    r.x[1..4].try_into().unwrap(),
                    &m,
                )?;
                self.calls = self.calls.saturating_add(1);
                return Ok(());
            }
            if slot == 22 && self.activity.is_some_and(|a| a.raw() == r.x[1]) {
                return Err(Fault::Service("borrowed activity JNI handle"));
            }
            if matches!(slot, 200 | 203 | 204 | 208 | 211 | 212) {
                array_region(
                    &self.vm,
                    self.t,
                    self.e,
                    slot,
                    r.x[1..5].try_into().unwrap(),
                    &mut m,
                )
                .map_err(|_| fault())?
            } else {
                r.x[0] = call(
                    &mut self.vm,
                    self.t,
                    self.e,
                    slot,
                    r.x[1..4].try_into().unwrap(),
                    &m,
                )
                .map_err(|_| fault())?;
            }
        } else {
            return Err(fault());
        }
        self.calls = self.calls.saturating_add(1);
        Ok(())
    }
    #[cfg(feature = "desktop-probe")]
    pub(crate) fn enable_probe(&mut self) -> Result<(), Fault> {
        if self.probe.is_some() {
            return Err(Fault::Ownership);
        }
        self.probe = Some(crate::desktop::Probe::new(&mut self.vm)?);
        Ok(())
    }
    #[cfg(feature = "desktop-probe")]
    pub(crate) fn probe_calls(&self) -> Option<u8> {
        self.probe.as_ref().map(|p| p.calls())
    }
    #[cfg(feature = "desktop-probe")]
    pub(crate) fn close_probe(&mut self) -> Result<(), Fault> {
        if let Some(p) = self.probe.take() {
            p.close(&mut self.vm, self.t, self.e)?
        }
        Ok(())
    }
    pub(crate) fn registered_activity(
        &self,
        mem: &AddressSpace,
        code: &CodeMap,
        name: &str,
        sig: &str,
    ) -> Result<(u64, u64), Fault> {
        let h = self
            .natives
            .find("android/app/NativeActivity", name, sig)
            .ok_or(Fault::Service("native activity method not registered"))?;
        let entry = self
            .natives
            .resolve(h, &Code(mem, code))
            .map_err(|_| Fault::Service("native method expired"))?;
        Ok((entry.guest_pc, self.activity.ok_or(Fault::Ownership)?.raw()))
    }
    pub(crate) fn refs(&self) -> usize {
        self.vm.reference_count()
    }
}
