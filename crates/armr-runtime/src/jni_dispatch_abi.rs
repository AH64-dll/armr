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
// Must agree with ArmrJavaReplyTag in armr_java.h. Exception was published first.
const REPLY_THROW: i32 = 5;
const REPLY_LOCAL_ALIAS: i32 = 6;
const REPLY_BUNDLE_SNAPSHOT: i32 = 7;
const REPLY_PREFERENCE_OBJECT: i32 = 8;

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

// The native owner calls under the Java VM lock. No borrowed display pointers
// escape the call; a zero pair clears transient configuration on teardown.
#[no_mangle]
unsafe extern "C" fn armr_java_resource_viewport(
    store: *mut Store,
    width: u32,
    height: u32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { store.as_mut() }.is_some_and(|s| s.set_resource_viewport(width, height)) as i32
    }))
    .unwrap_or(0)
}

// NDK API 24+. The same once-cached manifest backs ApplicationInfo.
// An unavailable app context is unknown, not the hardware/device SDK.
#[no_mangle]
unsafe extern "C" fn armr_java_target_sdk(store: &Store, files: *const Files) -> i32 {
    catch_unwind(|| {
        // SAFETY: the VM lock encloses this call and any mounted file handle.
        crate::jni::package_info::native_target_sdk(store, unsafe { files.as_ref() })
    })
    .unwrap_or(crate::jni::package_info::ANDROID_API_FUTURE)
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
    store: &mut Store,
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
        let Ok(mut guard) = locals.lock() else {
            return -1;
        };
        // SAFETY: a non-null filesystem lives at least as long as the JNI VM.
        // The native JNI mutex serializes unique Store access. Builder
        // methods mutate exactly one identity in Rust before returning a local
        // alias; unsupported methods never inspect an unimplemented argument.
        let intent_result = crate::jni::intent_data::Access {
            store,
            locals: &mut guard,
            heap: mem.guest_heap(),
            thread: request.thread,
        }
        .dispatch(member, request.kind, request.receiver, request.args, mem);
        let result = if let Some(result) = intent_result {
            result
        } else {
            match crate::jni::string_builder::dispatch(
                store,
                (&guard, request.thread),
                member,
                request.kind,
                request.receiver,
                request.args,
                mem,
            ) {
                Some(result) => result,
                None => {
                    let call = Call {
                        store,
                        thread: request.thread,
                        locals: &guard,
                        files: unsafe { files.as_ref() },
                        receiver: request.receiver,
                        args: request.args,
                    };
                    call.run(member, request.kind, mem)
                }
            }
        };
        drop(guard);
        unsafe { emit_reply(result, bits, class_ctx, ctx, receive) }
    }))
    .unwrap_or(-1)
}

// Boolean result tags are restricted to a scalar, a real pending exception,
// or a request to enqueue a validated native Runnable. No reference-return
// tags or arbitrary default value are accepted by this typed entry point.
#[no_mangle]
unsafe extern "C" fn armr_java_boolean_call(
    store: &mut Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    arrays: &mut crate::jni::arrays::Arrays,
    heap: &crate::heap::Heap,
    mem: &Space,
    files: *const Files,
    request: Request,
    a_form: i32,
    bits: &mut u64,
    aux: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut guard) = locals.lock() else {
            return -1;
        };
        let mut session = crate::jni::stateful::Session {
            store,
            locals: &mut guard,
            arrays,
            heap,
            mem,
            files: unsafe { files.as_ref() },
            method: request.method,
            receiver: request.receiver,
            args: request.args,
            thread: request.thread,
        };
        let result = crate::jni::boolean_call::execute(&mut session, methods, a_form != 0);
        drop(guard);
        match result {
            Ok(crate::jni::boolean_call::ResultKind::Post { runnable, delay }) => {
                *bits = runnable;
                *aux = delay;
                9
            }
            Ok(crate::jni::boolean_call::ResultKind::Reply(v)) => unsafe {
                emit_reply(Ok(v), bits, class_ctx, ctx, receive)
            },
            Err(error) => unsafe { emit_reply(Err(error), bits, class_ctx, ctx, receive) },
        }
    }))
    .unwrap_or(-1)
}

