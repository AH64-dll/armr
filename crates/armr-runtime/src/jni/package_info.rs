//! PackageManager's installed-package queries in the native host. The only
//! installed app we can attest to is the mounted base manifest, not a Java
//! class name, a profile version string, or a requested Play package.
use super::{
    context_dir::is_context,
    dispatch::{Call, Reply},
    file_query::Query,
    package_flags::Flags,
    payload::Store,
    reference::normalize,
};
use crate::files::Files;
use armr_jni::text::JavaString;
use armr_package::{parse_binary_manifest, ManifestInfo};
use std::io::Read;

const PM: &str = "android/content/pm/PackageManager";
const PKG: &str = "android/content/pm/PackageInfo";
const APP: &str = "android/content/pm/ApplicationInfo";
const ITEM: &str = "android/content/pm/PackageItemInfo";
const PKG_T: &str = "Landroid/content/pm/PackageInfo;";
const APP_T: &str = "Landroid/content/pm/ApplicationInfo;";
const NAME_NOT_FOUND: &str = "android/content/pm/PackageManager$NameNotFoundException";
const UNAVAILABLE: &str = "java/lang/UnsupportedOperationException";
const LIMIT: u64 = 8 * 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;
pub(crate) type ManifestCache = std::sync::OnceLock<Result<ManifestInfo>>;

pub(super) fn load<'a>(store: &'a Store, files: Option<&Files>) -> Result<&'a ManifestInfo> {
    store
        .manifest
        .get_or_init(|| {
            let mut file = files
                .ok_or("no guest filesystem")?
                .java_asset("/app/AndroidManifest.xml")
                .map_err(|e| {
                    if e == 2 {
                        "no base Android manifest is staged"
                    } else {
                        "staged Android manifest is unreadable"
                    }
                })?;
            let size = file
                .available()
                .map_err(|_| "cannot inspect staged manifest")?;
            if size > LIMIT {
                return Err("staged manifest exceeds limit");
            }
            let mut bytes = Vec::with_capacity(size as usize);
            file.take(LIMIT + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| "cannot read staged manifest")?;
            if bytes.len() as u64 > LIMIT {
                return Err("staged manifest exceeds limit");
            }
            let mut info = parse_binary_manifest(&bytes)
                .map_err(|_| "invalid or unsupported binary manifest")?;
            if Some(info.package.as_str()) != store.package.name() {
                return Err("base manifest does not match the selected package");
            }
            if info.has_resource_metadata() {
                if let Ok(table) = super::resources::load_for_package(store, files, &info.package) {
                    info.resolve_resource_metadata(table);
                }
            }
            Ok(info)
        })
        .as_ref()
        .map_err(|s| *s)
}

// Absent SDK declarations have Android defaults. Explicit unresolved or
// invalid declarations must never masquerade as those defaults.
pub(crate) const ANDROID_API_FUTURE: i32 = 10_000;
pub(crate) fn native_target_sdk(store: &Store, files: Option<&Files>) -> i32 {
    // In code running outside a known app, the NDK explicitly returns FUTURE.
    // Do not cache a failed parse from an as-yet unconfigured VM.
    if store.package.name().is_none() || files.is_none() {
        return ANDROID_API_FUTURE;
    }
    load(store, files)
        .ok()
        .and_then(|info| info.effective_target_sdk())
        .and_then(|sdk| i32::try_from(sdk).ok())
        .filter(|&value| value > 0)
        .unwrap_or(ANDROID_API_FUTURE)
}

