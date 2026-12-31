//! Native static object JNI A/V/direct contract. Rust owns class-token and
//! attached-reference provenance, signature decoding and real local state.
//! Only proven callback types cross the explicit native factory boundary.
use super::{
    call_target::{assignable, canonical, type_of},
    dispatch::{Call, Reply},
    handles::{Entry, GLOBAL_CLASS, LOCAL_CLASS, LOCAL_OBJECT},
    locals::Locals,
    members::{Member, Members},
    payload::{Payload, Store},
    reference,
    stateful::Session,
};
use crate::files::Files;
use armr_jni::abi::{method_signature, read_jvalues, read_varargs, Kind, ReadGuest};
use armr_jni::text::JavaString;

type Result<T> = std::result::Result<T, &'static str>;
pub(crate) enum Outcome {
    Reply(Reply),
    Native(Vec<u64>),
}
const UNSUPPORTED: &str = "java/lang/UnsupportedOperationException";
const OOM: Reply = Reply::Throw(
    "java/lang/OutOfMemoryError",
    "Static JNI object allocation failed",
);
const NULL: Reply = Reply::Throw(
    "java/lang/NullPointerException",
    "Null JNI static object argument",
);

fn class_entry<'a>(
    store: &'a Store,
    locals: &Locals,
    thread: u64,
    h: u64,
) -> Option<&'a Entry<Payload>> {
    store
        .handles
        .get(GLOBAL_CLASS, h)
        .or_else(|| {
            (locals.owner(h) == thread)
                .then(|| store.handles.get(LOCAL_CLASS, h))
                .flatten()
        })
        .filter(|entry| entry.backend == 0)
}
fn ref_type<'a>(store: &'a Store, locals: &Locals, thread: u64, h: u64) -> Option<&'a str> {
    type_of(store, locals, thread, h, false).or_else(|| type_of(store, locals, thread, h, true))
}
fn proven(store: &Store, files: Option<&Files>, source: &str, target: &str) -> bool {
    assignable(source, target)
        || super::dex_types::assignability(store, files, source, target) == Some(true)
}
pub(crate) fn valid_return(
    store: &Store,
    locals: &Locals,
    files: Option<&Files>,
    thread: u64,
    member: &Member,
    value: u64,
) -> bool {
    let Ok(sig) = std::str::from_utf8(&member.key.signature) else {
        return false;
    };
    let Ok(sig) = method_signature(sig, true) else {
        return false;
    };
    if thread == 0
        || !member.key.is_static
        || member.backend != 0
        || !(sig.returns.starts_with('L') || sig.returns.starts_with('['))
    {
        return false;
    }
    value == 0
        || ref_type(store, locals, thread, value)
            .is_some_and(|ty| proven(store, files, ty, sig.returns))
}
fn checked<M: super::arrays::Memory>(
    session: &Session<'_, M>,
    member: &Member,
    value: Reply,
    expected: &str,
) -> Result<Outcome> {
    let valid = match &value {
        Reply::Bits(h) | Reply::LocalAlias(h) => valid_return(
            session.store,
            session.locals,
            session.files,
            session.thread,
            member,
            *h,
        ),
        Reply::String(_) => proven(session.store, session.files, "java/lang/String", expected),
        Reply::Object(ty, _) | Reply::PreferenceObject(ty, _, _) => {
            proven(session.store, session.files, ty, expected)
        }
        Reply::IntArray(_) => proven(session.store, session.files, "[I", expected),
        Reply::ExtrasSnapshot(_) => {
            proven(session.store, session.files, "android/os/Bundle", expected)
        }
        Reply::Throw(_, _) => true,
        Reply::Unmatched => false,
    };
    if valid {
        Ok(Outcome::Reply(value))
    } else {
        Err("JNI static object result type or provenance is invalid")
    }
}

