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
#[test]
fn encode_standard_utf8_with_zero_and_supplementary_characters() {
    let bytes = JavaString::from_units(&[0, 0xd83d, 0xde00, 47, 32, 37])
        .unwrap()
        .modified_utf8();
    assert_eq!(encode(&bytes, b"/").unwrap(), b"%00%F0%9F%98%80/%20%25");
    assert!(encode(&[0xff], b"").is_none());
}
