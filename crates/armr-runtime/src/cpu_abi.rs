//! Dynarmic entry and exit boundaries.
use super::*;
use crate::{
    cpu::{self, Argument, Frame},
    heap::Heap,
};
#[no_mangle]
unsafe extern "C" fn armr_cpu_stage(
    heap: &Heap,
    args: *const Argument,
    count: usize,
    base: u64,
    size: usize,
    out: *mut Frame,
    err: *mut c_char,
    cap: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: native vector layout is checked at compile time. An empty
        // vector can return null and does not require a slice conversion.
        let args = if count == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(args, count) }
        };
        match Frame::stage(heap, args, base, size) {
            Ok(frame) => {
                // SAFETY: the caller owns a writable frame.
                unsafe { out.write(frame) };
                1
            }
            Err(message) => {
                // SAFETY: native error buffer holds cap bytes.
                unsafe { write_message(err, cap, message) };
                0
            }
        }
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_cpu_clear(heap: &Heap, start: u64, end: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| cpu::clear(heap, start, end).into())).unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_cpu_category(name: *const c_char, len: usize, x0: u64, x2: u64) -> u8 {
    catch_unwind(AssertUnwindSafe(|| {
        if len == 0 {
            return 7;
        }
        // SAFETY: the sealed registry owns the name for the call.
        let name = unsafe { std::slice::from_raw_parts(name.cast(), len) };
        cpu::category(std::str::from_utf8(name).unwrap_or_default(), x0, x2)
    }))
    .unwrap_or(7)
}

use cpu::{Action, Budget, Halt, Pc, Session};
type Step = unsafe extern "C" fn(*mut c_void, u32, *mut u64) -> i32;
struct Driver {
    ctx: *mut c_void,
    ticks: *mut Budget,
    step: Step,
}
impl Driver {
    fn call(&mut self, action: Action, out: &mut u64) -> i32 {
        // SAFETY: synchronous owner-thread adapter. No reference to the
        // tick counters is held while Dynarmic reenters AddTicks.
        unsafe { (self.step)(self.ctx, action as u32, out) }
    }
}
impl Session for Driver {
    fn budget(&mut self) -> &mut Budget {
        // SAFETY: exclusive access between calls to the native executor.
        unsafe { &mut *self.ticks }
    }
    fn run(&mut self) -> Halt {
        match self.call(Action::Run, &mut 0) {
            1 => Halt::Breakpoint,
            2 => Halt::Yield,
            _ => Halt::Stop,
        }
    }
    fn resume(&mut self) -> bool {
        self.call(Action::Resume, &mut 0) > 0
    }
    fn inter_slice(&mut self) -> Option<u64> {
        let mut next = 0;
        (self.call(Action::InterSlice, &mut next) > 0).then_some(next)
    }
}
#[no_mangle]
extern "C" fn armr_cpu_drive(
    ticks: *mut Budget,
    total: u64,
    slice: u64,
    renew: i32,
    ctx: *mut c_void,
    step: Step,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let mut driver = Driver { ctx, ticks, step };
        cpu::drive(&mut driver, total, slice, renew != 0);
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_cpu_charge(b: &mut Budget, ticks: u64) {
    b.charge(ticks);
}
#[no_mangle]
unsafe extern "C" fn armr_cpu_sample(
    data: *mut Pc,
    count: usize,
    key: &[u64; 3],
    values: &[u64; 10],
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if count == 0 {
            return;
        }
        // SAFETY: owner provides a contiguous, exclusively borrowed array.
        cpu::sample(
            unsafe { std::slice::from_raw_parts_mut(data, count) },
            *key,
            *values,
        )
    }));
}

#[derive(Default)]
struct Profile {
    state: crate::profile::Profile,
    pool: cpu::pool::Pool<NativeSession>,
}
impl std::ops::Deref for Profile {
    type Target = crate::profile::Profile;
    fn deref(&self) -> &Self::Target {
        &self.state
    }
}
#[no_mangle]
extern "C" fn armr_profile_create() -> *mut Profile {
    catch_unwind(|| Box::into_raw(Box::new(Profile::default()))).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_profile_destroy(p: *mut Profile) {
    // SAFETY: unique native owner, after all profile callbacks finish.
    if !p.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { drop(Box::from_raw(p)) }));
    }
}
#[no_mangle]
extern "C" fn armr_profile_query(p: &Profile, op: u32) -> usize {
    catch_unwind(AssertUnwindSafe(|| match op {
        0 => p.is_loaded().into(),
        1 => p.owner().into(),
        2 => p.ready().into(),
        3 => p.count(),
        4 => {
            p.close();
            1
        }
        _ => 0,
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_profile_shutdown_stage(p: &Profile, mode: u32, advance: u32) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if mode > 1 {
            return u32::MAX;
        }
        p.shutdown_stage(mode == 1, advance).unwrap_or(u32::MAX)
    }))
    .unwrap_or(u32::MAX)
}

