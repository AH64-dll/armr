//! Java string indices, hashes and comparisons use UTF-16 code units.
use armr_jni::text::JavaString;

pub fn scalar(value: &[u8], name: &str) -> Option<u64> {
    let string = JavaString::from_storage(value).ok()?;
    let units = string.units();
    Some(match name {
        "length" => units.len() as u64,
        "isEmpty" => u64::from(units.is_empty()),
        "hashCode" => units
            .iter()
            .fold(0u32, |h, &ch| h.wrapping_mul(31).wrapping_add(ch.into()))
            .into(),
        _ => return None,
    })
}

use super::{
    dispatch::{Call, Reply},
    reference::normalize,
};

/// Indices and returned data are Java UTF-16 units, including unpaired
/// surrogates. The JNI compatibility store supports legacy ordinary UTF-8
/// and canonical modified UTF-8, so never compare those encodings directly.
pub(super) fn same(a: &[u8], b: &[u8]) -> Option<bool> {
    Some(JavaString::from_storage(a).ok()?.units() == JavaString::from_storage(b).ok()?.units())
}

pub(super) fn method(
    call: &Call<'_>,
    kind: u32,
    name: &str,
    sig: &str,
    arg: impl Fn(usize) -> Result<u64, &'static str>,
) -> Result<Reply, &'static str> {
    use Reply::*;
    // Only exact implemented signatures reach the expensive UTF-16 decode.
    match (kind, name, sig) {
        (1, "charAt", "(I)C")
        | (1, "codePointAt" | "codePointBefore", "(I)I")
        | (1, "compareTo", "(Ljava/lang/String;)I")
        | (0, "substring", "(I)Ljava/lang/String;" | "(II)Ljava/lang/String;")
        | (0, "subSequence", "(II)Ljava/lang/CharSequence;")
        | (0, "concat", "(Ljava/lang/String;)Ljava/lang/String;")
        | (3, "startsWith", "(Ljava/lang/String;)Z" | "(Ljava/lang/String;I)Z")
        | (3, "endsWith", "(Ljava/lang/String;)Z")
        | (1, "indexOf", "(I)I" | "(II)I") => {}
        _ => return Ok(Unmatched),
    }
    let s =
        JavaString::from_storage(call.string(call.receiver)?).map_err(|_| "invalid Java string")?;
    let a = s.units();
    let index = |i| -> Result<usize, &'static str> { Ok(arg(i)? as u32 as usize) };
    const RANGE: Reply = Throw(
        "java/lang/StringIndexOutOfBoundsException",
        "String index outside UTF-16 length",
    );
    const NULL: Reply = Throw("java/lang/NullPointerException", "Null String argument");
    const OOM: Reply = Throw("java/lang/OutOfMemoryError", "String result too large");
    let high = |u| (0xd800..=0xdbff).contains(&u);
    let low = |u| (0xdc00..=0xdfff).contains(&u);
    let combine =
        |h: u16, l: u16| 0x10000 + ((u32::from(h) - 0xd800) << 10) + (u32::from(l) - 0xdc00);
    let codepoint = |at: usize| -> Option<u32> {
        let unit = *a.get(at)?;
        Some(if high(unit) {
            a.get(at + 1)
                .filter(|&&v| low(v))
                .map_or(unit.into(), |&v| combine(unit, v))
        } else {
            unit.into()
        })
    };
    let bits_int = |n: i32| Bits(u64::from(n as u32));
    match name {
        "charAt" => Ok(a.get(index(0)?).map_or(RANGE, |&unit| Bits(unit.into()))),
        "codePointAt" => Ok(codepoint(index(0)?).map_or(RANGE, |v| Bits(v.into()))),
        "codePointBefore" => {
            let n = index(0)?;
            if n == 0 || n > a.len() {
                return Ok(RANGE);
            }
            let unit = a[n - 1];
            Ok(Bits(if low(unit) && n >= 2 && high(a[n - 2]) {
                combine(a[n - 2], unit).into()
            } else {
                unit.into()
            }))
        }
        "substring" | "subSequence" => {
            let start = index(0)?;
            let end = if sig.starts_with("(II)") {
                index(1)?
            } else {
                a.len()
            };
            if start > end || end > a.len() {
                return Ok(RANGE);
            }
            if start == 0 && end == a.len() {
                return Ok(LocalAlias(call.receiver));
            }
            Ok(JavaString::from_units(&a[start..end]).map_or(OOM, |v| String(v.modified_utf8())))
        }
        "indexOf" => {
            // Java int argument is a Unicode code point; negative and out
            // of range values never match. Search UTF-16, not UTF-8 bytes.
            let v = arg(0)? as u32;
            let start = if sig == "(II)I" {
                (arg(1)? as i32).max(0) as usize
            } else {
                0
            };
            let result = if v > 0x10ffff || start >= a.len() {
                None
            } else if v <= 0xffff {
                a[start..].iter().position(|&u| u == v as u16)
            } else {
                let n = v - 0x10000;
                let pair = [0xd800 + (n >> 10) as u16, 0xdc00 + (n & 1023) as u16];
                a[start..].windows(2).position(|w| w == pair)
            };
            Ok(bits_int(
                result.map_or(-1, |offset| (offset + start) as i32),
            ))
        }
        _ => {
            let handle = arg(0)?;
            if handle == 0 {
                return Ok(NULL);
            }
            let entry = call.object(handle)?;
            let receiver_class = std::str::from_utf8(&entry.payload.name).unwrap_or("");
            if normalize(receiver_class) != "java/lang/String" {
                return Err("invalid String argument");
            }
            let t = JavaString::from_storage(call.store.text(entry.identity))
                .map_err(|_| "invalid String argument")?;
            let b = t.units();
            match name {
                "compareTo" => Ok(bits_int(
                    a.iter()
                        .zip(b)
                        .find_map(|(&x, &y)| (x != y).then_some(i32::from(x) - i32::from(y)))
                        .unwrap_or(a.len() as i32 - b.len() as i32),
                )),
                "startsWith" => {
                    let at = if sig == "(Ljava/lang/String;I)Z" {
                        index(1)?
                    } else {
                        0
                    };
                    Ok(Bits(u64::from(
                        a.get(at..).is_some_and(|tail| tail.starts_with(b)),
                    )))
                }
                "endsWith" => Ok(Bits(u64::from(a.ends_with(b)))),
                "concat" => {
                    if b.is_empty() {
                        return Ok(LocalAlias(call.receiver));
                    }
                    let mut units = Vec::new();
                    let Some(length) = a.len().checked_add(b.len()) else {
                        return Ok(OOM);
                    };
                    if length > armr_jni::text::MAX_UTF16_UNITS
                        || units.try_reserve_exact(length).is_err()
                    {
                        return Ok(OOM);
                    }
                    units.extend_from_slice(a);
                    units.extend_from_slice(b);
                    Ok(JavaString::from_units(&units).map_or(OOM, |v| String(v.modified_utf8())))
                }
                _ => Ok(Unmatched),
            }
        }
    }
}
#[test]
fn hash_uses_java_units_and_wraps() {
    let encoded = JavaString::from_units(&[65, 0, 0xd83d, 0xde00, 0xd800])
        .unwrap()
        .modified_utf8();
    assert_eq!(scalar(&encoded, "length"), Some(5));
    assert_eq!(scalar(b"hello world", "hashCode"), Some(1794106052));
    assert_eq!(scalar(b"", "isEmpty"), Some(1));
    assert_eq!(scalar(&[0xc2], "length"), None);
}
