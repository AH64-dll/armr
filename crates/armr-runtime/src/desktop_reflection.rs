//! Real desktop reflection only for a previously proven live member.
//! A Java reflection object is not an arbitrary member capability.
use super::*;
pub(super) unsafe fn execute(
    env: *mut JNIEnv,
    tokens: &mut Registry,
    op: u32,
    a: u64,
    b: u64,
    static_: bool,
) -> Result<u64> {
    let field = matches!(op, 28 | 29);
    let to = matches!(op, 28 | 30);
    let (raw, declaring, actual_static) = if field {
        let f = tokens.reflected_field(b)?;
        (f.raw, f.declaring, f.is_static)
    } else {
        let m = tokens.reflected_method(b)?;
        (m.raw, m.declaring, m.is_static)
    };
    let source = tokens.strong(a)?;
    // SAFETY: current attachment and actual VM object/member tokens are
    // held by caller. Only exact checked member IDs enter JNI.
    unsafe {
        let api = &**env;
        let pending = api.ExceptionCheck.ok_or("missing ExceptionCheck")?;
        let delete = api.DeleteLocalRef.ok_or("missing DeleteLocalRef")?;
        if pending(env) != JNI_FALSE {
            return Err("desktop reflection exception pending");
        }
        if to {
            let klass = source.raw as jclass;
            if static_ != actual_static
                || !source.class
                || api.IsSameObject.ok_or("missing IsSameObject")?(env, klass, declaring as jclass)
                    == JNI_FALSE
            {
                return Err("desktop reflection declaring class/staticness mismatch");
            }
            let value = if field {
                api.ToReflectedField.ok_or("missing ToReflectedField")?(
                    env,
                    klass,
                    raw as jfieldID,
                    u8::from(static_),
                )
            } else {
                api.ToReflectedMethod.ok_or("missing ToReflectedMethod")?(
                    env,
                    klass,
                    raw as jmethodID,
                    u8::from(static_),
                )
            };
            if pending(env) != JNI_FALSE {
                if !value.is_null() {
                    delete(env, value);
                }
                return Err("desktop reflection creation failed");
            }
            let result = tokens.insert(value as usize, false, false);
            if result.is_err() && !value.is_null() {
                delete(env, value);
            }
            return result;
        }
        // Never call FromReflected* on an unvalidated ordinary object.
        let find = api.FindClass.ok_or("missing FindClass")?;
        let instance = api.IsInstanceOf.ok_or("missing IsInstanceOf")?;
        let obj = source.raw as jobject;
        let types: &[&CStr] = if field {
            &[c"java/lang/reflect/Field"]
        } else {
            &[
                c"java/lang/reflect/Method",
                c"java/lang/reflect/Constructor",
            ]
        };
        let mut valid = false;
        for ty in types {
            let cls = find(env, ty.as_ptr());
            if cls.is_null() {
                return Err("desktop reflection class unavailable");
            }
            valid = instance(env, obj, cls) != JNI_FALSE;
            delete(env, cls);
            if valid {
                break;
            }
        }
        if !valid || pending(env) != JNI_FALSE {
            return Err("desktop reflection object type mismatch");
        }
        let actual = if field {
            api.FromReflectedField.ok_or("missing FromReflectedField")?(env, obj) as usize
        } else {
            api.FromReflectedMethod
                .ok_or("missing FromReflectedMethod")?(env, obj) as usize
        };
        if actual != raw || pending(env) != JNI_FALSE {
            return Err("desktop reflected object does not match retained member");
        }
        Ok(b)
    }
}
use std::ffi::CStr;
