//! The standard instance jobject-returning JNI call contract. Native retains
//! only exact host-owned callbacks and the independent optional real JVM.
use super::{
    call_target::{assignable, canonical, type_of},
    dispatch::{Call, Reply},
    handles::{Entry, GLOBAL_CLASS, LOCAL_CLASS},
    locals::Locals,
    members::{Member, Members},
    payload::{Payload, Store},
    reference,
    stateful::Session,
};
use armr_jni::abi::{method_signature, read_jvalues, read_varargs, Kind, ReadGuest};

type Result<T> = std::result::Result<T, &'static str>;
pub(crate) enum Outcome {
    Reply(Reply),
    Native(Vec<u64>),
}

fn ref_type<'a>(store: &'a Store, locals: &Locals, thread: u64, value: u64) -> Option<&'a str> {
    type_of(store, locals, thread, value, false)
        .or_else(|| type_of(store, locals, thread, value, true))
}
pub(crate) fn valid_return(
    store: &Store,
    locals: &Locals,
    thread: u64,
    member: &Member,
    value: u64,
) -> bool {
    let Ok(sig) = std::str::from_utf8(&member.key.signature) else {
        return false;
    };
    let Ok(sig) = method_signature(sig, false) else {
        return false;
    };
    if member.key.is_static
        || member.backend != 0
        || thread == 0
        || !(sig.returns.starts_with('L') || sig.returns.starts_with('['))
    {
        return false;
    }
    value == 0
        || ref_type(store, locals, thread, value).is_some_and(|ty| assignable(ty, sig.returns))
}
fn checked<M: super::arrays::Memory>(
    session: &Session<'_, M>,
    member: &Member,
    value: Reply,
    expected: &str,
) -> Result<Outcome> {
    let valid = match &value {
        Reply::Bits(v) | Reply::LocalAlias(v) => {
            valid_return(session.store, session.locals, session.thread, member, *v)
        }
        Reply::String(_) => assignable("java/lang/String", expected),
        Reply::Object(ty, _) | Reply::PreferenceObject(ty, _, _) => assignable(ty, expected),
        Reply::ExtrasSnapshot(_) => assignable("android/os/Bundle", expected),
        Reply::IntArray(_) => assignable("[I", expected),
        Reply::Throw(_, _) => true,
        Reply::Unmatched => false,
    };
    if valid {
        Ok(Outcome::Reply(value))
    } else {
        Err("JNI object result does not match the declared type or reference provenance")
    }
}

