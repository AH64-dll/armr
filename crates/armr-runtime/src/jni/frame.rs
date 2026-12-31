//! A/direct JNI calls borrow one guest AAPCS64 argument frame for the duration
//! of their synchronous V dispatch. Caller jvalue[] and stack never belong to
//! us. A nested dispatch therefore cannot overwrite its caller's save areas.
use crate::heap::{Heap, Kind, WritePolicy};
use std::{
    ffi::c_void,
    panic::{catch_unwind, AssertUnwindSafe},
};

#[repr(C)]
struct Saved {
    general: [u64; 5],
    vector: [[u64; 2]; 8],
}
const HEADER: usize = 32;
const GR_START: usize = HEADER;
// Leave 8 bytes after the 5 guest general registers to align SIMD saves.
const VR_START: usize = 80;
const END: usize = VR_START + 128;

struct Owned<'a>(&'a Heap, u64);
impl Owned<'_> {
    fn release(&mut self) -> bool {
        if self.1 == 0 {
            return true;
        }
        if self.0.write().release(self.1, true).is_err() {
            return false;
        }
        self.1 = 0;
        true
    }
}
impl Drop for Owned<'_> {
    fn drop(&mut self) {
        // A one-shot guest allocator failure must not leak a pinned frame
        // on an unwind or failed write. Normal dispatch reports cleanup failure.
        if !self.release() {
            let _ = self.release();
        }
    }
}

fn with_frame_count<T>(
    heap: &Heap,
    stack: u64,
    saved: Option<&Saved>,
    general_count: usize,
    invoke: impl FnOnce(u64) -> T,
) -> Option<T> {
    if general_count > 5 {
        return None;
    }
    let gr_end = GR_START + 8 * general_count;
    let size = if saved.is_some() { END } else { HEADER };
    let base = heap.write().alloc(size as u64, 16, Kind::Pinned, 0);
    if base == 0 {
        return None;
    }
    let mut frame = Owned(heap, base);
    let mut bytes = [0; END];
    bytes[0..8].copy_from_slice(&stack.to_le_bytes());
    if let Some(saved) = saved {
        bytes[8..16].copy_from_slice(&base.checked_add(gr_end as u64)?.to_le_bytes());
        bytes[16..24].copy_from_slice(&base.checked_add(END as u64)?.to_le_bytes());
        bytes[24..28].copy_from_slice(&(-(8 * general_count as i32)).to_le_bytes());
        bytes[28..32].copy_from_slice(&(-128i32).to_le_bytes());
        for (chunk, val) in bytes[GR_START..gr_end]
            .chunks_exact_mut(8)
            .zip(saved.general)
        {
            chunk.copy_from_slice(&val.to_le_bytes());
        }
        for (chunk, val) in bytes[VR_START..END]
            .chunks_exact_mut(8)
            .zip(saved.vector.iter().flatten())
        {
            chunk.copy_from_slice(&val.to_le_bytes());
        }
    }
    if heap.store(base, &bytes[..size], None, WritePolicy::Checked, None, None) == 0 {
        return None;
    }
    let result = invoke(base);
    frame.release().then_some(result)
}

fn with_frame<T>(
    heap: &Heap,
    stack: u64,
    saved: Option<&Saved>,
    invoke: impl FnOnce(u64) -> T,
) -> Option<T> {
    with_frame_count(heap, stack, saved, 5, invoke)
}

type Invoke = unsafe extern "C" fn(*mut c_void, u64) -> i32;
#[no_mangle]
unsafe extern "C" fn armr_java_with_args(
    heap: *const Heap,
    stack: u64,
    saved: *const Saved,
    ctx: *mut c_void,
    invoke: Option<Invoke>,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the native adapter borrows the VM heap and optional
        // repr(C) register snapshot for this synchronous call only.
        let Some((heap, f)) = (unsafe { heap.as_ref() }).zip(invoke) else {
            return -1;
        };
        let saved = unsafe { saved.as_ref() };
        with_frame(heap, stack, saved, |frame| {
            // SAFETY: callback is synchronous, non-throwing, and native owns ctx.
            unsafe { f(ctx, frame) }
        })
        .unwrap_or(-1)
    }))
    .unwrap_or(-1)
}

