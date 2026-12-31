//! Android Uri.encode operates on UTF-8, while JNI strings arrive in modified UTF-8.
use armr_jni::text::JavaString;
pub fn encode(source: &[u8], allow: &[u8]) -> Option<Vec<u8>> {
    let source = JavaString::from_storage(source).ok()?;
    let allow = JavaString::from_storage(allow).ok()?;
    let mut out = Vec::with_capacity(source.units().len());
    const HEX: &[u8] = b"0123456789ABCDEF";
    for decoded in char::decode_utf16(source.units().iter().copied()) {
        let ch = decoded.unwrap_or('?');
        let mut buf = [0; 2];
        let units = ch.encode_utf16(&mut buf);
        if ch.is_ascii_alphanumeric()
            || "_-!.~'()*".contains(ch)
            || units.iter().all(|u| allow.units().contains(u))
        {
            out.extend_from_slice(units);
        } else {
            for &b in ch.encode_utf8(&mut [0; 4]).as_bytes() {
                out.extend([
                    b'%' as u16,
                    HEX[(b >> 4) as usize] as u16,
                    HEX[(b & 15) as usize] as u16,
                ]);
            }
        }
    }
    Some(JavaString::from_units(&out).ok()?.modified_utf8())
}
// Android StringUri semantics are lexical, not WHATWG URL validation.
// No filesystem, resolver, DNS, network or Android permission is accessed.
// Reference: https://developer.android.com/reference/android/net/Uri
// Source semantics: https://github.com/aosp-mirror/platform_frameworks_base/blob/master/core/java/android/net/Uri.java
const URI: &str = "android/net/Uri";
type Part<'a> = Option<&'a [u16]>;
const SLASH: u16 = b'/' as u16;

