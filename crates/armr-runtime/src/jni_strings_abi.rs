//! String slots share the host's JNI mutex with the reference store.
use super::{jni_abi::Receive, space::Space, *};
use crate::{
    heap::Heap,
    jni::{locals::Locals, payload::Store, strings::Call},
};
use armr_jni::dispatch::{read_utf16, read_utf_bytes};
use std::sync::Mutex;

#[no_mangle]
unsafe extern "C" fn armr_string_new(
    mem: &Space,
    slot: u32,
    address: u64,
    length: i32,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(|| {
        let bytes = match slot {
            163 => read_utf16(mem, address, length).map(|s| s.modified_utf8()),
            167 => read_utf_bytes(mem, address),
            _ => return 0,
        };
        let Ok(bytes) = bytes else { return 0 };
        // SAFETY: the host copies the borrowed view synchronously.
        unsafe { receive(ctx, bytes.as_ptr().cast(), bytes.len()) }
    })
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_string_call(
    refs: &mut Store,
    heap: &Heap,
    memory: &Space,
    locals: &Mutex<Locals>,
    thread: u64,
    slot: u32,
    reference: u64,
    arg: u64,
    out: &mut u64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(guard) = locals.lock() else {
            return 0;
        };
        let call = Call {
            heap,
            memory,
            locals: &guard,
            thread,
        };
        let Some(result) = call.invoke(refs, slot, reference, arg) else {
            return 0;
        };
        *out = result;
        1
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_string_region(
    refs: &Store,
    mem: &Space,
    locals: &Mutex<Locals>,
    thread: u64,
    slot: u32,
    reference: u64,
    start: i32,
    len: i32,
    destination: u64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if !matches!(slot, 220 | 221) {
            return 0;
        }
        let Ok(guard) = locals.lock() else {
            return 0;
        };
        crate::jni::strings::region(
            refs,
            mem,
            &guard,
            thread,
            reference,
            slot == 221,
            [start as u64, len as u64, destination],
        )
    }))
    .unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_string_count(refs: &Store, utf: i32) -> usize {
    catch_unwind(|| refs.strings.count(utf != 0)).unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_string_clear(refs: &mut Store, heap: &Heap) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        refs.strings.clear(heap).is_some().into()
    }))
    .unwrap_or(0)
}
