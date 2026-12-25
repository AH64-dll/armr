//! One checked address space and one native global-exclusive monitor, with a
//! persistent thread-affine JIT per vCPU. Bounded slices are serialized (not
//! parallel execution); a yielded Android service receives no process lock.
use super::{Callbacks, NativeError, OwnedCpu, Registers, Slice, Stop};
use armr_memory::AddressSpace;
use std::{
    ffi::c_void,
    ptr::NonNull,
    sync::{atomic::AtomicBool, Arc, Mutex},
    time::Instant,
};
extern "C" {
    fn armr_monitor_create_v1(capacity: u32) -> *mut c_void;
    fn armr_monitor_destroy_v1(p: *mut c_void);
    fn armr_owned_create_group_v1(g: *mut c_void, c: *const Callbacks) -> *mut c_void;
}

struct Monitor(NonNull<c_void>);
// SAFETY: the group stores synchronized native reservation state, not a JIT;
// Rust serializes runs/creation and native processors own their own references.
unsafe impl Send for Monitor {}
impl Drop for Monitor {
    fn drop(&mut self) {
        // SAFETY: the handle came from create_v1, exclusively owned by this wrapper.
        unsafe { armr_monitor_destroy_v1(self.0.as_ptr()) };
    }
}
struct State {
    monitor: Monitor,
    memory: AddressSpace,
    host_epoch: u64,
}
struct Inner {
    state: Mutex<State>,
    stop: Arc<AtomicBool>,
    epoch: Instant,
}
#[derive(Clone)]
pub struct Machine(Arc<Inner>);
impl Machine {
    pub fn new(memory: AddressSpace, capacity: u32) -> Result<Self, NativeError> {
        if !(1..=64).contains(&capacity) {
            return Err(NativeError::Invalid);
        }
        // SAFETY: validated scalar capacity; no callbacks/borrowed pointers.
        let monitor = NonNull::new(unsafe { armr_monitor_create_v1(capacity) })
            .ok_or(NativeError::Unavailable)?;
        Ok(Self(Arc::new(Inner {
            state: Mutex::new(State {
                monitor: Monitor(monitor),
                memory,
                host_epoch: 1,
            }),
            stop: Arc::default(),
            epoch: Instant::now(),
        })))
    }
    /// Create on the worker that will run this CPU. Never share the JIT itself.
    pub fn attach(&self) -> Result<Processor, NativeError> {
        let guard = self.0.state.lock().map_err(|_| NativeError::Poisoned)?;
        let core = OwnedCpu::construct(
            AddressSpace::new(0, 0),
            self.0.stop.clone(),
            self.0.epoch,
            |cb| {
                // SAFETY: guard owns the live group; native retains the pool. Each
                // attached worker acquires a distinct slot or returns an error.
                unsafe { armr_owned_create_group_v1(guard.monitor.0.as_ptr(), cb) }
            },
        )?;
        Ok(Processor {
            core,
            machine: self.clone(),
            seen: 0,
        })
    }
    pub fn stop_token(&self) -> Stop {
        Stop(self.0.stop.clone())
    }
    /// Callbacks to inspect/edit memory must be short and non-reentrant. Blocking
    /// Android I/O and joins belong outside this lock, between CPU slices.
    pub fn inspect<T>(&self, f: impl FnOnce(&AddressSpace) -> T) -> Result<T, NativeError> {
        let s = self.0.state.lock().map_err(|_| NativeError::Poisoned)?;
        Ok(f(&s.memory))
    }
    /// Conservatively invalidates every CPU's cached code/local reservation
    /// before it can next run, including a write and remap of the same address.
    pub fn edit<T>(&self, f: impl FnOnce(&mut AddressSpace) -> T) -> Result<T, NativeError> {
        let mut s = self.0.state.lock().map_err(|_| NativeError::Poisoned)?;
        s.host_epoch = s
            .host_epoch
            .checked_add(1)
            .ok_or(NativeError::Unavailable)?;
        Ok(f(&mut s.memory))
    }
}
impl armr_memory::broker::GuestMemoryBroker for Machine {
    fn with_read<T>(
        &self,
        f: impl FnOnce(&AddressSpace) -> T,
    ) -> Result<T, armr_memory::broker::MemoryUnavailable> {
        self.inspect(f)
            .map_err(|_| armr_memory::broker::MemoryUnavailable)
    }
    fn with_write<T>(
        &self,
        f: impl FnOnce(&mut AddressSpace) -> T,
    ) -> Result<T, armr_memory::broker::MemoryUnavailable> {
        self.edit(f)
            .map_err(|_| armr_memory::broker::MemoryUnavailable)
    }
}
pub struct Processor {
    core: OwnedCpu,
    machine: Machine,
    seen: u64,
}
impl Processor {
    /// Build a frame between slices, without exposing the processor's private JIT.
    pub fn prepare_call(
        &self,
        entry: u64,
        continuation: u64,
        stack: &armr_memory::stack::GuestStack,
        args: &[crate::Arg],
        tp: u64,
    ) -> Result<Registers, NativeError> {
        if self.core.poisoned {
            return Err(NativeError::Poisoned);
        }
        self.machine
            .edit(|m| super::prepare_call_frame(m, entry, continuation, stack, args, tp))?
    }

