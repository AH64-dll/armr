//! Minimal Android binary XML reader for package metadata. Bounds checked and
//! deliberately independent of resource resolution, Java execution, and APK
//! signature verification. Unknown chunks/attributes never grant permissions.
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
    pub func_name: Option<String>,
}
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ManifestInfo {
    pub package: String,
    pub version_name: Option<String>,
    pub version_code: Option<u32>,
    pub min_sdk: Option<u32>,
    pub target_sdk: Option<u32>,
    pub has_code: bool,
    pub native_activities: Vec<NativeActivityInfo>,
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
fn pool(data: &[u8], header: usize) -> Result<Vec<String>> {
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
            let text = std::str::from_utf8(raw).map_err(|_| bad("invalid UTF8 pool"))?;
            if text.encode_utf16().count() != utf16_count {
                return Err(bad("string pool length mismatch"));
            }
            decoded_total = decoded_total
                .checked_add(text.len())
                .ok_or_else(|| bad("string pool expansion overflow"))?;
            if decoded_total > MAX_XML {
                return Err(bad("string pool expansion limit"));
            }
            list.push(text.to_owned());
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
    Text(String),
    Int(u32),
    Bool(bool),
    Unresolved,
}
impl Value {
    fn text(&self) -> Result<String> {
        match self {
            Self::Text(s) => Ok(s.clone()),
            _ => Err(unsupported(
                "manifest value needs unresolved Android resources or non-string type",
            )),
        }
    }
    fn int(&self) -> Result<u32> {
        match self {
            Self::Int(v) => Ok(*v),
            Self::Text(s) => s
                .parse()
                .map_err(|_| unsupported("non-integer SDK/version declaration")),
            _ => Err(unsupported("manifest value is not an integer")),
        }
    }
    fn boolean(&self) -> Result<bool> {
        match self {
            Self::Bool(v) => Ok(*v),
            Self::Text(s) if s == "true" => Ok(true),
            Self::Text(s) if s == "false" => Ok(false),
            _ => Err(unsupported("manifest boolean not resolved")),
        }
    }
}
type Attrs = BTreeMap<(String, String), Value>;
fn attr<'a>(a: &'a Attrs, ns: &str, name: &str) -> Option<&'a Value> {
    a.get(&(ns.to_owned(), name.to_owned()))
}
const SUPPORTED_ANDROID_IDS: &[(&str, u32)] = &[
    ("name", 0x01010003),
    ("hasCode", 0x0101000c),
    ("value", 0x01010024),
    ("minSdkVersion", 0x0101020c),
    ("versionCode", 0x0101021b),
    ("versionName", 0x0101021c),
    ("targetSdkVersion", 0x01010270),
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
            3 => Value::Text(required_string(p, value)?.to_owned()),
            0x10 | 0x11 => Value::Int(value),
            0x12 => Value::Bool(value != 0),
            // Do not reinterpret a resource ID or unsupported typed value as its
            // raw text; no resource table resolution is implemented yet.
            0 if raw.is_some() => Value::Text(raw.unwrap().to_owned()),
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
fn valid_package(s: &str) -> bool {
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
                    info = Some(ManifestInfo {
                        package,
                        version_code: attr(&a, ANDROID_URI, "versionCode")
                            .map(Value::int)
                            .transpose()?,
                        version_name: attr(&a, ANDROID_URI, "versionName")
                            .map(Value::text)
                            .transpose()?,
                        min_sdk: None,
                        target_sdk: None,
                        has_code: true,
                        native_activities: vec![],
                    });
                } else {
                    let m = info.as_mut().ok_or_else(|| bad("missing manifest root"))?;
                    match (parent.unwrap().name.as_str(), name.as_str(), ns.as_str()) {
                        ("manifest", "uses-sdk", "") if stack.len() == 1 => {
                            if sdk_seen {
                                return Err(bad("duplicate uses-sdk"));
                            }
                            sdk_seen = true;
                            m.min_sdk = attr(&a, ANDROID_URI, "minSdkVersion")
                                .map(Value::int)
                                .transpose()?;
                            m.target_sdk = attr(&a, ANDROID_URI, "targetSdkVersion")
                                .map(Value::int)
                                .transpose()?;
                        }
                        ("manifest", "application", "") if stack.len() == 1 => {
                            if app_seen {
                                return Err(bad("duplicate application"));
                            }
                            app_seen = true;
                            if let Some(v) = attr(&a, ANDROID_URI, "hasCode") {
                                m.has_code = v.boolean()?;
                            }
                        }
                        ("application", "activity", "")
                            if stack.len() == 2 && app_seen && parent.unwrap().ns.is_empty() =>
                        {
                            if let Some(v) = attr(&a, ANDROID_URI, "name") {
                                let n = v.text()?;
                                if n == "android.app.NativeActivity" {
                                    native = Some(m.native_activities.len());
                                    m.native_activities.push(NativeActivityInfo {
                                        name: n,
                                        lib_name: None,
                                        func_name: None,
                                    });
                                }
                            }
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
                                        let v = attr(&a, ANDROID_URI, "value")
                                            .ok_or_else(|| {
                                                unsupported(
                                                    "NativeActivity resource metadata unresolved",
                                                )
                                            })?
                                            .text()?;
                                        if v.len() > 255
                                            || v.is_empty()
                                            || !v.bytes().all(|b| {
                                                b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
                                            })
                                        {
                                            return Err(bad(
                                                "invalid NativeActivity metadata identifier",
                                            ));
                                        }
                                        if k == "android.app.lib_name" {
                                            m.native_activities[index].lib_name = Some(v)
                                        } else {
                                            m.native_activities[index].func_name = Some(v)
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
    info.ok_or_else(|| bad("manifest not found"))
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
