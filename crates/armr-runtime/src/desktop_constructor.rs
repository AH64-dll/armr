//! Bounded real-JVM constructor bridge. Host IO, reflection, arbitrary class
//! constructors and reference arguments are not capabilities of this adapter.
use super::*;
use crate::{
    abi::space::Space,
    heap::{Heap, Kind as AllocKind},
    jni::{
        handles::{Entry, GLOBAL_CLASS, LOCAL_CLASS, LOCAL_OBJECT},
        locals::Locals,
        payload::{Payload, Store},
        reference,
    },
};
use armr_jni::abi::{method_signature, read_jvalues, read_varargs, Kind, RawArg};
use std::ffi::CStr;
#[repr(C)]
struct Ctor {
    thread: u64,
    class: u64,
    method: u64,
    args: u64,
    array: u32,
}
fn permitted(class: &str, sig: &str) -> Option<&'static CStr> {
    Some(match (reference::normalize(class), sig) {
        ("isomr/Probe", "()V" | "(IFJD)V") => c"isomr/Probe",
        ("java/lang/Object", "()V") => c"java/lang/Object",
        ("java/lang/StringBuilder", "()V") => c"java/lang/StringBuilder",
        ("java/lang/Boolean", "(Z)V") => c"java/lang/Boolean",
        ("java/lang/Byte", "(B)V") => c"java/lang/Byte",
        ("java/lang/Character", "(C)V") => c"java/lang/Character",
        ("java/lang/Short", "(S)V") => c"java/lang/Short",
        ("java/lang/Integer", "(I)V") => c"java/lang/Integer",
        ("java/lang/Long", "(J)V") => c"java/lang/Long",
        ("java/lang/Float", "(F)V") => c"java/lang/Float",
        ("java/lang/Double", "(D)V") => c"java/lang/Double",
        _ => return None,
    })
}
fn primitive(a: RawArg) -> Result<jvalue> {
    Ok(match a.kind {
        Kind::Boolean => jvalue {
            z: if a.bits != 0 { JNI_TRUE } else { JNI_FALSE },
        },
        Kind::Byte => jvalue { b: a.bits as jbyte },
        Kind::Char => jvalue { c: a.bits as jchar },
        Kind::Short => jvalue {
            s: a.bits as jshort,
        },
        Kind::Int => jvalue { i: a.bits as jint },
        Kind::Long => jvalue { j: a.bits as jlong },
        Kind::Float => jvalue {
            f: f32::from_bits(a.bits as u32),
        },
        Kind::Double => jvalue {
            d: f64::from_bits(a.bits),
        },
        _ => return Err("unsupported constructor parameter type"),
    })
}
struct Inputs<'a> {
    refs: &'a mut Store,
    locals: &'a Mutex<Locals>,
    heap: &'a Heap,
    mem: &'a Space,
}
impl Vm {
    fn construct(&mut self, i: Inputs<'_>, r: Ctor) -> Result<u64> {
        if r.thread == 0 || r.array > 1 {
            return Err("invalid guest constructor call");
        }
        let env = self.environment(false)?;
        let (method, signature) = self.tokens.constructor(r.method)?;
        let owner = i
            .locals
            .lock()
            .map_err(|_| "JNI local manager unavailable")?
            .owner(r.class);
        let class = (owner == r.thread)
            .then(|| i.refs.handles.get(LOCAL_CLASS, r.class))
            .flatten()
            .or_else(|| i.refs.handles.get(GLOBAL_CLASS, r.class))
            .ok_or("invalid guest constructor class")?;
        let class_token = self.tokens.strong(class.backend)?;
        if !class_token.class {
            return Err("expected JVM class");
        }
        let declared =
            std::str::from_utf8(&class.payload.name).map_err(|_| "invalid class name")?;
        let trusted = permitted(declared, signature)
            .ok_or("desktop JVM constructor class or overload is unsupported")?;
        let label = class.payload.name.clone();
        let sig =
            method_signature(signature, false).map_err(|_| "invalid constructor descriptor")?;
        let raw = if r.array == 1 {
            read_jvalues(i.mem, r.args, &sig)
        } else {
            read_varargs(i.mem, r.args, &sig)
        }
        .map_err(|_| "invalid guest constructor arguments")?;
        let args = raw.into_iter().map(primitive).collect::<Result<Vec<_>>>()?;
        // SAFETY: env belongs to this attached thread. Verify both the declaring
        // Class and our classpath/boot identity. No host object pointer or caller-
        // chosen class/descriptor can enter this JNI call from guest argument bits.
        unsafe {
            let api = &**env;
            if api.ExceptionCheck.ok_or("missing ExceptionCheck")?(env) != JNI_FALSE {
                return Err("desktop JVM exception pending");
            }
            let same = api.IsSameObject.ok_or("missing IsSameObject")?;
            let delete = api.DeleteLocalRef.ok_or("missing DeleteLocalRef")?;
            let new = api.NewObjectA.ok_or("missing NewObjectA")?;
            let cls = class_token.raw as jclass;
            if same(env, cls, method.declaring as jclass) == JNI_FALSE {
                return Err("JVM constructor declaring class mismatch");
            }
            let expect = api.FindClass.ok_or("missing FindClass")?(env, trusted.as_ptr());
            if expect.is_null() {
                return Ok(0);
            }
            let allowed = same(env, cls, expect) != JNI_FALSE;
            delete(env, expect);
            if !allowed {
                return Err("not the permitted JVM constructor class");
            }
            let obj = new(
                env,
                cls,
                method.raw as jmethodID,
                if args.is_empty() {
                    ptr::null()
                } else {
                    args.as_ptr()
                },
            );
            // A constructor may throw; preserve the real JVM exception, return Java null.
            if obj.is_null() {
                return Ok(0);
            }
            let mut locals = match i.locals.lock() {
                Ok(s) => s,
                Err(_) => {
                    delete(env, obj);
                    return Err("JNI local manager unavailable");
                }
            };
            let guest = i.heap.write().alloc(8, 16, AllocKind::Zero, 0);
            if guest == 0 {
                delete(env, obj);
                return Err("guest JVM object allocation failed");
            }
            let token = match self.tokens.insert(obj as usize, false, false) {
                Ok(t) => t,
                Err(e) => {
                    delete(env, obj);
                    let _ = i.heap.write().release(guest, false);
                    return Err(e);
                }
            };
            if i.refs
                .put(
                    LOCAL_OBJECT,
                    guest,
                    Entry {
                        identity: guest,
                        backend: token,
                        payload: Payload {
                            method: 0,
                            name: label,
                        },
                    },
                    &[],
                )
                .is_none()
            {
                let _ = self.tokens.remove(token, false);
                delete(env, obj);
                let _ = i.heap.write().release(guest, false);
                return Err("cannot publish guest JVM object");
            }
            locals.track(r.thread, guest);
            Ok(guest)
        }
    }
}
#[no_mangle]
#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn armr_jvm_construct(
    desktop: &Desktop,
    refs: &mut Store,
    locals: &Mutex<Locals>,
    heap: &Heap,
    mem: &Space,
    request: Ctor,
    out: &mut u64,
    error: *mut c_char,
    cap: usize,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        desktop
            .0
            .lock()
            .map_err(|_| "desktop JVM unavailable")?
            .as_mut()
            .ok_or("desktop JVM not started")?
            .construct(
                Inputs {
                    refs,
                    locals,
                    heap,
                    mem,
                },
                request,
            )
    }))
    .unwrap_or(Err("desktop JVM constructor adapter panic"));
    match result {
        Ok(v) => {
            *out = v;
            1
        }
        Err(e) => {
            // SAFETY: caller lends cap bytes for the diagnostic.
            unsafe { write_message(error, cap, e) };
            0
        }
    }
}

