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
            Ok(Reply::Bits(value)) => {
                *bits = value;
                return 1;
            }
            Ok(Reply::String(bytes)) => (2, bytes),
            Ok(Reply::Integer(bytes)) => (3, bytes),
            Ok(Reply::Long(bytes)) => (4, bytes),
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
