//! Package-local compiled scalar resources. Contexts expose the staged app's own
//! resource table only; no global Android/framework/Google resource service.
use super::{
    context_dir::is_context,
    dispatch::{Call, Reply},
    payload::Store,
    reference::normalize,
};
use crate::files::Files;
use armr_jni::text::JavaString;
use armr_package::{parse_package_resources, PackageResources, ResourceLocale, MAX_RESOURCE_TABLE};
use std::io::Read;

const RESOURCES: &str = "android/content/res/Resources";
const RESOURCES_T: &str = "Landroid/content/res/Resources;";
const NOT_FOUND: &str = "android/content/res/Resources$NotFoundException";
const UNSUPPORTED: &str = "java/lang/UnsupportedOperationException";
type Result<T> = std::result::Result<T, &'static str>;
pub(crate) type ResourceCache = std::sync::OnceLock<Result<PackageResources>>;
/// Frozen explicit launcher option, not host LANG, location, or device state.
/// Java resources and native AConfiguration use the very same selected value.
pub(crate) fn launch_locale() -> Result<Option<ResourceLocale>> {
    static LOCALE: std::sync::OnceLock<Result<Option<ResourceLocale>>> = std::sync::OnceLock::new();
    *LOCALE.get_or_init(|| match std::env::var("ARMR_RESOURCE_LOCALE") {
        Ok(value) => ResourceLocale::parse(&value)
            .map(Some)
            .ok_or("ARMR_RESOURCE_LOCALE must be a two-letter language or ll-RR"),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(_) => Err("ARMR_RESOURCE_LOCALE is invalid"),
    })
}

fn load<'a>(store: &'a Store, files: Option<&Files>) -> Result<&'a PackageResources> {
    // Do not cache an unconfigured VM's failure. The manifest binds the
    // package identity to the staged base before consulting its string table.
    if files.is_none() || store.package.name().is_none() {
        return Err("no configured guest resource context");
    }
    let manifest = super::package_info::load(store, files)?;
    load_for_package(store, files, &manifest.package)
}

/// The caller has parsed and matched the staged manifest. This entry does not
/// recursively read the manifest cache while metadata is being resolved.
pub(super) fn load_for_package<'a>(
    store: &'a Store,
    files: Option<&Files>,
    package: &str,
) -> Result<&'a PackageResources> {
    if files.is_none() || store.package.name() != Some(package) {
        return Err("no matching guest resource context");
    }
    store
        .resources
        .get_or_init(|| {
            let mut file = files
                .ok_or("no guest filesystem")?
                .java_asset("/app/resources.arsc")
                .map_err(|_| "no readable base package resource table")?;
            let size = file
                .available()
                .map_err(|_| "cannot inspect resource table")?;
            if size > MAX_RESOURCE_TABLE as u64 {
                return Err("resource table exceeds limit");
            }
            let mut bytes = Vec::with_capacity(size as usize);
            file.take(MAX_RESOURCE_TABLE as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| "cannot read resource table")?;
            parse_package_resources(&bytes, package)
                .map_err(|_| "invalid or unsupported base package resource table")
        })
        .as_ref()
        .map_err(|s| *s)
}

