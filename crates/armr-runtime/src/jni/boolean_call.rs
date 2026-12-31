//! Instance JNI boolean calls. One Rust contract for A, V and the direct
//! adapter. Native owns JNIEnv/attachment and the real window callback queue;
//! Rust owns target, argument, result, and offline capability semantics.
use super::{
    call_target::{assignable, canonical, type_of},
    dispatch::{Call, Reply},
    members::Members,
    stateful::Session,
};
use armr_jni::abi::{method_signature, read_jvalues, read_varargs, Kind, ReadGuest};
type Result<T> = std::result::Result<T, &'static str>;

pub(crate) enum ResultKind {
    Reply(Reply),
    Post { runnable: u64, delay: u64 },
}
fn bits(value: bool) -> ResultKind {
    ResultKind::Reply(Reply::Bits(u64::from(value)))
}
fn reply(value: Reply) -> Result<ResultKind> {
    match value {
        Reply::Bits(v) if v <= 1 => Ok(ResultKind::Reply(Reply::Bits(v))),
        v @ Reply::Throw(_, _) => Ok(ResultKind::Reply(v)),
        _ => Err("unsupported or invalid JNI boolean result"),
    }
}

fn offline(
    call: &Call<'_>,
    class: &str,
    name: &str,
    sig: &str,
    arg: impl Fn(usize) -> Result<u64>,
) -> Option<Result<Reply>> {
    use Reply::*;
    // Scoped unavailable-provider responses, not arbitrary class/name prefixes,
    // account status, integrity or entitlement emulation. No boolean profile
    // override may turn any of these into a positive grant.
    if let Some(value) = super::scalar(class, name, sig) {
        return (value <= 1).then_some(Ok(Bits(value.into())));
    }
    let result=match (class,name,sig){
        ("com/ea/nimble/ISynergyEnvironment","isDataAvailable","()Z")
        | ("com/unity3d/player/UnityPlayer","initializeGoogleAr","()Z")
        | ("com/king/core/HapticManager","hasVibrator","()Z")
        | ("com/king/usdk/popupguard/internal/PopupDialog","isWebviewEnabled","()Z")
        | ("com/king/abm/internal/AdsPlatformAbstraction","isInternetPermissionGranted","()Z")
        | ("com/king/audio/AudioSessionHandler","IsUsingDeviceSpeaker","()Z")
        | ("com/king/usdk/notificationtokenprovider/NotificationTokenProviderModule",
           "isPushNotificationSupported"|"isPushNotificationsEnabled","()Z")
        | ("android/view/Display","isWideColorGamut","()Z")
        | ("com/popcap/SexyAppFramework/SexyAppFrameworkActivity","getHasCrashReport","()Z")
        | ("com/ea/game/pvzfree_row/PvZActivity","IsUserMusicPlaying","()Z")
        | ("com/ea/nimble/NimbleApplicationConfiguration","configValueExists","(Ljava/lang/String;)Z")
        | ("com/popcap/SexyAppFramework/SexyAppFrameworkActivity","Config_ConfigKeyExists","(Ljava/lang/String;)Z")
        | ("com/google/android/gms/common/GoogleApiAvailability"|"com/google/android/gms/common/GoogleApiAvailabilityLight",
            "isUserResolvableError","(I)Z")
        | ("com/google/android/gms/common/GooglePlayServicesUtil","isUserRecoverableError","(I)Z")
        | ("com/google/android/gms/common/GoogleApiAvailability","showErrorDialogFragment",
           "(Landroid/app/Activity;II)Z"|
           "(Landroid/app/Activity;IILandroid/content/DialogInterface$OnCancelListener;)Z"|
           "(Landroid/app/Activity;ILandroidx/activity/result/ActivityResultLauncher;Landroid/content/DialogInterface$OnCancelListener;)Z")
        => Bits(0),
        ("com/unity3d/player/PlayAssetDeliveryUnityWrapper","playCoreApiMissing","()Z")=>Bits(1),
        ("com/king/abm/internal/AdsPlatformAbstraction","isClassAvailable","(Ljava/lang/String;)Z")=>{
            if arg(0).ok().and_then(|h|call.string(h).ok()).is_none(){
                return Some(Err("isClassAvailable argument is invalid"))
            }
            Bits(0)
        }
        ("csdk/glucentralservices/util/AndroidPlatform","checkPrivateDirectoryExists","(Ljava/lang/String;Z)Z")=>{
            return Some((||{
                let path=arg(0)?;
                if path==0 {return Ok(Throw("java/lang/NullPointerException","Null directory path"))}
                // Only inspect the actual guest mount, never fabricate existence
                // or create a host path as a side effect of an existence query.
                Ok(Bits(super::file_query::Query::Directory.get(call.files,call.string(path)?)))
            })())
        }
        _=>return None
    };
    Some(Ok(result))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute<M: super::arrays::Memory + ReadGuest>(
    session: &mut Session<'_, M>,
    methods: &Members,
    a_form: bool,
) -> Result<ResultKind> {
    let m = methods
        .get(session.method)
        .ok_or("invalid JNI boolean method ID")?;
    let (Ok(declared), Ok(name), Ok(sig)) = (
        std::str::from_utf8(&m.class_name),
        std::str::from_utf8(&m.key.name),
        std::str::from_utf8(&m.key.signature),
    ) else {
        return Err("invalid JNI boolean metadata");
    };
    if session.thread == 0 || m.key.is_static || m.backend != 0 {
        return Err("invalid JNI boolean method or attachment");
    }
    let signature = method_signature(sig, false).map_err(|_| "invalid JNI boolean descriptor")?;
    if signature.returns != "Z" {
        return Err("JNI boolean method requires Z return descriptor");
    }
    if session.receiver == 0 {
        return reply(Reply::Throw(
            "java/lang/NullPointerException",
            "Null JNI boolean receiver",
        ));
    }
    let actual = type_of(
        session.store,
        session.locals,
        session.thread,
        session.receiver,
        false,
    )
    .ok_or("guest JNI CallBooleanMethodV object is invalid")?;
    let class = canonical(declared);
    if !assignable(actual, &class) {
        return Err("guest JNI CallBooleanMethodV receiver does not match declaring class");
    }
    let actual = canonical(actual);
    let raw = if a_form {
        read_jvalues(session.mem, session.args, &signature)
    } else {
        read_varargs(session.mem, session.args, &signature)
    }
    .map_err(|_| "invalid JNI boolean argument frame")?;
    let post = class == "android/os/Handler"
        && matches!(
            (name, sig),
            ("post", "(Ljava/lang/Runnable;)Z") | ("postDelayed", "(Ljava/lang/Runnable;J)Z")
        );
    for (value, desc) in raw.iter().zip(&signature.parameters) {
        if value.kind != Kind::Object || value.bits == 0 {
            continue;
        }
        let is_ads =
            class == "com/king/abm/internal/AdsPlatformAbstraction" && name == "isClassAvailable";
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
        .ok_or(if is_ads {
            "isClassAvailable argument is invalid"
        } else {
            "invalid JNI boolean reference argument"
        })?;
        // Only the host's actual registered proxy interface establishes
        // Runnable behavior. Do not guess application-defined inheritance.
        if !(assignable(ty, desc) || post && *desc == "Ljava/lang/Runnable;") {
            return Err(if is_ads {
                "isClassAvailable argument is invalid"
            } else {
                "JNI boolean argument class is incompatible or unknown"
            });
        }
    }
    let arg = |i: usize| {
        raw.get(i)
            .map(|v| v.bits)
            .ok_or("missing JNI boolean argument")
    };
    if post {
        let runnable = arg(0)?;
        if runnable == 0 {
            return reply(Reply::Throw(
                "java/lang/NullPointerException",
                "Null Runnable",
            ));
        }
        let delay = if name == "postDelayed" {
            (arg(1)? as i64).max(0) as u64
        } else {
            0
        };
        return Ok(ResultKind::Post { runnable, delay });
    }
    // The mutable resource path owns real Buffer and Scanner state. Its
    // current boolean overloads take zero arguments; do not accidentally
    // feed a raw A array to a routine that reads a va_list.
    if raw.is_empty() {
        let result = session.run(m, 3)?;
        if !matches!(result, Reply::Unmatched) {
            return reply(result);
        }
    }
    let call = Call {
        store: session.store,
        locals: session.locals,
        thread: session.thread,
        files: session.files,
        receiver: session.receiver,
        args: session.args,
    };
    if let Some(result) = offline(&call, &class, name, sig, arg) {
        return reply(result?);
    }
    // Known Object.equals when invoked on plain Object or a String virtual
    // receiver. Avoid pretending to execute arbitrary custom overrides.
    if class == "java/lang/Object" && name == "equals" && sig == "(Ljava/lang/Object;)Z" {
        let other = arg(0)?;
        if actual == "java/lang/Object" {
            let identity = |handle| {
                call.store
                    .handles
                    .resolve(handle, call.locals.owner(handle) == call.thread)
                    .map(|e| e.identity)
            };
            return Ok(bits(
                other != 0 && identity(other) == identity(call.receiver),
            ));
        }
        if actual == "java/lang/String" {
            if other == 0 {
                return Ok(bits(false));
            }
            let value = call.string(call.receiver)?;
            return match call.string(other) {
                Ok(other) => Ok(bits(
                    super::java_string::same(value, other)
                        .ok_or("invalid String equality operand")?,
                )),
                Err(_) => Ok(bits(false)),
            };
        }
    }
    let result = call.run_with_args(m, 3, session.mem, arg)?;
    if matches!(result, Reply::Unmatched)
        && class == "java/util/Iterator"
        && name == "hasNext"
        && sig == "()Z"
    {
        // A real preference snapshot was handled above. Legacy empty
        // iterators have no items; they cannot report available data.
        return Ok(bits(false));
    }
    reply(result)
}
