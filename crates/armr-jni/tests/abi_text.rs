use armr_jni::abi::*;
use armr_jni::text::*;

#[test]
fn modified_nul_bmp_and_unpaired_surrogates() {
    let a = JavaString::from_units(&[0, 0x7f, 0x80, 0x800, 0xd800, 0x20ac, 0xdc00]).unwrap();
    let expected = [
        0xc0, 0x80, 0x7f, 0xc2, 0x80, 0xe0, 0xa0, 0x80, 0xed, 0xa0, 0x80, 0xe2, 0x82, 0xac, 0xed,
        0xb0, 0x80,
    ];
    assert_eq!(a.modified_utf8(), expected);
    assert_eq!(JavaString::from_modified_utf8(&expected).unwrap(), a);
    assert_eq!(JavaString::from_modified_utf8(&[]).unwrap().units(), &[]);
}

#[test]
fn legacy_utf8_input_emits_canonical_modified_utf8() {
    let a = JavaString::from_modified_utf8("🙂".as_bytes()).unwrap();
    assert_eq!(a.units(), &[0xd83d, 0xde42]);
    assert_eq!(a.modified_utf8(), &[0xed, 0xa0, 0xbd, 0xed, 0xb9, 0x82]);
}

#[test]
fn utflimits_and_malformed() {
    for bad in [
        &[0][..],
        &[0x80],
        &[0xc0, 0x81],
        &[0xc1, 0xbf],
        &[0xe0, 0x80, 0x80],
        &[0xf4, 0x90, 0x80, 0x80],
        &[0xf0, 0x80, 0x80, 0x80],
        &[0xed, 0x80],
        &[0xe1, 0xff, 0x80],
    ] {
        assert_eq!(
            JavaString::from_modified_utf8(bad),
            Err(TextError::InvalidEncoding)
        );
    }
    assert_eq!(JavaString::from_units(&[5; 4097]), Err(TextError::TooLong));
    assert_eq!(
        JavaString::from_modified_utf8(&[b'a'; 4097]),
        Err(TextError::TooLong)
    );
    assert_eq!(
        JavaString::from_units(&[0xfffd; 4096])
            .unwrap()
            .modified_utf8()
            .len(),
        12288
    );
}

#[test]
fn field_method_descriptors_and_slot_budget() {
    let t = method_signature("([[I[Ljava/lang/String;JD)Ljava/lang/Object;", false).unwrap();
    assert_eq!(t.parameters, ["[[I", "[Ljava/lang/String;", "J", "D"]);
    assert_eq!(t.returns, "Ljava/lang/Object;");
    for bad in [
        "(V)V",
        "([V)V",
        "(I",
        "()VJ",
        "()L;",
        "(L/x;)I",
        "(Ljava.lang.String;)J",
        "(Lj//k;)V",
        "(I)",
    ] {
        assert!(method_signature(bad, true).is_err(), "{bad}");
    }
    assert_eq!(field_kind("[[[J"), Ok(Kind::Object));
    assert!(field_kind("V").is_err());
    assert!(field_kind(&format!("{}I", "[".repeat(256))).is_err());
    let d = format!("({})V", "I".repeat(255));
    assert!(method_signature(&d, true).is_ok());
    assert!(method_signature(&d, false).is_err());
}

struct Mem([u8; 192]);
impl ReadGuest for Mem {
    fn read(&self, a: u64, b: &mut [u8]) -> bool {
        let Ok(start) = usize::try_from(a) else {
            return false;
        };
        let Some(end) = start.checked_add(b.len()) else {
            return false;
        };
        let Some(slice) = self.0.get(start..end) else {
            return false;
        };
        b.copy_from_slice(slice);
        true
    }
}
impl Mem {
    fn set(&mut self, a: usize, b: &[u8]) {
        self.0[a..a + b.len()].copy_from_slice(b);
    }
}

#[test]
fn aarch64_variadic_mixed_banks_and_spill() {
    let mut m = Mem([0; 192]);
    m.set(8, &144u64.to_le_bytes());
    m.set(16, &96u64.to_le_bytes());
    m.set(24, &64u64.to_le_bytes());
    m.set(32, &(-8i32).to_le_bytes());
    m.set(36, &(-16i32).to_le_bytes());
    m.set(48, &3.5f64.to_le_bytes());
    m.set(88, &0x55667788_u64.to_le_bytes());
    m.set(144, &(-5i64).to_le_bytes());
    m.set(152, &(-2.0f64).to_le_bytes());
    let sig = method_signature("(FIJD)V", true).unwrap();
    let args = read_varargs(&m, 8, &sig).unwrap();
    assert_eq!(
        args.iter().map(|a| a.bits).collect::<Vec<_>>(),
        vec![
            3.5f32.to_bits() as u64,
            0x55667788,
            (-5i64) as u64,
            (-2.0f64).to_bits()
        ]
    );
}

#[test]
fn a_form_never_promotes_float() {
    let sig = method_signature("(FC)V", false).unwrap();
    let mut m = Mem([0; 192]);
    m.set(8, &2.5f32.to_le_bytes());
    m.set(12, &u32::MAX.to_le_bytes());
    m.set(16, &0x11_20ac_u64.to_le_bytes());
    let a = read_jvalues(&m, 8, &sig).unwrap();
    assert_eq!(a[0].bits, 2.5f32.to_bits() as u64);
    assert_eq!(a[1].bits, 0x20ac);
    assert_eq!(read_jvalues(&m, 0, &sig), Err(AbiError::Bounds));
    assert!(read_jvalues(&m, 0, &method_signature("()V", true).unwrap())
        .unwrap()
        .is_empty());
    assert_eq!(read_jvalues(&m, u64::MAX, &sig), Err(AbiError::Bounds));
}

#[test]
fn invalid_offsets_do_not_read_or_wrap() {
    let sig = method_signature("(I)V", true).unwrap();
    let mut m = Mem([0; 192]);
    for offset in [8, -7, -72] {
        m.set(32, &i32::to_le_bytes(offset));
        assert_eq!(read_varargs(&m, 8, &sig), Err(AbiError::InvalidVaList));
    }
    m.set(32, &(-8i32).to_le_bytes());
    assert_eq!(read_varargs(&m, 8, &sig), Err(AbiError::Bounds));
    assert_eq!(read_varargs(&m, u64::MAX, &sig), Err(AbiError::Bounds));
}
