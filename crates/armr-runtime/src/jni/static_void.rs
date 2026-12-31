//! Typed static void JNI. Genuine local host requests cross only this
//! narrow validation boundary. External SDKs, broadcasts, credentials and
//! cloud success are never synthesized to advance an app's boot state.
use super::{
    dispatch::{Call, Reply},
    members::Members,
    static_scalar::{checked_arguments, Outcome},
};
use armr_jni::abi::ReadGuest;
type Result<T> = std::result::Result<T, &'static str>;
const UNSUPPORTED: &str = "java/lang/UnsupportedOperationException";
pub(crate) fn execute(
    call: &Call<'_>,
    methods: &Members,
    arrays: &mut super::arrays::Arrays,
    method: u64,
    mem: &impl ReadGuest,
    a_form: bool,
) -> Result<Outcome> {
    let (class, name, sig, values) = checked_arguments(call, methods, method, mem, a_form, "V")?;
    if super::policy::needs_consent_provider(&class, name, sig) {
        return Ok(Outcome::Reply(Reply::Throw(
            UNSUPPORTED,
            "No consent provider is installed",
        )));
    }
    let result = match (class.as_str(), name, sig) {
        ("java/lang/System", "arraycopy", "(Ljava/lang/Object;ILjava/lang/Object;II)V") => {
            use super::arrays::CopyError;
            if values[0] == 0 || values[2] == 0 {
                Reply::Throw("java/lang/NullPointerException", "Null array")
            } else if let (Ok(a), Ok(b)) = (call.object(values[0]), call.object(values[2])) {
                match arrays.system_copy(
                    a.identity,
                    values[1] as i32,
                    b.identity,
                    values[3] as i32,
                    values[4] as i32,
                ) {
                    Ok(()) => Reply::Bits(0),
                    Err(CopyError::Store) => Reply::Throw(
                        "java/lang/ArrayStoreException",
                        "Incompatible component type",
                    ),
                    Err(CopyError::Bounds) => Reply::Throw(
                        "java/lang/ArrayIndexOutOfBoundsException",
                        "Array copy range",
                    ),
                    Err(CopyError::Unmodeled) => {
                        Reply::Throw(UNSUPPORTED, "Unknown application component hierarchy")
                    }
                    Err(CopyError::Allocation) => Reply::Throw(
                        "java/lang/OutOfMemoryError",
                        "Cannot snapshot array references",
                    ),
                }
            } else {
                Reply::Throw("java/lang/ArrayStoreException", "Not an array object")
            }
        }
        // Verify actual non-null references for exact host-owned operations.
        ("com/ea/EAThread/EAThread", "setCurrentThreadName", "(Ljava/lang/String;)V")
        | ("com/king/core/UncaughtExceptionWriter", "setBuildId", "(Ljava/lang/String;)V")
        | (
            "com/king/usdk/adinfo/AdvertisingId",
            "requestAdvertisingInfo" | "requestAppSetId",
            "(Landroid/app/Activity;)V",
        )
        | (
            "com/king/usdk/kdid/AnalyticsReceiver",
            "getValue",
            "(Ljava/lang/String;Landroid/app/Activity;)V",
        )
        | (
            "com/king/usdk/privacyagecompliance/UsdkAgeSignals",
            "request",
            "(Landroid/content/Context;JJJ)V",
        )
        | (
            "com/king/firebaseanalytics/FirebaseAnalyticsManager",
            "init",
            "(Landroid/app/Activity;JJZ)V",
        )
        | ("com/king/usdk/adinfo/ReferrerProvider", "startFetch", "(Landroid/app/Activity;J)V")
        | (
            "com/king/lifecycletracking/WebViewHelper",
            "getUserAgent",
            "(Landroid/app/Activity;J)V",
        )
        | ("com/popcap/pcsp/NetworkerJNI", "HttpGet", "(Ljava/lang/String;J)V") => {
            if values.first().copied().unwrap_or(0) == 0
                || (class == "com/king/usdk/kdid/AnalyticsReceiver" && values.get(1) == Some(&0))
            {
                return Ok(Outcome::Reply(Reply::Throw(
                    "java/lang/NullPointerException",
                    "Null native static argument",
                )));
            }
            return Ok(Outcome::Native(values));
        }
        ("com/king/core/UncaughtExceptionWriter", "enable", "()V") => {
            Reply::Throw(UNSUPPORTED, "Managed crash writer unavailable")
        }
        // No fabricated MAX/AdQuality initialized events or zero Adjust
        // identity; no empty fake cloud success, registered broadcast or
        // completed download. The exact native app can handle absence.
        (
            "com/applovin/mediation/unity/MaxUnityPlugin",
            "setBackgroundCallback" | "initializeSdk",
            _,
        )
        | (
            "com/ironsource/adqualitysdk/sdk/unity/IronSourceAdQuality",
            "setUnityISAdQualityInitListener" | "initialize",
            _,
        )
        | ("com/adjust/sdk/Adjust", "getAdid", _)
        | ("com/zeptolab/ctr/CtrAndroidCloudReader", "startReading", "(Ljava/lang/String;)V")
        | ("com/ea/nimble/Utility", "sendBroadcastSerializable" | "registerReceiver", _)
        | ("org/cocos2dx/lib/Cocos2dxDownloader", "createTask", _)
        | ("com/ea/game/pvzfree_row/AppShortcutUtil", "CreateShortcut" | "ApplyShortcuts", _)
        | ("com/ea/game/pvzfree_row/CrashlyticsBridge", _, _)
        | ("com/ea/EAAudioCore/AndroidEAAudioCore", "Startup", "()V")
        | (
            "com/ea/nimble/bridge/NimbleCppComponentRegistrar",
            "register",
            "(Ljava/lang/String;)V",
        ) => Reply::Throw(
            UNSUPPORTED,
            "Android managed or external provider unavailable",
        ),
        // Host glue owns thread priority/name and bounded local request
        // queues. Unknowns may be explicit trusted local scripts only.
        _ => return Ok(Outcome::Native(values)),
    };
    Ok(Outcome::Reply(result))
}
