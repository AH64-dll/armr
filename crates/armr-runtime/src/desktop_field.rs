//! Actual field access on the explicitly selected independent desktop JVM.
//! The Rust registry retains live JNI IDs and real declaring/type references.
//! Public fields declared by the configured application class loader only;
//! final writes and unrelated/platform/private fields are refused. No DEX.
use super::*;
use crate::jni::desktop::Field;
use std::ffi::CStr;

fn kind(sig: &[u8]) -> Result<u32> {
    armr_jni::abi::field_kind(std::str::from_utf8(sig).map_err(|_| "invalid field descriptor")?)
        .map_err(|_| "invalid field descriptor")?;
    match sig {
        b"Z" => Ok(0),
        b"B" => Ok(1),
        b"C" => Ok(2),
        b"S" => Ok(3),
        b"I" => Ok(4),
        b"J" => Ok(5),
        b"F" => Ok(6),
        b"D" => Ok(7),
        [b'L', .., b';'] | [b'[', ..] => Ok(8),
        _ => Err("invalid desktop JVM field descriptor"),
    }
}

/// No class-loader/field name authority comes from the guest. Obtain actual
/// metadata from the JVM and compare the declaring class and class loader by
/// reference identity. JNI GetFieldID may return an inherited field; this
/// initial bridge intentionally supports only exact declared fields.
pub(super) unsafe fn lookup(
    env: *mut JNIEnv,
    tokens: &mut Registry,
    class: u64,
    is_static: bool,
    name: &CStr,
    sig: &CStr,
) -> Result<u64> {
    let kind = kind(sig.to_bytes())?;
    let token = tokens.strong(class)?;
    if !token.class {
        return Err("desktop JVM field lookup requires a class");
    }
    // SAFETY: the caller holds the VM registry mutex and current attached
    // environment. All host references are produced by this actual VM, and
    // the scoped local frame is popped on all paths.
    unsafe {
        let api = &**env;
        let pending = api.ExceptionCheck.ok_or("missing ExceptionCheck")?;
        let push = api.PushLocalFrame.ok_or("missing PushLocalFrame")?;
        let pop = api.PopLocalFrame.ok_or("missing PopLocalFrame")?;
        let lookup = if is_static {
            api.GetStaticFieldID
        } else {
            api.GetFieldID
        }
        .ok_or("missing field lookup")?;
        let reflect = api.ToReflectedField.ok_or("missing ToReflectedField")?;
        let get_class = api.GetObjectClass.ok_or("missing GetObjectClass")?;
        let get_method = api.GetMethodID.ok_or("missing GetMethodID")?;
        let call_obj = api.CallObjectMethodA.ok_or("missing CallObjectMethodA")?;
        let call_int = api.CallIntMethodA.ok_or("missing CallIntMethodA")?;
        let same = api.IsSameObject.ok_or("missing IsSameObject")?;
        let retain = api.NewGlobalRef.ok_or("missing NewGlobalRef")?;
        let release = api.DeleteGlobalRef.ok_or("missing DeleteGlobalRef")?;
        let find = api.FindClass.ok_or("missing FindClass")?;
        let static_method = api.GetStaticMethodID.ok_or("missing GetStaticMethodID")?;
        let static_call = api
            .CallStaticObjectMethodA
            .ok_or("missing CallStaticObjectMethodA")?;
        if pending(env) != JNI_FALSE || push(env, 12) != JNI_OK {
            return Err("desktop JVM not ready for field lookup");
        }
        let result = (|| -> Result<u64> {
            let klass = token.raw as jclass;
            let field = lookup(env, klass, name.as_ptr(), sig.as_ptr());
            if field.is_null() {
                return Ok(0);
            } // real NoSuchFieldError remains pending
            let reflected = reflect(env, klass, field, u8::from(is_static));
            if reflected.is_null() || pending(env) != JNI_FALSE {
                return Err("desktop JVM could not reflect field");
            }
            let reflection_class = get_class(env, reflected);
            if reflection_class.is_null() {
                return Err("missing reflection class");
            }
            let method = |n: &CStr, d: &CStr| {
                let m = get_method(env, reflection_class, n.as_ptr(), d.as_ptr());
                if m.is_null() {
                    Err("missing Field metadata method")
                } else {
                    Ok(m)
                }
            };
            let mods = call_int(
                env,
                reflected,
                method(c"getModifiers", c"()I")?,
                ptr::null(),
            );
            if pending(env) != JNI_FALSE || mods & 1 == 0 || (mods & 8 != 0) != is_static {
                return Err("desktop JVM field is not public or staticness mismatches");
            }
            let declaring = call_obj(
                env,
                reflected,
                method(c"getDeclaringClass", c"()Ljava/lang/Class;")?,
                ptr::null(),
            );
            if declaring.is_null()
                || pending(env) != JNI_FALSE
                || same(env, declaring, klass) == JNI_FALSE
            {
                return Err("desktop JVM field must be declared by supplied class");
            }
            let class_class = get_class(env, declaring);
            if class_class.is_null() {
                return Err("missing Class metadata");
            }
            let loader_method = get_method(
                env,
                class_class,
                c"getClassLoader".as_ptr(),
                c"()Ljava/lang/ClassLoader;".as_ptr(),
            );
            if loader_method.is_null() {
                return Err("missing Class.getClassLoader");
            }
            let loader = call_obj(env, declaring, loader_method, ptr::null());
            if loader.is_null() || pending(env) != JNI_FALSE {
                return Err("platform/bootstrap field access is unavailable");
            }
            let loader_class = find(env, c"java/lang/ClassLoader".as_ptr());
            if loader_class.is_null() {
                return Err("missing ClassLoader");
            }
            let system_method = static_method(
                env,
                loader_class,
                c"getSystemClassLoader".as_ptr(),
                c"()Ljava/lang/ClassLoader;".as_ptr(),
            );
            if system_method.is_null() {
                return Err("missing system class loader method");
            }
            let system = static_call(env, loader_class, system_method, ptr::null());
            if system.is_null()
                || pending(env) != JNI_FALSE
                || same(env, loader, system) == JNI_FALSE
            {
                return Err("field not owned by configured application class loader");
            }
            let field_type = if kind == 8 {
                let t = call_obj(
                    env,
                    reflected,
                    method(c"getType", c"()Ljava/lang/Class;")?,
                    ptr::null(),
                );
                if t.is_null() || pending(env) != JNI_FALSE {
                    return Err("field type unavailable");
                }
                t
            } else {
                ptr::null_mut()
            };
            let owner = retain(env, declaring);
            if owner.is_null() {
                return Err("cannot retain field declaring class");
            }
            let reference_type = if field_type.is_null() {
                ptr::null_mut()
            } else {
                let t = retain(env, field_type);
                if t.is_null() {
                    release(env, owner);
                    return Err("cannot retain field object type");
                }
                t
            };
            let result = tokens.add_field(Field {
                raw: field as usize,
                declaring: owner as usize,
                reference_type: reference_type as usize,
                kind,
                is_static,
                writable: mods & 16 == 0,
            });
            if result.is_err() {
                release(env, owner);
                if !reference_type.is_null() {
                    release(env, reference_type);
                }
            }
            result
        })();
        pop(env, ptr::null_mut());
        result
    }
}

