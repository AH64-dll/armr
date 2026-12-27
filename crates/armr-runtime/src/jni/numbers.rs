//! Java integer wrapper conversions use two's-complement narrowing.
pub fn boxed(class: &str, signature: &str, raw: u64) -> Option<Vec<u8>> {
    Some(
        match (class, signature) {
            ("java/lang/Long", "(J)Ljava/lang/Long;") => (raw as i64).to_string(),
            ("java/lang/Integer", "(I)Ljava/lang/Integer;") => (raw as i32).to_string(),
            _ => return None,
        }
        .into_bytes(),
    )
}
pub fn parse(class: &str, bytes: &[u8]) -> Option<i64> {
    let decimal = std::str::from_utf8(bytes).ok()?;
    match class {
        "java/lang/Long" => decimal.parse().ok(),
        "java/lang/Integer" => decimal.parse::<i32>().ok().map(i64::from),
        _ => None,
    }
}
#[test]
fn integer_wraps_once_and_rejects_malformed_numbers() {
    assert_eq!(
        boxed("java/lang/Integer", "(I)Ljava/lang/Integer;", 0xffff_ffff).unwrap(),
        b"-1"
    );
    assert_eq!(parse("java/lang/Integer", b"-1"), Some(-1));
    assert_eq!(
        parse("java/lang/Long", b"-9223372036854775808"),
        Some(i64::MIN)
    );
    assert_eq!(parse("java/lang/Integer", b"2147483648"), None);
    assert_eq!(parse("java/lang/Long", b"12x"), None);
}