#[derive(Debug)]
struct Parts<'a> {
    source: &'a [u16],
    scheme: Part<'a>,
    ssp: &'a [u16],
    authority: Part<'a>,
    path: Part<'a>,
    query: Part<'a>,
    fragment: Part<'a>,
    hierarchical: bool,
}
impl<'a> Parts<'a> {
    fn parse(source: &'a [u16]) -> Self {
        let position = |start: usize, c: u8| {
            source[start..]
                .iter()
                .position(|&x| x == u16::from(c))
                .map(|n| n + start)
        };
        let colon = position(0, b':');
        let start = colon.map_or(0, |i| i + 1);
        let fragment_at = position(start, b'#');
        let end = fragment_at.unwrap_or(source.len());
        let query_at = position(start, b'?').filter(|&i| i < end);
        let path_end = query_at.unwrap_or(end);
        let hierarchical = colon.is_none() || source.get(start) == Some(&SLASH);
        let (authority, path_start) = if source[start..].starts_with(&[SLASH, SLASH]) {
            let a = start + 2;
            let b = source[a..]
                .iter()
                .position(|&u| matches!(u, 47 | 92 | 63 | 35))
                .map_or(source.len(), |i| i + a);
            (Some(&source[a..b]), b.min(path_end))
        } else {
            (None, start)
        };
        let path = hierarchical.then(|| &source[path_start..path_end]);
        Self {
            source,
            scheme: colon.map(|i| &source[..i]),
            ssp: &source[start..end],
            authority,
            path,
            query: query_at.map(|i| &source[i + 1..end]),
            fragment: fragment_at.map(|i| &source[i + 1..]),
            hierarchical,
        }
    }
    fn user(&self) -> Part<'a> {
        let a = self.authority?;
        a.iter().rposition(|&u| u == 64).map(|i| &a[..i])
    }
    fn authority_host_port(&self) -> Option<(&'a [u16], Option<usize>)> {
        let a = self.authority?;
        let start = self.user().map_or(0, |u| u.len() + 1);
        let hp = &a[start..];
        // Android finds a port separator only if the suffix is all ASCII
        // digits. A closing IPv6 bracket is part of the encoded host.
        let port = hp
            .iter()
            .rposition(|&u| !(48..=57).contains(&u))
            .filter(|&i| hp[i] == 58);
        Some((hp, port))
    }
    fn host(&self) -> Part<'a> {
        let (host_port, port) = self.authority_host_port()?;
        Some(&host_port[..port.unwrap_or(host_port.len())])
    }
    fn port(&self) -> i32 {
        self.authority_host_port()
            .and_then(|(hp, port)| {
                let digits = &hp[port? + 1..];
                if digits.is_empty() {
                    return None;
                }
                digits.iter().try_fold(0i32, |v, &d| {
                    v.checked_mul(10)?.checked_add(i32::from(d - 48))
                })
            })
            .unwrap_or(-1)
    }
    fn last_segment(&self) -> Part<'a> {
        self.path?.rsplit(|&u| u == SLASH).find(|p| !p.is_empty())
    }
}
fn decode_units(encoded: &[u16]) -> Vec<u16> {
    fn digit(c: u16) -> Option<u8> {
        if (48..=57).contains(&c) {
            Some((c - 48) as u8)
        } else if (65..=70).contains(&c) {
            Some((c - 65 + 10) as u8)
        } else if (97..=102).contains(&c) {
            Some((c - 97 + 10) as u8)
        } else {
            None
        }
    }
    let mut decoded = Vec::with_capacity(encoded.len());
    let mut bytes = Vec::new();
    let flush = |decoded: &mut Vec<u16>, bytes: &mut Vec<u8>| {
        // Java's forgiving UTF-8 decoder consumes an encoded surrogate as
        // one malformed sequence, unlike Rust's lossiness for that sequence.
        let mut start = 0;
        let mut i = 0;
        while i + 2 < bytes.len() {
            if bytes[i] == 0xed
                && (0xa0..=0xbf).contains(&bytes[i + 1])
                && (0x80..=0xbf).contains(&bytes[i + 2])
            {
                decoded.extend(String::from_utf8_lossy(&bytes[start..i]).encode_utf16());
                decoded.push(0xfffd);
                i += 3;
                start = i;
            } else {
                i += 1;
            }
        }
        decoded.extend(String::from_utf8_lossy(&bytes[start..]).encode_utf16());
        bytes.clear();
    };
    let mut i = 0;
    // Android's tolerant decoder keeps '+' unchanged. Even malformed
    // percent sequences are consumed incrementally: a truncated escape
    // emits a replacement and stops; a non-hex digit emits a replacement
    // but leaves subsequent characters and the prior partial octet.
    while i < encoded.len() {
        if encoded[i] != 37 {
            flush(&mut decoded, &mut bytes);
            decoded.push(encoded[i]);
            i += 1;
            continue;
        }
        i += 1;
        let mut octet = 0u8;
        for _ in 0..2 {
            let Some(&unit) = encoded.get(i) else {
                flush(&mut decoded, &mut bytes);
                decoded.push(0xfffd);
                return decoded;
            };
            i += 1;
            if let Some(v) = digit(unit) {
                octet = octet * 16 + v;
            } else {
                flush(&mut decoded, &mut bytes);
                decoded.push(0xfffd);
                break;
            }
        }
        bytes.push(octet);
    }
    flush(&mut decoded, &mut bytes);
    decoded
}
pub(super) fn scheme_of(bytes: &[u8]) -> Result<Option<Vec<u8>>, &'static str> {
    let value = JavaString::from_storage(bytes).map_err(|_| "invalid URI text")?;
    Parts::parse(value.units()).scheme.map(storage).transpose()
}
fn storage(units: &[u16]) -> Result<Vec<u8>, &'static str> {
    JavaString::from_units(units)
        .map(|s| s.modified_utf8())
        .map_err(|_| "invalid or oversized URI text")
}
use super::{
    dispatch::{Call, Reply},
    reference::normalize,
};
fn text_part(part: Part<'_>, decode: bool) -> Result<Reply, &'static str> {
    let Some(part) = part else {
        return Ok(Reply::Bits(0));
    };
    if decode {
        Ok(Reply::String(storage(&decode_units(part))?))
    } else {
        Ok(Reply::String(storage(part)?))
    }
}
pub(super) fn method(
    call: &Call<'_>,
    kind: u32,
    name: &str,
    sig: &str,
    arg: impl Fn(usize) -> Result<u64, &'static str>,
) -> Result<Reply, &'static str> {
    if (kind, name, sig) == (4, "parse", "(Ljava/lang/String;)Landroid/net/Uri;") {
        let h = arg(0)?;
        if h == 0 {
            return Ok(Reply::Throw("java/lang/NullPointerException", "uriString"));
        }
        let text = call.string(h)?;
        let text = JavaString::from_storage(text).map_err(|_| "invalid URI string")?;
        return Ok(Reply::Object("Landroid/net/Uri;", text.modified_utf8()));
    }
    if (kind, name, sig) == (4, "decode", "(Ljava/lang/String;)Ljava/lang/String;") {
        let h = arg(0)?;
        if h == 0 {
            return Ok(Reply::Bits(0));
        }
        let input =
            JavaString::from_storage(call.string(h)?).map_err(|_| "invalid encoded URI text")?;
        return text_part(Some(input.units()), true);
    }
    let is_string = matches!(
        name,
        "toString"
            | "getScheme"
            | "getSchemeSpecificPart"
            | "getEncodedSchemeSpecificPart"
            | "getAuthority"
            | "getEncodedAuthority"
            | "getPath"
            | "getEncodedPath"
            | "getQuery"
            | "getEncodedQuery"
            | "getFragment"
            | "getEncodedFragment"
            | "getUserInfo"
            | "getEncodedUserInfo"
            | "getHost"
            | "getLastPathSegment"
    ) && kind == 0
        && sig == "()Ljava/lang/String;";
    let is_bool = kind == 3
        && sig == "()Z"
        && matches!(
            name,
            "isHierarchical" | "isOpaque" | "isRelative" | "isAbsolute"
        );
    let is_number = kind == 1 && sig == "()I" && matches!(name, "getPort" | "hashCode");
    let equals = (kind, name, sig) == (3, "equals", "(Ljava/lang/Object;)Z");
    if !(is_string || is_bool || is_number || equals) {
        return Ok(Reply::Unmatched);
    }
    let receiver = call.object(call.receiver)?;
    if normalize(std::str::from_utf8(&receiver.payload.name).map_err(|_| "invalid URI receiver")?)
        != URI
    {
        return Err("invalid URI receiver");
    }
    let source = JavaString::from_storage(call.store.text(receiver.identity))
        .map_err(|_| "invalid URI receiver text")?;
    let p = Parts::parse(source.units());
    if is_bool {
        return Ok(Reply::Bits(u64::from(match name {
            "isHierarchical" => p.hierarchical,
            "isOpaque" => !p.hierarchical,
            "isRelative" => p.scheme.is_none(),
            _ => p.scheme.is_some(),
        })));
    }
    if is_number {
        let n = if name == "getPort" {
            p.port() as u32
        } else {
            p.source.iter().fold(0u32, |hash, &u| {
                hash.wrapping_mul(31).wrapping_add(u32::from(u))
            })
        };
        return Ok(Reply::Bits(u64::from(n)));
    }
    if equals {
        let h = arg(0)?;
        if h == 0 {
            return Ok(Reply::Bits(0));
        }
        let other = call.object(h)?;
        let same = normalize(
            std::str::from_utf8(&other.payload.name).map_err(|_| "invalid URI argument type")?,
        ) == URI
            && JavaString::from_storage(call.store.text(other.identity))
                .is_ok_and(|other| other.units() == source.units());
        return Ok(Reply::Bits(u64::from(same)));
    }
    let (part, decode) = match name {
        "toString" => (Some(p.source), false),
        "getScheme" => (p.scheme, false),
        "getEncodedSchemeSpecificPart" => (Some(p.ssp), false),
        "getSchemeSpecificPart" => (Some(p.ssp), true),
        "getEncodedAuthority" => (p.authority, false),
        "getAuthority" => (p.authority, true),
        "getEncodedPath" => (p.path, false),
        "getPath" => (p.path, true),
        "getEncodedQuery" => (p.query, false),
        "getQuery" => (p.query, true),
        "getEncodedFragment" => (p.fragment, false),
        "getFragment" => (p.fragment, true),
        "getEncodedUserInfo" => (p.user(), false),
        "getUserInfo" => (p.user(), true),
        "getHost" => (p.host(), true),
        "getLastPathSegment" => (p.last_segment(), true),
        _ => return Ok(Reply::Unmatched),
    };
    text_part(part, decode)
}

