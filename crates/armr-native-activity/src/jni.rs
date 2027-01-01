//! Actual readonly guest JavaVM/JNIEnv function tables, backed by the
//! explicitly modelled Stage A JNI subset (not desktop Java/ART).
use crate::Fault;
use armr_cpu::owned::Registers;
use armr_elf::modules::catalog::CodeMap;
use armr_jni::loans::{Allocation, Encoding, GuestAllocator, Loans};
use armr_jni::native::{CodeMap as NativeCode, Natives};
use armr_jni::{
    abi::ReadGuest,
    dispatch::{array_region, call, WriteGuest},
    invocation::{Invocation, JVM_TRAP},
    table::{GuestTable, TRAP},
    vm::{Env, Ref, RefKind, ThreadKey, Vm},
};
use armr_memory::{heap::GuestHeap, AddressSpace, Permissions};
mod arrays;
mod assets;
struct Buffers<'a>(&'a mut GuestHeap, &'a mut AddressSpace);
impl GuestAllocator for Buffers<'_> {
    fn writable(&self, at: u64, n: usize) -> bool {
        self.1.check_write(at, n).is_ok()
    }
    fn allocate_copy(&mut self, b: &[u8], alignment: usize) -> Option<Allocation> {
        if b.is_empty() || alignment > 16 || !alignment.is_power_of_two() {
            return None;
        }
        let p = self.0.pin(self.1, b.len() as u64).ok()?;
        let result = self
            .1
            .write(p, b)
            .and_then(|()| self.1.protect(p, Permissions::R))
            .and_then(|()| self.1.allocation_id(p, b.len()));
        match result {
            Ok(generation) => Some(Allocation {
                address: p,
                generation,
            }),
            Err(_) => {
                let _ = self.0.unpin(self.1, p);
                None
            }
        }
    }
    fn set_copy_flag(&mut self, p: u64) -> bool {
        self.1.write(p, &[1]).is_ok()
    }
    fn release_exact(&mut self, a: Allocation) -> bool {
        self.1.allocation_id(a.address, 1) == Ok(a.generation)
            && self.0.unpin(self.1, a.address).is_ok()
    }
}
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
/// Borrowed call-local member service; the legacy native route supplies None.
/// No managed storage or references are retained by Jni itself.
pub(crate) trait ScopedFieldDispatch {
    fn call(
        &mut self,
        jni: &mut Jni,
        slot: u16,
        raw: [u64; 3],
        mem: &AddressSpace,
    ) -> Result<u64, Fault>;
}
pub(crate) struct Jni {
    vm: Vm,
    natives: Natives,
    loans: Loans,
    arrays: arrays::Elements,
    loan_heap: GuestHeap,
    #[cfg(feature = "desktop-probe")]
    probe: Option<crate::desktop::Probe>,
    t: ThreadKey,
    e: Env,
    table: GuestTable,
    inv: Invocation,
    activity: Option<Ref>,
    assets: assets::Binding,
    env_mapping: armr_memory::MappingKey,
    pub(crate) calls: u64,
    owned_instance_scope: bool,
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
            assets::NAME,
            assets::STREAM,
            "[B",
            "[I",
            "[J",
            "java/lang/String",
            "java/lang/Class",
            "java/lang/Object",
        ]
        .into_iter()
        .chain(assets::DECLARING.iter().copied())
        .chain(armr_jni::vm::THROWABLE_CLASSES.iter().copied())
        {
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
            loans: Loans::default(),
            arrays: arrays::Elements::default(),
            loan_heap: GuestHeap::new(0x6100_0000, 2 * 1024 * 1024).map_err(|_| Fault::Memory)?,
            t,
            e,
            table,
            inv,
            activity: None,
            assets: assets::Binding::default(),
            env_mapping: m.mapping_key(ENV, 8).map_err(|_| Fault::Memory)?,
            calls: 0,
            owned_instance_scope: false,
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
        self.assets.retire(&mut self.vm, self.t, self.e)?;
        let g = self.activity.take().ok_or_else(fault)?;
        self.vm
            .delete(self.t, self.e, g, RefKind::Global)
            .map_err(|_| fault())
    }
    /// The caller proved the app-owned DEX declaration and entered a native local frame.
    #[cfg(feature = "owned-jni-probe")]
    pub(crate) fn owned_declared_class(
        &mut self,
        class: &armr_package::DexClass,
    ) -> Result<u64, Fault> {
        let name = class.name.as_str();
        self.vm.register_class(name).map_err(|_| fault())?;
        let local = self
            .vm
            .find_class(self.t, self.e, name)
            .map_err(|_| fault())?;
        if local == Ref::NULL
            || self
                .vm
                .class_name(self.t, self.e, local)
                .map_err(|_| fault())?
                != name
        {
            return Err(Fault::Ownership);
        }
        Ok(local.raw())
    }
    #[cfg(feature = "owned-mixed-activity")]
    pub(crate) fn begin_owned_instance(&mut self) -> Result<(), Fault> {
        self.begin()?;
        self.owned_instance_scope = true;
        Ok(())
    }
    #[cfg(feature = "owned-mixed-activity")]
    pub(crate) fn owned_instance_identity(
        &mut self,
        owner: &str,
    ) -> Result<armr_jni::vm::OwnedInstanceIdentity, Fault> {
        self.vm.register_class(owner).map_err(|_| fault())?;
        self.vm
            .owned_instance_identity(self.t, self.e, owner)
            .map_err(|_| fault())
    }
    #[cfg(feature = "owned-mixed-activity")]
    pub(crate) fn localize_owned_instance(
        &mut self,
        identity: &armr_jni::vm::OwnedInstanceIdentity,
        owner: &str,
    ) -> Result<u64, Fault> {
        self.vm
            .localize_owned_instance(self.t, self.e, identity, owner)
            .map(Ref::raw)
            .map_err(|_| fault())
    }
    #[cfg(feature = "owned-mixed-activity")]
    pub(crate) fn owned_array_identity(
        &mut self,
        component: &str,
    ) -> Result<armr_jni::vm::OwnedArrayIdentity, Fault> {
        self.vm.register_class(component).map_err(|_| fault())?;
        self.vm
            .register_class(&format!("[L{component};"))
            .map_err(|_| fault())?;
        self.vm
            .owned_array_identity(self.t, self.e, component)
            .map_err(|_| fault())
    }
    #[cfg(feature = "owned-mixed-activity")]
    pub(crate) fn localize_owned_array(
        &mut self,
        identity: &armr_jni::vm::OwnedArrayIdentity,
        component: &str,
    ) -> Result<u64, Fault> {
        self.vm
            .localize_owned_array(self.t, self.e, identity, component)
            .map(Ref::raw)
            .map_err(|_| fault())
    }
    #[cfg(feature = "owned-mixed-activity")]
    pub(crate) fn owned_array_matches(
        &self,
        raw: u64,
        identity: &armr_jni::vm::OwnedArrayIdentity,
        component: &str,
    ) -> Result<bool, Fault> {
        self.vm
            .current_native_array_matches(self.t, self.e, Ref::from_raw(raw), identity, component)
            .map_err(|_| Fault::Service("invalid or non-current JNI array reference"))
    }
    #[cfg(feature = "owned-mixed-activity")]
    pub(crate) fn current_field_class(&self, raw: u64) -> Result<String, Fault> {
        self.vm
            .current_native_class_name(self.t, self.e, Ref::from_raw(raw))
            .map(str::to_owned)
            .map_err(|_| Fault::Service("JNI field lookup requires current exact class local"))
    }
    #[cfg(feature = "owned-mixed-activity")]
    pub(crate) fn new_field_token(&self) -> Result<u64, Fault> {
        self.vm
            .current_native_member_token(self.t, self.e)
            .map_err(|_| fault())
    }
    #[cfg(feature = "owned-mixed-activity")]
    pub(crate) fn owned_instance_matches(
        &self,
        raw: u64,
        identity: &armr_jni::vm::OwnedInstanceIdentity,
        owner: &str,
    ) -> Result<bool, Fault> {
        self.vm
            .current_native_identity_matches(self.t, self.e, Ref::from_raw(raw), identity, owner)
            .map_err(|_| Fault::Service("invalid or non-current JNI instance return reference"))
    }
    #[cfg(feature = "owned-mixed-activity")]
    pub(crate) fn end_owned_instance(&mut self) -> Result<(), Fault> {
        self.owned_instance_scope = false;
        self.end()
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
        services: &armr_bionic::Services<armr_platform::SystemClocks>,
        field_dispatch: Option<&mut dyn ScopedFieldDispatch>,
    ) -> Result<(), Fault> {
        let mut m = Mem(mem);
        if n == u32::from(JVM_TRAP) {
            if self.owned_instance_scope {
                return Err(Fault::Service(
                    "JavaVM dispatch unavailable in owned instance JNI scope",
                ));
            }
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
            // Field access is only available through the synchronous checked
            // borrow for this native instance call, including exact static refs.
            // Other static fields, float/double, globals, and registrations remain denied.
            if self.owned_instance_scope
                && matches!(slot,94..=101|104..=110|144|145|154|171|173|174)
            {
                let fields = field_dispatch
                    .ok_or(Fault::Service("missing authoritative managed field scope"))?;
                r.x[0] = fields.call(self, slot, r.x[1..4].try_into().unwrap(), m.0)?;
                self.calls = self.calls.saturating_add(1);
                return Ok(());
            }
            // Scoped ordinary identities do not expose global refs,
            // native registrations, host factories, or a JavaVM handle.
            if self.owned_instance_scope
                && !matches!(slot, 4 | 15 | 17 | 19 | 20 | 23 | 24 | 25 | 31 | 32 | 228)
            {
                return Err(Fault::Service(
                    "unsupported JNI slot in owned instance scope",
                ));
            }
            if slot == 219 {
                if r.x[1] == 0 || r.x[1] & 7 != 0 || !m.write(r.x[1], &VM.to_le_bytes()) {
                    return Err(Fault::Service("invalid GetJavaVM output"));
                }
                r.x[0] = 0;
                self.calls = self.calls.saturating_add(1);
                return Ok(());
            }
            if let Some(op) = arrays::operation(slot) {
                r.x[0] = self.arrays.call(
                    &self.vm,
                    (self.t, self.e),
                    op,
                    r.x[1..4].try_into().unwrap(),
                    &mut self.loan_heap,
                    m.0,
                )?;
                self.calls = self.calls.saturating_add(1);
                return Ok(());
            }
            if matches!(slot, 165 | 166 | 169 | 170) {
                let enc = if matches!(slot, 165 | 166) {
                    Encoding::Utf16
                } else {
                    Encoding::ModifiedUtf8
                };
                let mut buffers = Buffers(&mut self.loan_heap, m.0);
                if matches!(slot, 165 | 169) {
                    r.x[0] = self
                        .loans
                        .acquire(
                            &self.vm,
                            (self.t, self.e),
                            Ref::from_raw(r.x[1]),
                            enc,
                            r.x[2],
                            &mut buffers,
                        )
                        .map_err(|_| Fault::Service("guest string borrow"))?
                } else {
                    self.loans
                        .release(
                            &self.vm,
                            (self.t, self.e),
                            Ref::from_raw(r.x[1]),
                            r.x[2],
                            enc,
                            &mut buffers,
                        )
                        .map_err(|_| Fault::Service("invalid guest string release"))?
                }
                self.calls = self.calls.saturating_add(1);
                return Ok(());
            }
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
            if matches!(slot, 33..=63) {
                if let Some(value) = self.assets.call(
                    &mut self.vm,
                    (self.t, self.e),
                    self.activity,
                    assets::Call {
                        slot,
                        raw: r.x[1..6].try_into().unwrap(),
                    },
                    &m,
                    services,
                )? {
                    r.x[0] = value;
                    self.calls = self.calls.saturating_add(1);
                    return Ok(());
                }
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
            if slot == 22
                && (self.activity.is_some_and(|a| a.raw() == r.x[1])
                    || self.assets.borrowed(r.x[1]))
            {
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
    pub(crate) fn validate_java_assets(
        &self,
        mem: &AddressSpace,
        env: u64,
        obj: u64,
    ) -> Result<(), Fault> {
        if self.activity.is_none()
            || env != ENV
            || !self.env_mapping.matches(mem, ENV, 8)
            || mem.permissions(ENV, 8) != Ok(Permissions::R)
            || self.vm.get_env(self.t, armr_jni::vm::JNI_VERSION) != Ok(self.e)
        {
            return Err(Fault::Ownership);
        }
        self.assets
            .check(&self.vm, self.t, self.e, Ref::from_raw(obj))
    }
    pub(crate) fn borrowed(&self) -> usize {
        self.loans.outstanding()
    }
    pub(crate) fn array_loans(&self) -> usize {
        self.arrays.count()
    }
    pub(crate) fn shutdown(&mut self, mem: &mut AddressSpace) -> Result<(), Fault> {
        #[cfg(feature = "desktop-probe")]
        let probe_ok = self.close_probe().is_ok();
        #[cfg(not(feature = "desktop-probe"))]
        let probe_ok = true;
        let bad_strings = self.loans.drain(&mut Buffers(&mut self.loan_heap, mem));
        let bad_arrays = self.arrays.discard(&mut self.loan_heap, mem);
        self.activity = None;
        self.assets = assets::Binding::default();
        self.natives = Natives::default();
        self.vm = Vm::new();
        if !probe_ok || bad_strings != 0 || bad_arrays != 0 {
            return Err(Fault::Service("stale JNI resource at shutdown"));
        }
        Ok(())
    }
    pub(crate) fn refs(&self) -> usize {
        self.vm.reference_count()
    }
}
