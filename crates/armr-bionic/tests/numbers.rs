use armr_bionic::{Errno, GuestMemory, GuestSlice, Return, Services};
use armr_platform::SystemClocks;
#[test]
fn lp64_numbers_base_prefix_bounds_overflow_and_wide_endpointers() {
    let s = Services::new(SystemClocks);
    let t = s.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        base: 0x1000,
        data: &mut [0; 128],
        writable: true,
    };
    let parse = |name: &str, text: &[u8], base, m: &mut GuestSlice| {
        m.data[..80].fill(0);
        m.write(0x1000, text).unwrap();
        s.call(t, name, [0x1000, 0x1060, base, 0, 0, 0], m).unwrap()
    };
    let end = |m: &GuestSlice| u64::from_le_bytes(m.data[96..104].try_into().unwrap());
    let ok = |x0| Return {
        x0,
        set_errno: None,
    };
    assert_eq!(
        parse("strtol", b"  -0xFFz", 0, &mut m),
        ok((-255i64) as u64)
    );
    assert_eq!(end(&m), 0x1007);
    assert_eq!(parse("strtoll", b"0778", 0, &mut m), ok(63));
    assert_eq!(end(&m), 0x1003);
    assert_eq!(parse("strtol", b"0x", 0, &mut m), ok(0));
    assert_eq!(end(&m), 0x1001);
    assert_eq!(parse("strtol", b"   -", 10, &mut m), ok(0));
    assert_eq!(end(&m), 0x1000);
    assert_eq!(
        parse("strtoll", b"-9223372036854775808", 10, &mut m),
        ok(i64::MIN as u64)
    );
    assert_eq!(
        parse("strtol", b"999999999999999999999! ", 10, &mut m),
        Return {
            x0: i64::MAX as u64,
            set_errno: Some(Errno(34))
        }
    );
    assert_eq!(end(&m), 0x1015);
    assert_eq!(parse("strtoull", b"-1", 10, &mut m), ok(u64::MAX));
    assert_eq!(
        parse("strtoul", b"-18446744073709551616", 10, &mut m),
        Return {
            x0: u64::MAX,
            set_errno: Some(Errno(34))
        }
    );
    assert_eq!(
        parse("strtol", b"5", 1, &mut m),
        Return {
            x0: 0,
            set_errno: Some(Errno::INVAL)
        }
    );
    let wide = [32u32, 45, 49, 50, 51, 120, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    assert_eq!(parse("wcstoll", &wide, 10, &mut m), ok((-123i64) as u64));
    assert_eq!(end(&m), 0x1000 + 20);
    assert_eq!(s.call(t, "iswspace", [9, 0, 0, 0, 0, 0], &mut m), Ok(ok(1)));
}