pub(super) fn query(
    call: &Call<'_>,
    kind: u32,
    class: &str,
    name: &str,
    sig: &str,
    arg: impl Fn(usize) -> Result<u64>,
) -> Option<Result<Reply>> {
    if let Some(reply) = Flags::method(call, kind, class, name, sig, &arg) {
        return Some(reply);
    }
    let which = match (kind, class, name, sig) {
        (0, PM, "getPackageInfo", "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;" |
            "(Ljava/lang/String;Landroid/content/pm/PackageManager$PackageInfoFlags;)Landroid/content/pm/PackageInfo;") => PKG_T,
        (
            0,
            PM,
            "getApplicationInfo",
            "(Ljava/lang/String;I)Landroid/content/pm/ApplicationInfo;" |
            "(Ljava/lang/String;Landroid/content/pm/PackageManager$ApplicationInfoFlags;)Landroid/content/pm/ApplicationInfo;",
        ) => APP_T,
        (0, c, "getApplicationInfo", "()Landroid/content/pm/ApplicationInfo;") if is_context(c) => {
            APP_T
        }
        (0, c, "getPackageManager", "()Landroid/content/pm/PackageManager;") if is_context(c) => {
            "Landroid/content/pm/PackageManager;"
        }
        (2, PKG, "getLongVersionCode", "()J") => PKG_T,
        _ => return None,
    };
    Some((|| {
        let obj = call.object(call.receiver)?;
        let ty =
            normalize(std::str::from_utf8(&obj.payload.name).map_err(|_| "invalid receiver type")?);
        if class == PM {
            if ty != PM {
                return Err("invalid PackageManager receiver");
            }
            let handle = arg(0)?;
            if handle == 0 {
                return Ok(Reply::Throw(
                    "java/lang/NullPointerException",
                    "packageName",
                ));
            }
            let input_flags = arg(1)?;
            let flags = if sig.starts_with("(Ljava/lang/String;I)") {
                u64::from(input_flags as u32)
            } else {
                if input_flags == 0 {
                    return Ok(Reply::Throw("java/lang/NullPointerException", "flags"));
                }
                let ty = if which == PKG_T {
                    Flags::Package
                } else {
                    Flags::Application
                };
                ty.read(call, input_flags)?
            };
            let requested = call.string(handle)?;
            if Some(requested) != call.store.package.name().map(str::as_bytes) {
                return Ok(Reply::Throw(
                    NAME_NOT_FOUND,
                    "package not installed in this host",
                ));
            }
            if flags != 0 {
                return Ok(Reply::Throw(
                    UNAVAILABLE,
                    "package query flags are not implemented",
                ));
            }
        } else if class == PKG {
            if ty != PKG {
                return Err("invalid PackageInfo receiver");
            }
            if call.store.text(obj.identity).is_empty() {
                return Ok(Reply::Bits(0));
            }
        } else if !is_context(ty) {
            return Err("invalid Context receiver");
        }
        if name == "getPackageManager" {
            return Ok(Reply::Object(which, Vec::new()));
        }
        let info = match load(call.store, call.files) {
            Ok(info) => info,
            Err(e) => return Ok(Reply::Throw(UNAVAILABLE, e)),
        };
        if kind == 2 {
            let code = u64::from(info.version_code.unwrap_or(0));
            return Ok(Reply::Bits(
                (u64::from(info.version_code_major.unwrap_or(0)) << 32) | code,
            ));
        }
        Ok(Reply::Object(which, info.package.as_bytes().to_vec()))
    })())
}