pub(super) fn query(
    call: &Call<'_>,
    kind: u32,
    class: &str,
    name: &str,
    sig: &str,
    arg: impl Fn(usize) -> Result<u64>,
) -> Option<Result<Reply>> {
    if !(class == RESOURCES || is_context(class)) {
        return None;
    }
    let context = is_context(class);
    let resources_object = kind == 0
        && context
        && name == "getResources"
        && sig == "()Landroid/content/res/Resources;";
    let metrics = class == RESOURCES
        && kind == 0
        && name == "getDisplayMetrics"
        && sig == "()Landroid/util/DisplayMetrics;";
    let text = kind == 0 && name == "getText" && sig == "(I)Ljava/lang/CharSequence;";
    let string = kind == 0 && name == "getString" && sig == "(I)Ljava/lang/String;";
    let integer = kind == 1 && class == RESOURCES && name == "getInteger" && sig == "(I)I";
    let boolean = kind == 3 && class == RESOURCES && name == "getBoolean" && sig == "(I)Z";
    // Only the current read-only Activity orientation is modeled; resource overrides are distinct.
    let configuration = (kind == 0
        && class == RESOURCES
        && name == "getConfiguration"
        && sig == "()Landroid/content/res/Configuration;")
        || (kind == 0
            && context
            && name == "createConfigurationContext"
            && sig == "(Landroid/content/res/Configuration;)Landroid/content/Context;")
        || (kind == 6
            && class == RESOURCES
            && name == "updateConfiguration"
            && sig == "(Landroid/content/res/Configuration;Landroid/util/DisplayMetrics;)V");
    // Do not accidentally return an unformatted string or pretend a default
    // value means an unsupported configuration/resource table has resolved.
    let unsupported_overload = kind == 0
        && ((name == "getString" && sig == "(I[Ljava/lang/Object;)Ljava/lang/String;")
            || (class == RESOURCES
                && name == "getText"
                && sig == "(ILjava/lang/CharSequence;)Ljava/lang/CharSequence;"));
    if !resources_object
        && !metrics
        && !text
        && !string
        && !integer
        && !boolean
        && !configuration
        && !unsupported_overload
    {
        return None;
    }
    Some((|| {
        let object = call.object(call.receiver)?;
        let ty = normalize(
            std::str::from_utf8(&object.payload.name).map_err(|_| "invalid resource receiver")?,
        );
        let Some(package) = call.store.package.name() else {
            return Ok(Reply::Throw(NOT_FOUND, "no selected Android package"));
        };
        if context {
            if !is_context(ty) {
                return Err("invalid Context receiver");
            }
        } else if ty != RESOURCES || call.store.text(object.identity) != package.as_bytes() {
            return Err("invalid Resources receiver or provenance");
        }
        if resources_object {
            // Real package identity; table reads remain lazy, so an app that
            // has no base string resources may still obtain its Resources.
            return Ok(Reply::Object(RESOURCES_T, package.as_bytes().to_vec()));
        }
        if metrics {
            if let Some((width, height)) = call.store.resource_viewport {
                let mut payload = b"DM1".to_vec();
                payload.extend_from_slice(&width.to_le_bytes());
                payload.extend_from_slice(&height.to_le_bytes());
                return Ok(Reply::Object("Landroid/util/DisplayMetrics;", payload));
            }
            return Ok(Reply::Throw(UNSUPPORTED, "no active resource viewport"));
        }
        if configuration {
            if name == "getConfiguration" {
                if let Some(orientation) = call
                    .store
                    .resource_viewport
                    .and_then(|(w, h)| crate::configuration_abi::orientation(w, h))
                {
                    return Ok(Reply::Object(
                        "Landroid/content/res/Configuration;",
                        vec![b'C', b'F', b'G', 1, orientation],
                    ));
                }
            }
            return Ok(Reply::Throw(
                UNSUPPORTED,
                "no live viewport or unsupported Configuration override",
            ));
        }
        if unsupported_overload {
            return Ok(Reply::Throw(
                UNSUPPORTED,
                "formatted/default resource text overload unavailable",
            ));
        }
        let id = arg(0)? as u32;
        let table = match load(call.store, call.files) {
            Ok(table) => table,
            Err(reason) => return Ok(Reply::Throw(NOT_FOUND, reason)),
        };
        let locale = launch_locale()?;
        let landscape = call
            .store
            .resource_viewport
            .map(|(width, height)| width > height);
        if integer || boolean {
            let value = if integer {
                table
                    .integer_for_display(id, locale, landscape)
                    .map(u64::from)
            } else {
                table
                    .boolean_for_display(id, locale, landscape)
                    .map(u64::from)
            };
            return Ok(match value {
                Some(bits) => Reply::Bits(bits),
                None => Reply::Throw(
                    NOT_FOUND,
                    "no supported selected scalar of requested resource type",
                ),
            });
        }
        let Some(value) = table.get_for_display(id, locale, landscape) else {
            return Ok(Reply::Throw(
                NOT_FOUND,
                "no supported package-local selected string at this ID",
            ));
        };
        if text && value.styled {
            return Ok(Reply::Throw(
                UNSUPPORTED,
                "styled Android CharSequence is unavailable",
            ));
        }
        // Return Java UTF-16 code units, including literal NUL and non-BMP
        // characters, with canonical JNI modified UTF-8 on the bridge.
        let units: Vec<u16> = value.text.encode_utf16().collect();
        match JavaString::from_units(&units) {
            Ok(encoded) => Ok(Reply::String(encoded.modified_utf8())),
            Err(_) => Ok(Reply::Throw(
                UNSUPPORTED,
                "resource text exceeds Java string limit",
            )),
        }
    })())
}
