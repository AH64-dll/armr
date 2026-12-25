//! One owned headless NativeActivity whose actual guest pthreads share its
//! JavaVM, address space and checked bionic services. No general APK sandbox.
use crate::workers::{Observed, WorkerVm};
use armr_android::{
    native::{AbiError, Delivery, Fields, Host, Layout, NativeActivity, MAX_SAVED_BYTES},
    Event,
};
use armr_bionic::{
    imports::ImportBuilder,
    workers::{Action, ThreadRuntime, WorkerConfig},
    Services,
};
use armr_cpu::{
    owned::{
        shared::{Machine, Processor},
        Exit,
    },
    Arg,
};
use armr_elf::modules::{catalog::CodeMap, PreparedModules};
use armr_memory::{
    batch::Batch, heap::GuestHeap, stack::GuestStack, AddressSpace, MappingKey, Permissions,
};
use armr_platform::SystemClocks;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
const IMPORT: u64 = 0x2000_0000;
const VM: u64 = 0x3100_0000;
const ENV_ARENA: u64 = 0x3200_0000;
const HEAP: u64 = 0x3800_0000;
const TERM: u64 = 0x4000_0000;
const DATA: u64 = 0x4100_0000;
const SAVE: u64 = 0x4200_0000;
const WORKERS: u64 = 0x5000_0000;
const TP: u64 = 0x6000_0000;
const STACK: u64 = 0x7000_0000;
static IDS: AtomicU64 = AtomicU64::new(1);
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
pub struct SharedActivity {
    rt: Arc<ThreadRuntime<SystemClocks>>,
    cpu: Processor,
    vm: Arc<WorkerVm>,
    stack: GuestStack,
    code: CodeMap,
    tid: u32,
    owner: u64,
    entry: u64,
    on_unload: Option<u64>,
    term: MappingKey,
    data: Option<Batch>,
    bound: bool,
    created: bool,
    destroyed: bool,
    stopped: bool,
    retired: bool,
    guest_calls: u64,
}
impl SharedActivity {
    /// Current mode supports only a checked ET_DYN with a fixed startup
    /// graph and known imports. ELF init/fini are refused here, not skipped.
    pub fn load(root: &str, catalog: &BTreeMap<&str, &[u8]>) -> Result<Self, String> {
        if catalog.len() > 32
            || catalog
                .values()
                .try_fold(0usize, |a, b| a.checked_add(b.len()))
                .is_none_or(|n| n > 8 << 20)
        {
            return Err("owned graph exceeds cap".into());
        }
        let mut ib = ImportBuilder::new(IMPORT).map_err(err)?;
        for n in [
            "pthread_create",
            "pthread_join",
            "pthread_detach",
            "pthread_exit",
            "malloc",
            "calloc",
            "free",
            "memcpy",
            "memcmp",
            "usleep",
        ] {
            ib.register(n).map_err(err)?;
        }
        let imports = Arc::new(ib.seal().map_err(err)?);
        let plan =
            PreparedModules::prepare(root, catalog, 0x1000_0000, &BTreeSet::new()).map_err(err)?;
        let (set, tls) = plan.link_static_tls(|n| imports.resolve(n)).map_err(err)?;
        let img = set
            .catalog_image(b"ANativeActivity_onCreate", 8 << 20, 512)
            .map_err(err)?;
        if !img.initializers.is_empty() || !img.finalizers.is_empty() {
            return Err("shared worker activity does not run ELF init/fini yet".into());
        }
        let load = set.root().metadata.export(b"JNI_OnLoad");
        let unload = set.root().metadata.export(b"JNI_OnUnload");
        let mut m = img.memory;
        if [load, unload]
            .into_iter()
            .flatten()
            .any(|p| !img.code.accepts(&m, p))
        {
            return Err("invalid guest hook".into());
        }
        imports.map(&mut m).map_err(err)?;
        tls.map(&mut m, TP).map_err(err)?;
        m.map(TERM, 4, Permissions::RX, &0xd4000001u32.to_le_bytes())
            .map_err(err)?;
        let term = m.mapping_key(TERM, 4).map_err(err)?;
        let mut batch = AddressSpace::new(4096, 1);
        batch.map(DATA, 4096, Permissions::RW, &[]).map_err(err)?;
        batch
            .write(DATA + 0x300, b"/data/user/0/armr.fixture\0")
            .map_err(err)?;
        let data = Some(m.install_batch(batch).map_err(err)?);
        let stack = GuestStack::map(&mut m, STACK, 65536).map_err(err)?;
        let svc = Arc::new(Services::new(SystemClocks));
        svc.install_heap(GuestHeap::new(HEAP, 1 << 20).map_err(err)?)
            .map_err(err)?;
        let tid = svc.attach_serial(TP, &mut m).map_err(err)?;
        let vm = Arc::new(WorkerVm::install(&mut m, VM, ENV_ARENA).map_err(err)?);
        let machine = Machine::new(m, 5).map_err(err)?;
        vm.admit_primary(tid, TP, &machine).map_err(err)?;
        let rt = ThreadRuntime::new_with_hooks(
            machine.clone(),
            svc,
            imports,
            img.code.clone(),
            WorkerConfig {
                arena: WORKERS,
                stack_size: 65536,
                max_workers: 4,
                max_created: 64,
                return_gate: TERM,
                slice_ticks: 4096,
                max_slices: 65536,
            },
            Some(tls),
            vm.clone(),
        )
        .map_err(err)?;
        let cpu = machine.attach().map_err(err)?;
        let owner = IDS
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |x| x.checked_add(1))
            .map_err(|_| "exhausted session ids")?;
        let mut h = Self {
            rt,
            cpu,
            vm,
            stack,
            code: img.code,
            tid,
            owner,
            entry: img.entry,
            on_unload: unload,
            term,
            data,
            bound: false,
            created: false,
            destroyed: false,
            stopped: false,
            retired: false,
            guest_calls: 0,
        };
        if let Some(pc) = load {
            if !matches!(
                h.call_guest(pc, &[VM, 0]).map_err(err)? as u32,
                0x10001 | 0x10002 | 0x10004 | 0x10006
            ) {
                return Err("guest JNI_OnLoad refused".into());
            }
        }
        Ok(h)
    }
    pub fn create(&mut self, saved: Option<&[u8]>) -> Result<NativeActivity, String> {
        if self.created || self.stopped || saved.is_some_and(|b| b.len() > MAX_SAVED_BYTES) {
            return Err("invalid create".into());
        }
        self.created = true;
        let result = (|| {
            let (env, activity) = self.vm.activity(self.tid).map_err(err)?;
            self.bound = true;
            let saved = saved.filter(|s| !s.is_empty());
            let batch = if let Some(bytes) = saved {
                let mut b = AddressSpace::new(bytes.len(), 1);
                b.map(SAVE, bytes.len(), Permissions::R, bytes)
                    .map_err(err)?;
                Some(
                    self.rt
                        .machine
                        .edit(|m| m.install_batch(b))
                        .map_err(err)?
                        .map_err(err)?,
                )
            } else {
                None
            };
            let l = Layout {
                activity: DATA,
                callbacks: DATA + 0x100,
                out_size: DATA + 0x200,
            };
            let f = Fields {
                java_vm: VM,
                jni_env: env,
                java_activity: activity,
                internal_path: DATA + 0x300,
                external_path: 0,
                sdk: 26,
                asset_manager: self.rt.services.asset_manager().map_err(err)?,
                obb_path: 0,
            };
            let r = NativeActivity::create(
                self,
                self.owner,
                l,
                f,
                self.entry,
                saved.map(|s| (SAVE, s.len())),
            )
            .map_err(err);
            if let Some(b) = batch {
                self.rt
                    .machine
                    .edit(|m| m.remove_batch(&b))
                    .map_err(err)?
                    .map_err(err)?
            }
            r
        })();
        if result.is_err() {
            self.quiesce()?
        }
        result
    }
    pub fn event(&mut self, a: &mut NativeActivity, e: Event) -> Result<Delivery, String> {
        if self.stopped || self.destroyed || !self.created || a.owner() != self.owner {
            return Err("dead/foreign activity".into());
        }
        // This bounded backend admits Activity destruction only once joined
        // workers are no longer borrowing its native state. The caller can
        // still cancel without entering guest destroy/unload at all.
        if e == Event::Destroy && self.observed()?.active != 1 {
            return Err("live guest workers: destroy refused; join or cancel first".into());
        }
        let r = a.dispatch(self, self.owner, e);
        if r.is_ok() && e == Event::Destroy {
            self.destroyed = true
        }
        if r.is_err() && a.cancelled() {
            self.quiesce()?
        }
        r.map_err(err)
    }
    pub fn observed(&self) -> Result<Observed, String> {
        self.vm.observed().map_err(err)
    }
    pub fn guest_calls(&self) -> u64 {
        self.guest_calls
    }
    pub fn finish(&mut self) -> Result<Observed, String> {
        if self.stopped || !self.destroyed {
            return Err("normal close requires completed Activity destruction".into());
        }
        if self.observed()?.active != 1 {
            self.quiesce()?;
            return Err(
                "guest left workers active after destroy: cancelled, no JNI_OnUnload".into(),
            );
        }
        if let Some(pc) = self.on_unload.take() {
            let r = self.call_guest(pc, &[VM, 0]).map_err(err);
            if r.is_err() {
                self.quiesce()?;
            }
            r?;
        }
        self.quiesce()?;
        self.observed()
    }
    pub fn cancel(&mut self, a: &mut NativeActivity) -> Result<Observed, String> {
        if a.owner() != self.owner || self.stopped {
            return Err("dead/foreign activity".into());
        }
        a.cancel();
        self.quiesce()?;
        self.observed()
    }
    fn quiesce(&mut self) -> Result<(), String> {
        if self.retired {
            return Ok(());
        }
        self.stopped = true;
        // Never call guest destroy/unload on Stop. Drain and join workers
        // BEFORE reclaiming their shared Activity, VM roots, TLS or stack.
        self.rt.shutdown(Duration::from_secs(3)).map_err(err)?;
        if self.bound {
            self.vm.retire_activity(self.tid).map_err(err)?;
            self.bound = false;
        }
        self.vm
            .retire_primary(self.tid, TP, &self.rt.machine)
            .map_err(err)?;
        self.rt
            .services
            .detach_thread(self.tid, true, &self.rt.machine)
            .map_err(err)?;
        let remaining_globals = self.vm.close(&self.rt.machine).map_err(err)?;
        self.rt
            .machine
            .edit(|m| {
                if let Some(b) = self.data.as_ref() {
                    m.remove_batch(b)?;
                }
                self.stack.release(m)?;
                m.unmap(TP)
            })
            .map_err(err)?
            .map_err(err)?;
        self.data = None;
        self.retired = true;
        if remaining_globals != 0 {
            return Err(format!(
                "guest left {remaining_globals} JNI global references"
            ));
        }
        Ok(())
    }
    fn execute(&mut self, pc: u64, args: &[u64]) -> Result<u64, AbiError> {
        if self.stopped || args.len() > 8 || self.code_id(pc).is_none() {
            return Err(AbiError::InvalidCode);
        }
        let args: Vec<_> = args.iter().copied().map(Arg::Gpr).collect();
        let mut regs = self
            .cpu
            .prepare_call(pc, TERM, &self.stack, &args, TP)
            .map_err(|_| AbiError::GuestFault)?;
        let sp = regs.sp;
        self.guest_calls += 1;
        for _ in 0..4096 {
            match self
                .cpu
                .run(&mut regs, 4096)
                .map_err(|_| AbiError::GuestFault)?
                .exit
            {
                Exit::Svc(0) if regs.pc == TERM + 4 && regs.sp == sp => {
                    let ok = self
                        .rt
                        .machine
                        .inspect(|m| {
                            self.term.matches(m, TERM, 4)
                                && m.instruction(TERM) == Ok(0xd4000001)
                                && self.stack.validate_sp(m, sp).is_ok()
                        })
                        .map_err(|_| AbiError::Memory)?;
                    return if ok {
                        Ok(regs.x[0])
                    } else {
                        Err(AbiError::StaleCode)
                    };
                }
                Exit::Svc(imm) => {
                    match self
                        .rt
                        .dispatch_frame(self.tid, imm, &mut self.cpu, &regs, &self.stack)
                        .map_err(|_| AbiError::GuestFault)?
                    {
                        Action::Return(v) => regs.x[0] = v,
                        Action::Exit(_) => return Err(AbiError::GuestFault),
                    }
                }
                Exit::Budget => {}
                _ => return Err(AbiError::GuestFault),
            }
        }
        Err(AbiError::GuestFault)
    }
}
impl Drop for SharedActivity {
    fn drop(&mut self) {
        if !self.retired {
            let _ = self.quiesce();
        }
    }
}
impl Host for SharedActivity {
    fn read(&self, at: u64, dst: &mut [u8]) -> bool {
        self.rt
            .machine
            .inspect(|m| m.read(at, dst).is_ok())
            .unwrap_or(false)
    }
    fn write(&mut self, at: u64, src: &[u8]) -> bool {
        self.rt
            .machine
            .edit(|m| m.write(at, src).is_ok())
            .unwrap_or(false)
    }
    fn data_id(&self, at: u64, n: usize) -> Option<u64> {
        self.rt
            .machine
            .inspect(|m| m.allocation_id(at, n).ok())
            .ok()
            .flatten()
    }
    fn code_id(&self, pc: u64) -> Option<u64> {
        self.rt
            .machine
            .inspect(|m| {
                if self.code.accepts(m, pc) {
                    m.allocation_id(pc, 4).ok()
                } else {
                    None
                }
            })
            .ok()
            .flatten()
    }
    fn call_guest(&mut self, pc: u64, args: &[u64]) -> Result<u64, AbiError> {
        self.vm
            .primary_frame(self.tid, true)
            .map_err(|_| AbiError::GuestFault)?;
        let r = self.execute(pc, args);
        self.vm
            .primary_frame(self.tid, false)
            .map_err(|_| AbiError::GuestFault)?;
        r
    }
    fn take_saved(&mut self, ptr: u64, n: usize) -> Result<Vec<u8>, AbiError> {
        if ptr == 0 || n > MAX_SAVED_BYTES {
            return Err(AbiError::SavedState);
        }
        self.rt
            .machine
            .edit(|m| self.rt.services.take_guest_allocation(ptr, n, m))
            .map_err(|_| AbiError::SavedState)?
            .map_err(|_| AbiError::SavedState)
    }
}
