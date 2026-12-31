//! Instance JNI void methods: shared checked A/V/direct contract. Rust
//! implements Java-owned mutations; typed host effects remain explicit.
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
fn finish(value: Reply) -> Result<Outcome> {
    match value {
        v @ (Reply::Bits(0) | Reply::Throw(_, _)) => Ok(Outcome::Reply(v)),
        _ => Err("JNI void method returned an invalid result"),
    }
}
// Legacy diagnostic labels still distinguish the exact native rejection;
// validation itself is now authoritative in Rust, before any side effect.
fn receiver_error(class: &str, name: &str) -> &'static str {
    match (class, name) {
        (
            "android/view/View" | "android/app/Activity" | "android/app/NativeActivity",
            "setKeepScreenOn",
        ) => "keep-screen-on receiver is invalid",
        ("android/app/Activity", "onStartupLoadingFinished") => {
            "startup-loading-finished receiver is invalid"
        }
        ("android/app/Activity", "initializeInputMapProvider") => "input-map receiver is invalid",
        ("com/king/core/AppNotRespondingTaskProcessor", "scheduleTaskOnUiThread") => {
            "AppNotRespondingTaskProcessor receiver is invalid"
        }
        ("com/king/device/DeviceImpl", _) => "DeviceImpl receiver does not match declaring class",
        ("com/king/usdk/cloudstorage/CloudStorage", "ClearKey") => {
            "CloudStorage.ClearKey receiver is invalid"
        }
        ("com/king/http/HttpManager", "cancelTask") => "HttpManager.cancelTask receiver is invalid",
        ("com/king/http/HttpManager", "shutDown") => "HttpManager.shutDown receiver is invalid",
        (_, "removeSplashScreen") => "configured splash-removal receiver is invalid",
        _ => "JNI void receiver is invalid: does not match declaring class",
    }
}
fn argument_error(class: &str, name: &str, index: usize) -> &'static str {
    match (class, name, index) {
        ("com/king/abm/internal/AdsPlatformAbstraction", "setActivity", _) => {
            "setActivity argument is invalid"
        }
        ("com/king/usdk/cloudstorage/CloudStorage", "ClearKey", _) => {
            "CloudStorage.ClearKey key is not a string reference"
        }
        ("com/king/http/HttpManager", "executeTask", _) => {
            "HttpManager.executeTask task object is invalid"
        }
        ("com/king/http/HttpManager", "addHeader", 0) => {
            "HttpManager.addHeader headers object is invalid"
        }
        ("com/king/http/HttpManager", "addHeader", _) => {
            "HttpManager.addHeader name or value is not a string reference"
        }
        (
            "com/king/usdk/localnotification/LocalNotificationModule",
            "scheduleLocalNotification",
            _,
        ) => "scheduleLocalNotification string argument is invalid",
        ("com/king/usdk/braze/BrazeAndroidModule", "configure", _) => {
            "Braze.configure string argument is invalid"
        }
        _ => "JNI void argument class or provenance is invalid",
    }
}
// These interface arguments may be represented by native proxy objects. In
// just these exact method contracts Rust validates live ownership here;
// the host must prove the proxy implements the requested interface.
fn native_proxy(class: &str, name: &str, sig: &str, index: usize, desc: &str) -> bool {
    matches!((class,name,sig,index,desc),
        ("android/app/Activity" | "android/app/NativeActivity","runOnUiThread","(Ljava/lang/Runnable;)V",0,"Ljava/lang/Runnable;") |
        ("android/view/Choreographer","postFrameCallback","(Landroid/view/Choreographer$FrameCallback;)V",0,"Landroid/view/Choreographer$FrameCallback;") |
        ("android/hardware/display/DisplayManager","registerDisplayListener","(Landroid/hardware/display/DisplayManager$DisplayListener;Landroid/os/Handler;)V",0,"Landroid/hardware/display/DisplayManager$DisplayListener;") |
        ("com/google/android/ump/ConsentInformation","requestConsentInfoUpdate",
        "(Landroid/app/Activity;Lcom/google/android/ump/ConsentRequestParameters;Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener;Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener;)V",
        2,"Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener;") |
        ("com/google/android/ump/ConsentInformation","requestConsentInfoUpdate",
        "(Landroid/app/Activity;Lcom/google/android/ump/ConsentRequestParameters;Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener;Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener;)V",
        3,"Lcom/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener;")
    )
}
pub(crate) fn execute<M: super::arrays::Memory + ReadGuest>(
    session: &mut Session<'_, M>,
    methods: &Members,
    a_form: bool,
) -> Result<Outcome> {
    let m = methods
        .get(session.method)
        .ok_or("invalid JNI void method ID")?;
    let (Ok(declared), Ok(name), Ok(sig)) = (
        std::str::from_utf8(&m.class_name),
        std::str::from_utf8(&m.key.name),
        std::str::from_utf8(&m.key.signature),
    ) else {
        return Err("invalid JNI void metadata");
    };
    if session.thread == 0 || m.key.is_static || m.backend != 0 {
        return Err("invalid JNI void method or attachment");
    }
    let signature = method_signature(sig, false).map_err(|_| "invalid JNI void descriptor")?;
    if signature.returns != "V" || name == "<init>" || name == "<clinit>" {
        return Err("JNI void call requires an ordinary instance V method");
    }
    if session.receiver == 0 {
        return finish(Reply::Throw(
            "java/lang/NullPointerException",
            "Null JNI void receiver",
        ));
    }
    let class = canonical(declared);
    let actual = type_of(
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
    .ok_or_else(|| receiver_error(&class, name))?;
    if !assignable(actual, &class) {
        return Err(receiver_error(&class, name));
    }
    let actual = canonical(actual);
    let args = if a_form {
        read_jvalues(session.mem, session.args, &signature)
    } else {
        read_varargs(session.mem, session.args, &signature)
    }
    .map_err(|_| "invalid JNI void argument frame")?;
    for (i, (v, desc)) in args.iter().zip(&signature.parameters).enumerate() {
        if v.kind != Kind::Object || v.bits == 0 {
            continue;
        }
        let ty = type_of(session.store, session.locals, session.thread, v.bits, false)
            .or_else(|| type_of(session.store, session.locals, session.thread, v.bits, true))
            .ok_or_else(|| argument_error(&class, name, i))?;
        if !(assignable(ty, desc) || native_proxy(&class, name, sig, i, desc)) {
            return Err(argument_error(&class, name, i));
        }
    }
    let arg = |i: usize| {
        args.get(i)
            .map(|v| v.bits)
            .ok_or("missing JNI void argument")
    };
    let normalized = (declared != class).then(|| Member {
        key: m.key.clone(),
        class_name: class.as_bytes().into(),
        backend: m.backend,
    });
    let m = normalized.as_ref().unwrap_or(m);
    if super::policy::needs_consent_provider(&class, name, sig) {
        return finish(Reply::Throw(
            "java/lang/UnsupportedOperationException",
            "No consent provider is installed",
        ));
    }
    let value = session.run_with_args(m, 6, arg)?;
    if !matches!(value, Reply::Unmatched) {
        return finish(value);
    }
    if class == "android/content/IntentFilter"
        && name == "addAction"
        && sig == "(Ljava/lang/String;)V"
    {
        return finish(super::intent_filter::add(
            session.store,
            session.locals,
            session.thread,
            session.receiver,
            arg(0)?,
        )?);
    }
    let call = Call {
        store: session.store,
        locals: session.locals,
        thread: session.thread,
        files: session.files,
        receiver: session.receiver,
        args: session.args,
    };
    if class == "java/lang/Thread" && name == "setName" && sig == "(Ljava/lang/String;)V" {
        let object = call.object(call.receiver)?;
        if call.store.current_threads.get(&session.thread) != Some(&object.identity) {
            return Err("Thread.setName receiver is not the current attached thread");
        }
        if arg(0)? == 0 {
            return finish(Reply::Throw(
                "java/lang/NullPointerException",
                "Null thread name",
            ));
        }
    }
    if actual == "android/view/MotionEvent" {
        // The prior generic MotionEvent scalar fallback acknowledged any
        // unknown V method. Recycle only actual recorded native event state.
        if name == "recycle" && sig == "()V" {
            let id = call.object(call.receiver)?.identity;
            return finish(if session.store.events.remove(&id).is_some() {
                Reply::Bits(0)
            } else {
                Reply::Throw(
                    "java/lang/IllegalStateException",
                    "MotionEvent already recycled or unavailable",
                )
            });
        }
        return Err("unsupported native MotionEvent void method");
    }
    if class == "com/king/usdk/cloudstorage/CloudStorage"
        && name == "ClearKey"
        && sig == "(Ljava/lang/String;)V"
    {
        if arg(0)? == 0 {
            return Err("CloudStorage.ClearKey key is not a string reference");
        }
        let _ = call.string(arg(0)?)?;
        return finish(Reply::Throw(
            "java/lang/UnsupportedOperationException",
            "No cloud provider is installed",
        ));
    }
    let value = call.run_with_args(m, 6, session.mem, arg)?;
    if !matches!(value, Reply::Unmatched) {
        return finish(value);
    }
    // Host executes only exact registered native callbacks/local lifecycle
    // effects or explicit vendor code; an unmatched method is not a no-op.
    Ok(Outcome::Native(args.into_iter().map(|v| v.bits).collect()))
}
