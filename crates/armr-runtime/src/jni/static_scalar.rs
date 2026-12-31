//! Exact static primitive JNI family. All 24 A/V/direct slots require a
//! current real class token, declaring member, descriptor and typed frame.
//! The native guest has no general managed execution or provider backend.
use super::{
    call_target::{assignable, canonical, type_of},
    dex_types,
    dispatch::{Call, Reply},
    handles::{GLOBAL_CLASS, LOCAL_CLASS},
    members::Members,
};
use armr_jni::abi::{method_signature, read_jvalues, read_varargs, Kind, ReadGuest};
use armr_jni::text::JavaString;
use armr_platform::{Clock, ClockSource, SystemClocks};

type Result<T> = std::result::Result<T, &'static str>;
pub(crate) enum Outcome {
    Reply(Reply),
    Native(Vec<u64>),
}

const UNSUPPORTED: &str = "java/lang/UnsupportedOperationException";
const NULL: Reply = Reply::Throw("java/lang/NullPointerException", "Null static JNI argument");
const NUMBER_FORMAT: Reply =
    Reply::Throw("java/lang/NumberFormatException", "Invalid integral string");

fn primitive_result(value: Reply, descriptor: &str) -> Result<Outcome> {
    Ok(Outcome::Reply(match value {
        Reply::Bits(v) => Reply::Bits(match descriptor {
            "Z" if v <= 1 => v,
            "B" => v as i8 as i32 as u32 as u64,
            "C" => v as u16 as u64,
            "S" => v as i16 as i32 as u32 as u64,
            "I" | "F" => v as u32 as u64,
            "J" | "D" => v,
            _ => return Err("invalid JNI static primitive result"),
        }),
        v @ Reply::Throw(_, _) => v,
        _ => return Err("invalid JNI static primitive result type"),
    }))
}

fn clock(class: &str, name: &str) -> Option<Reply> {
    let (source, nanos) = match (class, name) {
        ("java/lang/System", "nanoTime") => (Clock::Monotonic, true),
        ("java/lang/System", "currentTimeMillis") => (Clock::Realtime, false),
        ("android/os/SystemClock", "uptimeMillis") => (Clock::Monotonic, false),
        ("android/os/SystemClock", "elapsedRealtime") => (Clock::Boottime, false),
        ("android/os/SystemClock", "elapsedRealtimeNanos") => (Clock::Boottime, true),
        ("android/os/SystemClock", "currentThreadTimeMillis") => (Clock::ThreadCpu, false),
        _ => return None,
    };
    // Actual OS-backed clock of the host thread executing this guest.
    // Do not substitute monotonic wall time for thread CPU accounting.
    let Ok(stamp) = SystemClocks.now(source) else {
        return Some(Reply::Throw(UNSUPPORTED, "Native clock unavailable"));
    };
    let ns = i128::from(stamp.seconds) * 1_000_000_000 + i128::from(stamp.nanoseconds);
    Some(
        match i64::try_from(if nanos { ns } else { ns.div_euclid(1_000_000) }) {
            Ok(value) => Reply::Bits(value as u64),
            Err(_) => Reply::Throw(UNSUPPORTED, "Native clock outside jlong range"),
        },
    )
}

fn java_text(call: &Call<'_>, h: u64) -> Result<JavaString> {
    JavaString::from_storage(call.string(h)?).map_err(|_| "Invalid Java string storage")
}
fn parse_integral(call: &Call<'_>, class: &str, sig: &str, values: &[u64]) -> Result<Reply> {
    let h = *values.first().ok_or("Missing static parse argument")?;
    if h == 0 {
        return Ok(NUMBER_FORMAT);
    } // Java parse* null is not NPE.
    let text = java_text(call, h)?;
    // Java Character.digit has broader Unicode behavior than Rust's ASCII
    // parser. Explicitly refuse unsupported Unicode digits instead of
    // returning the wrong parse result or claiming all java.lang support.
    if text.units().iter().any(|&u| u > 0x7f) {
        return Ok(Reply::Throw(
            UNSUPPORTED,
            "Non-ASCII Java integral parse unavailable",
        ));
    }
    let bytes: Vec<u8> = text.units().iter().map(|&u| u as u8).collect();
    let ascii = std::str::from_utf8(&bytes).map_err(|_| "Invalid ASCII argument")?;
    let radix = if sig.contains(";I)") {
        values.get(1).copied().ok_or("Missing radix")? as u32
    } else {
        10
    };
    if !(2..=36).contains(&radix) {
        return Ok(NUMBER_FORMAT);
    }
    let value = match class {
        "java/lang/Byte" => i8::from_str_radix(ascii, radix).ok().map(i64::from),
        "java/lang/Short" => i16::from_str_radix(ascii, radix).ok().map(i64::from),
        "java/lang/Integer" => i32::from_str_radix(ascii, radix).ok().map(i64::from),
        "java/lang/Long" => i64::from_str_radix(ascii, radix).ok(),
        _ => return Err("Unsupported integral parser"),
    };
    Ok(value.map_or(NUMBER_FORMAT, |v| Reply::Bits(v as u64)))
}