pub(super) unsafe fn delete(env: *mut JNIEnv, tokens: &mut Registry, id: u64) -> Result<u64> {
    // SAFETY: field owns retained JVM global references; registry removal
    // transfers exactly one retirement, allowed even if exception pending.
    unsafe {
        let release = (**env).DeleteGlobalRef.ok_or("missing DeleteGlobalRef")?;
        let field = tokens.remove_field(id)?;
        release(env, field.declaring as jobject);
        if field.reference_type != 0 {
            release(env, field.reference_type as jobject);
        }
        Ok(0)
    }
}

#[repr(C)]
struct FieldRequest {
    receiver: u64,
    field: u64,
    value: u64,
    kind: u32,
    is_static: u32,
    write: u32,
}

unsafe fn access(vm: &mut Vm, r: FieldRequest) -> Result<u64> {
    if r.is_static > 1 || r.write > 1 {
        return Err("invalid desktop JVM field flags");
    }
    let env = vm.environment(false)?;
    let static_ = r.is_static != 0;
    let write = r.write != 0;
    let field = vm.tokens.field(r.field, static_, r.kind, write)?;
    let receiver = vm.tokens.strong(r.receiver)?;
    // SAFETY: Strong tokens are actual JNI references from this VM and
    // thread/global ownership; member exact kind/staticness/writability
    // verified before any call, and the real JVM validates receiver/types.
    unsafe {
        let api = &**env;
        let pending = api.ExceptionCheck.ok_or("missing ExceptionCheck")?;
        if pending(env) != JNI_FALSE {
            return Err("desktop JVM exception pending");
        }
        let obj = receiver.raw as jobject;
        let klass = field.declaring as jclass;
        let valid = if static_ {
            receiver.class
                && api.IsSameObject.ok_or("missing IsSameObject")?(env, obj, klass) != JNI_FALSE
        } else {
            api.IsInstanceOf.ok_or("missing IsInstanceOf")?(env, obj, klass) != JNI_FALSE
        };
        if !valid {
            return Err("desktop JVM field receiver mismatch");
        }
        let id = field.raw as jfieldID;
        macro_rules! read {
            ($instance:ident,$static:ident) => {{
                let get = if static_ { api.$static } else { api.$instance }
                    .ok_or("missing typed JVM field getter")?;
                get(env, obj, id)
            }};
        }
        macro_rules! set {
            ($instance:ident,$static:ident,$value:expr) => {{
                let put = if static_ { api.$static } else { api.$instance }
                    .ok_or("missing typed JVM field setter")?;
                put(env, obj, id, $value);
            }};
        }
        if write {
            match r.kind {
                0 if r.value as u8 <= 1 => {
                    set!(SetBooleanField, SetStaticBooleanField, r.value as jboolean)
                }
                1 => set!(SetByteField, SetStaticByteField, r.value as jbyte),
                2 => set!(SetCharField, SetStaticCharField, r.value as jchar),
                3 => set!(SetShortField, SetStaticShortField, r.value as jshort),
                4 => set!(SetIntField, SetStaticIntField, r.value as jint),
                5 => set!(SetLongField, SetStaticLongField, r.value as jlong),
                6 => set!(
                    SetFloatField,
                    SetStaticFloatField,
                    f32::from_bits(r.value as u32)
                ),
                7 => set!(
                    SetDoubleField,
                    SetStaticDoubleField,
                    f64::from_bits(r.value)
                ),
                8 => {
                    let value = if r.value == 0 {
                        ptr::null_mut()
                    } else {
                        vm.tokens.strong(r.value)?.raw as jobject
                    };
                    if !value.is_null()
                        && api.IsInstanceOf.ok_or("missing IsInstanceOf")?(
                            env,
                            value,
                            field.reference_type as jclass,
                        ) == JNI_FALSE
                    {
                        return Err("desktop JVM field object value type mismatch");
                    }
                    set!(SetObjectField, SetStaticObjectField, value)
                }
                _ => return Err("invalid desktop JVM field value/kind"),
            }
            return if pending(env) == JNI_FALSE {
                Ok(0)
            } else {
                Err("desktop JVM field write failed")
            };
        }
        let value = match r.kind {
            0 => read!(GetBooleanField, GetStaticBooleanField) as u64,
            1 => read!(GetByteField, GetStaticByteField) as i32 as u32 as u64,
            2 => read!(GetCharField, GetStaticCharField) as u64,
            3 => read!(GetShortField, GetStaticShortField) as i32 as u32 as u64,
            4 => read!(GetIntField, GetStaticIntField) as u32 as u64,
            5 => read!(GetLongField, GetStaticLongField) as u64,
            6 => read!(GetFloatField, GetStaticFloatField).to_bits() as u64,
            7 => read!(GetDoubleField, GetStaticDoubleField).to_bits(),
            8 => {
                let value = read!(GetObjectField, GetStaticObjectField);
                let delete = api.DeleteLocalRef.ok_or("missing DeleteLocalRef")?;
                if pending(env) != JNI_FALSE {
                    if !value.is_null() {
                        delete(env, value);
                    }
                    return Err("desktop JVM field read failed");
                }
                let result = vm.tokens.insert(value as usize, false, false);
                if result.is_err() && !value.is_null() {
                    delete(env, value);
                }
                return result;
            }
            _ => return Err("invalid desktop JVM field kind"),
        };
        if pending(env) == JNI_FALSE {
            Ok(value)
        } else {
            Err("desktop JVM field read failed")
        }
    }
}

#[no_mangle]
unsafe extern "C" fn armr_jvm_field(
    desktop: &Desktop,
    request: FieldRequest,
    out: &mut u64,
    error: *mut c_char,
    cap: usize,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut lock = desktop.0.lock().map_err(|_| "desktop JVM unavailable")?;
        let vm = lock.as_mut().ok_or("desktop JVM not started")?;
        // SAFETY: actual VM/environment held under registry mutex.
        unsafe { access(vm, request) }
    }))
    .unwrap_or(Err("desktop JVM field adapter panic"));
    match result {
        Ok(value) => {
            *out = value;
            1
        }
        Err(message) => {
            // SAFETY: the native caller supplies cap bytes of error storage.
            unsafe { write_message(error, cap, message) };
            0
        }
    }
}