type ProfileCall =
    unsafe extern "C" fn(*mut c_void, u32, usize, u64, u64, u64, Text, *mut c_void) -> i32;

#[no_mangle]
unsafe extern "C" fn armr_profile_step(
    p: &Profile,
    op: u32,
    data: *const u64,
    n: usize,
    runtime: *const Runtime,
    ctx: *mut c_void,
    call: Option<ProfileCall>,
    emit: Text,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: native owner lends either a configuration or the address vector.
        let values = if n == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(data, n) }
        };
        let invoke = |kind, index, address, arg, dso| {
            let mut ok = false;
            let detail = text(|out, dest| {
                // SAFETY: native callback is synchronous and cannot unwind.
                if let Some(callback) = call {
                    ok = unsafe { callback(ctx, kind, index, address, arg, dso, out, dest) } != 0
                }
            });
            if ok {
                Ok(())
            } else {
                Err(detail)
            }
        };
        let status = match op {
            0 if n == 8 => p.begin(values.try_into().unwrap()),
            1 => p.loaded(values),
            2 => p.initialize(|i, a| invoke(0, i, a, 0, 0)),
            3 => p.main(),
            4 | 5 if !runtime.is_null() => {
                // SAFETY: the live runtime outlasts every profile operation.
                crate::profile::finalize(unsafe { &*runtime }, op == 5, |f, tls| {
                    invoke(if tls { 2 } else { 1 }, 0, f.function, f.argument, f.dso)
                })
            }
            _ => Err("invalid profile operation".into()),
        };
        if let Err(message) = status {
            // SAFETY: message is copied by the caller before returning.
            unsafe { emit(ctx, message.as_ptr().cast(), message.len()) };
            0
        } else {
            1
        }
    }))
    .unwrap_or(0)
}

#[no_mangle]
unsafe extern "C" fn armr_cpu_describe(
    regs: &cpu::diagnostics::Snapshot,
    heap: &Heap,
    graph: &std::sync::RwLock<crate::elf::Graph>,
    imports: &crate::registry::Registry,
    kind: u32,
    address: u64,
    emit: Text,
    ctx: *mut c_void,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let text = {
            let graph = graph.read().unwrap_or_else(|e| e.into_inner());
            cpu::diagnostics::Report {
                regs,
                heap,
                graph: &graph,
                imports,
            }
            .describe(kind, address)
        };
        // SAFETY: native sink copies the string before returning.
        unsafe { emit(ctx, text.as_ptr().cast(), text.len()) }
    }));
}

#[no_mangle]
unsafe extern "C" fn armr_cpu_read(
    heap: &Heap,
    graph: &std::sync::RwLock<crate::elf::Graph>,
    a: u64,
    dst: *mut u8,
    len: usize,
    cache: *mut crate::heap::Cache,
    generation: *mut u64,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if dst.is_null() || len == 0 || len > 16 {
            return 0;
        }
        // SAFETY: Dynarmic provides a writable register and optional disjoint
        // per-session cache and generation outputs for this transfer.
        unsafe {
            cpu::memory::read(
                heap,
                graph,
                a,
                std::slice::from_raw_parts_mut(dst, len),
                cache.as_mut(),
                generation.as_mut(),
            )
        }
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_cpu_write(
    heap: &Heap,
    graph: &std::sync::RwLock<crate::elf::Graph>,
    a: u64,
    src: *const u8,
    len: usize,
    cache: *mut crate::heap::Cache,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if src.is_null() || len == 0 || len > 16 {
            return 0;
        }
        // SAFETY: Dynarmic supplies one readable register and a separate
        // exclusive cache when the fast path is active.
        unsafe {
            cpu::memory::write(
                heap,
                graph,
                a,
                std::slice::from_raw_parts(src, len),
                cache.as_mut(),
            )
        }
    }))
    .unwrap_or(0)
}