#[test]
fn lexical_uri_distinguishes_absent_empty_opaque_and_percent_text() {
    let utf: Vec<_> = "https://u%40a@[::1]:8443/a%2Fb/?#".encode_utf16().collect();
    let p = Parts::parse(&utf);
    let s = |x: Part<'_>| x.map(String::from_utf16_lossy);
    assert!(p.hierarchical);
    assert_eq!(s(p.scheme).as_deref(), Some("https"));
    assert_eq!(s(p.host()).as_deref(), Some("[::1]"));
    assert_eq!(p.port(), 8443);
    assert_eq!(s(p.user()).as_deref(), Some("u%40a"));
    assert_eq!(s(p.path).as_deref(), Some("/a%2Fb/"));
    assert_eq!(p.query, Some(&[][..]));
    assert_eq!(p.fragment, Some(&[][..]));
    assert_eq!(
        String::from_utf16_lossy(&decode_units(p.last_segment().unwrap())),
        "a/b"
    );
    for (text, hier, authority, path, query) in [
        ("file:///a", true, Some(""), Some("/a"), None),
        ("//host?x", true, Some("host"), Some(""), Some("x")),
        ("scheme:", false, None, None, None),
        ("mailto:a%2Bb@example.org?x", false, None, None, Some("x")),
        ("foo?#", true, None, Some("foo"), Some("")),
        ("x#?y", true, None, Some("x"), None),
        ("", true, None, Some(""), None),
    ] {
        let units: Vec<_> = text.encode_utf16().collect();
        let x = Parts::parse(&units);
        assert_eq!(
            (x.hierarchical, s(x.authority), s(x.path), s(x.query)),
            (
                hier,
                authority.map(str::to_owned),
                path.map(str::to_owned),
                query.map(str::to_owned)
            ),
            "{text}"
        );
    }
    let encoded: Vec<_> = "%F0%9F%98%80+%00%".encode_utf16().collect();
    assert_eq!(decode_units(&encoded), vec![0xd83d, 0xde00, 43, 0, 0xfffd]);
    let malformed: Vec<_> = "%G1%1G%ED%A0%80".encode_utf16().collect();
    assert_eq!(
        decode_units(&malformed),
        vec![0xfffd, 0, 49, 0xfffd, 1, 0xfffd]
    );
}
#[test]
fn encode_standard_utf8_with_zero_and_supplementary_characters() {
    let bytes = JavaString::from_units(&[0, 0xd83d, 0xde00, 47, 32, 37])
        .unwrap()
        .modified_utf8();
    assert_eq!(encode(&bytes, b"/").unwrap(), b"%00%F0%9F%98%80/%20%25");
    assert!(encode(&[0xff], b"").is_none());
}
