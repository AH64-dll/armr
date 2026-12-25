//! Checked single-core AArch64 slices. The only executable bytes are read from
//! guest X mappings; data and atomics use Rust-owned mappings and permissions.
//! No ambient host imports. Each SVC yields to the caller for explicit dispatch.
use armr_memory::AddressSpace;
use std::{
    cell::UnsafeCell,
    ffi::c_void,
    marker::PhantomData,
    panic::{catch_unwind, AssertUnwindSafe},
    ptr::NonNull,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};

#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Registers {
    pub x: [u64; 31],
    pub v: [[u64; 2]; 32],
    pub sp: u64,
    pub pc: u64,
    pub thread_pointer: u64,
    pub pstate: u32,
    pub fpcr: u32,
    pub fpsr: u32,
    reserved: u32,
}
impl Registers {
    pub fn at(pc: u64, sp: u64) -> Self {
        Self {
            pc,
            sp,
            ..Self::default()
        }
    }
}
#[repr(C)]
#[derive(Default)]
struct RawExit {
    reason: u32,
    detail: u32,
    address: u64,
    ticks: u64,
}
#[repr(C)]
struct Callbacks {
    version: u32,
    size: u32,
    user: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u32, u64, *mut u8, u32) -> u32,
    write: unsafe extern "C" fn(*mut c_void, u64, *const u8, u32) -> u32,
    cas: unsafe extern "C" fn(*mut c_void, u64, *const u8, *const u8, u32) -> u32,
    cancelled: unsafe extern "C" fn(*mut c_void) -> u32,
    counter_ns: unsafe extern "C" fn(*mut c_void) -> u64,
}
#[link(name = "armr_dynarmic_owned")]
extern "C" {
    fn armr_owned_create_v1(cb: *const Callbacks) -> *mut c_void;
    fn armr_owned_run_v1(
        cpu: *mut c_void,
        regs: *mut Registers,
        budget: u64,
        dirty: u32,
        out: *mut RawExit,
    ) -> u32;
    fn armr_owned_destroy_v1(cpu: *mut c_void);
}
struct Context {
    memory: AddressSpace,
    stop: Arc<AtomicBool>,
    epoch: Instant,
}
const FAULT: u32 = 2;
fn transfer_size(n: u32) -> bool {
    matches!(n, 1 | 2 | 4 | 8 | 16)
}
// All callbacks run synchronously on the single native owner thread. The caller
// provides initialized, aligned buffers of the indicated size, nonoverlapping
// with Context. None may retain these pointers or unwind into C++.
unsafe extern "C" fn read(p: *mut c_void, fetch: u32, a: u64, buf: *mut u8, n: u32) -> u32 {
    if p.is_null() || buf.is_null() || !transfer_size(n) {
        return FAULT;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the native owner obeys the callback contract above.
        let (c, b) = unsafe {
            (
                &*p.cast::<Context>(),
                std::slice::from_raw_parts_mut(buf, n as usize),
            )
        };
        match fetch {
            1 if n == 4 => c
                .memory
                .instruction(a)
                .map(|v| b.copy_from_slice(&v.to_le_bytes())),
            0 => c.memory.read(a, b),
            _ => return FAULT,
        }
        .map_or(FAULT, |()| 0)
    }))
    .unwrap_or(FAULT)
}
unsafe extern "C" fn write(p: *mut c_void, a: u64, buf: *const u8, n: u32) -> u32 {
    if p.is_null() || buf.is_null() || !transfer_size(n) {
        return FAULT;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: exclusive synchronous callback; both pointers live for this invocation.
        let (c, b) = unsafe {
            (
                &mut *p.cast::<Context>(),
                std::slice::from_raw_parts(buf, n as usize),
            )
        };
        c.memory.write(a, b).map_or(FAULT, |()| 0)
    }))
    .unwrap_or(FAULT)
}
unsafe extern "C" fn cas(p: *mut c_void, a: u64, old: *const u8, new: *const u8, n: u32) -> u32 {
    if p.is_null() || old.is_null() || new.is_null() || !transfer_size(n) {
        return FAULT;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: exclusive callback; two native initialized scalar/vector values
        // are input-only and neither aliases the pinned Rust context.
        let (c, o, v) = unsafe {
            (
                &mut *p.cast::<Context>(),
                std::slice::from_raw_parts(old, n as usize),
                std::slice::from_raw_parts(new, n as usize),
            )
        };
        c.memory
            .compare_exchange(a, o, v)
            .map_or(FAULT, |swapped| u32::from(!swapped))
    }))
    .unwrap_or(FAULT)
}
unsafe extern "C" fn cancelled(p: *mut c_void) -> u32 {
    // SAFETY: the pinned context is retained by the owning CPU until destruction.
    u32::from(
        unsafe { &*p.cast::<Context>() }
            .stop
            .load(Ordering::Acquire),
    )
}
unsafe extern "C" fn counter(p: *mut c_void) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: same pinned, live context; reads elapsed monotonic time only.
        unsafe { &*p.cast::<Context>() }
            .epoch
            .elapsed()
            .as_nanos()
            .min(u128::from(u64::MAX)) as u64
    }))
    .unwrap_or(0)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Budget,
    Svc(u32),
    Fault { access: u32, address: u64 },
    Exception { kind: u32, pc: u64 },
    Unsupported { detail: u32, pc: u64 },
    Cancelled,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeError {
    Unavailable,
    Invalid,
    WritableCode,
    Poisoned,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slice {
    pub exit: Exit,
    pub translated_ticks: u64,
}
#[derive(Clone)]
pub struct Stop(Arc<AtomicBool>);
impl Stop {
    pub fn request(&self) {
        self.0.store(true, Ordering::Release);
    }
}
/// Serial CPU. This handle cannot be sent/shared with another host thread.
/// Only the one-way Stop token is thread-safe.
pub struct OwnedCpu {
    native: NonNull<c_void>,
    ctx: Box<UnsafeCell<Context>>,
    dirty: bool,
    poisoned: bool,
    _bound: PhantomData<Rc<()>>,
}
impl OwnedCpu {
    pub fn new(memory: AddressSpace) -> Result<Self, NativeError> {
        Self::construct(memory, Arc::default(), Instant::now(), |cb| {
            // SAFETY: construct keeps the copied callback table and its data alive.
            unsafe { armr_owned_create_v1(cb) }
        })
    }
    fn construct(
        memory: AddressSpace,
        stop: Arc<AtomicBool>,
        epoch: Instant,
        create: impl FnOnce(&Callbacks) -> *mut c_void,
    ) -> Result<Self, NativeError> {
        let ctx = Box::new(UnsafeCell::new(Context {
            memory,
            stop,
            epoch,
        }));
        let cb = Callbacks {
            version: 1,
            size: std::mem::size_of::<Callbacks>() as u32,
            user: ctx.get().cast(),
            read,
            write,
            cas,
            cancelled,
            counter_ns: counter,
        };
        // SAFETY: native copies table by value; Box remains stable until Drop.
        let native = NonNull::new(create(&cb)).ok_or(NativeError::Unavailable)?;
        Ok(Self {
            native,
            ctx,
            dirty: true,
            poisoned: false,
            _bound: PhantomData,
        })
    }
    pub fn memory(&self) -> &AddressSpace {
        // SAFETY: a native call requires an exclusive borrow of this thread-bound owner.
        unsafe { &(*self.ctx.get()).memory }
    }
    pub fn memory_mut(&mut self) -> &mut AddressSpace {
        self.dirty = true;
        // SAFETY: exclusive owner; no native callbacks run between slices.
        unsafe { &mut (*self.ctx.get()).memory }
    }
    pub fn stop_token(&self) -> Stop {
        // SAFETY: native callback cannot run while this owner is borrowed here.
        Stop(unsafe { &*self.ctx.get() }.stop.clone())
    }
    /// Budget is in translated ticks (block granularity), never wall-clock time.
    /// Guest faults terminate this CPU; do not resume partially executed state.
    pub fn run(&mut self, regs: &mut Registers, budget: u64) -> Result<Slice, NativeError> {
        if self.poisoned {
            return Err(NativeError::Poisoned);
        }
        if !(1..=65536).contains(&budget) || regs.pc & 3 != 0 {
            return Err(NativeError::Invalid);
        }
        if self.dirty && self.memory().has_writable_code() {
            return Err(NativeError::WritableCode);
        }
        let mut result = RawExit::default();
        // SAFETY: unique owner of live handle; native callbacks borrow only ctx;
        // regs and result are aligned, C-layout, disjoint, live for this call.
        let rc = unsafe {
            armr_owned_run_v1(
                self.native.as_ptr(),
                regs,
                budget,
                u32::from(self.dirty),
                &mut result,
            )
        };
        self.dirty = false;
        if rc != 0 {
            self.poisoned = true;
            return Err(NativeError::Poisoned);
        }
        let exit = match result.reason {
            1 => Exit::Budget,
            2 => Exit::Svc(result.detail),
            3 => Exit::Fault {
                access: result.detail,
                address: result.address,
            },
            4 => Exit::Exception {
                kind: result.detail,
                pc: result.address,
            },
            5 => Exit::Unsupported {
                detail: result.detail,
                pc: result.address,
            },
            6 => Exit::Cancelled,
            _ => {
                self.poisoned = true;
                return Err(NativeError::Poisoned);
            }
        };
        self.poisoned = matches!(
            exit,
            Exit::Fault { .. } | Exit::Exception { .. } | Exit::Unsupported { .. }
        );
        Ok(Slice {
            exit,
            translated_ticks: result.ticks,
        })
    }
}
impl Drop for OwnedCpu {
    fn drop(&mut self) {
        // SAFETY: unique native ownership and no in-flight foreign calls.
        // Destroying the backend before Box<Context> prevents use-after-free.
        unsafe {
            armr_owned_destroy_v1(self.native.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use armr_memory::Permissions;
    fn program(words: &[u32]) -> (OwnedCpu, Registers) {
        let mut mem = AddressSpace::new(16384, 4);
        let code = words
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect::<Vec<_>>();
        mem.map(0x1000, code.len(), Permissions::RX, &code).unwrap();
        mem.map(0x2000, 256, Permissions::RW, &[]).unwrap();
        let r = Registers::at(0x1000, 0x2100);
        (OwnedCpu::new(mem).unwrap(), r)
    }
    #[test]
    fn native_math_memory_and_yield() {
        // add x0,x0,x1; str x0,[x2]; ldr x3,[x2]; svc #7
        let (mut c, mut r) = program(&[0x8b010000, 0xf9000040, 0xf9400043, 0xd40000e1]);
        r.x[0] = 42;
        r.x[1] = 81;
        r.x[2] = 0x2000;
        let out = c.run(&mut r, 512).unwrap();
        assert_eq!(out.exit, Exit::Svc(7));
        assert_eq!(r.x[3], 123);
        assert_eq!(r.pc, 0x1010);
        let mut b = [0; 8];
        c.memory().read(0x2000, &mut b).unwrap();
        assert_eq!(u64::from_le_bytes(b), 123);
    }
    #[test]
    fn unmapped_store_fails_without_guest_success() {
        let (mut c, mut r) = program(&[0xf9000040, 0xd40000e1]);
        r.x[2] = 0x3000;
        let out = c.run(&mut r, 64).unwrap();
        assert_eq!(
            out.exit,
            Exit::Fault {
                access: 1,
                address: 0x3000
            }
        );
        assert_eq!(c.run(&mut r, 64), Err(NativeError::Poisoned));
    }
    #[test]
    fn budget_and_stop() {
        let (mut c, mut r) = program(&[0x14000000]);
        assert_eq!(c.run(&mut r, 32).unwrap().exit, Exit::Budget);
        c.stop_token().request();
        assert_eq!(c.run(&mut r, 32).unwrap().exit, Exit::Cancelled);
    }
    #[test]
    fn clean_cache_after_host_code_change() {
        let (mut c, mut r) = program(&[0xd2800020, 0xd40000e1]);
        assert_eq!(c.run(&mut r, 64).unwrap().exit, Exit::Svc(7));
        assert_eq!(r.x[0], 1);
        let m = c.memory_mut();
        m.protect(0x1000, Permissions::RW).unwrap();
        m.write(0x1000, &0xd2800040u32.to_le_bytes()).unwrap();
        m.protect(0x1000, Permissions::RX).unwrap();
        r.pc = 0x1000;
        assert_eq!(c.run(&mut r, 64).unwrap().exit, Exit::Svc(7));
        assert_eq!(r.x[0], 2);
    }
}

#[cfg(test)]
mod exclusive_tests {
    use super::*;
    use armr_memory::Permissions;
    #[test]
    fn actual_128_bit_exclusive_and_permissions() {
        // Same original instructions as the baseline's MakeElf64ExclusiveMemoryFixture.
        let code = [0xc87f0861u32, 0xc8241865, 0xaa0403e0, 0xd40000e1]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let mut mem = AddressSpace::new(1024, 4);
        mem.map(0x1000, code.len(), Permissions::RX, &code).unwrap();
        mem.map(0x2000, 16, Permissions::RW, &[0xa5; 16]).unwrap();
        let mut c = OwnedCpu::new(mem).unwrap();
        let mut r = Registers::at(0x1000, 0x3000);
        r.x[3] = 0x2000;
        r.x[5] = 42;
        r.x[6] = 81;
        assert_eq!(c.run(&mut r, 64).unwrap().exit, Exit::Svc(7));
        assert_eq!(r.x[0], 0);
        assert_eq!(r.x[1], 0xa5a5a5a5a5a5a5a5);
        assert_eq!(r.x[2], r.x[1]);
        let mut b = [0; 16];
        c.memory().read(0x2000, &mut b).unwrap();
        assert_eq!(&b[..8], &42u64.to_le_bytes());
        assert_eq!(&b[8..], &81u64.to_le_bytes());
        r.pc = 0x2000;
        assert!(matches!(
            c.run(&mut r, 64).unwrap().exit,
            Exit::Fault {
                access: 3,
                address: 0x2000
            }
        ));
    }
}

impl OwnedCpu {
    /// Stage a first-party guest-call frame, no JIT run until caller invokes run.
    /// All argument spills and SP are aligned. LR is a caller-owned executable
    /// continuation; verify the exact terminal and balanced SP before success.
    pub fn prepare_call(
        &mut self,
        entry: u64,
        continuation: u64,
        stack: &armr_memory::stack::GuestStack,
        args: &[super::Arg],
        thread_pointer: u64,
    ) -> Result<Registers, NativeError> {
        if self.poisoned {
            return Err(NativeError::Poisoned);
        }
        prepare_call_frame(
            self.memory_mut(),
            entry,
            continuation,
            stack,
            args,
            thread_pointer,
        )
    }
}
/// Stage only a new AAPCS64 call on the caller's own stack. This helper is
/// compatible with Machine::edit; it performs no guest execution or host I/O.
/// The trusted caller separately proves the target belongs to admitted game code
/// (e.g. CatalogImage::code), and verifies the exact continuation after RET.
pub fn prepare_call_frame(
    memory: &mut AddressSpace,
    entry: u64,
    continuation: u64,
    stack: &armr_memory::stack::GuestStack,
    args: &[super::Arg],
    thread_pointer: u64,
) -> Result<Registers, NativeError> {
    memory
        .instruction(entry)
        .map_err(|_| NativeError::Invalid)?;
    memory
        .instruction(continuation)
        .map_err(|_| NativeError::Invalid)?;
    let f = super::marshal(args, stack.size()).map_err(|_| NativeError::Invalid)?;
    let sp = stack
        .stage(memory, &f.stack)
        .map_err(|_| NativeError::Invalid)?;
    let mut r = Registers::at(entry, sp);
    r.x[..8].copy_from_slice(&f.x);
    r.v[..8].copy_from_slice(&f.v);
    r.x[30] = continuation;
    r.thread_pointer = thread_pointer;
    Ok(r)
}

#[cfg(test)]
mod call_tests {
    use super::*;
    use crate::Arg;
    use armr_memory::{stack::GuestStack, Permissions};
    fn invoke(words: &[u32], arguments: &[Arg]) -> Registers {
        let mut mem = AddressSpace::new(64 * 1024, 8);
        let bytes = words
            .iter()
            .copied()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        mem.map(0x1000, bytes.len(), Permissions::RX, &bytes)
            .unwrap();
        mem.map(0x2000, 4, Permissions::RX, &0xd40000e1u32.to_le_bytes())
            .unwrap();
        let stack = GuestStack::map(&mut mem, 0x5000, 8192).unwrap();
        let mut cpu = OwnedCpu::new(mem).unwrap();
        let mut regs = cpu
            .prepare_call(0x1000, 0x2000, &stack, arguments, 0)
            .unwrap();
        let sp = regs.sp;
        assert_eq!(cpu.run(&mut regs, 256).unwrap().exit, Exit::Svc(7));
        assert_eq!(regs.pc, 0x2004);
        assert_eq!(regs.sp, sp);
        regs
    }
    #[test]
    fn float_and_vector_args_from_registers_and_stack() {
        // Original C++ MakeElf64EntryAbiFixture emitted the same A64 words.
        let mut words = vec![0x9e660000];
        for i in 1..8 {
            words.extend([0x9e660001 | (i << 5), 0xca010000]);
        }
        words.extend([0xf94003e1, 0xca010000, 0x9e670000, 0xd65f03c0]);
        let vals = [
            1.0f64.to_bits(),
            2.0f64.to_bits(),
            3.0f64.to_bits(),
            4.0f64.to_bits(),
            5.0f64.to_bits(),
            0x8000000000000000,
            0x0000000000000001,
            0x7ff81234567890ab,
            0xfff0000000000000,
        ];
        let regs = invoke(&words, &vals.map(Arg::F64Bits));
        assert_eq!(regs.v[0][0], vals.into_iter().fold(0, |a, b| a ^ b));
        let mut mixed = vec![Arg::V128([0x1111, 0x2222])];
        mixed.extend((0..8).map(Arg::Gpr));
        mixed.extend((1..8).map(|v| Arg::V128([v, v + 1])));
        mixed.extend([Arg::Gpr(0x9999), Arg::V128([0xaaaa, 0xbbbb])]);
        let regs = invoke(&[0x9e660000, 0x3dc007e0, 0xd65f03c0], &mixed);
        assert_eq!(regs.x[0], 0x1111);
        assert_eq!(regs.v[0], [0xaaaa, 0xbbbb]);
        let regs = invoke(&[0xd65f03c0], &[]);
        assert_eq!((regs.x[0], regs.v[0]), (0, [0, 0]));
    }
    #[test]
    fn real_register_and_stack_arguments() {
        let mut m = AddressSpace::new(64 * 1024, 8);
        // Same original ten-u64 ABI as MakeElf64EntryAbiFixture.
        let mut words = vec![];
        for ix in 1..8 {
            words.push(0x8b000000u32 | (ix << 16));
        }
        words.extend([0xf94003e8, 0x8b080000, 0xf94007e8, 0x8b080000, 0xd65f03c0]);
        let bytes = words
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        m.map(0x1000, bytes.len(), Permissions::RX, &bytes).unwrap();
        m.map(0x2000, 4, Permissions::RX, &0xd40000e1u32.to_le_bytes())
            .unwrap();
        let stack = GuestStack::map(&mut m, 0x5000, 8192).unwrap();
        let mut c = OwnedCpu::new(m).unwrap();
        let mut r = c
            .prepare_call(
                0x1000,
                0x2000,
                &stack,
                &(1..=10).map(Arg::Gpr).collect::<Vec<_>>(),
                0,
            )
            .unwrap();
        let sp = r.sp;
        assert_eq!(c.run(&mut r, 256).unwrap().exit, Exit::Svc(7));
        assert_eq!(r.pc, 0x2004);
        assert_eq!(r.sp, sp);
        assert_eq!(r.x[0], 55);
    }
}

#[cfg(feature = "multi-cpu")]
pub mod shared;
