//! JNI invocation adapter for the desktop Java probe. The VM is loaded from
//! the caller's absolute JDK path. No host JNI pointer is exposed to guests.
use super::{jni_abi::Name, *};
#[path = "desktop_class.rs"]
mod class;
#[path = "desktop_constructor.rs"]
mod constructor;
#[path = "desktop_field.rs"]
mod field;
#[path = "desktop_reflection.rs"]
mod reflection;
use crate::jni::desktop::{Method, Registry, Result, Return};
use jni_sys::*;
use libloading::Library;
use std::{ffi::CString, path::Path, ptr, sync::Mutex};

type Create = unsafe extern "system" fn(*mut *mut JavaVM, *mut *mut c_void, *mut c_void) -> jint;
struct Vm {
    // The VM may be shared across threads. A JNIEnv must never be cached here.
    address: usize,
    _module: Library,
    tokens: Registry,
}
struct Desktop(Mutex<Option<Vm>>);
#[repr(C)]
struct Request {
    op: u32,
    flag: i32,
    a: u64,
    b: u64,
    name: Name,
    signature: Name,
}
impl Vm {
    unsafe fn start(path: &str, classes: &str) -> Result<Self> {
        if !Path::new(path).is_absolute() || classes.is_empty() {
            return Err("invalid desktop JVM configuration");
        }
        let mut option_text = CString::new(format!("-Djava.class.path={classes}"))
            .map_err(|_| "invalid JVM class path")?
            .into_bytes_with_nul();
        let mut option = JavaVMOption {
            optionString: option_text.as_mut_ptr().cast(),
            extraInfo: ptr::null_mut(),
        };
        let mut args = JavaVMInitArgs {
            version: JNI_VERSION_1_8,
            nOptions: 1,
            options: &mut option,
            ignoreUnrecognized: JNI_FALSE,
        };
        let mut vm = ptr::null_mut();
        let mut env = ptr::null_mut();
        // SAFETY: the trusted launcher supplies a JDK library. The invocation
        // signature is JNI_CreateJavaVM from jni.h. All option storage lives
        // until startup returns, and the module is retained until destruction.
        let module =
            unsafe { Library::new(path) }.map_err(|_| "desktop JVM library could not be loaded")?;
        // SAFETY: the JDK exports the invocation API with the system ABI.
        let create = unsafe { module.get::<Create>(b"JNI_CreateJavaVM\0") }
            .map_err(|_| "missing JNI_CreateJavaVM")?;
        // SAFETY: both outputs are writable and args has JNI 1.8 layout.
        if unsafe { create(&mut vm, &mut env, ptr::addr_of_mut!(args).cast()) } != JNI_OK
            || vm.is_null()
            || env.is_null()
        {
            return Err("desktop JVM creation failed");
        }
        Ok(Self {
            address: vm as usize,
            _module: module,
            tokens: Registry::new(),
        })
    }
    fn api(&self) -> (*mut JavaVM, &JNIInvokeInterface_) {
        let vm = self.address as *mut JavaVM;
        // SAFETY: the invocation table is shared across threads and remains
        // valid for the life of the VM. Destruction holds the same mutex.
        (vm, unsafe { &**vm })
    }
    fn destroy(&self) -> Result<()> {
        self.tokens.shutdown()?;
        let (vm, api) = self.api();
        // SAFETY: owner thread, all backend-owned resources are drained.
        if unsafe { api.DestroyJavaVM.ok_or("missing DestroyJavaVM")?(vm) } != JNI_OK {
            return Err("desktop JVM destruction failed");
        }
        Ok(())
    }
    fn environment(&mut self, attach: bool) -> Result<*mut JNIEnv> {
        let (vm, api) = self.api();
        let mut env = ptr::null_mut();
        // SAFETY: GetEnv and AttachCurrentThread write only the current
        // caller's environment pointer. It is used within one locked call.
        let status = unsafe { api.GetEnv.ok_or("missing GetEnv")?(vm, &mut env, JNI_VERSION_1_8) };
        if status == JNI_EDETACHED && attach {
            // SAFETY: detached thread, writable output and default arguments.
            let status = unsafe {
                api.AttachCurrentThread
                    .ok_or("missing AttachCurrentThread")?(
                    vm, &mut env, ptr::null_mut()
                )
            };
            if status != JNI_OK || env.is_null() {
                return Err("desktop JVM attach failed");
            }
            self.tokens.attached();
        } else if status != JNI_OK || env.is_null() {
            return Err("desktop JVM thread is detached");
        }
        Ok(env.cast())
    }
    fn detach(&mut self) -> Result<()> {
        if self.tokens.should_detach()? {
            let (vm, api) = self.api();
            // SAFETY: this thread was attached by this backend and has no locals.
            if unsafe {
                api.DetachCurrentThread
                    .ok_or("missing DetachCurrentThread")?(vm)
            } != JNI_OK
            {
                return Err("desktop JVM detach failed");
            }
            self.tokens.detached();
        }
        Ok(())
    }
    unsafe fn call(&mut self, r: Request) -> Result<u64> {
        if (16..=18).contains(&r.op) {
            return Ok(self.tokens.counts()[(r.op - 16) as usize] as u64);
        }
        if r.op == 27 {
            return Ok(self.tokens.field_count() as u64);
        }
        if r.op == 2 {
            return self.detach().map(|_| 0);
        }
        let env = self.environment(r.op == 1)?;
        // SAFETY: current thread's JNIEnv, borrowed only for this operation.
        let api = unsafe { &**env };
        let flag = r.flag != 0;
        let tokens = &mut self.tokens;
        let name = |n: &Name| {
            // SAFETY: request strings are host spans live through dispatch.
            let bytes = unsafe { n.bytes() }.ok_or("invalid JNI text")?;
            CString::new(bytes).map_err(|_| "embedded zero in JNI name")
        };
        // SAFETY: every JNI call below uses this thread's environment. Host
        // references originate exclusively in the registry, with ownership
        // checked on retrieval. All method calls use validated zero-argument
        // descriptors and a live global reference to their declaring class.
        unsafe {
            let pending = api.ExceptionCheck.ok_or("missing ExceptionCheck")?;
            if !matches!(r.op, 1 | 10..=15 | 26) && pending(env) != JNI_FALSE {
                return Err("desktop JVM exception pending");
            }
            match r.op {
                1 => Ok(0),
                3 => Ok(api.GetVersion.ok_or("missing GetVersion")?(env) as u32 as u64),
                4 => {
                    let value =
                        api.FindClass.ok_or("missing FindClass")?(env, name(&r.name)?.as_ptr());
                    tokens.insert(value as usize, true, false)
                }
                5 => {
                    let class = tokens.strong(r.a)?;
                    if !class.class {
                        return Err("invalid desktop JVM class token");
                    }
                    let lookup = if flag {
                        api.GetStaticMethodID
                    } else {
                        api.GetMethodID
                    }
                    .ok_or("missing method lookup")?;
                    let sig = name(&r.signature)?;
                    let descriptor = sig.to_str().map_err(|_| "invalid JVM descriptor")?;
                    let method_name = name(&r.name)?;
                    let method =
                        lookup(env, class.raw as jclass, method_name.as_ptr(), sig.as_ptr());
                    if method.is_null() {
                        return Ok(0);
                    }
                    let owner =
                        api.NewGlobalRef.ok_or("missing NewGlobalRef")?(env, class.raw as jobject);
                    if owner.is_null() {
                        return Err("cannot retain declaring class");
                    }
                    let bound = Method::new(method as usize, owner as usize, flag, descriptor)
                        .with_name(method_name.as_bytes(), descriptor);
                    let result = tokens.add_method(bound);
                    if result.is_err() {
                        api.DeleteGlobalRef.ok_or("missing DeleteGlobalRef")?(env, owner);
                    }
                    result
                }
                28..=31 => reflection::execute(env, tokens, r.op, r.a, r.b, flag),
                25 => field::lookup(
                    env,
                    tokens,
                    r.a,
                    flag,
                    &name(&r.name)?,
                    &name(&r.signature)?,
                ),
                26 => field::delete(env, tokens, r.a),
                6 | 7 => {
                    let receiver = tokens.strong(r.a)?;
                    let ret = if r.op == 6 {
                        Return::Object
                    } else {
                        Return::Void
                    };
                    let m = tokens.method(r.b, flag, ret)?;
                    let obj = receiver.raw as jobject;
                    let class = m.declaring as jclass;
                    let valid = if flag {
                        receiver.class
                            && api.IsSameObject.ok_or("missing IsSameObject")?(env, obj, class)
                                != JNI_FALSE
                    } else {
                        api.IsInstanceOf.ok_or("missing IsInstanceOf")?(env, obj, class)
                            != JNI_FALSE
                    };
                    if !valid {
                        return Err("desktop JVM method receiver mismatch");
                    }
                    let method = m.raw as jmethodID;
                    if ret == Return::Void {
                        api.CallVoidMethodA.ok_or("missing CallVoidMethodA")?(
                            env,
                            obj,
                            method,
                            ptr::null(),
                        );
                        return Ok(0);
                    }
                    let invoke = if flag {
                        api.CallStaticObjectMethodA
                    } else {
                        api.CallObjectMethodA
                    }
                    .ok_or("missing object call")?;
                    let value = invoke(env, obj, method, ptr::null());
                    tokens.insert(value as usize, false, false)
                }
                8 => {
                    let value = api.GetObjectClass.ok_or("missing GetObjectClass")?(
                        env,
                        tokens.strong(r.a)?.raw as jobject,
                    );
                    tokens.insert(value as usize, true, false)
                }
                22..=24 => {
                    let class = |id| -> Result<jclass> {
                        let reference = tokens.strong(id)?;
                        if !reference.class {
                            return Err("desktop JNI relationship requires a class");
                        }
                        Ok(reference.raw as jclass)
                    };
                    match r.op {
                        22 => {
                            let parent =
                                api.GetSuperclass.ok_or("missing GetSuperclass")?(env, class(r.a)?);
                            if parent.is_null() {
                                return if pending(env) == JNI_FALSE {
                                    Ok(0)
                                } else {
                                    Err("GetSuperclass failed")
                                };
                            }
                            let result = tokens.insert(parent as usize, true, false);
                            if result.is_err() {
                                api.DeleteLocalRef.ok_or("missing DeleteLocalRef")?(env, parent);
                            }
                            result
                        }
                        23 => Ok(api.IsAssignableFrom.ok_or("missing IsAssignableFrom")?(
                            env,
                            class(r.a)?,
                            class(r.b)?,
                        ) as u64),
                        _ => {
                            let object = if r.a == 0 {
                                ptr::null_mut()
                            } else {
                                tokens.strong(r.a)?.raw as jobject
                            };
                            Ok(api.IsInstanceOf.ok_or("missing IsInstanceOf")?(
                                env,
                                object,
                                class(r.b)?,
                            ) as u64)
                        }
                    }
                }
                9 | 20 | 21 => {
                    let source = tokens.get(r.a)?;
                    let (create, delete) = match r.op {
                        9 => (api.NewGlobalRef, api.DeleteGlobalRef),
                        20 => (api.NewLocalRef, api.DeleteLocalRef),
                        _ => (api.NewWeakGlobalRef, api.DeleteWeakGlobalRef),
                    };
                    let delete = delete.ok_or("missing reference deletion")?;
                    let value =
                        create.ok_or("missing reference creation")?(env, source.raw as jobject);
                    let result =
                        tokens.insert_ref(value as usize, source.class, r.op != 20, r.op == 21);
                    if result.is_err() && !value.is_null() {
                        delete(env, value);
                    }
                    result
                }
                10 | 11 => {
                    let token = tokens.get(r.a)?;
                    let delete = if r.op == 10 {
                        api.DeleteLocalRef
                    } else if token.weak {
                        api.DeleteWeakGlobalRef
                    } else {
                        api.DeleteGlobalRef
                    }
                    .ok_or("missing reference deletion")?;
                    delete(env, tokens.remove(r.a, r.op == 11)?.raw as jobject);
                    Ok(0)
                }
                12 => {
                    let delete = api.DeleteGlobalRef.ok_or("missing DeleteGlobalRef")?;
                    delete(env, tokens.remove_method(r.a)?.declaring as jobject);
                    Ok(0)
                }
                13 => {
                    if pending(env) != JNI_FALSE {
                        return Err("desktop JVM exception pending");
                    }
                    let obj = |id| {
                        if id == 0 {
                            Ok(ptr::null_mut())
                        } else {
                            tokens.get(id).map(|v| v.raw as jobject)
                        }
                    };
                    Ok(
                        api.IsSameObject.ok_or("missing IsSameObject")?(env, obj(r.a)?, obj(r.b)?)
                            as u64,
                    )
                }
                14 => Ok(pending(env) as u64),
                15 => {
                    api.ExceptionClear.ok_or("missing ExceptionClear")?(env);
                    Ok(0)
                }
                _ => Err("invalid desktop JVM request"),
            }
        }
    }
}
#[no_mangle]
extern "C" fn armr_jvm_create() -> *mut Desktop {
    catch_unwind(|| Box::into_raw(Box::new(Desktop(Mutex::new(None))))).unwrap_or(ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_jvm_request(
    p: &Desktop,
    r: Request,
    out: &mut u64,
    error: *mut c_char,
    cap: usize,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut slot = p.0.lock().map_err(|_| "desktop JVM backend unavailable")?;
        if r.op == 0 {
            if slot.is_some() {
                return Err("desktop JVM is already started");
            }
            // SAFETY: launcher-provided library and class paths live throughout startup.
            *slot = Some(unsafe {
                Vm::start(
                    r.name.text().ok_or("invalid JVM path")?,
                    r.signature.text().ok_or("invalid class path")?,
                )?
            });
            return Ok(0);
        }
        let vm = slot.as_mut().ok_or("desktop JVM is not started")?;
        if r.op == 19 {
            vm.destroy()?;
            *slot = None;
            return Ok(0);
        }
        // SAFETY: native caller lends input spans until this call returns.
        unsafe { vm.call(r) }
    }))
    .unwrap_or(Err("desktop JVM adapter panic"));
    match result {
        Ok(value) => {
            *out = value;
            1
        }
        Err(message) => {
            // SAFETY: host provides cap bytes of error storage.
            unsafe { write_message(error, cap, message) };
            0
        }
    }
}
#[no_mangle]
unsafe extern "C" fn armr_jvm_destroy(p: *mut Desktop) {
    if p.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: sole host owner, after all requests have ended.
        let backend = unsafe { Box::from_raw(p) };
        if let Some(vm) = backend.0.into_inner().unwrap_or_else(|e| e.into_inner()) {
            // Never unload code underneath a live VM on failed teardown.
            if vm.destroy().is_err() {
                std::mem::forget(vm)
            }
        }
    }));
}