// Native dispatch has already validated field ID, current thread/reference
// ownership and receiver assignability. Empty, constructed objects have
// Java null/zero defaults and never borrow metadata from an installed app.
pub(crate) fn field(
    store: &Store,
    files: Option<&Files>,
    id: u64,
    class: &str,
    name: &str,
    sig: &str,
) -> Result<Reply> {
    let owned_class = matches!(class, APP | PKG | ITEM);
    if !owned_class {
        return Ok(Reply::Unmatched);
    }
    let known = matches!(
        (class, name, sig),
        (PKG | APP | ITEM, "packageName", "Ljava/lang/String;")
            | (PKG, "versionName", "Ljava/lang/String;")
            | (PKG, "versionCode" | "versionCodeMajor", "I")
            | (
                PKG,
                "applicationInfo",
                "Landroid/content/pm/ApplicationInfo;"
            )
            | (APP, "targetSdkVersion" | "minSdkVersion", "I")
            | (APP, "enabled", "Z")
            | (
                APP,
                "dataDir" | "sourceDir" | "publicSourceDir" | "nativeLibraryDir",
                "Ljava/lang/String;"
            )
            | (
                APP,
                "splitSourceDirs" | "splitPublicSourceDirs",
                "[Ljava/lang/String;"
            )
    );
    if !known {
        return Ok(Reply::Throw(
            UNAVAILABLE,
            "unimplemented package metadata field",
        ));
    }
    let tagged = store.text(id);
    if tagged.is_empty() {
        // Java ApplicationInfo initializes enabled=true. Other supported
        // empty record fields are null/zero, not mounted package metadata.
        return Ok(Reply::Bits(u64::from(class == APP && name == "enabled")));
    }
    let m = load(store, files)?;
    if tagged != m.package.as_bytes() {
        return Err("invalid package record provenance");
    }
    let s = |text: &str| -> Result<Reply> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let encoded =
            JavaString::from_units(&units).map_err(|_| "package text exceeds Java string limit")?;
        Ok(Reply::String(encoded.modified_utf8()))
    };
    match (class, name, sig) {
        (PKG | APP | ITEM, "packageName", "Ljava/lang/String;") => s(&m.package),
        (PKG, "versionName", "Ljava/lang/String;")
            if m.version_name_resource.is_some() && m.version_name.is_none() =>
        {
            Ok(Reply::Throw(
                UNAVAILABLE,
                "versionName reference has no invariant supported base resource",
            ))
        }
        (PKG, "versionName", "Ljava/lang/String;") => {
            m.version_name.as_deref().map_or(Ok(Reply::Bits(0)), s)
        }
        (PKG, "versionCode", "I") => Ok(Reply::Bits(m.version_code.unwrap_or(0).into())),
        (PKG, "versionCodeMajor", "I") => Ok(Reply::Bits(m.version_code_major.unwrap_or(0).into())),
        (PKG, "applicationInfo", "Landroid/content/pm/ApplicationInfo;") => {
            Ok(Reply::Object(APP_T, tagged.to_vec()))
        }
        (APP, "enabled", "Z") => Ok(m.application_enabled.map_or(
            Reply::Throw(UNAVAILABLE, "unresolved application enabled metadata"),
            |enabled| Reply::Bits(enabled.into()),
        )),
        (APP, "targetSdkVersion", "I") => Ok(m.effective_target_sdk().map_or(
            Reply::Throw(UNAVAILABLE, "unresolved or invalid targetSdkVersion"),
            |sdk| Reply::Bits(sdk.into()),
        )),
        (APP, "minSdkVersion", "I") => Ok(m.effective_min_sdk().map_or(
            Reply::Throw(UNAVAILABLE, "unresolved or invalid minSdkVersion"),
            |sdk| Reply::Bits(sdk.into()),
        )),
        (APP, "dataDir", "Ljava/lang/String;") => s(&format!("/data/data/{}", m.package)),
        (APP, "nativeLibraryDir", "Ljava/lang/String;")
            if Query::Directory.get(files, b"/app/lib/arm64-v8a") != 0 =>
        {
            s("/app/lib/arm64-v8a")
        }
        // The flat payload does not provide a real APK pathname. Do not
        // substitute the extraction directory for a readable APK file.
        (APP, "sourceDir" | "publicSourceDir" | "nativeLibraryDir", "Ljava/lang/String;")
        | (APP, "splitSourceDirs" | "splitPublicSourceDirs", "[Ljava/lang/String;") => {
            Ok(Reply::Bits(0))
        }
        _ => Ok(Reply::Throw(
            UNAVAILABLE,
            "unimplemented installed-package metadata field",
        )),
    }
}