// Integral instance results are scalar (with explicit return width),
// a Java throw, or an error. No reference-return or generic stub tag.
#[no_mangle]
unsafe extern "C" fn armr_java_integer_call(
    store: &mut Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    arrays: &mut crate::jni::arrays::Arrays,
    heap: &crate::heap::Heap,
    mem: &Space,
    files: *const Files,
    request: Request,
    a_form: i32,
    result_type: u32,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut guard) = locals.lock() else {
            return -1;
        };
        let mut session = crate::jni::stateful::Session {
            store,
            locals: &mut guard,
            arrays,
            heap,
            mem,
            files: unsafe { files.as_ref() },
            method: request.method,
            receiver: request.receiver,
            args: request.args,
            thread: request.thread,
        };
        let result =
            crate::jni::integer_call::execute(&mut session, methods, a_form != 0, result_type);
        drop(guard);
        unsafe { emit_reply(result, bits, class_ctx, ctx, receive) }
    }))
    .unwrap_or(-1)
}

// Typed jobject calls either resolve a Rust-owned payload, or return a
// checked argument vector for an exact host-owned callback. No generic stub.
#[no_mangle]
unsafe extern "C" fn armr_java_object_call(
    store: &mut Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    arrays: &mut crate::jni::arrays::Arrays,
    heap: &crate::heap::Heap,
    mem: &Space,
    files: *const Files,
    request: Request,
    a_form: i32,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut guard) = locals.lock() else {
            return -1;
        };
        let mut session = crate::jni::stateful::Session {
            store,
            locals: &mut guard,
            arrays,
            heap,
            mem,
            files: unsafe { files.as_ref() },
            method: request.method,
            receiver: request.receiver,
            args: request.args,
            thread: request.thread,
        };
        let result = crate::jni::object_call::execute(&mut session, methods, a_form != 0);
        drop(guard);
        match result {
            Ok(crate::jni::object_call::Outcome::Native(args)) => {
                let bytes: Vec<u8> = args.into_iter().flat_map(u64::to_le_bytes).collect();
                if unsafe { receive(ctx, bytes.as_ptr().cast(), bytes.len()) } != 0 {
                    10
                } else {
                    -1
                }
            }
            Ok(crate::jni::object_call::Outcome::Reply(value)) => unsafe {
                emit_reply(Ok(value), bits, class_ctx, ctx, receive)
            },
            Err(error) => unsafe { emit_reply(Err(error), bits, class_ctx, ctx, receive) },
        }
    }))
    .unwrap_or(-1)
}

// Only the exact modeled nonvirtual body may execute. No host callback
// fallback, no DEX method execution, and declaring class identity is checked.
#[no_mangle]
unsafe extern "C" fn armr_java_nonvirtual_call(
    store: &mut Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    arrays: &mut crate::jni::arrays::Arrays,
    heap: &crate::heap::Heap,
    mem: &Space,
    files: *const Files,
    request: Request,
    declaring: u64,
    a_form: i32,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut guard) = locals.lock() else {
            return -1;
        };
        let mut session = crate::jni::stateful::Session {
            store,
            locals: &mut guard,
            arrays,
            heap,
            mem,
            files: unsafe { files.as_ref() },
            method: request.method,
            receiver: request.receiver,
            args: request.args,
            thread: request.thread,
        };
        let reply = crate::jni::nonvirtual_call::execute(
            &mut session,
            methods,
            declaring,
            request.kind,
            a_form != 0,
        );
        drop(guard);
        unsafe { emit_reply(reply, bits, class_ctx, ctx, receive) }
    }))
    .unwrap_or(-1)
}
#[no_mangle]
unsafe extern "C" fn armr_java_alloc_object(
    store: &mut Store,
    locals: &std::sync::Mutex<Locals>,
    heap: &crate::heap::Heap,
    thread: u64,
    class: u64,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut guard) = locals.lock() else {
            return -1;
        };
        let reply =
            crate::jni::value_geometry::allocate_value(store, &mut guard, heap, thread, class);
        drop(guard);
        unsafe { emit_reply(reply, bits, class_ctx, ctx, receive) }
    }))
    .unwrap_or(-1)
}

// A native callback/script must return a live, attachment-owned or global
// reference assignable to the previously validated member's return type.
#[no_mangle]
extern "C" fn armr_java_object_result(
    store: &Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    thread: u64,
    method: u64,
    value: u64,
) -> i32 {
    catch_unwind(|| {
        let Ok(guard) = locals.lock() else { return 0 };
        methods
            .get(method)
            .is_some_and(|m| crate::jni::object_call::valid_return(store, &guard, thread, m, value))
            as i32
    })
    .unwrap_or(0)
}

