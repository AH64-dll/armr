//! Native instance JNI long, float and double methods. Each return kind is
//! checked against its Java descriptor, and A/V/direct consume their real
//! ABI widths before dispatching actual runtime state or a narrow host hook.
use super::{
    call_target::{assignable, canonical, type_of},
    dispatch::{Call, Reply},
    members::{Member, Members},
    stateful::Session,
};
use armr_jni::abi::{method_signature, read_jvalues, read_varargs, Kind, ReadGuest};

type Result<T> = std::result::Result<T, &'static str>;
pub(crate) enum Outcome {
    Reply(Reply),
    Native(Vec<u64>),
}
fn checked(value: Reply, kind: u32) -> Result<Outcome> {
    match value {
        Reply::Bits(bits) => Ok(Outcome::Reply(Reply::Bits(if kind == 5 {
            bits as u32 as u64
        } else {
            bits
        }))),
        value @ Reply::Throw(_, _) => Ok(Outcome::Reply(value)),
        _ => Err("invalid JNI wide scalar result"),
    }
}

pub(crate) fn execute<M: super::arrays::Memory + ReadGuest>(
    session: &mut Session<'_, M>,
    methods: &Members,
    a_form: bool,
    kind: u32,
) -> Result<Outcome> {
    // Stable ArmrJavaCall tags: LONG=2, FLOAT=5, DOUBLE=8.
    let expected = match kind {
        2 => "J",
        5 => "F",
        8 => "D",
        _ => return Err("invalid JNI wide result kind"),
    };
    let member = methods
        .get(session.method)
        .ok_or("invalid JNI wide method ID")?;
    let (Ok(declared), Ok(name), Ok(sig)) = (
        std::str::from_utf8(&member.class_name),
        std::str::from_utf8(&member.key.name),
        std::str::from_utf8(&member.key.signature),
    ) else {
        return Err("invalid JNI wide metadata");
    };
    if session.thread == 0 || member.key.is_static || member.backend != 0 {
        return Err("invalid JNI wide method or attachment");
    }
    let signature = method_signature(sig, false).map_err(|_| "invalid JNI wide descriptor")?;
    if signature.returns != expected || matches!(name, "<init>" | "<clinit>") {
        return Err("wrong JNI wide return descriptor");
    }
    if session.receiver == 0 {
        return checked(
            Reply::Throw("java/lang/NullPointerException", "Null JNI wide receiver"),
            kind,
        );
    }
    let live_type = |handle| {
        type_of(session.store, session.locals, session.thread, handle, false)
            .or_else(|| type_of(session.store, session.locals, session.thread, handle, true))
    };
    let class = canonical(declared);
    let actual = live_type(session.receiver).ok_or("invalid JNI wide receiver")?;
    if !assignable(actual, &class) {
        return Err("JNI wide receiver does not match declaring class");
    }
    let actual = canonical(actual);
    let raw = if a_form {
        read_jvalues(session.mem, session.args, &signature)
    } else {
        read_varargs(session.mem, session.args, &signature)
    }
    .map_err(|_| "invalid JNI wide argument frame")?;
    for (value, desc) in raw.iter().zip(&signature.parameters) {
        if value.kind == Kind::Object && value.bits != 0 {
            let ty = live_type(value.bits).ok_or("invalid JNI wide reference argument")?;
            if !assignable(ty, desc) {
                return Err("JNI wide argument class is incompatible or unknown");
            }
        }
    }
    let arg = |index: usize| {
        raw.get(index)
            .map(|v| v.bits)
            .ok_or("missing JNI wide argument")
    };
    let normalized = (declared != class).then(|| Member {
        key: member.key.clone(),
        class_name: class.as_bytes().into(),
        backend: member.backend,
    });
    let member = normalized.as_ref().unwrap_or(member);
    let result = session.run_with_args(member, kind, arg)?;
    if !matches!(result, Reply::Unmatched) {
        return checked(result, kind);
    }
    let call = Call {
        store: session.store,
        locals: session.locals,
        thread: session.thread,
        files: session.files,
        receiver: session.receiver,
        args: session.args,
    };

    // This virtual device has one recorded contact. Do not turn the older
    // generic MotionEvent fallback into successful arbitrary F/J methods.
    if actual == "android/view/MotionEvent" {
        let valid = matches!(
            (kind, name, sig),
            (2, "getEventTime", "()J")
                | (
                    5,
                    "getX"
                        | "getY"
                        | "getRawX"
                        | "getRawY"
                        | "getPressure"
                        | "getSize"
                        | "getTouchMajor"
                        | "getToolMajor",
                    "()F" | "(I)F"
                )
                | (5, "getXPrecision" | "getYPrecision", "()F")
        );
        if !valid {
            return Err("unsupported native motion-event wide method");
        }
        if sig == "(I)F" && arg(0)? as i32 != 0 {
            return checked(
                Reply::Throw(
                    "java/lang/IllegalArgumentException",
                    "Invalid pointer index",
                ),
                kind,
            );
        }
        // Event storage must exist; no read after recycle or synthetic event.
        let obj = call.object(call.receiver)?;
        let event = call
            .store
            .events
            .get(&obj.identity)
            .ok_or("missing motion-event payload")?;
        return checked(Reply::Bits(event.method(kind, name, sig, || arg(0))?), kind);
    }
    if class == super::input_device::RANGE
        && kind == 5
        && !matches!((name, sig), ("getMin" | "getMax" | "getRange", "()F"))
    {
        return Err("unsupported virtual motion-range float method");
    }

    // Real Number conversions use the existing boxed integer payload.
    // Floating preference-map snapshots are handled by their own records.
    if matches!(actual.as_str(), "java/lang/Integer" | "java/lang/Long")
        && matches!(
            class.as_str(),
            "java/lang/Number" | "java/lang/Integer" | "java/lang/Long"
        )
        && matches!(
            (kind, name, sig),
            (5, "floatValue", "()F") | (8, "doubleValue", "()D")
        )
    {
        let obj = call.object(call.receiver)?;
        let n = super::numbers::parse(&actual, call.store.text(obj.identity))
            .ok_or("invalid boxed integer payload")?;
        let bits = if kind == 5 {
            (n as f32).to_bits().into()
        } else {
            (n as f64).to_bits()
        };
        return checked(Reply::Bits(bits), kind);
    }

    // The typed F default in A form is literal jvalue.f, not a promoted
    // double. Consume the already-decoded arguments exactly once.
    if class == super::preferences::FILE
        && kind == 5
        && name == "getFloat"
        && sig == "(Ljava/lang/String;F)F"
    {
        return checked(call.preferences(kind, &class, name, sig, arg)?, kind);
    }
    let result = call.run_with_args(member, kind, session.mem, arg)?;
    if !matches!(result, Reply::Unmatched) {
        return checked(result, kind);
    }

    // Framework and provider absence stays explicit. Only an actual native
    // endpoint query or an exact registered app script may handle a miss.
    if class == "com/king/audio/AudioSessionHandler"
        && name == "GetHardwareOutputVolume"
        && sig == "()F"
        || !["java/", "javax/", "android/", "androidx/", "com/google/"]
            .iter()
            .any(|prefix| class.starts_with(prefix))
    {
        Ok(Outcome::Native(raw.into_iter().map(|v| v.bits).collect()))
    } else {
        Err("unsupported native JNI wide method")
    }
}
