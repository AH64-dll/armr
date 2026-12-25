use armr_android::{
    native::{AbiError, Delivery, Fields, Host, Layout, NativeActivity},
    Event,
};
use armr_bionic::Services;
use armr_cpu::owned::{Exit, OwnedCpu, Registers};
use armr_elf::modules::{
    catalog::{CatalogImage, CodeMap},
    ModuleError, PreparedModules,
};
use armr_input::{
    guest::{GuestInput, GuestIo, Value},
    PointerAction, Viewport,
};
use armr_memory::{heap::GuestHeap, AddressSpace, Permissions};
use armr_platform::SystemClocks;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
const BASE: u64 = 0x1000_0000;
const TRAPS: u64 = 0x2000_0000;
const RETURN: u64 = TRAPS + 0x1000;
const DATA: u64 = 0x3000_0000;
const TLS: u64 = 0x3400_0000;
const CTOR_ARGS: u64 = 0x3600_0000;
const MAX_PROCESS_HOOKS: usize = 128;
const STACK: u64 = 0x4000_0000;
const TOP: u64 = STACK + 65536;
const HEAP: u64 = 0x5000_0000;
const SAVED: u64 = 0x6000_0000;
const LIBC: &[&str] = &["calloc", "malloc", "free", "memcpy", "memcmp"];
const ASSETS: &[&str] = &[
    "AAssetManager_open",
    "AAsset_getLength64",
    "AAsset_getRemainingLength64",
    "AAsset_read",
    "AAsset_seek64",
    "AAsset_getBuffer",
    "AAsset_close",
];
const MAX_SAVED: usize = armr_android::native::MAX_SAVED_BYTES;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    Abi(AbiError),
    InvalidElf,
    MissingEntry,
    Dependency,
    UnexpectedInitializer,
    Import(String),
    Memory,
    InvalidMedia,
    Service(&'static str),
    Input,
    Stopped,
    Ownership,
    Bounds,
}
impl From<AbiError> for Fault {
    fn from(e: AbiError) -> Self {
        Self::Abi(e)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessReceipt {
    pub initializers: usize,
    pub jni_on_unload: bool,
    pub finalizers: usize,
}
pub trait Media {
    fn imports(&self) -> &'static [&'static str];
    /// Receives only this backend's installed guest RX service thunks.
    /// Implementations may return these *guest* addresses from supported
    /// proc-address queries. No host function pointer is exposed.
    fn bind_imports(&mut self, _entries: &[(&'static str, u64)]) -> Result<(), Fault> {
        Ok(())
    }
    /// Reserve only owned window/graphics mappings. Do not modify existing executable mappings.
    fn install(&mut self, _m: &mut AddressSpace) -> Result<(), Fault> {
        Ok(())
    }
    /// Host-provided implementation handles only media import names it explicitly advertised.
    fn call(&mut self, name: &str, r: &mut Registers, m: &mut AddressSpace) -> Result<(), Fault>;
}
struct Io<'a>(&'a mut AddressSpace, &'a CodeMap);
impl GuestIo for Io<'_> {
    fn executable(&self, pc: u64) -> bool {
        self.1.accepts(self.0, pc)
    }
    fn write_handle(&mut self, at: u64, v: u64) -> bool {
        self.0.write(at, &v.to_le_bytes()).is_ok()
    }
}
/// Single owner, immutable guest ELF code, supported first-party freestanding workload.
/// This is **not** a sandbox boundary for untrusted applications. Use an isolated process.
pub struct Driver<M: Media> {
    cpu: OwnedCpu,
    code: CodeMap,
    jni: crate::jni::Jni,
    input: GuestInput,
    services: Services<SystemClocks>,
    tid: u32,
    entry: u64,
    media: M,
    imports: Vec<&'static str>,
    live: BTreeMap<u64, (usize, u64)>,
    stopped: bool,
    active: bool,
    owner: u64,
    retired_handled: u64,
    initialized: usize,
    finalizers: Vec<u64>,
    on_unload: Option<u64>,
    last_fault: Option<Fault>,
}
impl<M: Media> Driver<M> {
    pub fn load(elf: &[u8], export: &[u8], media: M) -> Result<Self, Fault> {
        Self::load_catalog(
            "root.so",
            &BTreeMap::from([("root.so", elf)]),
            export,
            media,
        )
    }
    /// Only the supplied exact-name byte catalog is visible; DT_NEEDED cannot
    /// look up a host pathname. No dynamic app install or file discovery.
    pub fn load_catalog(
        root: &str,
        catalog: &BTreeMap<&str, &[u8]>,
        export: &[u8],
        mut media: M,
    ) -> Result<Self, Fault> {
        let total = catalog
            .values()
            .try_fold(0usize, |sum, b| sum.checked_add(b.len()))
            .ok_or(Fault::Bounds)?;
        if total > 8 * 1024 * 1024 || catalog.len() > 32 || export.is_empty() {
            return Err(Fault::Bounds);
        }
        let set =
            PreparedModules::prepare(root, catalog, BASE, &BTreeSet::new()).map_err(
                |e| match e {
                    ModuleError::Missing(_) => Fault::Dependency,
                    _ => Fault::InvalidElf,
                },
            )?;
        let mut imports = LIBC.to_vec();
        imports.extend_from_slice(ASSETS);
        imports.push("ANativeActivity_finish");
        imports.extend_from_slice(armr_input::guest::IMPORTS);
        let first_media = imports.len();
        imports.extend_from_slice(media.imports());
        if imports.len() > 256
            || imports.iter().any(|n| n.is_empty())
            || imports.iter().collect::<BTreeSet<_>>().len() != imports.len()
        {
            return Err(Fault::InvalidMedia);
        }
        let mut unknown = None;
        let (modules, static_tls) = set
            .link_static_tls(|name| {
                let pos = imports.iter().position(|s| s.as_bytes() == name);
                if pos.is_none() {
                    unknown = Some(String::from_utf8_lossy(name).into_owned())
                }
                pos.map(|i| TRAPS + 8 * i as u64)
            })
            .map_err(|_| unknown.map_or(Fault::InvalidElf, Fault::Import))?;
        let CatalogImage {
            memory: mut m,
            code,
            entry,
            initializers,
            finalizers,
        } = modules
            .catalog_image(export, 16 * 1024 * 1024, 256)
            .map_err(|_| Fault::MissingEntry)?;
        // Same fixed workload scope as guest entry; an ELF export is not an
        // application sandbox. No callbacks outside these validated catalog mappings.
        if initializers.len().saturating_add(finalizers.len()) > MAX_PROCESS_HOOKS {
            return Err(Fault::Bounds);
        }
        if !initializers.is_empty() {
            // AOSP constructors receive argc, argv, envp. The fixture owns one
            // argument and an empty environment; never copy host env or paths.
            let mut b = vec![0u8; 64];
            b[..8].copy_from_slice(&(CTOR_ARGS + 32).to_le_bytes());
            b[32..51].copy_from_slice(b"armr-owned-fixture\0");
            m.map(CTOR_ARGS, b.len(), Permissions::R, &b)
                .map_err(|_| Fault::Memory)?;
        }
        let mut tramp = vec![];
        for _ in &imports {
            tramp.extend_from_slice(&(0xd4000001u32 | (0x72 << 5)).to_le_bytes());
            tramp.extend_from_slice(&0xd65f03c0u32.to_le_bytes())
        }
        m.map(TRAPS, tramp.len(), Permissions::RX, &tramp)
            .map_err(|_| Fault::Memory)?;
        m.map(
            RETURN,
            4,
            Permissions::RX,
            &(0xd4000001u32 | (0x7f << 5)).to_le_bytes(),
        )
        .map_err(|_| Fault::Memory)?;
        // The bionic owner may initialize only its first 64 bytes. DT_TPREL
        // relocations and per-module initial contents follow that prefix.
        static_tls.map(&mut m, TLS).map_err(|_| Fault::Memory)?;
        for (base, size) in [(DATA, 4096), (STACK, 65536)] {
            m.map(base, size, Permissions::RW, &[])
                .map_err(|_| Fault::Memory)?;
        }
        m.write(DATA + 0x300, b"/data/user/0/armr.fixture\0")
            .map_err(|_| Fault::Memory)?;
        let entries: Vec<_> = imports
            .iter()
            .enumerate()
            .skip(first_media)
            .map(|(i, &name)| (name, TRAPS + 8 * i as u64))
            .collect();
        media.install(&mut m)?;
        media.bind_imports(&entries)?;
        let services = Services::new(SystemClocks);
        services
            .install_heap(GuestHeap::new(HEAP, 2 * 1024 * 1024).map_err(|_| Fault::Memory)?)
            .map_err(|_| Fault::Memory)?;
        let tid = services
            .attach_serial(TLS, &mut m)
            .map_err(|_| Fault::Memory)?;
        let jni = crate::jni::Jni::install(tid, &mut m)?;
        let on_load = modules.root().metadata.export(b"JNI_OnLoad");
        let on_unload = modules.root().metadata.export(b"JNI_OnUnload");
        if [on_load, on_unload]
            .into_iter()
            .flatten()
            .any(|pc| !code.accepts(&m, pc))
        {
            return Err(Fault::InvalidElf);
        }
        let mut host = Self {
            code,
            jni,
            cpu: OwnedCpu::new(m).map_err(|_| Fault::Service("Dynarmic unavailable"))?,
            input: GuestInput::new(true).map_err(|_| Fault::Input)?,
            services,
            tid,
            entry,
            media,
            imports,
            live: BTreeMap::new(),
            stopped: false,
            active: false,
            owner: 0,
            retired_handled: 0,
            initialized: 0,
            finalizers,
            on_unload,
            last_fault: None,
        };
        for pc in initializers {
            host.checked_process_call(pc, &[1, CTOR_ARGS, CTOR_ARGS + 16])?;
            host.initialized += 1;
        }
        if let Some(pc) = on_load {
            let v = host
                .call_guest(pc, &[crate::jni::VM, 0])
                .map_err(|e| host.last_fault.take().unwrap_or(e.into()))?;
            if !matches!(v as u32, 0x10001 | 0x10002 | 0x10004 | 0x10006) {
                return Err(Fault::Service("unsupported JNI_OnLoad version"));
            }
        }
        Ok(host)
    }
    fn checked_process_call(&mut self, pc: u64, args: &[u64]) -> Result<u64, Fault> {
        self.call_guest(pc, args)
            .map_err(|e| self.last_fault.take().unwrap_or(e.into()))
    }
    /// Explicit normal close after the last activity is gone. A cancelled,
    /// faulted or dropped process NEVER runs untrusted cleanup implicitly.
    /// Already scheduled hooks are consumed once; failure terminates the
    /// process without calling or retrying any more guest code.
    pub fn finish_process(&mut self) -> Result<ProcessReceipt, Fault> {
        if self.stopped {
            return Err(Fault::Stopped);
        }
        if self.active {
            return Err(Fault::Ownership);
        }
        let unload = self.on_unload.take();
        let finalizers = std::mem::take(&mut self.finalizers);
        let mut receipt = ProcessReceipt {
            initializers: self.initialized,
            jni_on_unload: false,
            finalizers: 0,
        };
        let result = (|| {
            if let Some(pc) = unload {
                self.checked_process_call(pc, &[crate::jni::VM, 0])?;
                receipt.jni_on_unload = true;
            }
            for pc in finalizers {
                self.checked_process_call(pc, &[])?;
                receipt.finalizers += 1;
            }
            Ok(receipt)
        })();
        self.stop();
        result.and_then(|r| self.last_fault.take().map_or(Ok(r), Err))
    }
    /// Grant only explicit app-owned immutable bytes; no directory traversal or
    /// host-selected files, and no new asset grants after guest activity entry.
    pub fn bind_asset(&mut self, name: &[u8], data: Vec<u8>) -> Result<(), Fault> {
        if self.owner != 0 || self.active || self.stopped {
            return Err(Fault::Ownership);
        }
        self.services
            .bind_asset(name, data)
            .map_err(|_| Fault::Service("asset grant refused"))
    }
    pub fn create(&mut self, saved: Option<&[u8]>) -> Result<NativeActivity, Fault> {
        if self.stopped {
            return Err(Fault::Stopped);
        }
        if self.active {
            return Err(Fault::Ownership);
        }
        let saved = saved.filter(|s| !s.is_empty());
        if let Some(b) = saved {
            if b.len() > MAX_SAVED {
                return Err(Fault::Bounds);
            }
            self.cpu
                .memory_mut()
                .map(SAVED, b.len(), Permissions::R, b)
                .map_err(|_| Fault::Memory)?;
        }
        let layout = Layout {
            activity: DATA,
            callbacks: DATA + 0x100,
            out_size: DATA + 0x180,
        };
        // Genuine guest-bound portable JNI subset; no desktop JVM/ART is implied.
        let f = Fields {
            java_vm: crate::jni::VM,
            jni_env: crate::jni::ENV,
            java_activity: self.jni.activity()?,
            internal_path: DATA + 0x300,
            external_path: 0,
            sdk: 26,
            asset_manager: self
                .services
                .asset_manager()
                .map_err(|_| Fault::Service("asset manager"))?,
            obb_path: 0,
        };
        self.owner = NEXT_OWNER
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| Fault::Ownership)?;
        let r = NativeActivity::create(
            self,
            self.owner,
            layout,
            f,
            self.entry,
            saved.map(|b| (SAVED, b.len())),
        );
        if saved.is_some() {
            self.cpu
                .memory_mut()
                .unmap(SAVED)
                .map_err(|_| Fault::Memory)?;
        }
        match r {
            Ok(a) => {
                self.active = true;
                Ok(a)
            }
            Err(e) => {
                self.stop();
                Err(self.last_fault.take().unwrap_or(e.into()))
            }
        }
    }
    pub fn event(&mut self, a: &mut NativeActivity, event: Event) -> Result<Delivery, Fault> {
        if self.stopped {
            return Err(Fault::Stopped);
        }
        if !self.active || a.owner() != self.owner {
            return Err(Fault::Ownership);
        }
        if matches!(event,Event::InputQueueCreated(q)|Event::InputQueueDestroyed(q) if q!=self.input.queue())
        {
            return Err(Fault::Input);
        }
        match a.dispatch(self, self.owner, event) {
            Ok(d) => {
                if matches!(
                    event,
                    Event::Focus(false) | Event::Pause | Event::WindowDestroyed(_)
                ) {
                    self.input.discard_pending();
                }
                if matches!(event, Event::InputQueueDestroyed(_)) {
                    self.retired_handled = self
                        .retired_handled
                        .saturating_add(self.input.finished().handled);
                    self.input.shutdown();
                    match GuestInput::new(true) {
                        Ok(next) => self.input = next,
                        Err(_) => {
                            self.stop();
                            a.cancel();
                            return Err(Fault::Input);
                        }
                    }
                }
                if event == Event::Destroy {
                    if let Err(e) = self.jni.retire_activity() {
                        self.stop();
                        return Err(e);
                    }
                    self.active = false;
                }
                Ok(d)
            }
            Err(e) => {
                if a.cancelled() {
                    self.stop();
                }
                Err(self.last_fault.take().unwrap_or(e.into()))
            }
        }
    }
    pub fn pointer(
        &mut self,
        a: &NativeActivity,
        action: PointerAction,
        point: (i32, i32),
        viewport: Viewport,
        time: u64,
    ) -> Result<(), Fault> {
        self.can_input(a)?;
        self.input
            .window_mut()
            .submit_pointer(action, point, viewport, viewport, time)
            .map_err(|_| Fault::Input)?;
        Ok(())
    }
    fn can_input(&self, a: &NativeActivity) -> Result<(), Fault> {
        if self.stopped || !self.active || a.owner() != self.owner || !a.accepts_pointer_input() {
            Err(Fault::Input)
        } else {
            Ok(())
        }
    }
    pub fn pump(&mut self, a: &NativeActivity) -> Result<bool, Fault> {
        self.can_input(a)?;
        let Some(cb) = self.input.begin_callback(7).map_err(|_| Fault::Input)? else {
            return Ok(false);
        };
        let result = self.call_guest(cb.guest_pc, &cb.args);
        match result {
            Ok(out) => {
                self.input
                    .complete_callback(cb, out as u32 != 0)
                    .map_err(|_| Fault::Input)?;
                Ok(true)
            }
            Err(e) => {
                self.stop();
                Err(self.last_fault.take().unwrap_or(e.into()))
            }
        }
    }
    fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        if let Err(e) = self.jni.shutdown(self.cpu.memory_mut()) {
            if self.last_fault.is_none() {
                self.last_fault = Some(e);
            }
        }

        self.services.request_stop();
        self.cpu.stop_token().request();
        self.input.shutdown();
    }
    pub fn shutdown(&mut self, a: &mut NativeActivity) {
        a.cancel();
        self.stop()
    }
    pub fn media(&self) -> &M {
        &self.media
    }
    pub fn queue(&self) -> u64 {
        self.input.queue()
    }
    pub fn handled(&self) -> u64 {
        self.retired_handled
            .saturating_add(self.input.finished().handled)
    }
    /// Explicit developer opt-in: the fixed desktop Java Probe only, never
    /// speaker/user code or a guest-selected classpath. Linux OpenJDK only.
    #[cfg(feature = "desktop-probe")]
    pub fn enable_owned_desktop_probe(&mut self) -> Result<(), Fault> {
        if self.owner != 0 || self.stopped {
            return Err(Fault::Ownership);
        }
        self.jni.enable_probe()
    }
    #[cfg(feature = "desktop-probe")]
    pub fn desktop_probe_calls(&self) -> Option<u8> {
        self.jni.probe_calls()
    }
    #[cfg(feature = "desktop-probe")]
    pub fn close_owned_desktop_probe(&mut self) -> Result<(), Fault> {
        if self.active {
            return Err(Fault::Ownership);
        }
        self.jni.close_probe()
    }
    /// Narrow host-to-guest instance invocation. This path only exposes int
    /// arguments/results and the real current activity receiver, not arbitrary
    /// host entry addresses or untyped cross-VM function-pointer dispatch.
    pub fn call_registered_activity_i32(
        &mut self,
        a: &mut NativeActivity,
        name: &str,
        ints: &[i32],
    ) -> Result<i32, Fault> {
        if self.stopped || !self.active || a.owner() != self.owner || a.cancelled() {
            return Err(Fault::Ownership);
        }
        if ints.len() > 6 || name.is_empty() || name.len() > 128 {
            return Err(Fault::Bounds);
        }
        let sig = format!("({})I", "I".repeat(ints.len()));
        let (pc, obj) = self
            .jni
            .registered_activity(self.cpu.memory(), &self.code, name, &sig)?;
        let mut args = vec![crate::jni::ENV, obj];
        args.extend(ints.iter().map(|&n| u64::from(n as u32)));
        match self.call_guest(pc, &args) {
            Ok(r) => Ok(r as i32),
            Err(e) => {
                a.cancel();
                self.stop();
                Err(self.last_fault.take().unwrap_or(e.into()))
            }
        }
    }
    pub fn jni_calls(&self) -> u64 {
        self.jni.calls
    }
    pub fn jni_string_loans(&self) -> usize {
        self.jni.borrowed()
    }
    pub fn jni_array_loans(&self) -> usize {
        self.jni.array_loans()
    }
    pub fn jni_references(&self) -> usize {
        self.jni.refs()
    }
    pub fn allocations(&self) -> usize {
        self.live.len()
    }
    fn libc(&mut self, name: &str, args: [u64; 6]) -> Result<u64, Fault> {
        let ret = self
            .services
            .invoke_serial(self.tid, name, args, self.cpu.memory_mut())
            .map_err(|_| Fault::Service("bionic"))?;
        match name {
            "calloc" | "malloc" if ret != 0 => {
                let size = if name == "calloc" {
                    args[0].checked_mul(args[1]).ok_or(Fault::Bounds)?
                } else {
                    args[0]
                };
                let n = usize::try_from(size).map_err(|_| Fault::Bounds)?;
                let id = self
                    .cpu
                    .memory()
                    .allocation_id(ret, n.max(1))
                    .map_err(|_| Fault::Memory)?;
                if self.live.insert(ret, (n, id)).is_some() {
                    return Err(Fault::Memory);
                }
            }
            "free" if args[0] != 0 => {
                self.live.remove(&args[0]).ok_or(Fault::Memory)?;
            }
            _ => {}
        }
        Ok(ret)
    }
    fn import(&mut self, name: &str, r: &mut Registers) -> Result<(), Fault> {
        if LIBC.contains(&name) || ASSETS.contains(&name) {
            r.x[0] = self.libc(name, r.x[..6].try_into().unwrap())?;
            Ok(())
        } else if armr_input::guest::IMPORTS.contains(&name) {
            let result = self
                .input
                .dispatch(
                    name,
                    r.x[..5].try_into().unwrap(),
                    &mut Io(self.cpu.memory_mut(), &self.code),
                )
                .map_err(|_| Fault::Input)?;
            match result {
                Value::Void => {}
                Value::X0(x) => r.x[0] = x,
                Value::S0(x) => r.v[0] = [u64::from(x), 0],
            }
            Ok(())
        } else if name == "ANativeActivity_finish" {
            Err(Fault::Service("guest requested finish"))
        } else {
            self.media.call(name, r, self.cpu.memory_mut())
        }
    }
}
impl<M: Media> Host for Driver<M> {
    fn read(&self, a: u64, b: &mut [u8]) -> bool {
        self.cpu.memory().read(a, b).is_ok()
    }
    fn write(&mut self, a: u64, b: &[u8]) -> bool {
        self.cpu.memory_mut().write(a, b).is_ok()
    }
    fn data_id(&self, a: u64, n: usize) -> Option<u64> {
        self.cpu.memory().allocation_id(a, n).ok()
    }
    fn code_id(&self, pc: u64) -> Option<u64> {
        if !self.code.accepts(self.cpu.memory(), pc) {
            return None;
        }
        self.cpu.memory().instruction(pc).ok()?;
        self.cpu.memory().allocation_id(pc, 4).ok()
    }
    fn take_saved(&mut self, p: u64, n: usize) -> Result<Vec<u8>, AbiError> {
        let &(size, id) = self.live.get(&p).ok_or(AbiError::SavedState)?;
        if n > size || n > MAX_SAVED || self.cpu.memory().allocation_id(p, n.max(1)) != Ok(id) {
            return Err(AbiError::SavedState);
        }
        let mut bytes = vec![0; n];
        if n != 0 && !self.read(p, &mut bytes) {
            return Err(AbiError::Memory);
        }
        self.libc("free", [p, 0, 0, 0, 0, 0])
            .map_err(|_| AbiError::Memory)?;
        Ok(bytes)
    }
    fn call_guest(&mut self, pc: u64, args: &[u64]) -> Result<u64, AbiError> {
        self.jni.begin().map_err(|_| AbiError::GuestFault)?;
        let out = self.call_inner(pc, args);
        if let Err(e) = self.jni.end() {
            self.last_fault = Some(e);
            return Err(AbiError::GuestFault);
        }
        out
    }
}
impl<M: Media> Driver<M> {
    fn call_inner(&mut self, pc: u64, args: &[u64]) -> Result<u64, AbiError> {
        if self.stopped {
            return Err(AbiError::Cancelled);
        }
        self.code_id(pc).ok_or(AbiError::InvalidCode)?;
        if args.len() > 8 {
            return Err(AbiError::GuestFault);
        }
        let mut r = Registers::at(pc, TOP);
        r.thread_pointer = TLS;
        r.x[..args.len()].copy_from_slice(args);
        r.x[30] = RETURN;
        for _ in 0..128 {
            let run = self
                .cpu
                .run(&mut r, 8192)
                .map_err(|_| AbiError::GuestFault)?;
            match run.exit {
                Exit::Svc(0x7f) if r.pc == RETURN + 4 && r.sp == TOP => return Ok(r.x[0]),
                Exit::Svc(n) if crate::jni::Jni::accepts(n) => {
                    if let Err(e) = self
                        .jni
                        .dispatch(n, &mut r, self.cpu.memory_mut(), &self.code)
                    {
                        self.last_fault = Some(e);
                        return Err(AbiError::GuestFault);
                    }
                }
                Exit::Svc(0x72) => {
                    let diff =
                        r.pc.checked_sub(TRAPS + 4)
                            .filter(|d| d % 8 == 0)
                            .ok_or(AbiError::GuestFault)?;
                    let name = *self
                        .imports
                        .get((diff / 8) as usize)
                        .ok_or(AbiError::GuestFault)?;
                    if let Err(e) = self.import(name, &mut r) {
                        self.last_fault = Some(e);
                        return Err(AbiError::GuestFault);
                    }
                }
                _ => return Err(AbiError::GuestFault),
            }
        }
        Err(AbiError::GuestFault)
    }
}