// The static object family uses actual class tokens and typed A/V frames.
// Native tag 13 carries only validated arguments to a registered proxy/script.
#[no_mangle]
unsafe extern "C" fn armr_java_static_object_call(
    store: &mut Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    arrays: &mut crate::jni::arrays::Arrays,
    heap: &crate::heap::Heap,
    mem: &Space,
    files: *const Files,
    request: Request,
    a_form: i32,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if request.kind != 4 {
            return -1;
        }
        let Ok(mut guard) = locals.lock() else {
            return -1;
        };
        let mut session = crate::jni::stateful::Session {
            store,
            locals: &mut guard,
            arrays,
            heap,
            mem,
            files: unsafe { files.as_ref() },
            method: request.method,
            receiver: request.receiver,
            args: request.args,
            thread: request.thread,
        };
        let result = crate::jni::static_object_call::execute(&mut session, methods, a_form != 0);
        drop(guard);
        match result {
            Ok(crate::jni::static_object_call::Outcome::Native(args)) => {
                let bytes: Vec<u8> = args.into_iter().flat_map(u64::to_le_bytes).collect();
                if unsafe { receive(ctx, bytes.as_ptr().cast(), bytes.len()) } != 0 {
                    13
                } else {
                    -1
                }
            }
            Ok(crate::jni::static_object_call::Outcome::Reply(value)) => unsafe {
                emit_reply(Ok(value), bits, class_ctx, ctx, receive)
            },
            Err(error) => unsafe { emit_reply(Err(error), bits, class_ctx, ctx, receive) },
        }
    }))
    .unwrap_or(-1)
}

// All static primitive slots share exact Rust validation and result width.
#[no_mangle]
unsafe extern "C" fn armr_java_static_scalar_call(
    store: &Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    mem: &Space,
    files: *const Files,
    request: Request,
    a_form: i32,
    result_type: u32,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if request.kind != 4 {
            return -1;
        }
        let Ok(guard) = locals.lock() else {
            return -1;
        };
        let call = Call {
            store,
            locals: &guard,
            thread: request.thread,
            files: unsafe { files.as_ref() },
            receiver: request.receiver,
            args: request.args,
        };
        let result = crate::jni::static_scalar::execute(
            &call,
            methods,
            request.method,
            mem,
            a_form != 0,
            result_type,
        );
        drop(guard);
        match result {
            Ok(crate::jni::static_scalar::Outcome::Native(args)) => {
                let bytes: Vec<u8> = args.into_iter().flat_map(u64::to_le_bytes).collect();
                if unsafe { receive(ctx, bytes.as_ptr().cast(), bytes.len()) } != 0 {
                    14
                } else {
                    -1
                }
            }
            Ok(crate::jni::static_scalar::Outcome::Reply(value)) => unsafe {
                emit_reply(Ok(value), bits, class_ctx, ctx, receive)
            },
            Err(error) => unsafe { emit_reply(Err(error), bits, class_ctx, ctx, receive) },
        }
    }))
    .unwrap_or(-1)
}

#[no_mangle]
unsafe extern "C" fn armr_java_static_void_call(
    store: &Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    arrays: &mut crate::jni::arrays::Arrays,
    mem: &Space,
    files: *const Files,
    request: Request,
    a_form: i32,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if request.kind != 4 {
            return -1;
        }
        let Ok(guard) = locals.lock() else {
            return -1;
        };
        let call = Call {
            store,
            locals: &guard,
            thread: request.thread,
            files: unsafe { files.as_ref() },
            receiver: request.receiver,
            args: request.args,
        };
        let result = crate::jni::static_void::execute(
            &call,
            methods,
            arrays,
            request.method,
            mem,
            a_form != 0,
        );
        drop(guard);
        match result {
            Ok(crate::jni::static_scalar::Outcome::Native(args)) => {
                let bytes: Vec<u8> = args.into_iter().flat_map(u64::to_le_bytes).collect();
                if unsafe { receive(ctx, bytes.as_ptr().cast(), bytes.len()) } != 0 {
                    15
                } else {
                    -1
                }
            }
            Ok(crate::jni::static_scalar::Outcome::Reply(value)) => unsafe {
                emit_reply(Ok(value), bits, class_ctx, ctx, receive)
            },
            Err(error) => unsafe { emit_reply(Err(error), bits, class_ctx, ctx, receive) },
        }
    }))
    .unwrap_or(-1)
}

