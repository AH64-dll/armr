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
