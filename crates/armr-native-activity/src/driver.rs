use armr_android::{
    native::{AbiError, Delivery, Fields, Host, Layout, NativeActivity},
    Event,
};
use armr_bionic::Services;
use armr_cpu::owned::{Exit, OwnedCpu, Registers};
use armr_elf::LoadPlan;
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
const STACK: u64 = 0x4000_0000;
const TOP: u64 = STACK + 65536;
const HEAP: u64 = 0x5000_0000;
const SAVED: u64 = 0x6000_0000;
const LIBC: &[&str] = &["calloc", "malloc", "free", "memcpy", "memcmp"];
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
pub trait Media {
    fn imports(&self) -> &'static [&'static str];
    /// Reserve only owned window/graphics mappings. Do not modify existing executable mappings.
    fn install(&mut self, _m: &mut AddressSpace) -> Result<(), Fault> {
        Ok(())
    }
    /// Host-provided implementation handles only media import names it explicitly advertised.
    fn call(&mut self, name: &str, r: &mut Registers, m: &mut AddressSpace) -> Result<(), Fault>;
}
struct Io<'a>(&'a mut AddressSpace);
impl GuestIo for Io<'_> {
    fn executable(&self, pc: u64) -> bool {
        (BASE..TRAPS).contains(&pc) && self.0.instruction(pc).is_ok()
    }
    fn write_handle(&mut self, at: u64, v: u64) -> bool {
        self.0.write(at, &v.to_le_bytes()).is_ok()
    }
}
/// Single owner, immutable guest ELF code, supported first-party freestanding workload.
/// This is **not** a sandbox boundary for untrusted applications. Use an isolated process.
pub struct Driver<M: Media> {
    cpu: OwnedCpu,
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
    last_fault: Option<Fault>,
}
impl<M: Media> Driver<M> {
    pub fn load(elf: &[u8], export: &[u8], mut media: M) -> Result<Self, Fault> {
        if elf.len() > 8 * 1024 * 1024 || export.is_empty() {
            return Err(Fault::Bounds);
        }
        let p = LoadPlan::parse(elf, BASE).map_err(|_| Fault::InvalidElf)?;
        let dynamic = p.dynamic().map_err(|_| Fault::InvalidElf)?;
        if !dynamic.needed().is_empty() {
            return Err(Fault::Dependency);
        }
        let entry = dynamic.export(export).ok_or(Fault::MissingEntry)?;
        let mut imports = LIBC.to_vec();
        imports.push("ANativeActivity_finish");
        imports.extend_from_slice(armr_input::guest::IMPORTS);
        imports.extend_from_slice(media.imports());
        if imports.len() > 256
            || imports.iter().any(|n| n.is_empty())
            || imports.iter().collect::<BTreeSet<_>>().len() != imports.len()
        {
            return Err(Fault::InvalidMedia);
        }
        let mut unknown = None;
        let linked = dynamic
            .relocate(|name| {
                let pos = imports.iter().position(|s| s.as_bytes() == name);
                if pos.is_none() {
                    unknown = Some(String::from_utf8_lossy(name).into_owned())
                }
                pos.map(|i| TRAPS + 8 * i as u64)
            })
            .map_err(|_| unknown.map_or(Fault::InvalidElf, Fault::Import))?;
        if !linked.initializers().is_empty() || !linked.finalizers().is_empty() {
            return Err(Fault::UnexpectedInitializer);
        }
        let mut m = linked
            .address_space(16 * 1024 * 1024, 256)
            .map_err(|_| Fault::Memory)?;
        if !(BASE..TRAPS).contains(&entry) || m.instruction(entry).is_err() {
            return Err(Fault::MissingEntry);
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
        for (base, size) in [(DATA, 4096), (TLS, 64), (STACK, 65536)] {
            m.map(base, size, Permissions::RW, &[])
                .map_err(|_| Fault::Memory)?;
        }
        m.write(DATA + 0x300, b"/data/user/0/armr.fixture\0")
            .map_err(|_| Fault::Memory)?;
        media.install(&mut m)?;
        let services = Services::new(SystemClocks);
        services
            .install_heap(GuestHeap::new(HEAP, 2 * 1024 * 1024).map_err(|_| Fault::Memory)?)
            .map_err(|_| Fault::Memory)?;
        let tid = services
            .attach_serial(TLS, &mut m)
            .map_err(|_| Fault::Memory)?;
        Ok(Self {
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
            last_fault: None,
        })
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
        // These opaque fixture fields are not an active Java VM. A fixture using JNI must
        // install real JavaVM/JNIEnv thunks before it can be admitted by this driver.
        let f = Fields {
            java_vm: DATA + 0x200,
            jni_env: DATA + 0x220,
            java_activity: DATA + 0x240,
            internal_path: DATA + 0x300,
            external_path: 0,
            sdk: 26,
            asset_manager: 0,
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
        self.stopped = true;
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
        if LIBC.contains(&name) {
            r.x[0] = self.libc(name, r.x[..6].try_into().unwrap())?;
            Ok(())
        } else if armr_input::guest::IMPORTS.contains(&name) {
            let result = self
                .input
                .dispatch(
                    name,
                    r.x[..5].try_into().unwrap(),
                    &mut Io(self.cpu.memory_mut()),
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
        if !(BASE..TRAPS).contains(&pc) {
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