#[no_mangle]
unsafe extern "C" fn armr_java_static_object_result(
    store: &Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    files: *const Files,
    thread: u64,
    method: u64,
    value: u64,
) -> i32 {
    catch_unwind(|| {
        let Ok(guard) = locals.lock() else { return 0 };
        methods.get(method).is_some_and(|m| {
            crate::jni::static_object_call::valid_return(
                store,
                &guard,
                unsafe { files.as_ref() },
                thread,
                m,
                value,
            )
        }) as i32
    })
    .unwrap_or(0)
}

// Called under the host JNI lock after the attachment is actually detached.
#[no_mangle]
extern "C" fn armr_java_thread_detach(store: &mut Store, thread: u64) {
    store.current_threads.remove(&thread);
}

// Void replies are a real completed mutation, a pending Java exception,
// or a typed argument vector for an explicit native effect.
#[no_mangle]
unsafe extern "C" fn armr_java_void_call(
    store: &mut Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    arrays: &mut crate::jni::arrays::Arrays,
    heap: &crate::heap::Heap,
    mem: &Space,
    files: *const Files,
    request: Request,
    a_form: i32,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut guard) = locals.lock() else {
            return -1;
        };
        let mut session = crate::jni::stateful::Session {
            store,
            locals: &mut guard,
            arrays,
            heap,
            mem,
            files: unsafe { files.as_ref() },
            method: request.method,
            receiver: request.receiver,
            args: request.args,
            thread: request.thread,
        };
        let result = crate::jni::void_call::execute(&mut session, methods, a_form != 0);
        drop(guard);
        match result {
            Ok(crate::jni::void_call::Outcome::Native(args)) => {
                let bytes: Vec<u8> = args.into_iter().flat_map(u64::to_le_bytes).collect();
                if unsafe { receive(ctx, bytes.as_ptr().cast(), bytes.len()) } != 0 {
                    11
                } else {
                    -1
                }
            }
            Ok(crate::jni::void_call::Outcome::Reply(value)) => unsafe {
                emit_reply(Ok(value), bits, class_ctx, ctx, receive)
            },
            Err(error) => unsafe { emit_reply(Err(error), bits, class_ctx, ctx, receive) },
        }
    }))
    .unwrap_or(-1)
}

// Wide call uses the same typed A/V argument contract and exception tags as
// the other instance families. Native tag 12 carries only narrowed arguments.
#[no_mangle]
unsafe extern "C" fn armr_java_wide_call(
    store: &mut Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    arrays: &mut crate::jni::arrays::Arrays,
    heap: &crate::heap::Heap,
    mem: &Space,
    files: *const Files,
    request: Request,
    a_form: i32,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut guard) = locals.lock() else {
            return -1;
        };
        let mut session = crate::jni::stateful::Session {
            store,
            locals: &mut guard,
            arrays,
            heap,
            mem,
            files: unsafe { files.as_ref() },
            method: request.method,
            receiver: request.receiver,
            args: request.args,
            thread: request.thread,
        };
        let result =
            crate::jni::wide_call::execute(&mut session, methods, a_form != 0, request.kind);
        drop(guard);
        match result {
            Ok(crate::jni::wide_call::Outcome::Native(args)) => {
                let bytes: Vec<u8> = args.into_iter().flat_map(u64::to_le_bytes).collect();
                if unsafe { receive(ctx, bytes.as_ptr().cast(), bytes.len()) } != 0 {
                    12
                } else {
                    -1
                }
            }
            Ok(crate::jni::wide_call::Outcome::Reply(value)) => unsafe {
                emit_reply(Ok(value), bits, class_ctx, ctx, receive)
            },
            Err(error) => unsafe { emit_reply(Err(error), bits, class_ctx, ctx, receive) },
        }
    }))
    .unwrap_or(-1)
}

#[no_mangle]
unsafe extern "C" fn armr_java_static_field(
    store: &Store,
    fields: &Members,
    locals: &std::sync::Mutex<Locals>,
    receiver: u64,
    field: u64,
    thread: u64,
    result_type: u32,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(guard) = locals.lock() else {
            return -1;
        };
        let call = Call {
            store,
            locals: &guard,
            thread,
            files: None,
            receiver,
            args: 0,
        };
        let result = crate::jni::static_field::read(&call, fields, field, result_type);
        drop(guard);
        unsafe { emit_reply(result, bits, class_ctx, ctx, receive) }
    }))
    .unwrap_or(-1)
}