    pub fn run(&mut self, regs: &mut Registers, budget: u64) -> Result<Slice, NativeError> {
        let mut s = self
            .machine
            .0
            .state
            .lock()
            .map_err(|_| NativeError::Poisoned)?;
        if self.seen != s.host_epoch {
            self.core.dirty = true;
            self.seen = s.host_epoch;
        }
        // No guest data is copied. Foreign callbacks borrow the map already held
        // by this worker; other workers and host accesses cannot see the empty
        // placeholder. Panics poison the gate rather than allowing a later run.
        // SAFETY: this thread exclusively owns the CPU, and no native call is in
        // progress. No Rust reference into the context crosses core.run().
        std::mem::swap(&mut s.memory, unsafe { &mut (*self.core.ctx.get()).memory });
        let result = self.core.run(regs, budget);
        // SAFETY: native call has returned and retained no map reference.
        std::mem::swap(&mut s.memory, unsafe { &mut (*self.core.ctx.get()).memory });
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::owned::Exit;
    use armr_memory::Permissions;
    fn setup() -> Machine {
        let mut m = AddressSpace::new(65536, 4);
        // ldxp x1,x2,[x3]; br x7 (budget yield); stxp w4,x5,x6,[x3]; svc #2
        // str x5,[x3]; svc #3
        let code = [
            0xc87f0861u32,
            0xd61f00e0,
            0xc8241865,
            0xd4000041,
            0xf9000065,
            0xd4000061,
        ]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
        m.map(0x1000, code.len(), Permissions::RX, &code).unwrap();
        m.map(0x2000, 32, Permissions::RW, &[]).unwrap();
        Machine::new(m, 2).unwrap()
    }
    fn regs(value: u64) -> Registers {
        let mut r = Registers::at(0x1000, 0x3000);
        r.x[3] = 0x2000;
        r.x[7] = 0x1008;
        r.x[5] = value;
        r.x[6] = value;
        r
    }
    fn reserve(c: &mut Processor, r: &mut Registers) {
        // A kernel SVC clears exclusives by design. A bounded scheduling yield
        // is not a guest exception and must preserve an unbroken reservation.
        r.x[7] = 0x1004; // spin on BR until a bounded slice yields at the barrier
        assert_eq!(c.run(r, 8).unwrap().exit, Exit::Budget);
        assert_eq!(r.pc, 0x1004);
        r.x[7] = 0x1008; // release the barrier without taking a guest exception
    }
    fn step(c: &mut Processor, r: &mut Registers, svc: u32) {
        assert_eq!(c.run(r, 512).unwrap().exit, Exit::Svc(svc));
    }
    #[test]
    fn racing_exclusive_first_store_wins() {
        let m = setup();
        let mut ca = m.attach().unwrap();
        let mut cb = m.attach().unwrap();
        assert!(matches!(m.attach(), Err(NativeError::Unavailable)));
        let mut a = regs(17);
        let mut b = regs(99);
        reserve(&mut ca, &mut a);
        reserve(&mut cb, &mut b);
        assert_eq!(a.x[1], 0);
        assert_eq!(b.x[1], 0);
        step(&mut cb, &mut b, 2);
        step(&mut ca, &mut a, 2);
        assert_eq!(b.x[4], 0);
        assert_ne!(a.x[4], 0);
        assert_eq!(
            m.inspect(|mem| {
                let mut v = [0; 8];
                mem.read(0x2000, &mut v).unwrap();
                u64::from_le_bytes(v)
            })
            .unwrap(),
            99
        );
        drop(cb);
        assert!(m.attach().is_ok());
    }
    #[test]
    fn cross_host_thread_aba_import_and_stop() {
        let m = setup();
        let mut first = m.attach().unwrap();
        let mut r = regs(17);
        reserve(&mut first, &mut r);
        let other = m.clone();
        std::thread::spawn(move || {
            let mut second = other.attach().unwrap();
            let mut b = regs(17);
            b.pc = 0x1010;
            step(&mut second, &mut b, 3);
            b.x[5] = 0;
            b.pc = 0x1010;
            step(&mut second, &mut b, 3);
        })
        .join()
        .unwrap();
        // Even though the final value is identical, the intervening stores break
        // this reservation (a bare compare-exchange would incorrectly succeed).
        step(&mut first, &mut r, 2);
        assert_ne!(r.x[4], 0);
        r.pc = 0x1000;
        reserve(&mut first, &mut r);
        m.edit(|mem| mem.write(0x2000, &[0; 8])).unwrap().unwrap();
        step(&mut first, &mut r, 2);
        assert_ne!(r.x[4], 0);
        m.stop_token().request();
        assert_eq!(first.run(&mut r, 64).unwrap().exit, Exit::Cancelled);
    }
    #[test]
    fn host_code_change_is_visible_to_every_processor() {
        let m = setup();
        let mut a = m.attach().unwrap();
        let mut b = m.attach().unwrap();
        let mut regs = regs(17);
        reserve(&mut a, &mut regs);
        regs.pc = 0x1000;
        reserve(&mut b, &mut regs);
        m.edit(|mem| {
            mem.protect(0x1000, Permissions::RW).unwrap();
            mem.write(0x1000, &0xd4000121u32.to_le_bytes()).unwrap(); // svc #9
            mem.protect(0x1000, Permissions::RX).unwrap();
        })
        .unwrap();
        regs.pc = 0x1000;
        step(&mut a, &mut regs, 9);
        regs.pc = 0x1000;
        step(&mut b, &mut regs, 9);
    }
}
