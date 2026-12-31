//! Exact named superclass implementation for the modeled compatibility VM.
//! Never turn a class-token or DEX declaration into authority to execute an
//! arbitrary managed/native method. Known exact-class calls reuse checked
//! stateful Java methods; Object base behavior is genuinely nonvirtual.
use super::{
    boolean_call,
    call_target::{assignable, canonical, type_of},
    dispatch::{Call, Reply},
    handles::{GLOBAL_CLASS, LOCAL_CLASS},
    integer_call,
    members::Members,
    object_call,
    stateful::Session,
    void_call, wide_call,
};
use armr_jni::abi::{method_signature, read_jvalues, read_varargs, Kind, ReadGuest};
type Result<T> = std::result::Result<T, &'static str>;

const UNSUPPORTED: Reply = Reply::Throw(
    "java/lang/UnsupportedOperationException",
    "Nonvirtual Java method has no modeled class implementation",
);
fn allowed(class: &str, actual: &str, name: &str, sig: &str) -> bool {
    if class == "java/lang/Number" {
        // These are concrete inherited Number methods; its int/long/float/
        // double methods are abstract and cannot be a nonvirtual target.
        return matches!(actual, "java/lang/Integer" | "java/lang/Long")
            && matches!((name, sig), ("byteValue", "()B") | ("shortValue", "()S"));
    }
    if class != actual {
        return false;
    }
    match class {
        "java/lang/String" => matches!(
            (name, sig),
            ("length" | "hashCode", "()I")
                | ("isEmpty", "()Z")
                | ("equals", "(Ljava/lang/Object;)Z")
                | ("charAt", "(I)C")
                | ("codePointAt" | "codePointBefore", "(I)I")
                | ("compareTo", "(Ljava/lang/String;)I")
                | ("indexOf", "(I)I" | "(II)I")
                | (
                    "substring",
                    "(I)Ljava/lang/String;" | "(II)Ljava/lang/String;"
                )
                | ("subSequence", "(II)Ljava/lang/CharSequence;")
                | ("concat", "(Ljava/lang/String;)Ljava/lang/String;")
                | (
                    "startsWith",
                    "(Ljava/lang/String;)Z" | "(Ljava/lang/String;I)Z"
                )
                | ("endsWith", "(Ljava/lang/String;)Z")
                | ("toString", "()Ljava/lang/String;")
        ),
        "java/lang/Integer" | "java/lang/Long" => matches!(
            (name, sig),
            ("byteValue", "()B")
                | ("shortValue", "()S")
                | ("intValue", "()I")
                | ("longValue", "()J")
                | ("floatValue", "()F")
                | ("doubleValue", "()D")
                | ("toString", "()Ljava/lang/String;")
        ),
        "java/lang/StringBuilder" | "java/lang/StringBuffer" => {
            if (name, sig) == ("toString", "()Ljava/lang/String;") {
                return true;
            }
            let Some((param, ret)) = sig.strip_prefix('(').and_then(|s| s.split_once(')')) else {
                return false;
            };
            name == "append"
                && canonical(ret) == class
                && matches!(
                    param,
                    "I" | "J" | "Z" | "C" | "Ljava/lang/String;" | "Ljava/lang/CharSequence;"
                )
        }
        "android/content/IntentFilter" => matches!(
            (name, sig),
            ("countActions", "()I")
                | ("hasAction", "(Ljava/lang/String;)Z")
                | ("getAction", "(I)Ljava/lang/String;")
                | ("addAction", "(Ljava/lang/String;)V")
        ),
        "java/io/File" => matches!(
            (name, sig),
            (
                "getName" | "getPath" | "getAbsolutePath" | "getParent",
                "()Ljava/lang/String;"
            ) | ("getParentFile", "()Ljava/io/File;")
                | (
                    "exists"
                        | "isFile"
                        | "isDirectory"
                        | "isAbsolute"
                        | "mkdir"
                        | "mkdirs"
                        | "createNewFile"
                        | "delete",
                    "()Z"
                )
                | ("renameTo", "(Ljava/io/File;)Z")
                | ("length", "()J")
        ),
        _ => false,
    }
}
fn identity<M: super::arrays::Memory>(s: &Session<'_, M>, handle: u64) -> Result<u64> {
    s.store
        .handles
        .resolve(handle, s.locals.owner(handle) == s.thread)
        .filter(|entry| entry.backend == 0)
        .map(|entry| entry.identity)
        .ok_or("invalid nonvirtual JNI reference")
}
fn object_base<M: super::arrays::Memory + ReadGuest>(
    session: &mut Session<'_, M>,
    actual: &str,
    name: &str,
    sig: &str,
    a_form: bool,
) -> Result<Reply> {
    let id = identity(session, session.receiver)?;
    let hash = |n: u64| n as u32 ^ (n >> 32) as u32;
    match (name, sig) {
        ("equals", "(Ljava/lang/Object;)Z") => {
            let sig =
                method_signature(sig, false).map_err(|_| "invalid Object.equals signature")?;
            let args = if a_form {
                read_jvalues(session.mem, session.args, &sig)
            } else {
                read_varargs(session.mem, session.args, &sig)
            }
            .map_err(|_| "invalid Object.equals arguments")?;
            let other = args[0].bits;
            if args[0].kind != Kind::Object {
                return Err("invalid Object.equals argument");
            }
            Ok(Reply::Bits(u64::from(
                other != 0 && identity(session, other)? == id,
            )))
        }
        ("hashCode", "()I") => Ok(Reply::Bits(u64::from(hash(id)))),
        ("getClass", "()Ljava/lang/Class;") => {
            // The receiver already has this exact known compatibility type;
            // class metadata itself does not execute any managed method.
            if super::hierarchy::parent(actual).is_none()
                && !matches!(
                    actual,
                    "android/graphics/Point"
                        | "android/graphics/PointF"
                        | "android/graphics/Rect"
                        | "android/graphics/RectF"
                )
            {
                return Ok(UNSUPPORTED);
            }
            object_call::class_token(session, actual)
        }
        ("toString", "()Ljava/lang/String;") => {
            // Object.toString calls hashCode virtually. String and the modeled
            // numeric wrappers have real overrides; unknown overrides are not
            // guessed. StringBuilder/Buffer inherit Object.hashCode.
            let call = Call {
                store: session.store,
                locals: session.locals,
                thread: session.thread,
                files: session.files,
                receiver: session.receiver,
                args: session.args,
            };
            let value = match actual {
                "java/lang/String" => {
                    super::java_string::scalar(call.string(call.receiver)?, "hashCode")
                        .ok_or("invalid String hash")? as u32
                }
                "java/lang/Integer" | "java/lang/Long" => {
                    let value = super::numbers::parse(actual, call.store.text(id))
                        .ok_or("invalid Number value")?;
                    if actual == "java/lang/Integer" {
                        value as u32
                    } else {
                        hash(value as u64)
                    }
                }
                "java/lang/Object" | "java/lang/StringBuilder" | "java/lang/StringBuffer" => {
                    hash(id)
                }
                _ => return Ok(UNSUPPORTED),
            };
            Ok(Reply::String(
                format!("{}@{:x}", actual.replace('/', "."), value).into_bytes(),
            ))
        }
        ("<init>", "()V")
            if actual == "java/lang/Object"
                || matches!(
                    actual,
                    "android/graphics/Point"
                        | "android/graphics/PointF"
                        | "android/graphics/Rect"
                        | "android/graphics/RectF"
                ) =>
        {
            Ok(Reply::Bits(0))
        }
        _ => Ok(UNSUPPORTED),
    }
}
pub(crate) fn execute<M: super::arrays::Memory + ReadGuest>(
    session: &mut Session<'_, M>,
    methods: &Members,
    declaring: u64,
    kind: u32,
    a_form: bool,
) -> Result<Reply> {
    let m = methods
        .get(session.method)
        .ok_or("invalid nonvirtual method ID")?;
    let class = session
        .store
        .handles
        .get(GLOBAL_CLASS, declaring)
        .or_else(|| {
            (session.locals.owner(declaring) == session.thread)
                .then(|| session.store.handles.get(LOCAL_CLASS, declaring))
                .flatten()
        })
        .ok_or("invalid nonvirtual declaring class")?;
    if session.thread == 0
        || class.backend != 0
        || m.backend != 0
        || m.key.is_static
        || m.key.class != class.identity
    {
        return Err("nonvirtual class/method identity mismatch");
    }
    let class_name =
        canonical(std::str::from_utf8(&class.payload.name).map_err(|_| "invalid class metadata")?);
    let declared =
        canonical(std::str::from_utf8(&m.class_name).map_err(|_| "invalid method class metadata")?);
    if class_name != declared {
        return Err("nonvirtual class name mismatch");
    }
    let name = std::str::from_utf8(&m.key.name).map_err(|_| "invalid method name")?;
    let sig = std::str::from_utf8(&m.key.signature).map_err(|_| "invalid method descriptor")?;
    let descriptor = method_signature(sig, false).map_err(|_| "invalid nonvirtual descriptor")?;
    let expected = match kind {
        0 => "",
        1 => "Z",
        2 => "B",
        3 => "C",
        4 => "S",
        5 => "I",
        6 => "J",
        7 => "F",
        8 => "D",
        9 => "V",
        _ => return Err("invalid nonvirtual return kind"),
    };
    if (kind == 0 && !(descriptor.returns.starts_with('L') || descriptor.returns.starts_with('[')))
        || (kind != 0 && descriptor.returns != expected)
    {
        return Err("wrong nonvirtual return descriptor");
    }
    if session.receiver == 0 {
        return Ok(Reply::Throw(
            "java/lang/NullPointerException",
            "Null nonvirtual receiver",
        ));
    }
    let actual = canonical(
        type_of(
            session.store,
            session.locals,
            session.thread,
            session.receiver,
            false,
        )
        .or_else(|| {
            type_of(
                session.store,
                session.locals,
                session.thread,
                session.receiver,
                true,
            )
        })
        .ok_or("invalid nonvirtual receiver")?,
    );
    if !assignable(&actual, &declared) {
        return Err("nonvirtual receiver not compatible with declaring class");
    }
    if declared == "java/lang/Object" {
        return object_base(session, &actual, name, sig, a_form);
    }
    if kind == 9 && name == "<init>" && declared == actual {
        if let Some(reply) =
            super::value_geometry::construct_existing(session, &declared, sig, a_form)?
        {
            return Ok(reply);
        }
        return Ok(UNSUPPORTED);
    }
    if !allowed(&declared, &actual, name, sig) {
        return Ok(UNSUPPORTED);
    }
    // Exact modeled class body, or concrete Number narrowing, never virtual
    // dispatch to a custom app override or native provider.
    match kind {
        0 => match object_call::execute(session, methods, a_form)? {
            object_call::Outcome::Reply(reply) => Ok(reply),
            object_call::Outcome::Native(_) => Ok(UNSUPPORTED),
        },
        1 => match boolean_call::execute(session, methods, a_form)? {
            boolean_call::ResultKind::Reply(reply) => Ok(reply),
            boolean_call::ResultKind::Post { .. } => Ok(UNSUPPORTED),
        },
        2..=5 => integer_call::execute(
            session,
            methods,
            a_form,
            match kind {
                2 => 1,
                3 => 2,
                4 => 3,
                _ => 0,
            },
        ),
        6..=8 => match wide_call::execute(
            session,
            methods,
            a_form,
            match kind {
                6 => 2,
                7 => 5,
                _ => 8,
            },
        )? {
            wide_call::Outcome::Reply(reply) => Ok(reply),
            wide_call::Outcome::Native(_) => Ok(UNSUPPORTED),
        },
        9 => match void_call::execute(session, methods, a_form)? {
            void_call::Outcome::Reply(reply) => Ok(reply),
            void_call::Outcome::Native(_) => Ok(UNSUPPORTED),
        },
        _ => unreachable!(),
    }
}