// Reused by the static void contract, so class provenance and true A/V
// argument widths cannot diverge between scalar and void calls.
pub(super) fn checked_arguments<'m>(
    call: &Call<'_>,
    methods: &'m Members,
    method: u64,
    mem: &impl ReadGuest,
    a_form: bool,
    expected: &str,
) -> Result<(String, &'m str, &'m str, Vec<u64>)> {
    let member = methods.get(method).ok_or("Invalid JNI static method ID")?;
    let (Ok(declared), Ok(name), Ok(sig)) = (
        std::str::from_utf8(&member.class_name),
        std::str::from_utf8(&member.key.name),
        std::str::from_utf8(&member.key.signature),
    ) else {
        return Err("Invalid JNI static member metadata");
    };
    if call.thread == 0
        || !member.key.is_static
        || member.backend != 0
        || matches!(name, "<init>" | "<clinit>")
    {
        return Err("Invalid JNI static member or attachment");
    }
    let signature = method_signature(sig, true).map_err(|_| "Invalid JNI static signature")?;
    if signature.returns != expected {
        return Err("Wrong JNI static return descriptor");
    }
    let class = canonical(declared);
    let token = call
        .store
        .handles
        .get(GLOBAL_CLASS, call.receiver)
        .or_else(|| {
            (call.locals.owner(call.receiver) == call.thread)
                .then(|| call.store.handles.get(LOCAL_CLASS, call.receiver))
                .flatten()
        })
        .filter(|e| e.backend == 0)
        .ok_or("Invalid JNI static class token")?;
    if token.identity != member.key.class
        || !std::str::from_utf8(&token.payload.name).is_ok_and(|s| canonical(s) == class)
    {
        return Err("JNI static method does not belong to supplied class");
    }
    let raw = if a_form {
        read_jvalues(mem, call.args, &signature)
    } else {
        read_varargs(mem, call.args, &signature)
    }
    .map_err(|_| "Invalid JNI static argument frame")?;
    for (arg, desc) in raw.iter().zip(&signature.parameters) {
        if arg.kind == Kind::Boolean && arg.bits > 1 {
            return Err(match class.as_str() {
                "com/king/core/GameLib" => "orientation argument is not boolean",
                "com/king/firebaseanalytics/FirebaseAnalyticsManager" => {
                    if name == "init" {
                        "Firebase Analytics initialization argument is not boolean"
                    } else {
                        "Firebase Analytics collection argument is not boolean"
                    }
                }
                _ => "Invalid jboolean argument",
            });
        }
        if arg.kind == Kind::Object
            && arg.bits != 0
            && !type_of(call.store, call.locals, call.thread, arg.bits, false)
                .or_else(|| type_of(call.store, call.locals, call.thread, arg.bits, true))
                .is_some_and(|ty| {
                    assignable(ty, desc)
                        || dex_types::assignability(call.store, call.files, ty, desc) == Some(true)
                })
        {
            return Err(match class.as_str() {
                "com/king/usdk/popupwebview/internal/PopupFactory" => {
                    "PopupFactory activity is invalid"
                }
                "com/king/usdk/kdid/AnalyticsReceiver" => "AnalyticsReceiver activity is invalid",
                "com/king/usdk/privacyagecompliance/UsdkAgeSignals" => {
                    "Age Signals context is invalid"
                }
                "com/king/firebaseanalytics/FirebaseAnalyticsManager" => {
                    "Firebase Analytics activity is invalid"
                }
                "com/king/usdk/adinfo/ReferrerProvider" => "referrer activity is invalid",
                "com/king/lifecycletracking/WebViewHelper" => {
                    "WebView user-agent activity is invalid"
                }
                _ => "JNI static argument class or provenance is invalid",
            });
        }
    }
    let vals: Vec<u64> = raw.iter().map(|v| v.bits).collect();
    Ok((class, name, sig, vals))
}