#[test]
fn pure_values_do_not_admit_io_or_resource_sized_constructors() {
    assert!(permitted("Ljava/lang/Integer;", "(I)V").is_some());
    assert!(permitted("java/lang/StringBuilder", "()V").is_some());
    for (cls, sig) in [
        ("java/io/File", "()V"),
        ("java/lang/Thread", "()V"),
        ("java/lang/StringBuilder", "(I)V"),
        ("isomr/Probe", "(Ljava/lang/Object;)V"),
        ("child/isomr/Probe", "(IFJD)V"),
    ] {
        assert!(permitted(cls, sig).is_none());
    }
}

#[test]
fn jvalue_fields_receive_the_declared_primitive_width_and_sign() {
    let convert = |kind, bits| primitive(RawArg { kind, bits }).unwrap();
    // SAFETY: each union field matches the variant assigned by primitive.
    unsafe {
        assert_eq!(convert(Kind::Boolean, 1).z, JNI_TRUE);
        assert_eq!(convert(Kind::Byte, 0xfe).b, -2);
        assert_eq!(convert(Kind::Char, 0xff21).c, 0xff21);
        assert_eq!(convert(Kind::Short, 0xfffe).s, -2);
        assert_eq!(convert(Kind::Int, 0xffff_fff9).i, -7);
        assert_eq!(convert(Kind::Long, u64::MAX - 8).j, -9);
        assert_eq!(convert(Kind::Float, 0x8000_0000).f.to_bits(), 0x8000_0000);
        assert_eq!(
            convert(Kind::Double, 0x8000_0000_0000_0000).d.to_bits(),
            0x8000_0000_0000_0000
        );
    }
    assert!(primitive(RawArg {
        kind: Kind::Object,
        bits: 0x777
    })
    .is_err());
}