fn class_entry<'a>(
    store: &'a Store,
    locals: &Locals,
    thread: u64,
    value: u64,
) -> Option<&'a Entry<Payload>> {
    store
        .handles
        .get(GLOBAL_CLASS, value)
        .or_else(|| {
            (locals.owner(value) == thread)
                .then(|| store.handles.get(LOCAL_CLASS, value))
                .flatten()
        })
        .filter(|entry| entry.backend == 0)
}
pub(super) fn class_token<M: super::arrays::Memory>(
    session: &mut Session<'_, M>,
    name: &str,
) -> Result<Reply> {
    let handle = reference::allocate(session.heap, 0, name, &[])
        .ok_or("JNI class token allocation failed")?;
    if session
        .store
        .put(
            LOCAL_CLASS,
            handle,
            Entry {
                identity: handle,
                backend: 0,
                payload: Payload {
                    method: 0,
                    name: name.as_bytes().into(),
                },
            },
            &[],
        )
        .is_none()
    {
        let _ = session.heap.write().release(handle, false);
        return Err("JNI class token registration failed");
    }
    session.locals.track(session.thread, handle);
    Ok(Reply::Bits(handle))
}
fn string_arg(call: &Call<'_>, value: u64) -> Result<Option<String>> {
    if value == 0 {
        return Ok(None);
    }
    super::context_dir::native_text(call.string(value)?)
        .map(Some)
        .ok_or("JNI text is not valid Unicode")
}
fn framework<M: super::arrays::Memory>(
    session: &mut Session<'_, M>,
    methods: &Members,
    class: &str,
    actual: &str,
    name: &str,
    sig: &str,
    arg: impl Fn(usize) -> Result<u64> + Copy,
) -> Result<Reply> {
    use Reply::*;
    let call = Call {
        store: session.store,
        locals: session.locals,
        thread: session.thread,
        files: session.files,
        receiver: session.receiver,
        args: session.args,
    };
    let null = Throw("java/lang/NullPointerException", "Null JNI object argument");
    match (class, name, sig) {
        ("java/lang/Class", "getName", "()Ljava/lang/String;") => {
            let entry = class_entry(
                session.store,
                session.locals,
                session.thread,
                session.receiver,
            )
            .ok_or("invalid JNI Class receiver")?;
            let name =
                std::str::from_utf8(&entry.payload.name).map_err(|_| "invalid Class metadata")?;
            Ok(String(canonical(name).replace('/', ".").into_bytes()))
        }
        ("java/lang/Class", "getClassLoader", "()Ljava/lang/ClassLoader;") => {
            let entry = class_entry(
                session.store,
                session.locals,
                session.thread,
                session.receiver,
            )
            .ok_or("invalid JNI Class receiver")?;
            let ty = canonical(
                std::str::from_utf8(&entry.payload.name).map_err(|_| "invalid Class metadata")?,
            );
            // Java/Android framework metadata belongs to the bootstrap loader.
            // The app's single compatibility metadata loader is not a DEX VM.
            if ty.starts_with("java/") || ty.starts_with("android/") {
                Ok(Bits(0))
            } else {
                Ok(Object("Ljava/lang/ClassLoader;", Vec::new()))
            }
        }
        ("java/lang/ClassLoader", "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;") => {
            let Some(name) = string_arg(&call, arg(0)?)? else {
                return Ok(null);
            };
            let ty = canonical(&name);
            // A FindClass compatibility token by itself is not a declaration.
            // Only proven framework nodes or actual package DEX declarations
            // may produce metadata class tokens here; no managed VM is loaded.
            if ty.is_empty()
                || ty.len() > 1024
                || ty.contains(['\0', '[', ';', '(', ')'])
                || ty.split('/').any(str::is_empty)
                || !(super::hierarchy::parent(&ty).is_some()
                    || super::dex_types::declared(session.store, session.files, &ty))
            {
                return Ok(Throw(
                    "java/lang/ClassNotFoundException",
                    "No class metadata in the native loader",
                ));
            }
            class_token(session, &ty)
        }
        ("java/lang/ClassLoader", "findLibrary", "(Ljava/lang/String;)Ljava/lang/String;") => {
            let Some(name) = string_arg(&call, arg(0)?)? else {
                return Ok(null);
            };
            // The package importer stages native ARM64 libraries here. The
            // returned guest path is backed by a real mounted regular file;
            // no Unity-name exception, host path or arbitrary success.
            if name.is_empty()
                || name.len() > 251
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
                || matches!(name.as_str(), "." | "..")
            {
                return Ok(Bits(0));
            }
            let path = format!("/app/lib/arm64-v8a/lib{name}.so");
            Ok(
                if super::file_query::Query::File.get(call.files, path.as_bytes()) != 0 {
                    String(path.into_bytes())
                } else {
                    Bits(0)
                },
            )
        }
        ("java/lang/reflect/Method", "getName" | "getDeclaringClass" | "toString", _) => {
            let obj = call.object(call.receiver)?;
            let reflected = methods
                .get(obj.payload.method)
                .ok_or("invalid reflected Method receiver")?;
            match (name, sig) {
                ("getName", "()Ljava/lang/String;") => Ok(String(reflected.key.name.to_vec())),
                ("getDeclaringClass", "()Ljava/lang/Class;") => {
                    let name = canonical(
                        std::str::from_utf8(&reflected.class_name)
                            .map_err(|_| "invalid reflected class")?,
                    );
                    class_token(session, &name)
                }
                ("toString", "()Ljava/lang/String;")
                    if reflected.class_name.as_ref() == b"java/lang/Runnable"
                        && reflected.key.name.as_ref() == b"run"
                        && reflected.key.signature.as_ref() == b"()V" =>
                {
                    Ok(String(
                        b"public abstract void java.lang.Runnable.run()".to_vec(),
                    ))
                }
                _ => Err("unsupported reflected Method accessor"),
            }
        }
        ("java/lang/Object" | "java/lang/String", "toString", "()Ljava/lang/String;")
            if actual == "java/lang/String" =>
        {
            Ok(LocalAlias(call.receiver))
        }
        ("java/lang/Object", "toString", "()Ljava/lang/String;")
            if actual == "java/lang/Object" =>
        {
            let id = call.object(call.receiver)?.identity;
            Ok(String(
                format!("java.lang.Object@{:x}", id as u32 ^ (id >> 32) as u32).into_bytes(),
            ))
        }
        (
            "java/lang/Throwable",
            "getMessage" | "getLocalizedMessage" | "toString",
            "()Ljava/lang/String;",
        ) => {
            let obj = call.object(call.receiver)?;
            let msg = call.store.text(obj.identity);
            if name != "toString" {
                return Ok(if msg.is_empty() {
                    Bits(0)
                } else {
                    String(msg.to_vec())
                });
            }
            let mut value = actual.replace('/', ".").into_bytes();
            if !msg.is_empty() {
                value.extend_from_slice(b": ");
                value.extend_from_slice(msg)
            }
            Ok(String(value))
        }
        (
            "android/content/Intent",
            "getStringArrayExtra",
            "(Ljava/lang/String;)[Ljava/lang/String;",
        ) => {
            // The existing represented extras hold only supported scalar
            // values. No array-valued setter claims success, so an array
            // query has no value; an actual String key is still required.
            let key = arg(0)?;
            if key != 0 {
                let _ = call.string(key)?;
            }
            Ok(Bits(0))
        }
        (_, "getAssets", "()Landroid/content/res/AssetManager;")
            if super::context_dir::is_context(class) =>
        {
            if call.files.is_some() {
                Ok(Object("Landroid/content/res/AssetManager;", Vec::new()))
            } else {
                Ok(Throw(
                    "java/lang/IllegalStateException",
                    "No guest application asset mount",
                ))
            }
        }
        (_, "getPackageName", "()Ljava/lang/String;") if super::context_dir::is_context(class) => {
            Ok(match call.store.package.name() {
                Some(name) => String(name.as_bytes().to_vec()),
                None => Throw(
                    "java/lang/IllegalStateException",
                    "No launch package configured",
                ),
            })
        }
        (_, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;")
            if super::context_dir::is_context(class) =>
        {
            // Audio is a represented virtual output service. Tokens for other
            // service names don't imply actual device/account support.
            Ok(match string_arg(&call, arg(0)?)?.as_deref() {
                None => null,
                Some("audio") => Object("Landroid/media/AudioManager;", Vec::new()),
                Some(_) => Bits(0),
            })
        }
        ("android/media/AudioManager", "getProperty", "(Ljava/lang/String;)Ljava/lang/String;") => {
            let Some(key) = string_arg(&call, arg(0)?)? else {
                return Ok(null);
            };
            Ok(
                super::audio_manager::property(&key, call.store.audio_tracks.output_property)
                    .map_or(Bits(0), |v| String(v.into_bytes())),
            )
        }
        ("com/google/android/ump/FormError", "getMessage", "()Ljava/lang/String;") => Ok(String(
            b"No consent service is available in the native-only host".to_vec(),
        )),
        (
            "csdk/glucentralservices/util/AndroidPlatform",
            "readAssetAsString",
            "(Ljava/lang/String;)Ljava/lang/String;",
        ) => {
            use std::io::Read;
            let Some(path) = string_arg(&call, arg(0)?)? else {
                return Ok(null);
            };
            let unavailable = Throw(
                "java/io/IOException",
                "Guest asset is missing, unreadable or too large",
            );
            const LIMIT: u64 = 16 * 1024 * 1024;
            let Some(file) = call.files.and_then(|files| files.java_asset(&path).ok()) else {
                return Ok(unavailable);
            };
            let mut bytes = Vec::new();
            if file.take(LIMIT + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > LIMIT {
                return Ok(unavailable);
            }
            if std::str::from_utf8(&bytes).is_err() {
                return Ok(Throw("java/io/IOException", "Asset is not valid UTF-8"));
            }
            Ok(String(bytes))
        }
        (
            "com/king/usdk/cloudstorage/CloudStorage",
            "Load",
            "(Ljava/lang/String;)Ljava/lang/String;",
        ) => {
            if arg(0)? == 0 {
                return Ok(null);
            }
            let _ = call.string(arg(0)?)?;
            Ok(Bits(0)) // No cloud provider or cloud state.
        }
        _ => Ok(Unmatched),
    }
}

pub(crate) fn execute<M: super::arrays::Memory + ReadGuest>(
    session: &mut Session<'_, M>,
    methods: &Members,
    a_form: bool,
) -> Result<Outcome> {
    let method = methods
        .get(session.method)
        .ok_or("invalid JNI object method ID")?;
    let (Ok(declared), Ok(name), Ok(sig)) = (
        std::str::from_utf8(&method.class_name),
        std::str::from_utf8(&method.key.name),
        std::str::from_utf8(&method.key.signature),
    ) else {
        return Err("invalid JNI object metadata");
    };
    if session.thread == 0 || method.key.is_static || method.backend != 0 {
        return Err("invalid JNI object method or attachment");
    }
    let signature = method_signature(sig, false).map_err(|_| "invalid JNI object descriptor")?;
    if !(signature.returns.starts_with('L') || signature.returns.starts_with('[')) {
        return Err("JNI object call requires a reference return descriptor");
    }
    if session.receiver == 0 {
        return Ok(Outcome::Reply(Reply::Throw(
            "java/lang/NullPointerException",
            "Null JNI object receiver",
        )));
    }
    let class = canonical(declared);
    let actual = ref_type(
        session.store,
        session.locals,
        session.thread,
        session.receiver,
    )
    .ok_or("invalid JNI object receiver")?;
    if !assignable(actual, &class) {
        return Err(
            if class == "com/king/usdk/cloudstorage/CloudStorage" && name == "Load" {
                "CloudStorage.Load receiver is invalid"
            } else {
                "JNI object receiver does not match declaring class"
            },
        );
    }
    let actual = canonical(actual);
    let raw = if a_form {
        read_jvalues(session.mem, session.args, &signature)
    } else {
        read_varargs(session.mem, session.args, &signature)
    }
    .map_err(|_| "invalid JNI object argument frame")?;
    for (i, (v, desc)) in raw.iter().zip(&signature.parameters).enumerate() {
        if v.kind == Kind::Object
            && v.bits != 0
            && !ref_type(session.store, session.locals, session.thread, v.bits)
                .is_some_and(|ty| assignable(ty, desc))
        {
            return Err(match (class.as_str(), name, i) {
                ("com/king/usdk/cloudstorage/CloudStorage", "Load", 0) => {
                    "CloudStorage.Load key is not a string reference"
                }
                ("com/king/http/HttpManager", "createTask", 6) => {
                    "HttpManager.createTask body is not a byte-array reference"
                }
                _ => "JNI object argument class or provenance is invalid",
            });
        }
    }
    let arg = |i: usize| {
        raw.get(i)
            .map(|v| v.bits)
            .ok_or("missing JNI object argument")
    };
    if class == "android/media/AudioManager"
        && name == "getDevices"
        && sig == "(I)[Landroid/media/AudioDeviceInfo;"
    {
        let value = super::audio_device_info::list(session, arg(0)? as u32);
        return checked(session, method, value, signature.returns);
    }
    if class == "android/media/AudioDeviceInfo" && name == "getSampleRates" && sig == "()[I" {
        let call = Call {
            store: session.store,
            locals: session.locals,
            thread: session.thread,
            files: session.files,
            receiver: session.receiver,
            args: session.args,
        };
        let value = super::audio_device_info::rates(&call)?;
        return checked(session, method, value, signature.returns);
    }
    let normalized = (declared != class).then(|| Member {
        key: method.key.clone(),
        class_name: class.as_bytes().into(),
        backend: method.backend,
    });
    let m = normalized.as_ref().unwrap_or(method);
    let resource = session.run_with_args(m, 0, arg)?;
    if !matches!(resource, Reply::Unmatched) {
        return checked(session, m, resource, signature.returns);
    }
    if let Some(value) = (super::intent_data::Access {
        store: session.store,
        locals: session.locals,
        heap: Some(session.heap),
        thread: session.thread,
    })
    .dispatch_with_args(m, 0, session.receiver, arg)
    {
        return checked(session, m, value?, signature.returns);
    }
    if let Some(value) = super::string_builder::dispatch_with_args(
        session.store,
        (session.locals, session.thread),
        m,
        0,
        session.receiver,
        arg,
    ) {
        return checked(session, m, value?, signature.returns);
    }
    let call = Call {
        store: session.store,
        locals: session.locals,
        thread: session.thread,
        files: session.files,
        receiver: session.receiver,
        args: session.args,
    };
    // All other preference calls already consume the supplied typed argument
    // closure. The older direct float bridge re-read the original va_list.
    let value = if class == "android/content/SharedPreferences$Editor"
        && name == "putFloat"
        && sig == "(Ljava/lang/String;F)Landroid/content/SharedPreferences$Editor;"
    {
        call.preferences(0, &class, name, sig, arg)?
    } else {
        call.run_with_args(m, 0, session.mem, arg)?
    };
    if !matches!(value, Reply::Unmatched) {
        return checked(session, m, value, signature.returns);
    }
    let value = framework(session, methods, &class, &actual, name, sig, arg)?;
    if !matches!(value, Reply::Unmatched) {
        return checked(session, m, value, signature.returns);
    }
    // Only the native bridge decides whether it owns an exact host callback
    // or a registered vendor script. No object or scalar default is invented.
    Ok(Outcome::Native(raw.into_iter().map(|v| v.bits).collect()))
}