pub(crate) fn execute(
    call: &Call<'_>,
    methods: &Members,
    method: u64,
    mem: &impl ReadGuest,
    a_form: bool,
    result_type: u32,
) -> Result<Outcome> {
    let expected = ["Z", "B", "C", "S", "I", "J", "F", "D"]
        .get(result_type as usize)
        .copied()
        .ok_or("Invalid JNI static result kind")?;
    let (class, name, sig, vals) = checked_arguments(call, methods, method, mem, a_form, expected)?;
    let arg = |i: usize| vals.get(i).copied().ok_or("Missing JNI static argument");
    if sig == "()J" {
        if let Some(v) = clock(&class, name) {
            return primitive_result(v, expected);
        }
    }
    if matches!(expected, "F" | "D") {
        if let Some(v) = super::static_float::evaluate(&class, name, sig, &vals) {
            return primitive_result(Reply::Bits(v), expected);
        }
    }
    use Reply::{Bits, Throw};
    let result = match (class.as_str(), name, sig) {
        ("android/media/AudioTrack", "getMinBufferSize", "(III)I") => Bits(
            super::audio_track::minimum(arg(0)? as i32, arg(1)? as i32, arg(2)? as i32),
        ),
        ("java/lang/Boolean", "parseBoolean", "(Ljava/lang/String;)Z") => {
            let h = arg(0)?;
            let yes = h != 0
                && java_text(call, h)?.units().len() == 4
                && java_text(call, h)?
                    .units()
                    .iter()
                    .zip(b"true")
                    .all(|(&u, &c)| u == u16::from(c) || u == u16::from(c.to_ascii_uppercase()));
            Bits(u64::from(yes))
        }
        ("java/lang/Boolean", "logicalAnd" | "logicalOr" | "logicalXor", "(ZZ)Z") => {
            let (a, b) = (arg(0)?, arg(1)?);
            Bits(match name {
                "logicalAnd" => a & b,
                "logicalOr" => a | b,
                _ => a ^ b,
            })
        }
        ("java/lang/Byte", "parseByte", "(Ljava/lang/String;)B" | "(Ljava/lang/String;I)B")
        | ("java/lang/Short", "parseShort", "(Ljava/lang/String;)S" | "(Ljava/lang/String;I)S")
        | ("java/lang/Integer", "parseInt", "(Ljava/lang/String;)I" | "(Ljava/lang/String;I)I")
        | ("java/lang/Long", "parseLong", "(Ljava/lang/String;)J" | "(Ljava/lang/String;I)J") => {
            parse_integral(call, &class, sig, &vals)?
        }
        ("java/lang/Character", "reverseBytes", "(C)C")
        | ("java/lang/Short", "reverseBytes", "(S)S") => {
            Bits(u64::from((arg(0)? as u16).swap_bytes()))
        }
        ("java/lang/Integer", "bitCount", "(I)I") => Bits(u64::from((arg(0)? as u32).count_ones())),
        ("java/lang/Long", "bitCount", "(J)I") => Bits(u64::from(arg(0)?.count_ones())),
        ("java/lang/Integer", "compare", "(II)I") => {
            Bits(((arg(0)? as i32).cmp(&(arg(1)? as i32)) as i32) as u64)
        }
        ("java/lang/Long", "compare", "(JJ)I") => {
            Bits(((arg(0)? as i64).cmp(&(arg(1)? as i64)) as i32) as u64)
        }
        ("java/lang/Math" | "java/lang/StrictMath", "abs", "(I)I") => {
            Bits((arg(0)? as i32).wrapping_abs() as u64)
        }
        ("java/lang/Math" | "java/lang/StrictMath", "abs", "(J)J") => {
            Bits((arg(0)? as i64).wrapping_abs() as u64)
        }
        ("java/lang/Math" | "java/lang/StrictMath", "min" | "max", "(II)I") => {
            let (a, b) = (arg(0)? as i32, arg(1)? as i32);
            Bits(if name == "min" { a.min(b) } else { a.max(b) } as u64)
        }
        ("java/lang/Math" | "java/lang/StrictMath", "min" | "max", "(JJ)J") => {
            let (a, b) = (arg(0)? as i64, arg(1)? as i64);
            Bits(if name == "min" { a.min(b) } else { a.max(b) } as u64)
        }
        ("java/lang/Float", "floatToRawIntBits" | "floatToIntBits", "(F)I") => {
            let a = arg(0)? as u32;
            Bits(u64::from(
                if name == "floatToIntBits" && f32::from_bits(a).is_nan() {
                    0x7fc00000
                } else {
                    a
                },
            ))
        }
        ("java/lang/Double", "doubleToRawLongBits" | "doubleToLongBits", "(D)J") => {
            let a = arg(0)?;
            Bits(
                if name == "doubleToLongBits" && f64::from_bits(a).is_nan() {
                    0x7ff8000000000000
                } else {
                    a
                },
            )
        }
        ("java/lang/Float", "isNaN" | "isInfinite", "(F)Z") => {
            let n = f32::from_bits(arg(0)? as u32);
            Bits(u64::from(if name == "isNaN" {
                n.is_nan()
            } else {
                n.is_infinite()
            }))
        }
        ("java/lang/Double", "isNaN" | "isInfinite", "(D)Z") => {
            let n = f64::from_bits(arg(0)?);
            Bits(u64::from(if name == "isNaN" {
                n.is_nan()
            } else {
                n.is_infinite()
            }))
        }
        // Exact, explicitly unavailable external provider calls. No flat
        // policy or arbitrary class suffix may grant service/identity state.
        (
            "com/google/android/gms/common/GooglePlayServicesUtil"
            | "com/google/android/gms/common/GooglePlayServicesUtilLight",
            "isGooglePlayServicesAvailable",
            "(Landroid/content/Context;)I" | "(Landroid/content/Context;I)I",
        ) => {
            if arg(0)? == 0 {
                NULL
            } else {
                Bits(1)
            } // SERVICE_MISSING
        }
        (
            "com/google/android/gms/common/GooglePlayServicesUtil"
            | "com/google/android/gms/common/GooglePlayServicesUtilLight",
            "isUserRecoverableError",
            "(I)Z",
        ) => Bits(0),
        (
            "com/king/usdk/popupwebview/internal/PopupFactory",
            "isSupportedByOs",
            "(Landroid/app/Activity;)Z",
        ) => {
            if arg(0)? == 0 {
                NULL
            } else {
                Bits(0)
            }
        }
        (
            "com/ea/game/pvzfree_row/NetworkMonitorBridge",
            "initialize" | "isOnline" | "isConnected" | "isNetworkAvailable",
            "()Z" | "(Landroid/content/Context;)Z",
        )
        | ("com/king/core/Device", "isTablet", "()Z")
        | ("com/king/device/DeviceImpl", "isInternetReachableCached", "()Z")
        | ("com/king/network/Network", "isInternetReachable", "()Z")
        | ("com/king/core/GameLib", "isInMultiWindowMode", "()Z")
        | ("com/king/usdk/identitygpgs/GooglePlayServices", "isAvailable", "()Z")
        | ("com/king/usdk/adinfo/AdvertisingId", "isAdvertisingInfoReceived", "()Z")
        | ("com/popcap/SexyAppFramework/SexyAppFrameworkActivity", "getHasCrashReport", "()Z") => {
            Bits(0)
        }
        ("com/ea/EAMIO/StorageDirectory", "GetPrimaryExternalStorageState", "()I") => {
            if call
                .files
                .is_some_and(|f| f.java_external_storage_state() == "mounted")
            {
                Bits(1)
            } else {
                Throw(UNSUPPORTED, "Writable guest storage unavailable")
            }
        }
        (
            "com/ea/game/pvzfree_row/PvZActivity",
            "getSafeInsetLeft" | "getSafeInsetTop" | "getSafeInsetRight" | "getSafeInsetBottom",
            "()I",
        ) => Bits(0),
        (
            "com/king/usdk/adinfo/AppInstallTimeProvider",
            "getInstallTimeMsts" | "getUpdateTimeMsts",
            "(Landroid/app/Activity;)J",
        ) => {
            if arg(0)? == 0 {
                NULL
            } else {
                Throw(
                    UNSUPPORTED,
                    "Android package install/update timestamp unavailable",
                )
            }
        }
        ("android/os/Debug", "getPss" | "getNativeHeapSize", "()J") => {
            Throw(UNSUPPORTED, "Android memory accounting unavailable")
        }
        ("com/king/device/DeviceImpl", "getNetworkTypeCached", "()I") => {
            Throw(UNSUPPORTED, "Android connectivity category unavailable")
        }
        _ => return Ok(Outcome::Native(vals)), // exact registered local script only, validated host boundary.
    };
    primitive_result(result, expected)
}
