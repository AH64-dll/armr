//! Native instance integral JNI methods. A jvalue array has real member
//! widths, whereas direct/V uses AAPCS64 promotions. Both feed the same
//! validated stateful and read-only Java implementation.
use super::{
    call_target::{assignable, canonical, type_of},
    dispatch::{Call, Reply},
    members::{Member, Members},
    stateful::Session,
};
use armr_jni::abi::{method_signature, read_jvalues, read_varargs, Kind, ReadGuest};

type Result<T> = std::result::Result<T, &'static str>;

fn typed_result(value: Reply, descriptor: &str) -> Result<Reply> {
    match value {
        Reply::Bits(bits) => Ok(Reply::Bits(match descriptor {
            // AArch64 integral results are returned in W0. Keep the JVM
            // signedness for byte/short and unsigned UTF-16 for char.
            "B" => bits as i8 as i32 as u32 as u64,
            "C" => bits as u16 as u64,
            "S" => bits as i16 as i32 as u32 as u64,
            "I" => bits as u32 as u64,
            _ => return Err("unsupported JNI integer return descriptor"),
        })),
        value @ Reply::Throw(_, _) => Ok(value),
        _ => Err("unsupported JNI instance integer method"),
    }
}

fn offline(class: &str, name: &str, sig: &str) -> Option<Reply> {
    // These existing APIs document our actual lack of an external provider.
    // Never consult arbitrary numeric overrides for security/consent status.
    if let Some(value) = super::offline_privacy::method(class, name, sig) {
        return Some(Reply::Bits(value.into()));
    }
    match (class, name, sig) {
        (
            "com/google/android/gms/common/GoogleApiAvailability"
            | "com/google/android/gms/common/GoogleApiAvailabilityLight",
            "isGooglePlayServicesAvailable",
            "(Landroid/content/Context;)I" | "(Landroid/content/Context;I)I",
        ) => Some(Reply::Bits(1)), // SERVICE_MISSING
        ("com/google/android/ump/FormError", "getErrorCode", "()I") => {
            Some(Reply::Bits(3)) // Offline failure diagnostic
        }
        ("android/media/AudioDeviceInfo", _, _) => {
            super::audio_device_info::method(name, sig).map(|v| Reply::Bits(v.into()))
        }
        _ => None,
    }
}

pub(crate) fn execute<M: super::arrays::Memory + ReadGuest>(
    session: &mut Session<'_, M>,
    methods: &Members,
    a_form: bool,
    result_type: u32,
) -> Result<Reply> {
    // This code is shared by twelve slots, not by a permissive integral
    // alias. A jint getter cannot execute a different return descriptor.
    let expected = match result_type {
        0 => "I",
        1 => "B",
        2 => "C",
        3 => "S",
        _ => return Err("invalid JNI integer result kind"),
    };
    let method = methods
        .get(session.method)
        .ok_or("invalid JNI integer method ID")?;
    let (Ok(declared), Ok(name), Ok(sig)) = (
        std::str::from_utf8(&method.class_name),
        std::str::from_utf8(&method.key.name),
        std::str::from_utf8(&method.key.signature),
    ) else {
        return Err("invalid JNI integer metadata");
    };
    if session.thread == 0 || method.key.is_static || method.backend != 0 {
        return Err("invalid JNI integer method or attachment");
    }
    let signature = method_signature(sig, false).map_err(|_| "invalid JNI integer descriptor")?;
    if signature.returns != expected {
        return Err("wrong JNI integral return descriptor");
    }
    if session.receiver == 0 {
        return Ok(Reply::Throw(
            "java/lang/NullPointerException",
            "Null JNI integer receiver",
        ));
    }
    let actual = type_of(
        session.store,
        session.locals,
        session.thread,
        session.receiver,
        false,
    )
    .ok_or("invalid JNI integer receiver")?;
    let class = canonical(declared);
    if !assignable(actual, &class) {
        return Err("JNI integer receiver does not match declaring class");
    }
    let actual = canonical(actual);
    let raw = if a_form {
        read_jvalues(session.mem, session.args, &signature)
    } else {
        read_varargs(session.mem, session.args, &signature)
    }
    .map_err(|_| "invalid JNI integer argument frame")?;
    for (value, desc) in raw.iter().zip(&signature.parameters) {
        if value.kind != Kind::Object || value.bits == 0 {
            continue;
        }
        let ty = type_of(
            session.store,
            session.locals,
            session.thread,
            value.bits,
            false,
        )
        .or_else(|| {
            type_of(
                session.store,
                session.locals,
                session.thread,
                value.bits,
                true,
            )
        })
        .ok_or("invalid JNI integer reference argument")?;
        if !assignable(ty, desc) {
            return Err("JNI integer argument class is incompatible or unknown");
        }
    }
    let arg = |index: usize| {
        raw.get(index)
            .map(|v| v.bits)
            .ok_or("missing JNI integer argument")
    };
    // Legacy member records may spell class names with dots. Normalize only
    // the class label; preserve the actual member token and descriptor.
    let normalized = (declared != class).then(|| Member {
        key: method.key.clone(),
        class_name: class.as_bytes().into(),
        backend: method.backend,
    });
    let method = normalized.as_ref().unwrap_or(method);
    let result = session.run_with_args(method, 1, arg)?;
    if !matches!(result, Reply::Unmatched) {
        return typed_result(result, expected);
    }
    let call = Call {
        store: session.store,
        locals: session.locals,
        thread: session.thread,
        files: session.files,
        receiver: session.receiver,
        args: session.args,
    };

    // Restrict integer values of the virtual input device to its actual
    // advertised state (one touchscreen), not every unknown ()I method.
    if class == super::input_device::DEVICE
        && !matches!((name, sig), ("getId" | "getSources", "()I"))
    {
        return Err("unsupported native input-device integer method");
    }
    if actual == "android/view/MotionEvent" {
        if !matches!(
            (name, sig),
            (
                "getAction" | "getActionMasked" | "getDeviceId" | "getPointerCount" | "getSource",
                "()I"
            ) | ("getToolType", "(I)I")
        ) {
            return Err("unsupported native motion-event integer method");
        }
        // One actual contact exists in the represented event.
        if name == "getToolType" && arg(0)? as i32 != 0 {
            return Ok(Reply::Throw(
                "java/lang/IllegalArgumentException",
                "Invalid pointer index",
            ));
        }
    }
    if expected == "I" {
        if let Some(result) = offline(&class, name, sig) {
            return typed_result(result, expected);
        }
    }
    // Existing Integer/Long payloads carry genuine signed values. Number
    // declares these inherited Java narrowing conversions on those types.
    if matches!(
        class.as_str(),
        "java/lang/Number" | "java/lang/Integer" | "java/lang/Long"
    ) && matches!((name, sig), ("byteValue", "()B") | ("shortValue", "()S"))
    {
        let obj = call.object(call.receiver)?;
        let value = super::numbers::parse(&actual, call.store.text(obj.identity))
            .ok_or("invalid boxed integer payload")?;
        return typed_result(Reply::Bits(value as u64), expected);
    }
    if class == "java/lang/CharSequence"
        && actual == "java/lang/String"
        && name == "length"
        && sig == "()I"
    {
        let value = super::java_string::scalar(call.string(call.receiver)?, "length")
            .ok_or("invalid Java string")?;
        return typed_result(Reply::Bits(value), expected);
    }
    typed_result(call.run_with_args(method, 1, session.mem, arg)?, expected)
}