unsafe fn emit_reply(
    result: Result<Reply, &'static str>,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    let (code, bytes) = match result {
        Ok(Reply::Unmatched) => return 0,
        Ok(Reply::Throw(class, message)) => {
            // SAFETY: receiver copies a static exception class before returning.
            if unsafe { receive(class_ctx, class.as_ptr().cast(), class.len()) } == 0 {
                return -1;
            }
            (REPLY_THROW, message.as_bytes().to_vec())
        }
        Ok(Reply::Bits(value)) => {
            *bits = value;
            return 1;
        }
        Ok(Reply::LocalAlias(handle)) => {
            *bits = handle;
            return REPLY_LOCAL_ALIAS;
        }
        Ok(Reply::ExtrasSnapshot(identity)) => {
            *bits = identity;
            return REPLY_BUNDLE_SNAPSHOT;
        }
        Ok(Reply::PreferenceObject(class, source, index)) => {
            *bits = source;
            if unsafe { receive(class_ctx, class.as_ptr().cast(), class.len()) } == 0 {
                return -1;
            }
            (REPLY_PREFERENCE_OBJECT, index.to_le_bytes().to_vec())
        }
        Ok(Reply::String(bytes)) => (2, bytes),
        Ok(Reply::Object(class, bytes)) => {
            // SAFETY: host copies the class into a separate owned string.
            if unsafe { receive(class_ctx, class.as_ptr().cast(), class.len()) } == 0 {
                return -1;
            }
            (3, bytes)
        }
        Ok(Reply::IntArray(values)) => (4, values.into_iter().flat_map(u32::to_le_bytes).collect()),
        Err(message) => (-1, message.as_bytes().to_vec()),
    };
    // SAFETY: host receiver copies the result or error before returning.
    if unsafe { receive(ctx, bytes.as_ptr().cast(), bytes.len()) } != 0 {
        code
    } else {
        -1
    }
}

#[no_mangle]
unsafe extern "C" fn armr_java_resource_call(
    store: &mut Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    arrays: &mut crate::jni::arrays::Arrays,
    heap: &crate::heap::Heap,
    mem: &Space,
    files: *const Files,
    req: Request,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(m) = methods.get(req.method) else {
            return 0;
        };
        if !matches!(
            crate::jni::reference::normalize(std::str::from_utf8(&m.class_name).unwrap_or("")),
            "android/content/res/AssetManager"
                | "java/io/InputStream"
                | "java/util/Scanner"
                | "java/nio/Buffer"
                | "java/nio/ByteBuffer"
                | "java/nio/DirectByteBuffer"
        ) {
            return 0;
        }
        let Ok(mut guard) = locals.lock() else {
            return -1;
        };
        // SAFETY: the optional mounted filesystem is owned by this VM. All borrows end before callback.
        let r = crate::jni::stateful::Session {
            store,
            locals: &mut guard,
            arrays,
            heap,
            mem,
            files: unsafe { files.as_ref() },
            method: req.method,
            receiver: req.receiver,
            args: req.args,
            thread: req.thread,
        }
        .run(m, req.kind);
        drop(guard);
        unsafe { emit_reply(r, bits, class_ctx, ctx, receive) }
    }))
    .unwrap_or(-1)
}
// Compatibility entry point for native consumers of the original asset-only ABI.
#[no_mangle]
unsafe extern "C" fn armr_java_asset_call(
    store: &mut Store,
    methods: &Members,
    locals: &std::sync::Mutex<Locals>,
    arrays: &mut crate::jni::arrays::Arrays,
    heap: &crate::heap::Heap,
    mem: &Space,
    files: *const Files,
    req: Request,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    unsafe {
        armr_java_resource_call(
            store, methods, locals, arrays, heap, mem, files, req, bits, class_ctx, ctx, receive,
        )
    }
}
/// Bind the newly allocated preference snapshot object only after the C++
/// VM has registered the fresh local reference. The producer is Rust's
/// PreferenceObject reply, not an arbitrary guest address or serialized map.
#[no_mangle]
unsafe extern "C" fn armr_preferences_bind(
    store: &Store,
    source: u64,
    dest: u64,
    selector: super::jni_abi::Name,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if source == dest || !store.handles.live(source) {
            return 0;
        }
        let Some(entry) = store.handles.get(crate::jni::handles::LOCAL_OBJECT, dest) else {
            return 0;
        };
        if entry.identity != dest || selector.len != 4 {
            return 0;
        }
        let Ok(class) = std::str::from_utf8(&entry.payload.name) else {
            return 0;
        };
        let Some(value) = (unsafe { selector.bytes() }).and_then(|v| v.try_into().ok()) else {
            return 0;
        };
        let class = crate::jni::reference::normalize(class);
        let index = u32::from_le_bytes(value) as usize;
        i32::from(store.preferences.lock().is_ok_and(|mut prefs| {
            prefs.bind_collection(source, dest, class, index, store.text(source))
        }))
    }))
    .unwrap_or(0)
}

