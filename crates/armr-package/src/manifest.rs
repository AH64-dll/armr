//! Minimal Android binary XML reader for package metadata. Bounds checked and
//! deliberately independent of Java execution and APK
//! signature verification. Static display/SDK resource refs are resolved only
//! against an independently parsed, matching base package table.
#![forbid(unsafe_code)]
use armr_types::{ArmrError, ErrorKind, Result};
use std::collections::{BTreeMap, BTreeSet};

const ANDROID_URI: &str = "http://schemas.android.com/apk/res/android";
const NONE: u32 = u32::MAX;
const MAX_XML: usize = 8 * 1024 * 1024;
const MAX_STRINGS: usize = 131_072;
const MAX_DEPTH: usize = 128;

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct NativeActivityInfo {
    pub name: String,
    pub lib_name: Option<String>,
    /// Explicit resources must resolve; only a genuinely omitted field gets Android's default.
    pub lib_name_resource: Option<MetadataReference>,
    pub func_name_resource: Option<MetadataReference>,
    pub func_name: Option<String>,
    /// Only literal fixed landscape/portrait; unresolved or sensor-driven values are not guessed.
    pub fixed_portrait: Option<bool>,
}
/// Preserve the compiled resource type; a dynamic reference requires Android's
/// runtime package-ID mapping and must not be treated as a static ID.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum MetadataReference {
    Static(u32),
    Dynamic(u32),
}
impl MetadataReference {
    pub fn id(self) -> u32 {
        match self {
            Self::Static(id) | Self::Dynamic(id) => id,
        }
    }
    fn static_id(self) -> Option<u32> {
        match self {
            Self::Static(id) if id != 0 => Some(id),
            _ => None,
        }
    }
}
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ManifestInfo {
    pub package: String,
    pub version_name: Option<String>,
    /// Explicit compiled metadata provenance, even when the value resolves.
    pub version_name_resource: Option<MetadataReference>,
    pub version_code: Option<u32>,
    pub version_code_major: Option<u32>,
    pub min_sdk: Option<u32>,
    pub min_sdk_resource: Option<MetadataReference>,
    pub target_sdk: Option<u32>,
    pub target_sdk_resource: Option<MetadataReference>,
    pub has_code: bool,
    /// Manifest-declared application enabled state, not a device user override.
    pub application_enabled: Option<bool>,
    pub application_enabled_resource: Option<MetadataReference>,
    pub native_activities: Vec<NativeActivityInfo>,
    /// Explicit, literal optional library declarations; not capability grants.
    pub optional_shared_libraries: usize,
    /// Literal MAIN/LAUNCHER targets observed in one filter. Read-only
    /// structure only, not executable admission or an intent resolver.
    pub diagnostic_launcher_classes: Option<Vec<String>>,
    /// Bounded literal component policy shape, never executable authorization.
    pub diagnostic_launcher_policies: Vec<String>,
    // Direct NativeActivity prerequisites, separate from ordinary metadata.
    activity_count: usize,
    has_activity_alias: bool,
    managed_candidate: Option<String>,
    resolved_managed_launcher: bool,
    pub(crate) explicit_theme: Option<u32>,
    native_has_code_false: bool,
    native_route_issue: Option<&'static str>,
}
/// Literal contract for direct unmanaged NativeActivity only. The named
/// symbol must still be resolved by the real checked native loader.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct NativeActivityRoute {
    pub package: String,
    pub root_library: String,
    pub entry: String,
    pub fixed_portrait: Option<bool>,
}
impl ManifestInfo {
    pub(crate) fn has_native_route_resources(&self) -> bool {
        self.native_activities
            .iter()
            .any(|a| a.lib_name_resource.is_some() || a.func_name_resource.is_some())
    }
    pub fn has_resource_metadata(&self) -> bool {
        self.has_native_route_resources()
            || self.version_name_resource.is_some()
            || self.min_sdk_resource.is_some()
            || self.target_sdk_resource.is_some()
            || self.application_enabled_resource.is_some()
    }
    /// Resolve typed, static metadata only from the actual matching base table.
    /// Keep references even on success so callers can distinguish provenance.
    /// A declared reference that cannot be resolved is not an omitted value.
    pub fn resolve_resource_metadata(&mut self, table: &crate::PackageResources) {
        if table.package() != self.package {
            return;
        }
        for activity in &mut self.native_activities {
            let name = |reference: MetadataReference| {
                reference
                    .static_id()
                    .and_then(|id| table.invariant_text(id))
                    .map(str::to_owned)
            };
            if let Some(reference) = activity.lib_name_resource {
                activity.lib_name = name(reference);
            }
            if let Some(reference) = activity.func_name_resource {
                activity.func_name = name(reference);
            }
        }
        if let Some(reference) = self.version_name_resource {
            self.version_name = reference
                .static_id()
                .and_then(|id| table.invariant_text(id))
                .map(str::to_owned);
        }
        let sdk = |reference: MetadataReference| {
            reference
                .static_id()
                .and_then(|id| table.invariant_integer(id))
                .filter(|&value| (1..=i32::MAX as u32).contains(&value))
        };
        if let Some(reference) = self.min_sdk_resource {
            self.min_sdk = sdk(reference);
        }
        if let Some(reference) = self.target_sdk_resource {
            self.target_sdk = sdk(reference);
        }
        if let Some(reference) = self.application_enabled_resource {
            self.application_enabled = reference
                .static_id()
                .and_then(|id| table.invariant_boolean(id));
        }
    }
    pub fn effective_min_sdk(&self) -> Option<u32> {
        self.min_sdk
            .or_else(|| self.min_sdk_resource.is_none().then_some(1))
            .filter(|&value| (1..=i32::MAX as u32).contains(&value))
    }
    pub fn effective_target_sdk(&self) -> Option<u32> {
        self.target_sdk
            .or_else(|| {
                if self.target_sdk_resource.is_none() {
                    self.effective_min_sdk()
                } else {
                    None
                }
            })
            .filter(|&value| (1..=i32::MAX as u32).contains(&value))
    }
    /// One explicitly declared application-owned Activity for a headless bytecode
    /// diagnostic. This is not a Launcher intent resolver or GMS capability.
    #[cfg(feature = "import-apk")]
    pub(crate) fn managed_probe_class(&self) -> Result<&str> {
        if self.has_activity_alias && !self.resolved_managed_launcher {
            return Err(unsupported("unresolved Android launcher alias: need one explicitly exported, enabled MAIN/LAUNCHER alias to an earlier same-app Activity without extra policy"));
        }
        if self.min_sdk_resource.is_some() || self.target_sdk_resource.is_some() {
            return Err(unsupported("managed route requires literal or omitted SDK metadata; minSdkVersion/targetSdkVersion resource references remain unsupported"));
        }
        if !self.has_code
            || self.application_enabled != Some(true)
            || ((self.activity_count != 1 || self.has_activity_alias)
                && !self.resolved_managed_launcher)
            || self.native_route_issue.is_some()
            || self.optional_shared_libraries != 0
        {
            return Err(unsupported("managed route requires a standalone Activity or one exported MAIN/LAUNCHER with private inactive siblings; component and provider requirements remain unsupported"));
        }
        let name = self.managed_candidate.as_deref().ok_or_else(|| {
            unsupported("managed probe requires one literal managed Activity class")
        })?;
        let prefix = self.package.replace('.', "/") + "/";
        // A literal foreign Java class must be the exact resolved launcher,
        // not a guessed class from its name, a different installed package,
        // or an intent target. The same APK's validated DEX must then
        // declare this exact class before code can be admitted.
        if !name.starts_with(&prefix)
            && (!self.resolved_managed_launcher
                || !self
                    .diagnostic_launcher_classes
                    .as_ref()
                    .is_some_and(|roots| roots.len() == 1 && roots[0] == name))
        {
            return Err(unsupported("managed foreign Java Activity requires one exact explicit enabled exported MAIN/LAUNCHER in the supplied APK; additional filters/launchMode and unmodeled component policy remain unsupported"));
        }
        Ok(name)
    }
    pub fn native_activity_route(&self) -> Result<NativeActivityRoute> {
        if !self.native_has_code_false {
            return Err(unsupported(
                "NativeActivity requires explicit android:hasCode=false",
            ));
        }
        if self.has_activity_alias {
            return Err(unsupported(
                "direct NativeActivity does not resolve an activity-alias",
            ));
        }
        if let Some(reason) = self.native_route_issue {
            return Err(unsupported(reason));
        }
        // Entry names may be proven invariant; SDK admission remains literal-only.
        // Staged files are independently revalidated before the guest starts.
        if self.min_sdk_resource.is_some() || self.target_sdk_resource.is_some() {
            return Err(unsupported(
                "direct NativeActivity requires literal SDK declarations",
            ));
        }
        if self.activity_count != 1 || self.native_activities.len() != 1 {
            return Err(unsupported(
                "NativeActivity requires exactly one unambiguous android.app.NativeActivity",
            ));
        }
        let activity = &self.native_activities[0];
        if (activity.lib_name_resource.is_some() && activity.lib_name.is_none())
            || (activity.func_name_resource.is_some() && activity.func_name.is_none())
        {
            return Err(unsupported("NativeActivity entry metadata resource did not resolve to an invariant plain base string"));
        }
        let name = activity.lib_name.as_deref().unwrap_or("main");
        if !valid_native_library_name(name) {
            return Err(bad("invalid NativeActivity library name"));
        }
        let entry = activity
            .func_name
            .as_deref()
            .unwrap_or("ANativeActivity_onCreate");
        if entry.len() > 255
            || !entry
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            || !entry
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(bad("invalid NativeActivity entry symbol"));
        }
        Ok(NativeActivityRoute {
            package: self.package.clone(),
            root_library: format!("lib/arm64-v8a/lib{name}.so"),
            entry: entry.to_owned(),
            fixed_portrait: activity.fixed_portrait,
        })
    }
}
pub(crate) fn valid_native_library_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 240
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
impl NativeActivityRoute {
    pub fn match_profile(&self, package: &str, root_library: &str) -> Result<()> {
        if self.package != package || self.root_library != root_library {
            return Err(bad(
                "NativeActivity manifest package/root library does not match the selected profile",
            ));
        }
        Ok(())
    }
}
fn bad(msg: &str) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, msg)
}
fn unsupported(msg: &str) -> ArmrError {
    ArmrError::new(ErrorKind::Unsupported, msg)
}
fn sub(data: &[u8], at: usize, n: usize) -> Result<&[u8]> {
    data.get(
        at..at
            .checked_add(n)
            .ok_or_else(|| bad("AXML offset overflow"))?,
    )
    .ok_or_else(|| bad("truncated AXML"))
}
fn u16at(data: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(sub(data, at, 2)?.try_into().unwrap()))
}
fn u32at(data: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(sub(data, at, 4)?.try_into().unwrap()))
}
fn chunk(d: &[u8]) -> Result<(u16, usize, usize)> {
    let kind = u16at(d, 0)?;
    let header = usize::from(u16at(d, 2)?);
    let size = u32at(d, 4)? as usize;
    if header < 8 || header > size || size > d.len() || size % 4 != 0 {
        return Err(bad("invalid AXML chunk size"));
    }
    Ok((kind, header, size))
}
fn len8(d: &[u8], at: &mut usize) -> Result<usize> {
    let a = *sub(d, *at, 1)?.first().unwrap();
    *at += 1;
    if a & 0x80 == 0 {
        Ok(usize::from(a))
    } else {
        let b = sub(d, *at, 1)?[0];
        *at += 1;
        Ok((usize::from(a & 0x7f) << 8) | usize::from(b))
    }
}
fn len16(d: &[u8], at: &mut usize) -> Result<usize> {
    let a = u16at(d, *at)?;
    *at += 2;
    if a & 0x8000 == 0 {
        Ok(usize::from(a))
    } else {
        let b = u16at(d, *at)?;
        *at += 2;
        Ok((usize::from(a & 0x7fff) << 16) | usize::from(b))
    }
}
// AAPT2's UTF8-flagged pool uses modified UTF-8 for supplementary
// characters (a separately encoded UTF-16 surrogate pair). Accept ordinary
// UTF-8 too, as older producers may write scalar UTF-8. Do not replace invalid
// sequences or unpaired surrogates with guessed text.
fn pool_text8(raw: &[u8]) -> Result<String> {
    if let Ok(text) = std::str::from_utf8(raw) {
        return Ok(text.to_owned());
    }
    let mut units = Vec::with_capacity(raw.len());
    let mut iter = raw.iter().copied();
    while let Some(head) = iter.next() {
        let (mut code, tails, minimum) = match head {
            0..=0x7f => (u32::from(head), 0, 0),
            0xc0..=0xdf => (u32::from(head & 0x1f), 1, 0x80),
            0xe0..=0xef => (u32::from(head & 0x0f), 2, 0x800),
            0xf0..=0xf4 => (u32::from(head & 0x07), 3, 0x10000),
            _ => return Err(bad("invalid UTF8 pool")),
        };
        for _ in 0..tails {
            let next = iter
                .next()
                .filter(|byte| byte & 0xc0 == 0x80)
                .ok_or_else(|| bad("invalid UTF8 pool"))?;
            code = (code << 6) | u32::from(next & 0x3f);
        }
        if (code < minimum && !(head == 0xc0 && code == 0)) || code > 0x10ffff {
            return Err(bad("invalid UTF8 pool"));
        }
        if code <= 0xffff {
            units.push(code as u16);
        } else {
            let code = code - 0x10000;
            units.push(0xd800 | (code >> 10) as u16);
            units.push(0xdc00 | (code & 0x3ff) as u16);
        }
    }
    String::from_utf16(&units).map_err(|_| bad("invalid UTF8 pool surrogate pair"))
}
pub(super) fn pool(data: &[u8], header: usize) -> Result<Vec<String>> {
    if header < 28 {
        return Err(bad("short AXML string pool header"));
    }
    let count = u32at(data, 8)? as usize;
    let styles = u32at(data, 12)? as usize;
    let flags = u32at(data, 16)?;
    let start = u32at(data, 20)? as usize;
    let style_start = u32at(data, 24)? as usize;
    if count > MAX_STRINGS || styles > MAX_STRINGS {
        return Err(bad("AXML pool limit"));
    }
    let offsets_end = header
        .checked_add(
            count
                .checked_add(styles)
                .and_then(|n| n.checked_mul(4))
                .ok_or_else(|| bad("AXML pool offset overflow"))?,
        )
        .ok_or_else(|| bad("AXML pool offset overflow"))?;
    if start < offsets_end
        || start > data.len()
        || (style_start != 0 && (style_start < start || style_start > data.len()))
    {
        return Err(bad("invalid AXML string offsets"));
    }
    let strings = sub(
        data,
        start,
        if style_start == 0 {
            data.len() - start
        } else {
            style_start - start
        },
    )?;
    let mut list = Vec::with_capacity(count);
    let mut decoded_total = 0usize;
    for i in 0..count {
        let mut at = u32at(data, header + i * 4)? as usize;
        if flags & 0x100 != 0 {
            let utf16_count = len8(strings, &mut at)?;
            let len = len8(strings, &mut at)?;
            let raw = sub(strings, at, len)?;
            if sub(strings, at + len, 1)? != [0] {
                return Err(bad("missing UTF8 pool terminator"));
            }
            let text = pool_text8(raw)?;
            if text.encode_utf16().count() != utf16_count {
                return Err(bad("string pool length mismatch"));
            }
            decoded_total = decoded_total
                .checked_add(text.len())
                .ok_or_else(|| bad("string pool expansion overflow"))?;
            if decoded_total > MAX_XML {
                return Err(bad("string pool expansion limit"));
            }
            list.push(text);
        } else {
            let len = len16(strings, &mut at)?;
            let len_bytes = len
                .checked_mul(2)
                .ok_or_else(|| bad("UTF16 length overflow"))?;
            if len_bytes > MAX_XML {
                return Err(bad("UTF16 string limit"));
            }
            let raw = sub(strings, at, len_bytes)?;
            if u16at(strings, at + len_bytes)? != 0 {
                return Err(bad("missing UTF16 pool terminator"));
            }
            let units = raw
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect::<Vec<_>>();
            let text = String::from_utf16(&units).map_err(|_| bad("invalid UTF16 pool"))?;
            decoded_total = decoded_total
                .checked_add(text.len())
                .ok_or_else(|| bad("string pool expansion overflow"))?;
            if decoded_total > MAX_XML {
                return Err(bad("string pool expansion limit"));
            }
            list.push(text);
        }
    }
    Ok(list)
}
fn get_string(pool: &[String], index: u32) -> Result<Option<&str>> {
    if index == NONE {
        return Ok(None);
    }
    pool.get(index as usize)
        .map(|s| Some(s.as_str()))
        .ok_or_else(|| bad("invalid AXML string index"))
}
fn required_string(pool: &[String], index: u32) -> Result<&str> {
    get_string(pool, index)?.ok_or_else(|| bad("required XML name is missing"))
}
#[derive(Debug, Clone)]
enum Value {
    Dimension(u32),
    FloatBits(u32),
    Color(u32),
    Text(String),
    RawText(String),
    Int(u32),
    Bool(bool),
    Resource(MetadataReference),
    Unresolved,
}
impl Value {
    fn text(&self) -> Result<String> {
        match self {
            Self::Text(s) | Self::RawText(s) => Ok(s.clone()),
            _ => Err(unsupported(
                "manifest value needs unresolved Android resources or non-string type",
            )),
        }
    }
    fn int(&self) -> Result<u32> {
        match self {
            Self::Int(v) => Ok(*v),
            Self::Text(s) | Self::RawText(s) => s
                .parse()
                .map_err(|_| unsupported("non-integer SDK/version declaration")),
            _ => Err(unsupported("manifest value is not an integer")),
        }
    }
    fn boolean(&self) -> Result<bool> {
        match self {
            Self::Bool(v) => Ok(*v),
            Self::Text(s) | Self::RawText(s) if s == "true" => Ok(true),
            Self::Text(s) | Self::RawText(s) if s == "false" => Ok(false),
            _ => Err(unsupported("manifest boolean not resolved")),
        }
    }
}
type Attrs = BTreeMap<(String, String), Value>;
fn attr<'a>(a: &'a Attrs, ns: &str, name: &str) -> Option<&'a Value> {
    a.get(&(ns.to_owned(), name.to_owned()))
}
const SUPPORTED_ANDROID_IDS: &[(&str, u32)] = &[
    ("targetActivity", 0x01010202),
    ("exported", 0x01010010),
    ("permission", 0x01010006),
    ("theme", 0x01010000),
    ("background", 0x010100d4),
    ("orientation", 0x010100c4),
    ("layout_weight", 0x01010181),
    ("id", 0x010100d0),
    ("layout_width", 0x010100f4),
    ("layout_height", 0x010100f5),
    ("textSize", 0x01010095),
    ("autoText", 0x0101016a),
    ("capitalize", 0x01010169),
    ("text", 0x0101014f),
    ("name", 0x01010003),
    ("enabled", 0x0101000e),
    ("hasCode", 0x0101000c),
    ("value", 0x01010024),
    ("minSdkVersion", 0x0101020c),
    ("versionCode", 0x0101021b),
    ("versionCodeMajor", 0x01010576),
    ("versionName", 0x0101021c),
    ("targetSdkVersion", 0x01010270),
    ("required", 0x0101028e),
];
fn namespace_active(p: &[String], ns: &str, stack: &[(u32, u32)]) -> bool {
    ns.is_empty()
        || stack
            .iter()
            .any(|(_, uri)| get_string(p, *uri).ok().flatten() == Some(ns))
}
fn attrs(
    data: &[u8],
    header: usize,
    p: &[String],
    resources: &[u32],
    namespaces: &[(u32, u32)],
) -> Result<Attrs> {
    let ext = header;
    let start = usize::from(u16at(data, ext + 8)?);
    let size = usize::from(u16at(data, ext + 10)?);
    let count = usize::from(u16at(data, ext + 12)?);
    if start < 20 || size < 20 || count > 4096 {
        return Err(bad("invalid AXML attribute layout"));
    }
    let at = ext
        .checked_add(start)
        .ok_or_else(|| bad("attribute offset overflow"))?;
    sub(
        data,
        at,
        count
            .checked_mul(size)
            .ok_or_else(|| bad("attribute size overflow"))?,
    )?;
    let mut out = BTreeMap::new();
    for i in 0..count {
        let a = at + i * size;
        let ns = get_string(p, u32at(data, a)?)?.unwrap_or("").to_owned();
        let name_index = u32at(data, a + 4)?;
        let name = required_string(p, name_index)?.to_owned();
        if !namespace_active(p, &ns, namespaces) {
            return Err(bad("undeclared XML attribute namespace"));
        }
        let mapped_id = resources.get(name_index as usize).copied().unwrap_or(0);
        if ns == ANDROID_URI {
            if let Some((_, expected)) = SUPPORTED_ANDROID_IDS.iter().find(|(n, _)| *n == name) {
                if mapped_id != *expected {
                    return Err(bad(
                        "recognized Android attribute has mismatched resource ID",
                    ));
                }
            }
        } else if ns.is_empty() && name == "package" && mapped_id != 0 {
            return Err(bad("package attribute unexpectedly has a resource ID"));
        }
        if let Some((expected_name, _)) = SUPPORTED_ANDROID_IDS
            .iter()
            .find(|(_, id)| *id == mapped_id)
        {
            if name != *expected_name || ns != ANDROID_URI {
                return Err(bad(
                    "recognized Android resource ID has inconsistent name or namespace",
                ));
            }
        }
        let raw = get_string(p, u32at(data, a + 8)?)?;
        if u16at(data, a + 12)? != 8 || sub(data, a + 14, 1)?[0] != 0 {
            return Err(bad("invalid Res_value"));
        }
        let ty = sub(data, a + 15, 1)?[0];
        let value = u32at(data, a + 16)?;
        let value = match ty {
            1 => Value::Resource(MetadataReference::Static(value)),
            7 => Value::Resource(MetadataReference::Dynamic(value)),
            5 => Value::Dimension(value),
            4 => Value::FloatBits(value),
            0x1c..=0x1f => Value::Color(value),
            3 => Value::Text(required_string(p, value)?.to_owned()),
            0x10 | 0x11 => Value::Int(value),
            0x12 => Value::Bool(value != 0),
            // Do not reinterpret a resource ID or unsupported typed value as its
            // raw text; only explicit typed metadata references are resolved.
            0 if raw.is_some() => Value::RawText(raw.unwrap().to_owned()),
            _ => Value::Unresolved,
        };
        if out.insert((ns, name), value).is_some() {
            return Err(bad("duplicate XML attribute"));
        }
    }
    Ok(out)
}
#[derive(Clone)]
struct Element {
    ns: String,
    name: String,
    native: Option<usize>,
}
pub(crate) fn valid_package(s: &str) -> bool {
    let mut count = 0;
    let valid = s.split('.').all(|part| {
        count += 1;
        !part.is_empty()
            && part.as_bytes()[0].is_ascii_alphabetic()
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    });
    valid && count >= 2 && s.len() <= 255
}
/// Parse binary (not text XML) AndroidManifest metadata only. Reject unreadable
/// or resource-dependent values needed by the checked NativeActivity path.
#[path = "managed_layout_xml.rs"]
mod managed_layout_xml;
pub use managed_layout_xml::{read_text_layout, AndroidTextLayout};
#[path = "weighted_layout_xml.rs"]
mod weighted_layout_xml;
pub use weighted_layout_xml::{read_weighted_layout, WeightedChild, WeightedLayout};