// Separate opt-in ABI, one transfer, exclusive per-session 80-byte cache.
// Never reinterpret the original 40-byte legacy cache as a pair.
#[no_mangle]
unsafe extern "C" fn armr_cpu_read_pair(
    heap: &Heap,
    graph: &std::sync::RwLock<crate::elf::Graph>,
    a: u64,
    dst: *mut u8,
    len: usize,
    pair: *mut crate::heap::CachePair,
    ways: u32,
    stats: *mut crate::heap::CachePairStats,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if dst.is_null() || len == 0 || len > 16 || !matches!(ways, 1 | 2) {
            return 0;
        }
        // SAFETY: same disjoint caller-owned register memory and exclusive
        // cache contract as armr_cpu_read. Stats are optional and disjoint.
        unsafe {
            let Some(pair) = pair.as_mut() else {
                return 0;
            };
            cpu::memory::read_pair(
                heap,
                graph,
                a,
                std::slice::from_raw_parts_mut(dst, len),
                pair,
                ways,
                stats.as_mut(),
            )
        }
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_cpu_write_pair(
    heap: &Heap,
    graph: &std::sync::RwLock<crate::elf::Graph>,
    a: u64,
    src: *const u8,
    len: usize,
    pair: *mut crate::heap::CachePair,
    ways: u32,
    stats: *mut crate::heap::CachePairStats,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if src.is_null() || len == 0 || len > 16 || !matches!(ways, 1 | 2) {
            return 0;
        }
        // SAFETY: one readable register, an exclusive cache and optional stats.
        unsafe {
            let Some(pair) = pair.as_mut() else {
                return 0;
            };
            cpu::memory::write_pair(
                heap,
                graph,
                a,
                std::slice::from_raw_parts(src, len),
                pair,
                ways,
                stats.as_mut(),
            )
        }
    }))
    .unwrap_or(0)
}

#[test]
fn cache_pair_abi_guards_ways_pointer_and_size() {
    let heap = Heap::new(0x10000, 8192, [0; 3]).unwrap();
    let graph = std::sync::RwLock::new(crate::elf::Graph::default());
    let a = heap.write().alloc(64, 16, crate::heap::Kind::Normal, 0);
    let mut pair = crate::heap::CachePair::default();
    let mut stats = crate::heap::CachePairStats::default();
    let mut out = [5u8; 16];
    // SAFETY: all nonnull pointers are live and disjoint; invalid calls
    // intentionally present nulls or out-of-contract lengths rejected first.
    unsafe {
        for ways in [0, 3] {
            assert_eq!(
                armr_cpu_read_pair(
                    &heap,
                    &graph,
                    a,
                    out.as_mut_ptr(),
                    1,
                    &mut pair,
                    ways,
                    &mut stats
                ),
                0
            );
        }
        assert_eq!(
            armr_cpu_read_pair(
                &heap,
                &graph,
                a,
                std::ptr::null_mut(),
                1,
                &mut pair,
                2,
                &mut stats
            ),
            0
        );
        assert_eq!(
            armr_cpu_read_pair(
                &heap,
                &graph,
                a,
                out.as_mut_ptr(),
                17,
                &mut pair,
                2,
                &mut stats
            ),
            0
        );
        assert_eq!(
            armr_cpu_read_pair(
                &heap,
                &graph,
                a,
                out.as_mut_ptr(),
                0,
                &mut pair,
                2,
                &mut stats
            ),
            0
        );
        assert_eq!(
            armr_cpu_write_pair(
                &heap,
                &graph,
                a,
                out.as_ptr(),
                1,
                std::ptr::null_mut(),
                2,
                &mut stats
            ),
            0
        );
        assert_eq!(out, [5u8; 16]);
        assert_eq!(
            armr_cpu_write_pair(&heap, &graph, a, out.as_ptr(), 16, &mut pair, 2, &mut stats),
            1
        );
        assert_eq!(
            armr_cpu_write_pair(
                &heap,
                &graph,
                a + 1,
                out.as_ptr(),
                1,
                &mut pair,
                2,
                &mut stats
            ),
            2
        );
        assert_eq!(stats.primary_hits, 1);
    }
}

