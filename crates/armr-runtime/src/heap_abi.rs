//! Opaque heap owner and checked transfers for native JIT callers.
//! Pointers into guest storage never cross this interface except for
//! Dynarmic's direct page table. All buffers are borrowed for one call.
use super::*;
use crate::heap::{Cache, Heap, Kind, Origin, WritePolicy, FIDELITY, GENERATIONS};
use std::sync::atomic::Ordering::Relaxed;
#[repr(C)]
#[derive(Clone, Copy)]
struct View {
    data: *const u8,
    len: usize,
}
impl View {
    unsafe fn string(&self) -> &str {
        if self.data.is_null() || self.len == 0 {
            return "";
        }
        // SAFETY: caller lends len readable bytes until the call returns.
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(self.data, self.len.min(4096)) })
            .unwrap_or("")
    }
}
#[repr(C)]
struct Event {
    regs: [u64; 4],
    thread: u64,
    dispatch: u64,
    jni_seq: u64,
    name: View,
    jni: View,
    note: View,
    recent: View,
    guest: i32,
}
impl Event {
    unsafe fn origin(&self) -> Origin<'_> {
        // SAFETY: each view is borrowed together with the event.
        unsafe {
            Origin {
                regs: self.regs,
                thread: self.thread,
                dispatch: self.dispatch,
                jni_seq: self.jni_seq,
                name: self.name.string(),
                jni: self.jni.string(),
                note: self.note.string(),
                recent: self.recent.string(),
                guest: self.guest != 0,
            }
        }
    }
}
fn boundary<T: Default>(f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_default()
}
#[no_mangle]
extern "C" fn armr_heap_create(
    base: u64,
    size: usize,
    block: usize,
    offset: usize,
    len: usize,
) -> *mut Heap {
    catch_unwind(|| {
        Heap::new(base, size, [block, offset, len])
            .map_or(std::ptr::null_mut(), |h| Box::into_raw(Box::new(h)))
    })
    .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_heap_destroy(h: *mut Heap) {
    if !h.is_null() {
        // SAFETY: sole owner, sessions already stopped.
        boundary(|| unsafe { drop(Box::from_raw(h)) });
    }
}
#[no_mangle]
extern "C" fn armr_heap_fidelity(on: i32) {
    FIDELITY.store(on != 0, Relaxed)
}
#[no_mangle]
extern "C" fn armr_heap_generations() -> u64 {
    GENERATIONS.load(Relaxed)
}
#[no_mangle]
unsafe extern "C" fn armr_heap_read(
    h: *const Heap,
    a: u64,
    out: *mut u8,
    n: usize,
    cache: *mut Cache,
    untracked: i32,
    generation: *mut u64,
) -> u32 {
    // SAFETY: exclusive output buffers, optional caller-owned cache and
    // generation. Invalid heap handles from failed reservations are null.
    boundary(|| unsafe {
        if !generation.is_null() {
            *generation = 0
        }
        let Some(h) = h.as_ref() else { return 0 };
        if n > h.size || (out.is_null() && n != 0) {
            return 0;
        }
        let buf = if n == 0 {
            &mut []
        } else {
            std::slice::from_raw_parts_mut(out, n)
        };
        h.load(a, buf, cache.as_mut(), untracked != 0, generation.as_mut())
    })
}
#[no_mangle]
unsafe extern "C" fn armr_heap_write(
    h: *const Heap,
    a: u64,
    input: *const u8,
    n: usize,
    cache: *mut Cache,
    untracked: i32,
    event: *const Event,
    generation: *mut u64,
) -> u32 {
    // SAFETY: live native input and event, optional distinct writable outputs.
    boundary(|| unsafe {
        if !generation.is_null() {
            *generation = 0
        }
        let Some(h) = h.as_ref() else { return 0 };
        if n > h.size || (input.is_null() && n != 0) {
            return 0;
        }
        let bytes = if n == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(input, n)
        };
        let origin = event.as_ref().map(|e| e.origin());
        h.store(
            a,
            bytes,
            cache.as_mut(),
            if untracked != 0 {
                WritePolicy::CommittedOnly
            } else {
                WritePolicy::Checked
            },
            origin.as_ref(),
            generation.as_mut(),
        )
    })
}
#[no_mangle]
unsafe extern "C" fn armr_heap_annotate(h: *const Heap, address: u64, event: *const Event) {
    // SAFETY: handle and event views are live for the call.
    boundary(|| unsafe {
        if let Some(h) = h.as_ref() {
            h.write().annotate(address, &(*event).origin())
        }
    })
}
#[no_mangle]
unsafe extern "C" fn armr_heap_label(h: *const Heap, tag: *const c_char, dump: i32) {
    // SAFETY: tag is null or terminated.
    boundary(|| unsafe {
        let Some(h) = h.as_ref() else { return };
        let s = if tag.is_null() {
            ""
        } else {
            std::ffi::CStr::from_ptr(tag).to_str().unwrap_or("")
        };
        if dump != 0 {
            h.read().dump(s)
        } else {
            h.write().watches.tag = s.into()
        }
    })
}
#[no_mangle]
unsafe extern "C" fn armr_heap_failure(h: *const Heap, out: *mut u64) -> i32 {
    // SAFETY: out has space for the ten snapshot fields.
    boundary(|| unsafe {
        let Some(values) = h.as_ref().and_then(|h| h.read().failure) else {
            return 0;
        };
        std::ptr::copy_nonoverlapping(values.as_ptr(), out, 10);
        1
    })
}
#[no_mangle]
unsafe extern "C" fn armr_heap_text(
    h: *const Heap,
    a: u64,
    n: usize,
    failure: i32,
    out: *mut c_char,
    cap: usize,
) -> usize {
    // SAFETY: optional caller-owned output.
    boundary(|| unsafe {
        let Some(h) = h.as_ref() else { return 0 };
        let s = if failure != 0 {
            h.read().failure_text()
        } else {
            h.read().describe(a, n)
        };
        write_message(out, cap, &s);
        s.len()
    })
}
#[no_mangle]
unsafe extern "C" fn armr_heap_query(h: *const Heap, op: u32, a: u64, n: usize) -> u64 {
    // SAFETY: handle lives until native owner destruction.
    boundary(|| {
        let Some(h) = (unsafe { h.as_ref() }) else {
            return 0;
        };
        let s = h.read();
        match op {
            0 => s.arena.committed() as u64,
            1 => s.count() as u64,
            2 => s.allocated as u64,
            3 => s.generation,
            4 => s.free.visits as u64,
            5 => s.executable(a).into(),
            6 | 7 => s.span(a, n).is_some_and(|r| s.access(&r, op == 7)).into(),
            8 => s.arena.table().0 as u64,
            9 => s.arena.table().1 as u64,
            10 => s.watches.active(a.wrapping_sub(h.base) as usize).into(),
            _ => 0,
        }
    })
}
#[no_mangle]
unsafe extern "C" fn armr_heap_change(
    h: *const Heap,
    op: u32,
    a: u64,
    b: u64,
    c: u64,
    d: u64,
    out: *mut u64,
    error: *mut c_char,
    cap: usize,
) -> i32 {
    // SAFETY: live owner, scalar parameters, distinct result and error buffers.
    unsafe {
        guarded(error, cap, || {
            let h = h.as_ref().ok_or("guest heap configuration is invalid")?;
            let mut s = h.write();
            *out = match op {
                0 => s.alloc(a, b, Kind::Normal, 0),
                1 => s.alloc(a.saturating_mul(c), b, Kind::Zero, 0),
                2 => s.alloc(a, 16, Kind::Pinned, 0),
                3 => {
                    let p = s.alloc(a, b, Kind::Mapping(c as u8), d);
                    if p == 0 {
                        return Err(s.failure_text());
                    }
                    p
                }
                4 | 5 => {
                    s.release(a, op == 5)?;
                    0
                }
                6 => s.realloc(a, b)?,
                7 | 8 => {
                    s.unmap(a, b as usize, op == 8)?;
                    0
                }
                9 | 10 => {
                    s.protect(a, b as usize, c as u8, op == 10)?;
                    0
                }
                11 => {
                    s.exec(a, b as usize, c != 0);
                    0
                }
                12 => s.map_file(a, b as usize, c, d as i32).into(),
                13 => {
                    if !s.check() {
                        return Err("guest heap partition or AVL index inconsistent".into());
                    }
                    1
                }
                14 => {
                    s.inject = Some(a as usize);
                    0
                }
                15 => {
                    s.flush();
                    0
                }
                16 => s.build_table(a as usize).into(),
                17 => s.select_jit_table(),
                _ => return Err("unknown guest heap operation".into()),
            };
            Ok(())
        })
    }
}
impl Host {
    pub(crate) fn heap(&self) -> Option<&Heap> {
        // SAFETY: optional handle lives with this runtime.
        unsafe { self.heap.as_ref() }
    }
    pub(crate) fn annotate(&self, a: u64, lr: u64, fp: u64, sp: u64) {
        // SAFETY: scalar guest values and live host context.
        unsafe { (self.annotate)(self.context, a, lr, fp, sp) }
    }
}
