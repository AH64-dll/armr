//! Opt-in bounded guest pthread worker owner, backed by actual shared native
//! Dynarmic processors. All host-facing startup/cleanup remains in Rust.
//! Bionic workers remain the default. Only an opt-in, first-party checked
//! ThreadHooks extension may admit an independent guest-runtime SVC domain;
//! no host JVM or automatic Java attachment is introduced.
use crate::{
    imports::{Error as ImportError, Imports},
    Errno, Services,
};
use armr_cpu::{
    owned::{
        shared::{Machine, Processor},
        Exit, NativeError, Registers,
    },
    Arg,
};
use armr_elf::modules::{catalog::CodeMap, static_tls::StaticTls};
use armr_memory::{stack::GuestStack, Fault, MappingKey, Permissions};
use armr_platform::ClockSource;
use std::{
    collections::BTreeMap,
    sync::{mpsc, Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
mod once;
const PAGE: u64 = 4096;
const ATTR_BYTES: usize = 56;
const ATTR_NAMES: &[&str] = &[
    "pthread_attr_init",
    "pthread_attr_destroy",
    "pthread_attr_setdetachstate",
    "pthread_attr_setstacksize",
    "pthread_attr_getstack",
    "pthread_getattr_np",
];
#[derive(Clone, Copy)]
struct Attr {
    detached: bool,
    stack_size: usize,
    stack_base: u64,
}
impl Attr {
    fn wire(self) -> [u8; ATTR_BYTES] {
        let mut b = [0; ATTR_BYTES];
        b[..4].copy_from_slice(&u32::from(self.detached).to_le_bytes());
        b[8..16].copy_from_slice(&self.stack_base.to_le_bytes());
        b[16..24].copy_from_slice(&(self.stack_size as u64).to_le_bytes());
        b[24..32].copy_from_slice(&PAGE.to_le_bytes());
        b
    }
}

/// Optional first-party runtime extension. A3 owns thread lifecycle and
/// validates logical identity, native frame and guarded stack before allowing
/// another admitted SVC domain. Implementations must validate the exact live
/// mapping/call cell of their own domain; guest pointers never become host
/// function pointers. Only scalar x0 returns are supported here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookError {
    State,
    Memory,
    InvalidCall,
    Unsupported,
}
pub trait ThreadHooks: Send + Sync + 'static {
    /// Authorize the scheduler's actual new logical worker (initially detached
    /// from a VM). Failure must rollback any new state; no guest execution here.
    fn admit(&self, tid: u32, tp: u64, machine: &Machine) -> Result<(), HookError>;
    /// Return Some only for the extension's own verified SVC/PC and trusted
    /// admitted thread; None means no matching domain and no side effects.
    /// Do not reenter the native CPU, hold map locks across waits, or release
    /// the worker's Bionic TLS/stack. A3 still owns its thread-call lease.
    fn dispatch(
        &self,
        tid: u32,
        imm: u32,
        paused: &Registers,
        machine: &Machine,
    ) -> Result<Option<u64>, HookError>;
    /// Retire all guest-thread extension state once, before Bionic detach or
    /// storage reclamation, including worker fault/Stop and already self-detached
    /// VM states. A failed cleanup is fatal; A3 retains the affected storage.
    fn finish(&self, tid: u32, tp: u64, machine: &Machine) -> Result<(), HookError>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidConfiguration,
    Memory,
    Import(ImportError),
    Hook(HookError),
    Cpu(NativeError),
    InvalidStart,
    UnexpectedExit,
    GuestFault,
    Cancelled,
    Timeout,
    Cleanup,
    WorkerPanic,
    DestructorExit,
    FrameRequired,
    Nesting,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Return(u64),
    Exit(u64),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Returned(u64),
    Failed(Error),
}
struct Record {
    admitted: bool,
    joining: bool,
    detached: bool,
    outcome: Option<Outcome>,
    host: Option<JoinHandle<()>>,
    resources: Option<Arc<Resources>>,
}
#[derive(Default)]
struct State {
    next: u64,
    stopped: bool,
    detached_failure: Option<Error>,
    detached_done: Vec<JoinHandle<()>>,
    active_dispatches: usize,
    join_waits: BTreeMap<u64, u64>,
    attrs: BTreeMap<(u64, u64), Attr>,
    once_running: BTreeMap<(u64, u64), u32>,
    records: BTreeMap<u64, Record>,
}
struct Resources {
    tid: u32,
    tp: u64,
    tp_key: MappingKey,
    tp_len: usize,
    stack: GuestStack,
}
struct Active<'a>(&'a Mutex<State>, &'a Condvar);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        if let Ok(mut s) = self.0.lock() {
            s.active_dispatches -= 1;
            self.1.notify_all();
        }
    }
}
pub struct WorkerConfig {
    pub arena: u64,
    pub stack_size: usize,
    pub max_workers: usize,
    pub max_created: u64,
    pub return_gate: u64,
    pub slice_ticks: u64,
    pub max_slices: u64,
}
pub struct ThreadRuntime<C> {
    pub machine: Machine,
    pub services: Arc<Services<C>>,
    pub imports: Arc<Imports>,
    code: CodeMap,
    config: WorkerConfig,
    return_key: MappingKey,
    tls_template: Option<StaticTls>,
    hooks: Option<Arc<dyn ThreadHooks>>,
    tls_span: u64,
    stride: u64,
    state: Mutex<State>,
    changed: Condvar,
}
impl<C: ClockSource + Send + Sync + 'static> ThreadRuntime<C> {
    /// The loader reserves worker arena separately from heap/module mappings.
    /// No guest-supplied start routine or TLS/stack range can become host code.
    pub fn new(
        machine: Machine,
        services: Arc<Services<C>>,
        imports: Arc<Imports>,
        code: CodeMap,
        config: WorkerConfig,
    ) -> Result<Arc<Self>, Error> {
        Self::new_scoped(machine, services, imports, code, config, None, None)
    }
    /// A pinned static initial-exec ELF TLS template from the authorized
    /// module graph. Dynamic TLS loading remains unsupported.
    pub fn new_with_tls(
        machine: Machine,
        services: Arc<Services<C>>,
        imports: Arc<Imports>,
        code: CodeMap,
        config: WorkerConfig,
        tls: StaticTls,
    ) -> Result<Arc<Self>, Error> {
        Self::new_scoped(machine, services, imports, code, config, Some(tls), None)
    }
    /// Opt-in trusted runtime domain (e.g. a session-owned JavaVM bridge).
    /// Main-thread admission/retirement belongs to the caller, which already
    /// owns its Bionic attachment and guarded stack. Only new pthread workers
    /// are admitted/finished automatically by this scheduler.
    pub fn new_with_hooks(
        machine: Machine,
        services: Arc<Services<C>>,
        imports: Arc<Imports>,
        code: CodeMap,
        config: WorkerConfig,
        tls: Option<StaticTls>,
        hooks: Arc<dyn ThreadHooks>,
    ) -> Result<Arc<Self>, Error> {
        Self::new_scoped(machine, services, imports, code, config, tls, Some(hooks))
    }
    fn new_scoped(
        machine: Machine,
        services: Arc<Services<C>>,
        imports: Arc<Imports>,
        code: CodeMap,
        config: WorkerConfig,
        tls_template: Option<StaticTls>,
        hooks: Option<Arc<dyn ThreadHooks>>,
    ) -> Result<Arc<Self>, Error> {
        let align = tls_template
            .as_ref()
            .map(|t| t.alignment().max(PAGE))
            .unwrap_or(PAGE);
        let aligned = |n: u64, a: u64| {
            n.checked_add(a - 1)
                .map(|x| x & !(a - 1))
                .ok_or(Error::InvalidConfiguration)
        };
        let tls_len = tls_template.as_ref().map(|t| t.bytes().len()).unwrap_or(64);
        if tls_len < 64 || !align.is_power_of_two() {
            return Err(Error::InvalidConfiguration);
        }
        let tls_span = aligned(tls_len as u64, PAGE)?;
        let valid = config.arena != 0
            && config.arena % align == 0
            && config.stack_size >= 4096
            && config.stack_size <= 8 * 1024 * 1024
            && config.stack_size % 4096 == 0
            && (1..=63).contains(&config.max_workers)
            && (1..=65536).contains(&config.max_created)
            && (1..=65536).contains(&config.slice_ticks)
            && config.max_slices > 0;
        if !valid {
            return Err(Error::InvalidConfiguration);
        }
        let stride = aligned(
            tls_span
                .checked_add(2 * PAGE + config.stack_size as u64)
                .ok_or(Error::InvalidConfiguration)?,
            align,
        )?;
        config
            .arena
            .checked_add(
                stride
                    .checked_mul(config.max_created)
                    .ok_or(Error::InvalidConfiguration)?,
            )
            .ok_or(Error::InvalidConfiguration)?;
        let return_key = machine
            .inspect(|m| {
                if m.instruction(config.return_gate).ok() != Some(0xd4000001) {
                    return Err(Error::InvalidConfiguration);
                }
                m.mapping_key(config.return_gate, 4)
                    .map_err(|_| Error::InvalidConfiguration)
            })
            .map_err(Error::Cpu)??;
        Ok(Arc::new(Self {
            machine,
            services,
            imports,
            code,
            config,
            return_key,
            tls_template,
            hooks,
            tls_span,
            stride,
            state: Mutex::default(),
            changed: Condvar::new(),
        }))
    }
    fn reserve(&self) -> Result<u64, Errno> {
        let mut s = self.state.lock().map_err(|_| Errno::IO)?;
        if s.stopped
            || s.records.len() >= self.config.max_workers
            || s.next >= self.config.max_created
        {
            return Err(Errno::AGAIN);
        }
        let tp = self.config.arena + s.next * self.stride;
        s.next += 1;
        s.records.insert(
            tp,
            Record {
                admitted: false,
                joining: false,
                detached: false,
                outcome: None,
                host: None,
                resources: None,
            },
        );
        Ok(tp)
    }
    fn allocate(&self, tp: u64, stack_size: usize) -> Result<Resources, Errno> {
        let tp_len = self
            .tls_template
            .as_ref()
            .map(|t| t.bytes().len())
            .unwrap_or(64);
        let (stack, tp_key) = self
            .machine
            .edit(|m| {
                let key = if let Some(t) = self.tls_template.as_ref() {
                    t.map(m, tp)?
                } else {
                    m.map(tp, 64, Permissions::RW, &[])?;
                    m.mapping_key(tp, 64)?
                };
                let stack = match GuestStack::map(m, tp + self.tls_span + PAGE, stack_size) {
                    Ok(s) => s,
                    Err(e) => {
                        m.unmap(tp)?;
                        return Err(e);
                    }
                };
                Ok::<_, Fault>((stack, key))
            })
            .map_err(|_| Errno::IO)?
            .map_err(|_| Errno::AGAIN)?;
        match self.services.attach_thread_at(tp, &self.machine) {
            Ok(tid) => Ok(Resources {
                tid,
                tp,
                tp_key,
                tp_len,
                stack,
            }),
            Err(e) => {
                self.machine
                    .edit(|m| {
                        if !tp_key.matches(m, tp, tp_len) {
                            return Err(Fault::Unmapped);
                        }
                        stack.release(m)?;
                        m.unmap(tp)
                    })
                    .map_err(|_| Errno::IO)?
                    .map_err(|_| Errno::IO)?;
                Err(e)
            }
        }
    }
    fn detach_bionic(&self, res: &Resources) -> Result<(), Error> {
        self.services
            .detach_thread(res.tid, true, &self.machine)
            .map_err(|_| Error::Cleanup)
    }
    fn detach_tls(&self, res: &Resources) -> Result<(), Error> {
        if let Some(hooks) = &self.hooks {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                hooks.finish(res.tid, res.tp, &self.machine)
            }))
            .map_err(|_| Error::WorkerPanic)?
            .map_err(Error::Hook)?;
        }
        self.detach_bionic(res)
    }
    fn release_memory(&self, res: &Resources) -> Result<(), Error> {
        if self
            .services
            .threads
            .lock()
            .map_err(|_| Error::Cleanup)?
            .attached(res.tid)
        {
            return Err(Error::Cleanup);
        }

        self.machine
            .edit(|m| {
                if !res.tp_key.matches(m, res.tp, res.tp_len) {
                    return Err(Fault::Unmapped);
                }
                res.stack.release(m)?;
                m.unmap(res.tp)
            })
            .map_err(Error::Cpu)?
            .map_err(|_| Error::Cleanup)
    }
    /// No native worker exists yet. If cleanup fails retain its resource
    /// receipt and stop the session rather than dropping an unreleased record.
    fn cleanup_unstarted(&self, res: &Resources, hook_admitted: bool) -> Result<(), Error> {
        let detach = if hook_admitted {
            self.detach_tls(res)
        } else {
            self.detach_bionic(res)
        };
        match detach.and_then(|()| self.release_memory(res)) {
            Ok(()) => {
                self.discard_reservation(res.tp);
                Ok(())
            }
            Err(e) => {
                self.complete(res.tp, Outcome::Failed(e));
                self.request_stop();
                Err(e)
            }
        }
    }
    fn discard_reservation(&self, tp: u64) {
        if let Ok(mut s) = self.state.lock() {
            s.records.remove(&tp);
            self.changed.notify_all();
        }
    }
    // Complete detached records under the registry gate; the memory release
    // itself is a short checked edit. A cleanup failure is retained and
    // reported instead of silently forgetting a live/stale mapping.
    fn reap_detached(&self, s: &mut State, tp: u64) -> Result<(), Error> {
        let r = s.records.get_mut(&tp).ok_or(Error::Cleanup)?;
        if r.detached && r.outcome.is_some() {
            if r.admitted {
                if let Some(Outcome::Failed(e)) = r.outcome {
                    if e != Error::Cancelled {
                        s.detached_failure.get_or_insert(e);
                    }
                }
            }
            let res = r.resources.as_ref().ok_or(Error::Cleanup)?;
            if let Err(e) = self.release_memory(res) {
                r.outcome = Some(Outcome::Failed(e));
                return Err(e);
            }
            let r = s.records.remove(&tp).ok_or(Error::Cleanup)?;
            if let Some(host) = r.host {
                s.detached_done.push(host);
            }
        }
        Ok(())
    }
    fn detach_record(&self, tp: u64) -> Result<(), Error> {
        let mut s = self.state.lock().map_err(|_| Error::Cleanup)?;
        s.records.get_mut(&tp).ok_or(Error::Cleanup)?.detached = true;
        let r = self.reap_detached(&mut s, tp);
        self.changed.notify_all();
        r
    }
    fn complete(&self, tp: u64, outcome: Outcome) {
        if let Ok(mut s) = self.state.lock() {
            if let Some(r) = s.records.get_mut(&tp) {
                r.outcome = Some(outcome);
                let _ = self.reap_detached(&mut s, tp);
            }
            self.changed.notify_all();
        }
    }
    fn default_attr(&self) -> Attr {
        Attr {
            detached: false,
            stack_size: self.config.stack_size,
            stack_base: 0,
        }
    }
    fn attr_key(m: &armr_memory::AddressSpace, addr: u64) -> Result<(u64, u64), Errno> {
        if addr == 0
            || addr % 8 != 0
            || m.check_read(addr, ATTR_BYTES).is_err()
            || m.check_write(addr, ATTR_BYTES).is_err()
        {
            return Err(Errno::FAULT);
        }
        Ok((
            addr,
            m.allocation_id(addr, ATTR_BYTES)
                .map_err(|_| Errno::FAULT)?,
        ))
    }
    fn attr_write(m: &mut armr_memory::AddressSpace, addr: u64, a: Attr) -> Result<(), Errno> {
        m.write(addr, &a.wire()).map_err(|_| Errno::FAULT)
    }
    fn attribute(&self, name: &str, args: [u64; 6]) -> Result<Result<u64, Errno>, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Cleanup)?;
        self.machine
            .edit(|m| {
                if name == "pthread_getattr_np" {
                    let r = s.records.get(&args[0]).ok_or(Errno(3))?;
                    if !r.admitted || r.outcome.is_some() {
                        return Err(Errno(3));
                    }
                    let res = r.resources.as_ref().ok_or(Errno::INVAL)?;
                    let key = Self::attr_key(m, args[1])?;
                    if s.attrs.contains_key(&key) {
                        return Err(Errno::BUSY);
                    }
                    if s.attrs.len() >= 4096 {
                        return Err(Errno::AGAIN);
                    }
                    let a = Attr {
                        detached: r.detached,
                        stack_size: res.stack.size(),
                        stack_base: res.stack.base(),
                    };
                    Self::attr_write(m, args[1], a)?;
                    s.attrs.insert(key, a);
                    return Ok(0);
                }
                let key = Self::attr_key(m, args[0])?;
                if name == "pthread_attr_init" {
                    if s.attrs.contains_key(&key) {
                        return Err(Errno::BUSY);
                    }
                    if s.attrs.len() >= 4096 {
                        return Err(Errno::AGAIN);
                    }
                    let a = self.default_attr();
                    Self::attr_write(m, args[0], a)?;
                    s.attrs.insert(key, a);
                    return Ok(0);
                }
                let a = s.attrs.get_mut(&key).ok_or(Errno::INVAL)?;
                match name {
                    "pthread_attr_destroy" => {
                        m.write(args[0], &[0; ATTR_BYTES])
                            .map_err(|_| Errno::FAULT)?;
                        s.attrs.remove(&key);
                        Ok(0)
                    }
                    "pthread_attr_setdetachstate" => {
                        if args[1] as u32 > 1 {
                            return Err(Errno::INVAL);
                        }
                        let new = Attr {
                            detached: args[1] as u32 == 1,
                            ..*a
                        };
                        Self::attr_write(m, args[0], new)?;
                        *a = new;
                        Ok(0)
                    }
                    "pthread_attr_setstacksize" => {
                        let n = usize::try_from(args[1]).map_err(|_| Errno::INVAL)?;
                        if n < 16384 || n > self.config.stack_size {
                            return Err(Errno::INVAL);
                        }
                        let n = n.checked_add(4095).ok_or(Errno::INVAL)? & !4095;
                        if n > self.config.stack_size {
                            return Err(Errno::INVAL);
                        }
                        let new = Attr {
                            stack_size: n,
                            stack_base: 0,
                            ..*a
                        };
                        Self::attr_write(m, args[0], new)?;
                        *a = new;
                        Ok(0)
                    }
                    "pthread_attr_getstack" => {
                        if args[1] == 0
                            || args[2] == 0
                            || m.check_write(args[1], 8).is_err()
                            || m.check_write(args[2], 8).is_err()
                        {
                            return Err(Errno::FAULT);
                        }
                        m.write(args[1], &a.stack_base.to_le_bytes())
                            .map_err(|_| Errno::FAULT)?;
                        m.write(args[2], &(a.stack_size as u64).to_le_bytes())
                            .map_err(|_| Errno::FAULT)?;
                        Ok(0)
                    }
                    _ => Err(Errno::NOTSUP),
                }
            })
            .map_err(Error::Cpu)
    }
    fn create(
        self: &Arc<Self>,
        parent: u32,
        out: u64,
        attr: u64,
        start: u64,
        arg: u64,
    ) -> Result<Result<u64, Errno>, Error> {
        // POSIX pthread_create inherits only the parent's blocked mask, not
        // its alternate signal stack or arbitrary host signal state.
        let parent_mask = self
            .services
            .threads
            .lock()
            .map_err(|_| Error::Cleanup)?
            .signal_mask(parent)
            .map_err(|_| Error::Cleanup)?;
        let attributes = if attr == 0 {
            self.default_attr()
        } else {
            let s = self.state.lock().map_err(|_| Error::Cleanup)?;
            match self
                .machine
                .inspect(|m| {
                    Self::attr_key(m, attr)
                        .and_then(|k| s.attrs.get(&k).copied().ok_or(Errno::INVAL))
                })
                .map_err(Error::Cpu)?
            {
                Ok(v) => v,
                Err(e) => return Ok(Err(e)),
            }
        };
        if attributes.stack_base != 0 {
            return Ok(Err(Errno::NOTSUP));
        }

        let out_key = self
            .machine
            .inspect(|m| {
                if !self.code.accepts(m, start) {
                    return Err(Errno::INVAL);
                }
                if out == 0 || out % 8 != 0 || m.check_write(out, 8).is_err() {
                    return Err(Errno::FAULT);
                }
                m.mapping_key(out, 8).map_err(|_| Errno::FAULT)
            })
            .map_err(Error::Cpu)?;
        let out_key = match out_key {
            Ok(k) => k,
            Err(e) => return Ok(Err(e)),
        };
        let tp = match self.reserve() {
            Ok(p) => p,
            Err(e) => return Ok(Err(e)),
        };
        let resources = match self.allocate(tp, attributes.stack_size) {
            Ok(r) => Arc::new(r),
            Err(e) => {
                self.discard_reservation(tp);
                return Ok(Err(e));
            }
        };
        self.state
            .lock()
            .map_err(|_| Error::Cleanup)?
            .records
            .get_mut(&tp)
            .ok_or(Error::Cleanup)?
            .resources = Some(resources.clone());
        let inherited = self
            .services
            .threads
            .lock()
            .map_err(|_| Error::Cleanup)?
            .set_signal_mask(resources.tid, parent_mask);
        if inherited.is_err() {
            self.cleanup_unstarted(&resources, false)?;
            return Err(Error::Cleanup);
        }
        // A failed admission is required to have no extension state. A panic
        // is unknown state, so preserve all storage and stop this session.
        if let Some(hooks) = &self.hooks {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                hooks.admit(resources.tid, resources.tp, &self.machine)
            })) {
                Ok(Ok(())) => {
                    let live = self
                        .machine
                        .inspect(|m| {
                            resources.tp_key.matches(m, resources.tp, resources.tp_len)
                                && resources
                                    .stack
                                    .validate_sp(m, resources.stack.top())
                                    .is_ok()
                        })
                        .map_err(Error::Cpu)?;
                    if !live {
                        self.cleanup_unstarted(&resources, true)?;
                        return Err(Error::Memory);
                    }
                }
                Ok(Err(e)) => {
                    self.cleanup_unstarted(&resources, false)?;
                    return Err(Error::Hook(e));
                }
                Err(_) => {
                    self.complete(tp, Outcome::Failed(Error::WorkerPanic));
                    self.request_stop();
                    return Err(Error::WorkerPanic);
                }
            }
        }
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (gate_tx, gate_rx) = mpsc::sync_channel::<bool>(1);
        let runtime = Arc::clone(self);
        let res = resources.clone();
        let host = thread::Builder::new()
            .name("armr-guest-worker".into())
            .spawn(move || {
                // Worker owns its thread-affine native processor and cannot run
                // guest code before the creator publishes pthread_t.
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        match runtime.machine.attach() {
                            Ok(mut cpu) => {
                                if ready_tx.send(true).is_err() || gate_rx.recv() != Ok(true) {
                                    return Err(Error::Cancelled);
                                }
                                let ret = runtime.call_guest(&mut cpu, &res, start, arg)?;
                                runtime.finalize_tls(&mut cpu, &res)?;
                                Ok(match ret {
                                    Action::Return(x) | Action::Exit(x) => x,
                                })
                            }
                            Err(e) => {
                                let _ = ready_tx.send(false);
                                Err(Error::Cpu(e))
                            }
                        }
                    }))
                    .unwrap_or(Err(Error::WorkerPanic));
                match runtime.detach_tls(&res) {
                    Ok(()) => runtime.complete(
                        tp,
                        match result {
                            Ok(v) => Outcome::Returned(v),
                            Err(e) => Outcome::Failed(e),
                        },
                    ),
                    Err(e) => {
                        // Unknown extension/Bionic teardown state is terminal.
                        // Do not resume another guest task with orphaned refs.
                        runtime.request_stop();
                        runtime.complete(tp, Outcome::Failed(e));
                    }
                }
            });
        let host = match host {
            Ok(h) => h,
            Err(_) => {
                self.cleanup_unstarted(&resources, true)?;
                return Ok(Err(Errno::AGAIN));
            }
        };
        {
            let mut s = self.state.lock().map_err(|_| Error::Cleanup)?;
            s.records.get_mut(&tp).ok_or(Error::Cleanup)?.host = Some(host);
        }
        if ready_rx.recv_timeout(Duration::from_secs(3)) != Ok(true) {
            self.detach_record(tp)?;
            let _ = gate_tx.send(false);
            return Ok(Err(Errno::AGAIN));
        }
        // Hold scheduler state during the final admission so Stop cannot be
        // interposed between publication and the start gate.
        let mut s = self.state.lock().map_err(|_| Error::Cleanup)?;
        if s.stopped {
            drop(s);
            self.detach_record(tp)?;
            let _ = gate_tx.send(false);
            return Ok(Err(Errno::INTR));
        }
        let write = self.machine.edit(|m| {
            if !out_key.matches(m, out, 8) {
                return Err(Errno::FAULT);
            }
            m.write(out, &tp.to_le_bytes()).map_err(|_| Errno::FAULT)
        });
        match write {
            Ok(Ok(())) => {
                if gate_tx.send(true).is_err() {
                    drop(s);
                    self.detach_record(tp)?;
                    return Err(Error::WorkerPanic);
                }
                let record = s.records.get_mut(&tp).ok_or(Error::Cleanup)?;
                record.admitted = true;
                record.detached = attributes.detached;
                Ok(Ok(0))
            }
            Ok(Err(e)) => {
                drop(s);
                self.detach_record(tp)?;
                let _ = gate_tx.send(false);
                Ok(Err(e))
            }
            Err(e) => {
                drop(s);
                self.detach_record(tp)?;
                let _ = gate_tx.send(false);
                Err(Error::Cpu(e))
            }
        }
    }
    fn join(&self, caller: u32, target: u64, result: u64) -> Result<Result<u64, Errno>, Error> {
        let caller = self
            .services
            .threads
            .lock()
            .map_err(|_| Error::Cleanup)?
            .storage(caller)
            .ok_or(Error::Memory)?;
        if caller == target {
            return Ok(Err(Errno(35)));
        }
        let key = if result == 0 {
            None
        } else {
            let k = self
                .machine
                .inspect(|m| {
                    if result % 8 != 0 || m.check_write(result, 8).is_err() {
                        return Err(Errno::FAULT);
                    }
                    m.mapping_key(result, 8).map_err(|_| Errno::FAULT)
                })
                .map_err(Error::Cpu)?;
            match k {
                Ok(k) => Some(k),
                Err(e) => return Ok(Err(e)),
            }
        };
        let mut s = self.state.lock().map_err(|_| Error::Cleanup)?;
        let Some(r) = s.records.get(&target) else {
            return Ok(Err(Errno(3)));
        };
        if !r.admitted || r.detached || r.joining {
            return Ok(Err(Errno::INVAL));
        }
        let mut next = target;
        for _ in 0..=s.join_waits.len() {
            if next == caller {
                return Ok(Err(Errno(35)));
            }
            let Some(&n) = s.join_waits.get(&next) else {
                break;
            };
            next = n;
        }
        s.records.get_mut(&target).unwrap().joining = true;
        s.join_waits.insert(caller, target);
        while !s.stopped && s.records[&target].outcome.is_none() {
            s = self.changed.wait(s).map_err(|_| Error::Cleanup)?;
        }
        s.join_waits.remove(&caller);
        if s.stopped {
            if let Some(r) = s.records.get_mut(&target) {
                r.joining = false;
            }
            return Ok(Err(Errno::INTR));
        }
        let outcome = s.records[&target].outcome.ok_or(Error::Cleanup)?;
        if let (Outcome::Returned(value), Some(key)) = (outcome, key) {
            let r = self
                .machine
                .edit(|m| {
                    if !key.matches(m, result, 8) {
                        return Err(Errno::FAULT);
                    }
                    m.write(result, &value.to_le_bytes())
                        .map_err(|_| Errno::FAULT)
                })
                .map_err(Error::Cpu)?;
            if let Err(e) = r {
                if let Some(r) = s.records.get_mut(&target) {
                    r.joining = false;
                }
                return Ok(Err(e));
            }
        }
        let record = s.records.remove(&target).ok_or(Error::Cleanup)?;
        drop(s);
        let host = record.host.ok_or(Error::Cleanup)?;
        host.join().map_err(|_| Error::WorkerPanic)?;
        self.release_memory(record.resources.as_ref().ok_or(Error::Cleanup)?)?;
        if let Outcome::Failed(e) = outcome {
            return Err(e);
        }
        Ok(Ok(0))
    }
    fn detach(&self, target: u64) -> Result<Result<u64, Errno>, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Cleanup)?;
        let Some(r) = s.records.get_mut(&target) else {
            return Ok(Err(Errno(3)));
        };
        if !r.admitted || r.detached || r.joining {
            return Ok(Err(Errno::INVAL));
        }
        r.detached = true;
        self.reap_detached(&mut s, target)?;
        Ok(Ok(0))
    }
    fn begin_dispatch(&self) -> Result<Active<'_>, Error> {
        let finished = {
            let mut s = self.state.lock().map_err(|_| Error::Cleanup)?;
            if s.stopped {
                return Err(Error::Cancelled);
            }
            s.active_dispatches = s.active_dispatches.checked_add(1).ok_or(Error::Cleanup)?;
            let mut ready = Vec::new();
            let mut i = 0;
            while i < s.detached_done.len() {
                if s.detached_done[i].is_finished() {
                    ready.push(s.detached_done.swap_remove(i));
                } else {
                    i += 1;
                }
            }
            ready
        };

        let active = Active(&self.state, &self.changed);
        for h in finished {
            h.join().map_err(|_| Error::WorkerPanic)?;
        }
        Ok(active)
    }
    /// All named imports require exact executable cell provenance. Special
    /// thread lifecycle calls are handled here rather than fake libc success.
    pub fn dispatch(
        self: &Arc<Self>,
        tid: u32,
        imm: u32,
        pc_after: u64,
        args: [u64; 6],
    ) -> Result<Action, Error> {
        let _active = self.begin_dispatch()?;
        let name = self
            .machine
            .inspect(|m| self.imports.name(imm, pc_after, m))
            .map_err(Error::Cpu)?
            .map_err(Error::Import)?;
        if !self
            .services
            .threads
            .lock()
            .map_err(|_| Error::Cleanup)?
            .attached(tid)
        {
            return Err(Error::InvalidConfiguration);
        }
        if name == "pthread_once" {
            return Err(Error::FrameRequired);
        }
        if !matches!(
            name,
            "pthread_create" | "pthread_join" | "pthread_detach" | "pthread_exit"
        ) && !ATTR_NAMES.contains(&name)
        {
            return self
                .imports
                .dispatch_shared(imm, pc_after, args, tid, &self.services, &self.machine)
                .map(Action::Return)
                .map_err(|error| self.terminal_import(error));
        }
        let (storage, id) = self
            .services
            .threads
            .lock()
            .map_err(|_| Error::Cleanup)?
            .begin_call(tid)
            .map_err(|e| Error::Import(ImportError::Dispatch(e)))?;
        struct Lease<'a>(&'a Mutex<crate::tls::Threads>, u32);
        impl Drop for Lease<'_> {
            fn drop(&mut self) {
                self.0
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .end_call(self.1);
            }
        }
        let _lease = Lease(&self.services.threads, tid);
        let valid = |m: &armr_memory::AddressSpace| {
            id.matches(m, storage, 64) && m.check_write(storage, 64).is_ok()
        };
        if !self.machine.inspect(valid).map_err(Error::Cpu)? {
            return Err(Error::Memory);
        }
        let code = |r: Result<u64, Errno>| Action::Return(r.unwrap_or_else(|e| e.0 as u64));
        let result = match name {
            "pthread_create" => self
                .create(tid, args[0], args[1], args[2], args[3])
                .map(code),
            "pthread_join" => self.join(tid, args[0], args[1]).map(code),
            "pthread_detach" => self.detach(args[0]).map(code),
            "pthread_exit" => Ok(Action::Exit(args[0])),
            _ => self.attribute(name, args).map(code),
        }?;
        if !self.machine.inspect(valid).map_err(Error::Cpu)? {
            return Err(Error::Memory);
        }
        Ok(result)
    }

    fn call_guest(
        self: &Arc<Self>,
        cpu: &mut Processor,
        res: &Resources,
        entry: u64,
        value: u64,
    ) -> Result<Action, Error> {
        if !self
            .machine
            .inspect(|m| self.code.accepts(m, entry))
            .map_err(Error::Cpu)?
        {
            return Err(Error::InvalidStart);
        }
        let mut regs: Registers = cpu
            .prepare_call(
                entry,
                self.config.return_gate,
                &res.stack,
                &[Arg::Gpr(value)],
                res.tp,
            )
            .map_err(Error::Cpu)?;
        for _ in 0..self.config.max_slices {
            if self.state.lock().map_err(|_| Error::Cleanup)?.stopped {
                return Err(Error::Cancelled);
            }
            match cpu
                .run(&mut regs, self.config.slice_ticks)
                .map_err(Error::Cpu)?
                .exit
            {
                Exit::Budget => continue,
                Exit::Svc(0) => {
                    let good = regs.pc == self.config.return_gate + 4
                        && regs.sp == res.stack.top()
                        && self
                            .machine
                            .inspect(|m| {
                                self.return_key.matches(m, self.config.return_gate, 4)
                                    && m.instruction(self.config.return_gate) == Ok(0xd4000001)
                            })
                            .map_err(Error::Cpu)?;
                    return if good {
                        Ok(Action::Return(regs.x[0]))
                    } else {
                        Err(Error::UnexpectedExit)
                    };
                }
                Exit::Svc(imm) => {
                    match self.dispatch_register_frame(res.tid, imm, cpu, &mut regs, &res.stack)? {
                        Action::Return(x) => regs.x[0] = x,
                        Action::Exit(x) => return Ok(Action::Exit(x)),
                    }
                }
                Exit::Cancelled => return Err(Error::Cancelled),
                _ => return Err(Error::GuestFault),
            }
        }
        Err(Error::Timeout)
    }
    fn finalize_tls(self: &Arc<Self>, cpu: &mut Processor, res: &Resources) -> Result<(), Error> {
        // POSIX destructor iteration bound, preserving each real guest callback.
        for _ in 0..4 {
            let calls = self
                .services
                .threads
                .lock()
                .map_err(|_| Error::Cleanup)?
                .drain(res.tid)
                .map_err(|_| Error::Cleanup)?;
            if calls.is_empty() {
                return Ok(());
            }
            for call in calls {
                if matches!(
                    self.call_guest(cpu, res, call.function, call.value)?,
                    Action::Exit(_)
                ) {
                    return Err(Error::DestructorExit);
                }
                self.services
                    .threads
                    .lock()
                    .map_err(|_| Error::Cleanup)?
                    .complete(res.tid, call)
                    .map_err(|_| Error::Cleanup)?;
            }
        }
        Ok(())
    }
    /// A compiler stack-protector failure is process-terminal, including
    /// unrelated guest workers and outstanding waits. Typed dispatch paths
    /// must use this same error boundary instead of returning guest success.
    pub(super) fn terminal_import(&self, error: ImportError) -> Error {
        if error == ImportError::Dispatch(crate::DispatchError::StackProtection) {
            self.request_stop();
        }
        Error::Import(error)
    }
    /// Stop is terminal for a session. Wake imports and stop bounded CPU slices.
    pub fn request_stop(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.stopped = true;
            self.changed.notify_all();
        }
        self.services.request_stop();
        self.machine.stop_token().request();
    }
    /// Drain owned running workers, including detached ones, before map disposal.
    /// Do not call while owning a guest-memory view or from one of these workers.
    pub fn shutdown(&self, timeout: Duration) -> Result<(), Error> {
        self.request_stop();
        let end = Instant::now().checked_add(timeout).ok_or(Error::Timeout)?;
        let mut s = self.state.lock().map_err(|_| Error::Cleanup)?;
        while s.active_dispatches != 0 || s.records.values().any(|r| r.outcome.is_none()) {
            let rem = end.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Err(Error::Timeout);
            }
            s = self
                .changed
                .wait_timeout(s, rem.min(Duration::from_secs(1)))
                .map_err(|_| Error::Cleanup)?
                .0;
        }
        let records = std::mem::take(&mut s.records);
        let detached = std::mem::take(&mut s.detached_done);
        let mut failure = s.detached_failure;
        drop(s);
        for h in detached {
            if h.join().is_err() {
                failure.get_or_insert(Error::WorkerPanic);
            }
        }
        for r in records.into_values() {
            if let Some(host) = r.host {
                if host.join().is_err() {
                    failure.get_or_insert(Error::WorkerPanic);
                }
            }
            if let Some(res) = r.resources.as_ref() {
                if let Err(e) = self.release_memory(res) {
                    failure.get_or_insert(e);
                }
            } else {
                failure.get_or_insert(Error::Cleanup);
            }
            if r.admitted {
                if let Some(Outcome::Failed(e)) = r.outcome {
                    if e != Error::Cancelled {
                        failure.get_or_insert(e);
                    }
                }
            }
        }
        if let Some(e) = failure {
            // A partially drained failed shutdown remains terminal, and a
            // repeated shutdown cannot report false success after records were
            // consumed. The caller must discard this entire process/session.
            if let Ok(mut s) = self.state.lock() {
                s.detached_failure.get_or_insert(e);
            }
            return Err(e);
        }
        Ok(())
    }
}
