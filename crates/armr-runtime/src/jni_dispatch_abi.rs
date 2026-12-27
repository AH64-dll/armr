//! Synchronous VM-locked bridge for Java member calls.
use super::{jni_abi::Receive, space::Space, *};
use crate::{
    files::Files,
    jni::{
        dispatch::{Call, Reply},
        locals::Locals,
        members::Members,
        motion_event::Event,
        payload::Store,
    },
};
#[no_mangle]
unsafe extern "C" fn armr_java_configure_package(
    store: *mut Store,
    name: super::jni_abi::Name,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if store.is_null() || name.len > 1024 {
            return 0;
        }
        // SAFETY: host invokes under its JNI lock before initializing the VM.
        unsafe { name.bytes() }.is_some_and(|value| unsafe { &mut *store }.configure_package(value))
            as i32
    }))
    .unwrap_or(0)
}

#[repr(C)]
struct Request {
    method: u64,
    receiver: u64,
    args: u64,
    thread: u64,
    kind: u32,
}
#[no_mangle]
unsafe extern "C" fn armr_java_call(
    store: &Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    mem: &Space,
    files: *const Files,
    request: Request,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(member) = methods.get(request.method) else {
            return 0;
        };
        let Ok(guard) = locals.lock() else {
            return -1;
        };
        // SAFETY: a non-null filesystem lives at least as long as the JNI VM.
        let call = Call {
            store,
            thread: request.thread,
            locals: &guard,
            files: unsafe { files.as_ref() },
            receiver: request.receiver,
            args: request.args,
        };
        let result = call.run(member, request.kind, mem);
        drop(guard);
        let (code, bytes) = match result {
            Ok(Reply::Unmatched) => return 0,
            Ok(Reply::Throw(class, message)) => {
                // SAFETY: receiver copies a static exception class before returning.
                if unsafe { receive(class_ctx, class.as_ptr().cast(), class.len()) } == 0 {
                    return -1;
                }
                (5, message.as_bytes().to_vec())
            }
            Ok(Reply::Bits(value)) => {
                *bits = value;
                return 1;
            }
            Ok(Reply::String(bytes)) => (2, bytes),
            Ok(Reply::Object(class, bytes)) => {
                // SAFETY: host copies the class into a separate owned string.
                if unsafe { receive(class_ctx, class.as_ptr().cast(), class.len()) } == 0 {
                    return -1;
                }
                (3, bytes)
            }
            Ok(Reply::IntArray(values)) => {
                (4, values.into_iter().flat_map(u32::to_le_bytes).collect())
            }
            Err(message) => (-1, message.as_bytes().to_vec()),
        };
        // SAFETY: host receiver copies the result or error before returning.
        if unsafe { receive(ctx, bytes.as_ptr().cast(), bytes.len()) } != 0 {
            code
        } else {
            -1
        }
    }))
    .unwrap_or(-1)
}

#[no_mangle]
extern "C" fn armr_motion_set(
    store: &mut Store,
    id: u64,
    source: u64,
    action: i32,
    x: f32,
    y: f32,
    time: i64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if id == 0 || !store.handles.live(id) {
            return 0;
        }
        let event = if source == 0 {
            Event { action, x, y, time }
        } else {
            let Some(event) = store.events.get(&source) else {
                return 0;
            };
            *event
        };
        store.events.insert(id, event);
        1
    }))
    .unwrap_or(0)
}