// Each returned reference is local and separately deletable. The first
// local allocation's identity stays pinned by the compatibility ref teardown
// until VM shutdown, even when all aliases are deleted.
pub(super) fn local_for_identity<M: super::arrays::Memory>(
    session: &mut Session<'_, M>,
    existing: Option<u64>,
    ty: &str,
    value: &[u8],
) -> Option<(u64, u64)> {
    if !session.locals.ensure(session.thread, 1) {
        return None;
    }
    let h = reference::allocate(session.heap, 1, ty, value)?;
    let identity = existing.unwrap_or(h);
    let entry = Entry {
        identity,
        backend: 0,
        payload: Payload {
            method: session.method,
            name: ty.as_bytes().into(),
        },
    };
    if session.store.put(LOCAL_OBJECT, h, entry, value).is_none() {
        let _ = session.heap.write().release(h, false);
        return None;
    }
    session.locals.track(session.thread, h);
    Some((h, identity))
}
fn singleton<M: super::arrays::Memory>(
    session: &mut Session<'_, M>,
    key: &'static str,
    ty: &str,
    value: &[u8],
) -> Reply {
    if session.store.static_objects.try_reserve(1).is_err() {
        return OOM;
    }
    let existing = session.store.static_objects.get(key).copied();
    match local_for_identity(session, existing, ty, value) {
        Some((handle, id)) => {
            session.store.static_objects.insert(key, id);
            Reply::Bits(handle)
        }
        None => OOM,
    }
}
fn current_thread<M: super::arrays::Memory>(session: &mut Session<'_, M>) -> Reply {
    if session.store.current_threads.try_reserve(1).is_err() {
        return OOM;
    }
    let existing = session.store.current_threads.get(&session.thread).copied();
    match local_for_identity(session, existing, "Ljava/lang/Thread;", &[]) {
        Some((h, id)) => {
            session.store.current_threads.insert(session.thread, id);
            Reply::Bits(h)
        }
        None => OOM,
    }
}
fn empty_array<M: super::arrays::Memory>(session: &mut Session<'_, M>) -> Reply {
    let ty = "[Ljava/lang/String;";
    let Some((h, _)) = local_for_identity(session, None, ty, &[]) else {
        return OOM;
    };
    if session.arrays.objects.create(h, ty, 0, None) {
        return Reply::Bits(h);
    }
    session.store.handles.remove(LOCAL_OBJECT, h, false);
    session.locals.forget(h);
    session.store.reclaim(h);
    let _ = session.heap.write().release(h, false);
    OOM
}
// Only interfaces with actual native callback routes implemented here.
// A DEX declaration alone is not proof that a proxy can execute its methods.
fn supported_proxy_interface(ty: &str) -> bool {
    matches!(
        canonical(ty).as_str(),
        "java/lang/Runnable"
            | "android/os/Handler$Callback"
            | "android/view/Choreographer$FrameCallback"
            | "android/hardware/display/DisplayManager$DisplayListener"
            | "com/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener"
            | "com/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener"
    )
}