#[no_mangle]
unsafe extern "C" fn armr_java_with_args_count(
    heap: *const Heap,
    stack: u64,
    saved: *const Saved,
    general_count: u32,
    ctx: *mut c_void,
    invoke: Option<Invoke>,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some((heap, f)) = (unsafe { heap.as_ref() }).zip(invoke) else {
            return -1;
        };
        let saved = unsafe { saved.as_ref() };
        with_frame_count(heap, stack, saved, general_count as usize, |frame| unsafe {
            f(ctx, frame)
        })
        .unwrap_or(-1)
    }))
    .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use armr_jni::abi::{method_signature, read_varargs, ReadGuest};
    struct Reader<'a>(&'a Heap);
    impl ReadGuest for Reader<'_> {
        fn read(&self, addr: u64, data: &mut [u8]) -> bool {
            self.0.load(addr, data, None, false, None) != 0
        }
    }
    fn saved() -> Saved {
        Saved {
            general: [10, 20, 30, 40, 50],
            vector: std::array::from_fn(|i| [((i + 1) as f64).to_bits(), 0xC0FFEE]),
        }
    }
    #[test]
    fn direct_preserves_general_vector_and_spilled_arguments() {
        let heap = Heap::new(0x10000, 16384, [0; 3]).unwrap();
        let caller = heap.write().alloc(16, 16, Kind::Zero, 0);
        assert_ne!(caller, 0);
        let spill = [60u64.to_le_bytes(), 9.0f64.to_bits().to_le_bytes()].concat();
        assert_ne!(
            heap.store(caller, &spill, None, WritePolicy::Checked, None, None),
            0
        );
        let before = heap.read().count();
        // Six integer slots, nine doubles; the last of each are on the
        // borrowed caller stack in their left-to-right spill order.
        let sig = method_signature("(IIIIIDDDDDDDDID)V", true).unwrap();
        let outcome = with_frame(&heap, caller, Some(&saved()), |f| {
            assert_eq!(heap.read().count(), before + 1);
            let args = read_varargs(&Reader(&heap), f, &sig).unwrap();
            assert_eq!(
                args.iter()
                    .filter(|a| a.kind == armr_jni::abi::Kind::Int)
                    .map(|a| a.bits)
                    .collect::<Vec<_>>(),
                [10, 20, 30, 40, 50, 60]
            );
            assert_eq!(
                args.iter()
                    .filter(|a| a.kind == armr_jni::abi::Kind::Double)
                    .map(|a| f64::from_bits(a.bits))
                    .collect::<Vec<_>>(),
                [1., 2., 3., 4., 5., 6., 7., 8., 9.]
            );
            7
        });
        assert_eq!(outcome, Some(7));
        assert_eq!(heap.read().count(), before);
        assert!(Reader(&heap).read(caller, &mut [0; 8]));
    }
    #[test]
    fn nested_array_frames_are_borrowed_and_all_exit_paths_reclaim_allocations() {
        let heap = Heap::new(0x10000, 16384, [0; 3]).unwrap();
        let caller = heap.write().alloc(8, 16, Kind::Zero, 0);
        assert_ne!(caller, 0);
        let before = heap.read().count();
        for i in 0..256 {
            let r = with_frame(&heap, caller, None, |outer| {
                let mut b = [0xff; 32];
                assert!(Reader(&heap).read(outer, &mut b));
                assert_eq!(&b[..8], &caller.to_le_bytes());
                assert_eq!(&b[8..], &[0; 24]);
                assert!(heap.write().release(outer, false).is_err());
                let nested = with_frame(&heap, 0, Some(&saved()), |inner| {
                    assert_ne!(inner, outer);
                    assert_eq!(heap.read().count(), before + 2);
                    false
                });
                assert_eq!(nested, Some(false));
                assert_eq!(heap.read().count(), before + 1);
                let mut again = [0; 32];
                assert!(Reader(&heap).read(outer, &mut again));
                assert_eq!(b, again);
                i
            });
            assert_eq!(r, Some(i));
            assert_eq!(heap.read().count(), before);
        }
        let _ = catch_unwind(AssertUnwindSafe(|| {
            with_frame(&heap, 0, None, |_| panic!("fixture callback"))
        }));
        assert_eq!(heap.read().count(), before);
        assert!(with_frame(&heap, 0, None, |_| {
            heap.write().inject = Some(0);
            true
        })
        .is_none());
        assert_eq!(heap.read().count(), before);
        assert!(Reader(&heap).read(caller, &mut [0; 8]));
    }
}