type Dispose = unsafe extern "C" fn(*mut c_void);
struct NativeSession(std::ptr::NonNull<c_void>, Dispose);
// SAFETY: the session is an owning native shared_ptr. Destruction can
// occur on the shutdown thread. Invocation stays on the guest thread
// identified by the handle, and each cached slot has exclusive access.
unsafe impl Send for NativeSession {}
impl Drop for NativeSession {
    fn drop(&mut self) {
        // SAFETY: one matching disposer per successful creation.
        unsafe { (self.1)(self.0.as_ptr()) }
    }
}
#[no_mangle]
unsafe extern "C" fn armr_profile_session(
    p: &Profile,
    thread: u64,
    attached: i32,
    ctx: *mut c_void,
    create: unsafe extern "C" fn(*mut c_void, i32) -> *mut c_void,
    invoke: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32,
    dispose: Dispose,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        p.pool.with(thread, attached != 0, |slot, primary| {
            if slot.is_none() {
                // SAFETY: synchronous noexcept adapter returns an owned handle or null.
                let Some(ptr) = std::ptr::NonNull::new(unsafe { create(ctx, primary.into()) })
                else {
                    return 0;
                };
                *slot = Some(NativeSession(ptr, dispose));
            }
            // SAFETY: the slot retains the handle until the callback returns.
            unsafe { invoke(ctx, slot.as_ref().unwrap().0.as_ptr()) }
        })
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_profile_forget(p: &Profile, thread: u64, all: i32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if all != 0 {
            p.pool.clear()
        } else {
            p.pool.detach(thread)
        }
    }));
}

use cpu::pool::Processors;
#[no_mangle]
extern "C" fn armr_processors_create(count: usize) -> *mut Processors {
    catch_unwind(|| Box::into_raw(Box::new(Processors::new(count)))).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_processors_destroy(p: *mut Processors) {
    if !p.is_null() {
        // SAFETY: monitor is destroyed after the last session is released.
        let _ = catch_unwind(|| unsafe { drop(Box::from_raw(p)) });
    }
}
#[no_mangle]
extern "C" fn armr_processors_acquire(p: &Processors) -> usize {
    catch_unwind(|| p.acquire())
        .ok()
        .flatten()
        .unwrap_or(usize::MAX)
}
#[no_mangle]
unsafe extern "C" fn armr_processors_release(
    p: &Processors,
    id: usize,
    ctx: *mut c_void,
    clear: unsafe extern "C" fn(*mut c_void, usize),
) {
    // SAFETY: ctx is the live monitor. The synchronous callback cannot unwind.
    let _ = catch_unwind(|| p.release(id, || unsafe { clear(ctx, id) }));
}

#[no_mangle]
extern "C" fn armr_cpu_elapsed(stats: &mut cpu::ImportStats, ns: u64) {
    let _ = catch_unwind(AssertUnwindSafe(|| stats.elapsed(ns)));
}
#[no_mangle]
extern "C" fn armr_cpu_sleep(stats: &mut cpu::ImportStats, count: u64, total: u64, maximum: u64) {
    let _ = catch_unwind(AssertUnwindSafe(|| stats.sleep(count, total, maximum)));
}

use crate::elf::{Graph as ImageGraph, SessionMapping};
use std::sync::RwLock as GraphLock;
#[no_mangle]
extern "C" fn armr_cpu_mapping_create() -> *mut SessionMapping {
    catch_unwind(|| Box::into_raw(Box::new(SessionMapping::default())))
        .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_cpu_mapping_destroy(p: *mut SessionMapping) {
    if !p.is_null() {
        // SAFETY: owned by one native CPU session, released after its last operation.
        drop(unsafe { Box::from_raw(p) });
    }
}
#[no_mangle]
unsafe extern "C" fn armr_cpu_mapping_read(
    m: &mut SessionMapping,
    g: &GraphLock<ImageGraph>,
    h: &Heap,
    a: u64,
    out: *mut u8,
    n: usize,
) -> u32 {
    if out.is_null()
        || !(1..=16).contains(&n)
        || h.contains(a)
        || !(65536..0x7fff_ffff_f000).contains(&a)
    {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: native owner supplied one writable register of n bytes.
        m.read(g, a, unsafe { std::slice::from_raw_parts_mut(out, n) }) as u32
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_cpu_mapping_write(
    m: &mut SessionMapping,
    g: &GraphLock<ImageGraph>,
    h: &Heap,
    a: u64,
    input: *const u8,
    n: usize,
) -> u32 {
    if input.is_null()
        || !(1..=16).contains(&n)
        || h.contains(a)
        || !(65536..0x7fff_ffff_f000).contains(&a)
    {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: native owner supplied one readable register of n bytes.
        m.write(g, a, unsafe { std::slice::from_raw_parts(input, n) }) as u32
    }))
    .unwrap_or(0)
}

#[no_mangle]
unsafe extern "C" fn armr_cpu_fast_read(
    mapping: *mut SessionMapping,
    heap: &Heap,
    graph: &GraphLock<ImageGraph>,
    a: u64,
    dst: *mut u8,
    len: usize,
    cache: *mut crate::heap::Cache,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if dst.is_null() || len == 0 || len > 16 {
            return 0;
        }
        // SAFETY: native owner supplies one writable register and optional
        // disjoint per-session cache/mapping.
        unsafe {
            cpu::memory::fast_read(
                mapping.as_mut(),
                heap,
                graph,
                a,
                std::slice::from_raw_parts_mut(dst, len),
                cache.as_mut(),
            )
        }
    }))
    .unwrap_or(0)
}