pub(crate) fn execute<M: super::arrays::Memory + ReadGuest>(
    session: &mut Session<'_, M>,
    methods: &Members,
    a_form: bool,
) -> Result<Outcome> {
    let method = methods
        .get(session.method)
        .ok_or("invalid JNI static object method ID")?;
    let (Ok(declared), Ok(name), Ok(sig)) = (
        std::str::from_utf8(&method.class_name),
        std::str::from_utf8(&method.key.name),
        std::str::from_utf8(&method.key.signature),
    ) else {
        return Err("invalid JNI static object metadata");
    };
    if session.thread == 0
        || !method.key.is_static
        || method.backend != 0
        || matches!(name, "<init>" | "<clinit>")
    {
        return Err("invalid JNI static object method or attachment");
    }
    let signature =
        method_signature(sig, true).map_err(|_| "invalid JNI static object signature")?;
    if !(signature.returns.starts_with('L') || signature.returns.starts_with('[')) {
        return Err("JNI static object call requires reference return descriptor");
    }
    let class = canonical(declared);
    let token = class_entry(
        session.store,
        session.locals,
        session.thread,
        session.receiver,
    )
    .ok_or("invalid JNI static object class token")?;
    // Same single-loader class identity, even through a fresh local/global
    // token. A different declaring class or an ordinary Object is not valid.
    if token.identity != method.key.class
        || !std::str::from_utf8(&token.payload.name).is_ok_and(|t| canonical(t) == class)
    {
        return Err("JNI static object method does not belong to the supplied class");
    }
    let raw = if a_form {
        read_jvalues(session.mem, session.args, &signature)
    } else {
        read_varargs(session.mem, session.args, &signature)
    }
    .map_err(|_| "invalid JNI static object argument frame")?;
    for (v, desc) in raw.iter().zip(&signature.parameters) {
        if v.kind == Kind::Object
            && v.bits != 0
            && !ref_type(session.store, session.locals, session.thread, v.bits)
                .is_some_and(|ty| proven(session.store, session.files, ty, desc))
        {
            return Err(match (class.as_str(), name) {
                ("com/king/usdk/popupwebview/internal/PopupFactory", "initFactory") => {
                    "PopupFactory activity is invalid"
                }
                ("com/king/abm/internal/DefaultFileSystem", "getDefaultAppDirectory") => {
                    "default app directory activity is invalid"
                }
                ("com/king/core/AndroidCallstackUtils", "getPackageVersionName") => {
                    "package version context is invalid"
                }
                _ => "JNI static object argument class or provenance is invalid",
            });
        }
    }
    let arg = |i: usize| {
        raw.get(i)
            .map(|v| v.bits)
            .ok_or("missing JNI static object argument")
    };
    let normalized = (declared != class).then(|| Member {
        key: method.key.clone(),
        class_name: class.as_bytes().into(),
        backend: method.backend,
    });
    let method = normalized.as_ref().unwrap_or(method);
    let call = Call {
        store: session.store,
        locals: session.locals,
        thread: session.thread,
        files: session.files,
        receiver: session.receiver,
        args: session.args,
    };
    let result = call.run_with_args(method, 4, session.mem, arg)?;
    if !matches!(result, Reply::Unmatched) {
        return checked(session, method, result, signature.returns);
    }

    let native = || Outcome::Native(raw.iter().map(|v| v.bits).collect());
    let value=match(class.as_str(),name,sig){
        ("java/lang/Thread","currentThread","()Ljava/lang/Thread;")=>current_thread(session),
        ("android/view/MotionEvent","obtain","(Landroid/view/MotionEvent;)Landroid/view/MotionEvent;")=>{
            let source=arg(0)?;
            if source==0 {NULL} else {
                let source=call.object(source)?;
                let event=*session.store.events.get(&source.identity).ok_or("missing MotionEvent source payload")?;
                if let Some((h,id))=local_for_identity(session,None,"Landroid/view/MotionEvent;",&[]){
                    session.store.events.insert(id,event);Reply::Bits(h)
                } else {OOM}
            }
        }
        ("android/os/Environment","getExternalStorageState","()Ljava/lang/String;")=>{
            Reply::String(session.files.map_or("unmounted",Files::java_external_storage_state).as_bytes().to_vec())
        }
        ("com/king/abm/internal/DefaultFileSystem","getDefaultAppDirectory","(Landroid/app/Activity;)Ljava/lang/String;")=>{
            if arg(0)?==0 {NULL} else if session.files.and_then(|f|f.mounted_metadata("/data")).is_some_and(|m|m.is_dir()){
                Reply::String(b"/data".to_vec())
            } else {Reply::Throw(UNSUPPORTED,"Guest data mount unavailable")}
        }
        ("com/king/core/AndroidCallstackUtils","getPackageVersionName","(Landroid/content/Context;)Ljava/lang/String;")=>{
            if arg(0)?==0 {NULL} else {
                match super::package_info::load(session.store,session.files){
                    Ok(info)=>match info.version_name.as_deref(){
                        Some(name)=>Reply::String(JavaString::from_units(&name.encode_utf16().collect::<Vec<_>>())
                            .map_err(|_|"package version string too large")?.modified_utf8()),
                        None if info.version_name_resource.is_some()=>Reply::Throw(UNSUPPORTED,"Manifest version resource is unresolved"),
                        None=>Reply::Bits(0),
                    },
                    Err(e)=>Reply::Throw(UNSUPPORTED,e),
                }
            }
        }
        // There is no managed Java callstack runtime to enumerate.
        ("com/king/core/AndroidCallstackUtils","getThreadsCallstacks","()[Ljava/lang/String;")=>empty_array(session),
        ("com/king/usdk/braze/BrazeAndroidModule$ForcedIGPOrientation","valueOf","(Ljava/lang/String;)Lcom/king/usdk/braze/BrazeAndroidModule$ForcedIGPOrientation;")=>{
            let h=arg(0)?;
            if h==0 {NULL} else {
                let symbol=JavaString::from_storage(call.string(h)?).map_err(|_|"invalid orientation string")?;
                let key=match String::from_utf16(symbol.units()).ok().as_deref(){
                    Some("NONE")=>Some("NONE"),Some("PORTRAIT")=>Some("PORTRAIT"),Some("LANDSCAPE")=>Some("LANDSCAPE"),_=>None,
                };
                if let Some(k)=key {
                    singleton(session,k,"Lcom/king/usdk/braze/BrazeAndroidModule$ForcedIGPOrientation;",k.as_bytes())
                } else {Reply::Throw("java/lang/IllegalArgumentException","Unknown orientation value")}
            }
        }
        // These two local facades have explicit absent-service methods, not
        // a live SDK, consent choice, credential, or successful Play lookup.
        ("com/google/android/gms/common/GoogleApiAvailability","getInstance","()Lcom/google/android/gms/common/GoogleApiAvailability;")=>
            singleton(session,"offline-gms","Lcom/google/android/gms/common/GoogleApiAvailability;",&[]),
        ("com/google/android/gms/common/GoogleApiAvailabilityLight","getInstance","()Lcom/google/android/gms/common/GoogleApiAvailabilityLight;")=>
            singleton(session,"offline-gms-light","Lcom/google/android/gms/common/GoogleApiAvailabilityLight;",&[]),
        ("com/google/android/ump/UserMessagingPlatform","getConsentInformation","(Landroid/content/Context;)Lcom/google/android/ump/ConsentInformation;")=>{
            if arg(0)?==0 {NULL} else {singleton(session,"offline-consent","Lcom/google/android/ump/ConsentInformation;",&[])}
        }
        ("com/google/android/gms/ads/identifier/AdvertisingIdClient","getAdvertisingIdInfo","(Landroid/content/Context;)Lcom/google/android/gms/ads/identifier/AdvertisingIdClient$Info;")=>{
            if arg(0)?==0 {NULL} else {Reply::Throw("java/io/IOException","Advertising ID provider is unavailable")}
        }
        ("com/king/usdk/popupwebview/internal/PopupFactory","initFactory","(Landroid/app/Activity;)Lcom/king/usdk/popupwebview/internal/PopupFactory;")=>{
            if arg(0)?==0 {NULL} else {Reply::Throw(UNSUPPORTED,"WebView popup provider unavailable")}
        }
        ("bitter/jnibridge/JNIBridge","newInterfaceProxy","(J[Ljava/lang/Class;)Ljava/lang/Object;")=>{
            let (handle,interfaces)=(arg(0)?,arg(1)?);
            if interfaces==0 {NULL} else {
                let id=call.object(interfaces)?.identity;
                let count=session.arrays.objects.length(id,Some("[Ljava/lang/Class;")).ok_or("invalid proxy interface array")?;
                let valid=handle!=0 && (1..=64).contains(&count) && (0..count).all(|i|
                    session.arrays.objects.get(id,i).flatten().is_some_and(|e|e.class&&supported_proxy_interface(&e.ty)));
                if !valid {Reply::Throw("java/lang/IllegalArgumentException","Unsupported native proxy interface or handle")}
                else{return Ok(native())}
            }
        }
        ("com/unity3d/player/ReflectionHelper","newProxyInstance","(Lcom/unity3d/player/UnityPlayer;JLjava/lang/Class;)Ljava/lang/Object;")=>{
            let (handle,token)=(arg(1)?,arg(2)?);
            if token==0 {NULL} else {
                let valid=handle!=0 && class_entry(session.store,session.locals,session.thread,token)
                    .and_then(|e|std::str::from_utf8(&e.payload.name).ok()).is_some_and(supported_proxy_interface);
                if !valid {Reply::Throw("java/lang/IllegalArgumentException","Unsupported native proxy interface or handle")}
                else{return Ok(native())}
            }
        }
        // Previous placeholders did not implement these external/managed
        // factories. Never mint an arbitrary field/method/identifier or
        // downloader/persistence/delivery object to hide absence.
        ("com/unity3d/player/ReflectionHelper",_,_)|
        ("com/unity3d/player/PlayAssetDeliveryUnityWrapper",_,_)|
        ("com/ea/nimble/bridge/NimbleCppComponentRegistrar",_,_)|
        ("com/ea/nimble/PersistenceService",_,_)|
        ("org/cocos2dx/lib/Cocos2dxDownloader",_,_)=>Reply::Throw(UNSUPPORTED,"Managed reflection or external provider unavailable"),
        _ if !["java/","javax/","android/","androidx/","com/google/"].iter().any(|prefix|class.starts_with(prefix))=>return Ok(native()),
        _=>return Err("unsupported native JNI static object method"),
    };
    checked(session, method, value, signature.returns)
}
