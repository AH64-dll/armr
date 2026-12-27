//! Synchronous VM-locked bridge for Java member calls.
use super::{jni_abi::Receive, space::Space, *};
use crate::{
    files::Files,
    jni::{
        dispatch::{Call, Reply},
        members::Members,
        payload::Store,
    },
};
#[repr(C)]
struct Request {
    method: u64,
    receiver: u64,
    args: u64,
    kind: u32,
}
#[no_mangle]
unsafe extern "C" fn armr_java_call(
    store: &Store,
    methods: &Members,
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
        // SAFETY: a non-null filesystem lives at least as long as the JNI VM.
        let call = Call {
            store,
            files: unsafe { files.as_ref() },
            receiver: request.receiver,
            args: request.args,
        };
        let (code, bytes) = match call.run(member, request.kind, mem) {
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