/// Called only while the VM lock is held, after allocating the destination Bundle.
#[no_mangle]
extern "C" fn armr_bundle_snapshot(store: &Store, source: u64, dest: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let same_object = source == dest || !store.handles.live(source);
        let fresh_bundle = store
            .handles
            .get(crate::jni::handles::LOCAL_OBJECT, dest)
            .is_some_and(|entry| {
                entry.identity == dest && entry.payload.name.as_ref() == b"Landroid/os/Bundle;"
            });
        if same_object || !fresh_bundle {
            return 0;
        }
        i32::from(
            store
                .bundles
                .lock()
                .is_ok_and(|mut s| s.snapshot(source, dest)),
        )
    }))
    .unwrap_or(0)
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

#[no_mangle]
extern "C" fn armr_java_static_float(
    methods: &Members,
    mem: &Space,
    method: u64,
    args: u64,
    a_form: i32,
    double_result: i32,
    out: &mut u64,
) -> i32 {
    crate::jni::static_float::dispatch(methods, mem, method, args, a_form, double_result, out)
}

#[no_mangle]
unsafe extern "C" fn armr_java_audio_configure_v1(
    store: &mut Store,
    api: *const crate::jni::audio_track::AudioApi,
) -> i32 {
    let Some(api) = (unsafe { api.as_ref() }) else {
        return 0;
    };
    i32::from(store.audio_tracks.configure(*api))
}

#[no_mangle]
extern "C" fn armr_java_audio_float_source_v1(
    store: &mut Store,
    open: Option<crate::jni::audio_track::OpenSource>,
) {
    store.audio_tracks.float_open = open;
}
#[no_mangle]
extern "C" fn armr_java_audio_channel_gains_v1(
    store: &mut Store,
    set: Option<unsafe extern "C" fn(u64, f32, f32) -> i32>,
) {
    store.audio_tracks.channel_gains = set;
}
#[no_mangle]
extern "C" fn armr_java_audio_output_properties_v1(
    store: &mut Store,
    query: Option<extern "C" fn(u32) -> u32>,
) {
    store.audio_tracks.output_property = query;
}
#[no_mangle]
extern "C" fn armr_java_media_codec_v1(
    store: &mut Store,
    api: &crate::files::audio_wave::DecoderApi,
) {
    store.audio_tracks.vorbis = Some(*api);
}
#[no_mangle]
extern "C" fn armr_java_value_new(
    store: &mut Store,
    locals: &std::sync::Mutex<Locals>,
    heap: &crate::heap::Heap,
    members: &Members,
    mem: &Space,
    thread: u64,
    class: u64,
    method: u64,
    args: u64,
    a_form: i32,
    out: &mut u64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut guard) = locals.lock() else {
            return -1;
        };
        match crate::jni::audio_track::construct(
            store,
            &mut guard,
            heap,
            members,
            mem,
            thread,
            class,
            method,
            args,
            a_form != 0,
        ) {
            Ok(Some(handle)) => {
                *out = handle;
                return 1;
            }
            Ok(None) => {}
            Err(_) => return -1,
        }
        match crate::jni::value_geometry::construct(
            store,
            &mut guard,
            heap,
            members,
            mem,
            thread,
            class,
            method,
            args,
            a_form != 0,
        ) {
            Ok(Some(handle)) => {
                *out = handle;
                1
            }
            Ok(None) => 0,
            Err(_) => -1,
        }
    }))
    .unwrap_or(-1)
}
#[no_mangle]
unsafe extern "C" fn armr_java_instance_field(
    store: &mut Store,
    fields: &Members,
    locals: &std::sync::Mutex<Locals>,
    files: *const Files,
    request: Request,
    write: i32,
    bits: &mut u64,
    class_ctx: *mut c_void,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(guard) = locals.lock() else {
            return -1;
        };
        let field = crate::jni::instance_field::FieldRequest {
            thread: request.thread,
            receiver: request.receiver,
            field: request.method,
            kind: request.kind,
            write: write != 0,
            bits: request.args,
        };
        let result = crate::jni::instance_field::execute(
            store,
            &guard,
            fields,
            unsafe { files.as_ref() },
            field,
        );
        drop(guard);
        unsafe { emit_reply(result, bits, class_ctx, ctx, receive) }
    }))
    .unwrap_or(-1)
}