#[no_mangle]
unsafe extern "C" fn armr_cpu_fast_write(
    mapping: *mut SessionMapping,
    heap: &Heap,
    graph: &GraphLock<ImageGraph>,
    a: u64,
    src: *const u8,
    len: usize,
    cache: *mut crate::heap::Cache,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if src.is_null() || len == 0 || len > 16 {
            return 0;
        }
        // SAFETY: native owner supplies one readable register and optional
        // disjoint per-session cache/mapping.
        unsafe {
            cpu::memory::fast_write(
                mapping.as_mut(),
                heap,
                graph,
                a,
                std::slice::from_raw_parts(src, len),
                cache.as_mut(),
            )
        }
    }))
    .unwrap_or(0)
}

#[test]
fn fused_abi_refuses_invalid_length_and_null_buffer() {
    let heap = Heap::new(0x10000, 8192, [0; 3]).unwrap();
    let graph = GraphLock::new(ImageGraph::default());
    let mut b = [7u8; 4];
    let mapping = std::ptr::null_mut();
    let cache = std::ptr::null_mut();
    // SAFETY: valid live heap/graph with exactly one four-byte buffer.
    // The deliberately invalid ABI arguments must be rejected before any
    // out-of-bounds slice construction or pointer dereference.
    unsafe {
        assert_eq!(
            armr_cpu_fast_read(mapping, &heap, &graph, 0, std::ptr::null_mut(), 4, cache),
            0
        );
        assert_eq!(
            armr_cpu_fast_write(mapping, &heap, &graph, 0, std::ptr::null(), 4, cache),
            0
        );
        assert_eq!(
            armr_cpu_fast_read(mapping, &heap, &graph, 0, b.as_mut_ptr(), 0, cache),
            0
        );
        assert_eq!(
            armr_cpu_fast_write(mapping, &heap, &graph, 0, b.as_ptr(), 17, cache),
            0
        );
        assert_eq!(
            armr_cpu_fast_read(mapping, &heap, &graph, 0, b.as_mut_ptr(), 4, cache),
            4
        );
        assert_eq!(b, [0; 4]);
    }
}

/// The native Android CPU counter is monotonic and shared by every guest thread.
/// Anchor once to OS monotonic time when available, then advance with Instant;
/// a clock read failure cannot switch epochs halfway through a process.
#[no_mangle]
pub extern "C" fn armr_cpu_host_counter_ns_v1() -> u64 {
    use armr_platform::{Clock, ClockSource, SystemClocks};
    use std::{sync::OnceLock, time::Instant};
    static EPOCH: OnceLock<(Instant, u64)> = OnceLock::new();
    let (start, base) = EPOCH.get_or_init(|| {
        let start = Instant::now();
        let base = SystemClocks
            .now(Clock::Monotonic)
            .ok()
            .and_then(|stamp| {
                u64::try_from(stamp.seconds)
                    .ok()?
                    .checked_mul(1_000_000_000)?
                    .checked_add(u64::from(stamp.nanoseconds))
            })
            .unwrap_or(0);
        (start, base)
    });
    base.saturating_add(u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX))
}
