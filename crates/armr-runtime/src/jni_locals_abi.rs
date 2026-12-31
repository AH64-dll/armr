//! JNI reference bookkeeping and attachment-scoped exceptions.
use super::{
    jni_abi::{Name, Receive},
    *,
};
use crate::jni::locals::{Exception, Locals};
use std::sync::Mutex;
type Store = Mutex<Locals>;
#[no_mangle]
extern "C" fn armr_locals_create() -> *mut Store {
    catch_unwind(|| Box::into_raw(Box::<Store>::default())).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_locals_destroy(p: *mut Store) {
    if !p.is_null() {
        // SAFETY: released exactly once after the last attachment.
        let _ = catch_unwind(|| unsafe { drop(Box::from_raw(p)) });
    }
}
#[no_mangle]
extern "C" fn armr_local_op(p: &Store, op: u32, thread: u64, value: u64) -> u64 {
    catch_unwind(|| {
        let mut state = p.lock().unwrap();
        match op {
            0 => return state.owner(value),
            1 => state.track(thread, value),
            2 => state.forget(value),
            3 => return state.push(thread, value as u32).into(),
            4 => state.detach(thread),
            5 => return state.exception(thread).is_some().into(),
            6 => state.clear(thread),
            7 => state.bind(thread, value),
            8 => return state.ensure(thread, value as u32).into(),
            _ => return 0,
        }
        1
    })
    .unwrap_or(0)
}
type CopyRefs = unsafe extern "C" fn(*mut c_void, *const u64, usize) -> i32;
#[no_mangle]
unsafe extern "C" fn armr_local_refs(
    p: &Store,
    thread: u64,
    pop: i32,
    keep: u64,
    ctx: *mut c_void,
    receive: CopyRefs,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: receiver only copies the temporary slice to a native vector.
        let copy = |v: &[u64]| unsafe { receive(ctx, v.as_ptr(), v.len()) != 0 };
        let mut state = p.lock().unwrap();
        if pop != 0 {
            state.pop(thread, keep, copy)
        } else {
            copy(&state.owned(thread))
        }
        .into()
    })
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_local_throw(
    p: &Store,
    thread: u64,
    class: Name,
    message: Name,
    identity: u64,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: native host lends the class name and modified UTF-8 bytes.
        let Some(class) = (unsafe { class.text() }) else {
            return 0;
        };
        let Some(bytes) = (unsafe { message.bytes() }) else {
            return 0;
        };
        if thread == 0 {
            return 0;
        }
        p.lock().unwrap().throw(
            thread,
            Exception {
                class: class.to_owned(),
                message: bytes.to_vec(),
                identity,
            },
        );
        1
    })
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_local_exception(
    p: &Store,
    thread: u64,
    class: *mut c_void,
    message: *mut c_void,
    identity: &mut u64,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(exception) = p.lock().unwrap().exception(thread).cloned() else {
            return 0;
        };
        *identity = exception.identity;
        // SAFETY: receiver synchronously copies the class and message into
        // distinct host strings. No state lock is held during either call.
        unsafe {
            (receive(
                class,
                exception.class.as_ptr().cast(),
                exception.class.len(),
            ) != 0
                && receive(
                    message,
                    exception.message.as_ptr().cast(),
                    exception.message.len(),
                ) != 0)
                .into()
        }
    }))
    .unwrap_or(0)
}
