//! Opt-in, trusted synthetic ELF runner. This is deliberately not an APK host.
//! Native JIT execution is not a sandbox. The caller owns and authorizes fixtures.
use super::{Event, Session, State, StopToken};
use armr_cpu::{
    marshal,
    owned::{Exit, OwnedCpu, Registers, Stop},
    Arg, Returned,
};
use armr_elf::modules::PreparedModules;
use armr_memory::{AddressSpace, Permissions};
use armr_types::{ArmrError, ErrorKind, Result};
use std::collections::{BTreeMap, BTreeSet};

const RETURN_GATE: u64 = 0x7fff_0000;
const STACK: u64 = 0x7ff0_0000;
const STACK_SIZE: usize = 64 * 1024;
const CALL_TICK_BUDGET: u64 = 1_048_576;
const SVC_LIMIT: usize = 1024;
fn host_error(reason: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::Protocol, reason)
}

/// Host calls are explicit decisions; unknown SVCs cannot be executed as
/// arbitrary syscalls. Return gate SVC 0 is reserved for the guest return.
pub trait ServiceDispatch {
    fn svc(
        &mut self,
        service: u32,
        registers: &mut Registers,
        memory: &mut AddressSpace,
    ) -> Result<()>;
}
pub struct RejectServices;
impl ServiceDispatch for RejectServices {
    fn svc(&mut self, service: u32, _: &mut Registers, _: &mut AddressSpace) -> Result<()> {
        Err(ArmrError::new(
            ErrorKind::Unsupported,
            format!("synthetic guest service {service} is unavailable"),
        ))
    }
}
#[derive(Clone)]
pub struct NativeStop {
    state: StopToken,
    cpu: Stop,
}
impl NativeStop {
    pub fn request(&self) {
        self.state.request_stop();
        self.cpu.request();
    }
}
pub struct NativeFixtureSession {
    state: Session,
    cpu: OwnedCpu,
    ctor: Vec<u64>,
    dtor: Vec<u64>,
    entry: u64,
}
impl NativeFixtureSession {
    /// All module bytes are supplied explicitly by the caller; dependency names
    /// cannot access the filesystem. No proprietary APK or service is provisioned.
    pub fn from_catalog(
        root: &str,
        catalog: &BTreeMap<&str, &[u8]>,
        entry_symbol: &[u8],
        host_deps: &BTreeSet<&str>,
        host_resolver: impl FnMut(&[u8]) -> Option<u64>,
    ) -> Result<Self> {
        let prepared = PreparedModules::prepare(root, catalog, 0x1000_0000, host_deps)
            .map_err(|e| host_error(format!("prepare module set: {e:?}")))?;
        let modules = prepared
            .link(host_resolver)
            .map_err(|e| host_error(format!("link: {e:?}")))?;
        let entry = modules
            .root()
            .metadata
            .export(entry_symbol)
            .ok_or_else(|| host_error("root entry export missing"))?;
        let ctor = modules.initializers().collect::<Vec<_>>();
        let dtor = modules.finalizers().collect::<Vec<_>>();
        // Budget includes both fixtures and scratch stack; fail if maps overlap.
        let mut mem = modules
            .address_space(32 * 1024 * 1024, 256)
            .map_err(|e| host_error(format!("map modules: {e:?}")))?;
        mem.map(STACK, STACK_SIZE, Permissions::RW, &[])
            .map_err(|e| host_error(format!("map stack: {e:?}")))?;
        mem.map(
            RETURN_GATE,
            4,
            Permissions::RX,
            &0xd4000001u32.to_le_bytes(),
        )
        .map_err(|e| host_error(format!("map return gate: {e:?}")))?;
        for address in ctor
            .iter()
            .chain(dtor.iter())
            .chain(std::iter::once(&entry))
        {
            mem.instruction(*address)
                .map_err(|e| host_error(format!("invalid executable target: {e:?}")))?;
        }
        let cpu = OwnedCpu::new(mem).map_err(|e| {
            ArmrError::new(ErrorKind::Unavailable, format!("Dynarmic backend: {e:?}"))
        })?;
        Ok(Self {
            state: Session::new(),
            cpu,
            ctor,
            dtor,
            entry,
        })
    }
    pub fn state(&self) -> State {
        self.state.state()
    }
    pub fn stop_token(&self) -> NativeStop {
        NativeStop {
            state: self.state.stop_token(),
            cpu: self.cpu.stop_token(),
        }
    }
    pub fn memory(&self) -> &AddressSpace {
        self.cpu.memory()
    }
    fn fail<T>(&mut self, err: ArmrError) -> Result<T> {
        let _ = self.state.transition(Event::Fail);
        self.cpu.stop_token().request();
        Err(err)
    }
    /// Run dependency-first ELF constructors, exactly once. Failure poisons
    /// this fixture session; there is no speculative retry of guest side-effects.
    pub fn start(&mut self, services: &mut impl ServiceDispatch) -> Result<()> {
        self.state.transition(Event::Start)?;
        for pc in self.ctor.clone() {
            if let Err(e) = self.call_at(pc, &[], services) {
                return self.fail(e);
            }
        }
        if let Err(e) = self.state.transition(Event::Ready) {
            return self.fail(e);
        }
        Ok(())
    }
    pub fn run_entry(
        &mut self,
        args: &[Arg],
        services: &mut impl ServiceDispatch,
    ) -> Result<Returned> {
        if self.state() != State::Running {
            return Err(host_error("fixture session not running"));
        }
        match self.call_at(self.entry, args, services) {
            Ok(v) => Ok(v),
            Err(e) => self.fail(e),
        }
    }
    /// Graceful finish executes destructors before setting Stop. Cancellation
    /// instead aborts and drops the JIT without executing more untrusted code.
    pub fn finish(&mut self, services: &mut impl ServiceDispatch) -> Result<()> {
        if self.state() != State::Running {
            return Err(host_error("fixture session not running"));
        }
        if !self.state.stop_token().stop_requested() {
            for pc in self.dtor.clone() {
                if let Err(e) = self.call_at(pc, &[], services) {
                    return self.fail(e);
                }
            }
        }
        self.state.transition(Event::Stop)?;
        self.cpu.stop_token().request();
        self.state.transition(Event::Stopped)?;
        Ok(())
    }
    fn call_at(
        &mut self,
        pc: u64,
        args: &[Arg],
        services: &mut impl ServiceDispatch,
    ) -> Result<Returned> {
        if self.state.stop_token().stop_requested() {
            return Err(ArmrError::new(ErrorKind::Cancelled, "fixture stopped"));
        }
        self.cpu
            .memory()
            .instruction(pc)
            .map_err(|e| host_error(format!("entry not executable: {e:?}")))?;
        let frame =
            marshal(args, STACK_SIZE).map_err(|e| host_error(format!("AAPCS64 marshal: {e:?}")))?;
        let sp = STACK + (STACK_SIZE - frame.stack.len()) as u64;
        self.cpu
            .memory_mut()
            .write(STACK, &vec![0; STACK_SIZE])
            .map_err(|e| host_error(format!("clear fixture stack: {e:?}")))?;
        if !frame.stack.is_empty() {
            self.cpu
                .memory_mut()
                .write(sp, &frame.stack)
                .map_err(|e| host_error(format!("seed fixture stack: {e:?}")))?
        }
        let mut registers = Registers::at(pc, sp);
        registers.x[..8].copy_from_slice(&frame.x);
        registers.v[..8].copy_from_slice(&frame.v);
        registers.x[30] = RETURN_GATE;
        let mut remaining = CALL_TICK_BUDGET;
        let mut svc_count = 0;
        while remaining > 0 {
            if self.state.stop_token().stop_requested() {
                return Err(ArmrError::new(ErrorKind::Cancelled, "fixture stopped"));
            }
            let out = self
                .cpu
                .run(&mut registers, remaining.min(65_536))
                .map_err(|e| host_error(format!("native slice: {e:?}")))?;
            remaining = remaining.saturating_sub(out.translated_ticks.max(1));
            match out.exit {
                Exit::Budget => continue,
                Exit::Svc(0) if registers.pc == RETURN_GATE + 4 && registers.sp == sp => {
                    return Ok(Returned {
                        x0: registers.x[0],
                        v0: registers.v[0],
                    })
                }
                Exit::Svc(0) => return Err(host_error("invalid return gate")),
                Exit::Svc(service) => {
                    svc_count += 1;
                    if svc_count > SVC_LIMIT {
                        return Err(host_error("fixture service-call budget exceeded"));
                    }
                    services.svc(service, &mut registers, self.cpu.memory_mut())?;
                }
                Exit::Cancelled => {
                    return Err(ArmrError::new(ErrorKind::Cancelled, "native JIT cancelled"))
                }
                other => return Err(host_error(format!("native guest failed: {other:?}"))),
            }
        }
        Err(host_error("fixture translated-tick budget exhausted"))
    }
}