#[path = "managed_entry.rs"]
mod managed_entry;
pub fn parse_binary_manifest(data: &[u8]) -> Result<ManifestInfo> {
    if data.len() > MAX_XML {
        return Err(bad("manifest too large"));
    }
    let (kind, header, total) = chunk(data)?;
    if kind != 3 || header != 8 || total != data.len() {
        return Err(bad("expected complete Android binary XML chunk"));
    }
    let mut at = header;
    let mut strings = None;
    let mut resources = Vec::new();
    let mut resource_map_seen = false;
    let mut stack: Vec<Element> = vec![];
    let mut namespace_stack: Vec<(u32, u32)> = vec![];
    let mut info = None;
    let mut root_closed = false;
    let mut meta_seen = BTreeSet::new();
    let mut sdk_seen = false;
    let mut app_seen = false;
    let mut managed_entries = managed_entry::Entries::default();
    let mut diagnostic_entries = managed_entry::DiagnosticEntries::default();
    while at < total {
        let (kind, head, size) = chunk(&data[at..])?;
        let c = &data[at..at + size];
        at += size;
        match kind {
            1 if strings.is_none() && info.is_none() => strings = Some(pool(c, head)?),
            0x0180 if head == 8 => {
                if resource_map_seen || info.is_some() || (c.len() - head) % 4 != 0 {
                    return Err(bad("invalid XML resource map"));
                }
                resource_map_seen = true;
                let p = strings
                    .as_ref()
                    .ok_or_else(|| bad("resource map before string pool"))?;
                if (c.len() - head) / 4 > p.len() {
                    return Err(bad("resource map larger than string pool"));
                }
                resources = c[head..]
                    .chunks_exact(4)
                    .map(|v| u32::from_le_bytes(v.try_into().unwrap()))
                    .collect();
            }
            0x0100 | 0x0101 => {
                let p = strings.as_ref().ok_or_else(|| bad("missing string pool"))?;
                if head < 16 {
                    return Err(bad("short XML namespace header"));
                }
                let prefix = u32at(c, head)?;
                let uri = u32at(c, head + 4)?;
                get_string(p, prefix)?;
                required_string(p, uri)?;
                if kind == 0x0100 {
                    if namespace_stack.len() >= 256 {
                        return Err(bad("namespace limit"));
                    }
                    namespace_stack.push((prefix, uri));
                } else if namespace_stack.pop() != Some((prefix, uri)) {
                    return Err(bad("namespace end mismatch"));
                }
            }
            0x0102 => {
                if root_closed || stack.len() >= MAX_DEPTH || head < 16 {
                    return Err(bad("invalid XML element nesting"));
                }
                let p = strings.as_ref().ok_or_else(|| bad("missing string pool"))?;
                let ns = get_string(p, u32at(c, head)?)?.unwrap_or("").to_owned();
                let name = required_string(p, u32at(c, head + 4)?)?.to_owned();
                if !namespace_active(p, &ns, &namespace_stack) {
                    return Err(bad("undeclared XML element namespace"));
                }
                let a = attrs(c, head, p, &resources, &namespace_stack)?;
                let parent = stack.last();
                let mut native = None;
                if stack.is_empty() {
                    if info.is_some() || name != "manifest" || !ns.is_empty() {
                        return Err(bad("not an Android manifest root"));
                    }
                    let package = attr(&a, "", "package")
                        .ok_or_else(|| bad("package missing"))?
                        .text()?;
                    if !valid_package(&package) {
                        return Err(bad("invalid Android package identifier"));
                    }
                    // A version name is display metadata. A reference to a
                    // resource table should not erase independently parsed
                    // package identity, version code, SDK or NativeActivity.
                    let (version_name, version_name_resource) =
                        match attr(&a, ANDROID_URI, "versionName") {
                            None | Some(Value::Resource(MetadataReference::Static(0))) => {
                                (None, None)
                            }
                            Some(Value::Resource(reference)) => (None, Some(*reference)),
                            Some(val) => (Some(val.text()?), None),
                        };
                    info = Some(ManifestInfo {
                        package,
                        version_code_major: attr(&a, ANDROID_URI, "versionCodeMajor")
                            .map(Value::int)
                            .transpose()?,
                        version_code: attr(&a, ANDROID_URI, "versionCode")
                            .map(Value::int)
                            .transpose()?,
                        version_name,
                        version_name_resource,
                        min_sdk: None,
                        min_sdk_resource: None,
                        target_sdk: None,
                        target_sdk_resource: None,
                        has_code: true,
                        application_enabled: None,
                        application_enabled_resource: None,
                        native_activities: vec![],
                        optional_shared_libraries: 0,
                        diagnostic_launcher_classes: None,
                        diagnostic_launcher_policies: Vec::new(),
                        activity_count: 0,
                        has_activity_alias: false,
                        managed_candidate: None,
                        resolved_managed_launcher: false,
                        explicit_theme: None,
                        native_has_code_false: false,
                        native_route_issue: if !matches!(
                            attr(&a, "", "package"),
                            Some(Value::Text(_))
                        ) {
                            Some("NativeActivity package identifier is not a typed literal")
                        } else if attr(&a, "", "split").is_some()
                            || attr(&a, "", "configForSplit").is_some()
                            || attr(&a, ANDROID_URI, "isFeatureSplit").is_some()
                        {
                            Some("split/feature manifests require Android package management")
                        } else {
                            None
                        },
                    });
                } else {
                    let m = info.as_mut().ok_or_else(|| bad("missing manifest root"))?;
                    managed_entries.element(&stack, &ns, &name, &a, &m.package);
                    diagnostic_entries.element(&stack, &ns, &name, &a, &m.package);
                    match (parent.unwrap().name.as_str(), name.as_str(), ns.as_str()) {
                        ("manifest", "uses-sdk", "") if stack.len() == 1 => {
                            if sdk_seen {
                                return Err(bad("duplicate uses-sdk"));
                            }
                            sdk_seen = true;
                            let sdk = |name| -> Result<(Option<u32>, Option<MetadataReference>)> {
                                match attr(&a, ANDROID_URI, name) {
                                    None => Ok((None, None)),
                                    Some(Value::Resource(reference)) => {
                                        Ok((None, Some(*reference)))
                                    }
                                    Some(value) => Ok((Some(value.int()?), None)),
                                }
                            };
                            (m.min_sdk, m.min_sdk_resource) = sdk("minSdkVersion")?;
                            (m.target_sdk, m.target_sdk_resource) = sdk("targetSdkVersion")?;
                        }
                        ("manifest", "application", "") if stack.len() == 1 => {
                            if app_seen {
                                return Err(bad("duplicate application"));
                            }
                            app_seen = true;
                            m.explicit_theme = match attr(&a, ANDROID_URI, "theme") {
                                Some(Value::Resource(MetadataReference::Static(id))) => Some(*id),
                                _ => None,
                            };
                            (m.application_enabled, m.application_enabled_resource) =
                                match attr(&a, ANDROID_URI, "enabled") {
                                    None => (Some(true), None),
                                    Some(Value::Resource(r)) => (None, Some(*r)),
                                    Some(v) => (Some(v.boolean()?), None),
                                };
                            if let Some(v) = attr(&a, ANDROID_URI, "hasCode") {
                                m.has_code = v.boolean()?;
                                m.native_has_code_false = matches!(v, Value::Bool(false));
                            }
                            // Custom application classes and factories need a managed runtime.
                            if attr(&a, ANDROID_URI, "name").is_some_and(|v| {
                                !matches!(v, Value::Text(name) if name == "android.app.Application")
                            }) || attr(&a, ANDROID_URI, "appComponentFactory").is_some()
                            {
                                m.native_route_issue = Some(
                                    "custom application/component factory requires managed Android",
                                );
                            }
                            if attr(&a, ANDROID_URI, "enabled")
                                .is_some_and(|v| !matches!(v, Value::Bool(true)))
                                || attr(&a, ANDROID_URI, "process").is_some()
                            {
                                m.native_route_issue = Some(
                                    "disabled/unresolved application or separate Android process",
                                );
                            }
                        }
                        ("application", "activity", "")
                            if stack.len() == 2 && app_seen && parent.unwrap().ns.is_empty() =>
                        {
                            m.activity_count += 1;
                            if attr(&a, ANDROID_URI, "enabled")
                                .is_some_and(|v| !matches!(v, Value::Bool(true)))
                                || attr(&a, ANDROID_URI, "process").is_some()
                            {
                                m.native_route_issue = Some("disabled/unresolved NativeActivity or separate Android process");
                            }
                            if let Some(v) = attr(&a, ANDROID_URI, "name") {
                                let n = v.text()?;
                                if matches!(v, Value::Text(_)) && n != "android.app.NativeActivity"
                                {
                                    let name = managed_entry::component(&m.package, &n, true);
                                    if let Some(theme) = attr(&a, ANDROID_URI, "theme") {
                                        m.explicit_theme = match theme {
                                            Value::Resource(MetadataReference::Static(id)) => {
                                                Some(*id)
                                            }
                                            _ => None,
                                        };
                                    }
                                    m.managed_candidate = name;
                                }
                                if n == "android.app.NativeActivity" {
                                    if !matches!(v, Value::Text(_)) {
                                        m.native_route_issue =
                                            Some("NativeActivity class is not a typed literal");
                                    }
                                    native = Some(m.native_activities.len());
                                    m.native_activities.push(NativeActivityInfo {
                                        name: n,
                                        lib_name_resource: None,
                                        func_name_resource: None,
                                        lib_name: None,
                                        func_name: None,
                                        fixed_portrait: match attr(
                                            &a,
                                            ANDROID_URI,
                                            "screenOrientation",
                                        ) {
                                            Some(Value::Int(1)) => Some(true),
                                            Some(Value::Int(0)) => Some(false),
                                            Some(Value::Text(value)) if value == "portrait" => {
                                                Some(true)
                                            }
                                            Some(Value::Text(value)) if value == "landscape" => {
                                                Some(false)
                                            }
                                            _ => None,
                                        },
                                    });
                                }
                            }
                        }
                        ("application", "uses-library" | "uses-native-library", "")
                            if stack.len() == 2 && app_seen && parent.unwrap().ns.is_empty() =>
                        {
                            // Android defaults required to true. Only an explicit, typed
                            // false on a named library is safe evidence that absence is OK.
                            // Do not resolve a vendor library, expose a Java class, or change
                            // DT_NEEDED admission on the basis of this declaration.
                            let literal_name = matches!(
                                attr(&a, ANDROID_URI, "name"),
                                Some(Value::Text(n)) if !n.is_empty() && n.len() <= 255
                                    && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
                            );
                            if literal_name
                                && matches!(
                                    attr(&a, ANDROID_URI, "required"),
                                    Some(Value::Bool(false))
                                )
                            {
                                m.optional_shared_libraries += 1;
                            } else {
                                m.native_route_issue = Some("required, unresolved or unnamed Android shared library has no configured provider");
                            }
                        }
                        ("application", "activity-alias", "")
                            if stack.len() == 2 && app_seen && parent.unwrap().ns.is_empty() =>
                        {
                            m.has_activity_alias = true;
                        }
                        (
                            "application",
                            "service" | "receiver" | "provider" | "uses-static-library",
                            "",
                        ) if stack.len() == 2 && app_seen && parent.unwrap().ns.is_empty() => {
                            m.native_route_issue = Some("Android component/alias/library declarations require a broader runtime");
                        }
                        ("manifest", "instrumentation" | "uses-split", "") if stack.len() == 1 => {
                            m.native_route_issue =
                                Some("instrumentation/split requires Android package management");
                        }
                        ("activity", "meta-data", "") => {
                            if let Some(index) = parent.unwrap().native {
                                if let Some(v) = attr(&a, ANDROID_URI, "name") {
                                    let k = v.text()?;
                                    if matches!(
                                        k.as_str(),
                                        "android.app.lib_name" | "android.app.func_name"
                                    ) {
                                        if !meta_seen.insert((index, k.clone())) {
                                            return Err(bad("duplicate NativeActivity metadata"));
                                        }
                                        if !matches!(v, Value::Text(_)) {
                                            m.native_route_issue = Some("NativeActivity metadata name is not a typed literal");
                                        }
                                        if attr(&a, ANDROID_URI, "resource").is_some() {
                                            return Err(unsupported("NativeActivity entry metadata must contain a string value, not a resource-ID argument"));
                                        }
                                        let field = &mut m.native_activities[index];
                                        match attr(&a,ANDROID_URI,"value"){
                                            Some(Value::Text(v)) => {
                                                if v.is_empty() || v.len()>255 || !v.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'_' || b==b'-'){
                                                    return Err(bad("invalid NativeActivity metadata identifier"));
                                                }
                                                if k=="android.app.lib_name"{field.lib_name=Some(v.clone());}else{field.func_name=Some(v.clone());}
                                            }
                                            Some(Value::Resource(v))=>{
                                                if k=="android.app.lib_name"{field.lib_name_resource=Some(*v);}else{field.func_name_resource=Some(*v);}
                                            }
                                            _=>return Err(unsupported("NativeActivity entry metadata requires an explicit typed string value")),
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                stack.push(Element { ns, name, native });
            }
            0x0103 => {
                let p = strings.as_ref().ok_or_else(|| bad("missing string pool"))?;
                if head < 16 {
                    return Err(bad("short end element"));
                }
                let ns = get_string(p, u32at(c, head)?)?.unwrap_or("");
                let name = required_string(p, u32at(c, head + 4)?)?;
                diagnostic_entries.end(&stack);
                let e = stack
                    .pop()
                    .ok_or_else(|| bad("end element without start"))?;
                if e.name != name || e.ns != ns {
                    return Err(bad("end element mismatch"));
                }
                if stack.is_empty() {
                    root_closed = true
                }
            }
            // AndroidManifest does not require text nodes; explicit refusal
            // rather than silently dropping potentially relevant content.
            _ => return Err(unsupported("unhandled binary XML chunk")),
        }
    }
    if !root_closed || !stack.is_empty() || !namespace_stack.is_empty() {
        return Err(bad("incomplete binary manifest"));
    }
    let mut result = info.ok_or_else(|| bad("manifest not found"))?;
    managed_entries.finish(&mut result);
    (
        result.diagnostic_launcher_classes,
        result.diagnostic_launcher_policies,
    ) = diagnostic_entries.finish();
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_invalid_headers() {
        assert!(parse_binary_manifest(b"<manifest/>").is_err());
        assert!(parse_binary_manifest(&[3, 0, 8, 0, 8, 0, 0, 0]).is_err());
        assert!(parse_binary_manifest(&[3, 0, 4, 0, 8, 0, 0, 0]).is_err());
    }
}
