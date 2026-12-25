use armr_platform::calendar::{local, local_seconds, utc, utc_seconds};
#[test]
fn utc_normalizes_signed_dates_leap_centuries_and_rejects_tm_year_overflow() {
    let epoch = utc(0).unwrap();
    assert_eq!(
        (epoch.year, epoch.mon, epoch.mday, epoch.wday, epoch.yday),
        (70, 0, 1, 4, 0)
    );
    let prior = utc(-1).unwrap();
    assert_eq!(
        (prior.year, prior.mon, prior.mday, prior.hour, prior.min, prior.sec, prior.wday),
        (69, 11, 31, 23, 59, 59, 3)
    );
    let leap = utc(951782400).unwrap();
    assert_eq!(
        (leap.year, leap.mon, leap.mday, leap.yday),
        (100, 1, 29, 59)
    );
    let mut v = epoch;
    v.year = 0;
    v.mon = 1;
    v.mday = 29;
    let (_, normalized) = utc_seconds(v).unwrap();
    assert_eq!(
        (normalized.year, normalized.mon, normalized.mday),
        (0, 2, 1)
    );
    v.year = 100;
    v.mon = -1;
    v.mday = 32;
    v.hour = -1;
    v.min = 60;
    v.sec = -1;
    let (_, normalized) = utc_seconds(v).unwrap();
    assert_eq!(
        (
            normalized.year,
            normalized.mon,
            normalized.mday,
            normalized.hour,
            normalized.min,
            normalized.sec
        ),
        (99, 11, 31, 23, 59, 59)
    );
    for invalid in [i64::MAX, i64::MIN] {
        assert!(utc(invalid).is_err());
    }
}
#[test]
fn actual_local_time_roundtrip_respects_current_host_offset_and_dst() {
    for t in [951782400, 1704067200, 1719792000, 1735689600, 2147483648] {
        let wall = local(t).unwrap();
        let naive = utc_seconds(wall).unwrap().0;
        assert_eq!(naive - wall.utc_offset, t);
        assert_eq!(local_seconds(wall).unwrap().0, t);
    }
    #[cfg(target_os = "linux")]
    assert_eq!(local_seconds(local(-1).unwrap()).unwrap().0, -1);
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn deterministic_utc_and_normalization_match_native_libc() {
    use armr_platform::calendar::BrokenDown;
    #[repr(C)]
    struct Tm {
        fields: [i32; 9],
        offset: i64,
        zone: *const u8,
    }
    const _: () = assert!(std::mem::size_of::<Tm>() == 56);
    extern "C" {
        fn gmtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
        fn timegm(tm: *mut Tm) -> i64;
    }
    let mut seed = 91u64;
    let mut next = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 16) as i32
    };
    let fields = |v: BrokenDown| {
        [
            v.sec, v.min, v.hour, v.mday, v.mon, v.year, v.wday, v.yday, v.isdst,
        ]
    };
    for i in 0..1200 {
        let t = i64::from(next()) * 1000 + i;
        let mut wire = Tm {
            fields: [0; 9],
            offset: 0,
            zone: std::ptr::null(),
        };
        assert!(!unsafe { gmtime_r(&t, &mut wire) }.is_null());
        let got = utc(t).unwrap();
        assert_eq!(fields(got), wire.fields);
        assert_eq!(utc_seconds(got).unwrap().0, t);
        let mut dirty = got;
        dirty.mon = next() % 100;
        dirty.mday = next() % 300;
        dirty.hour = next() % 1000;
        dirty.min = next() % 10000;
        dirty.sec = next() % 50000;
        let mut native = Tm {
            fields: fields(dirty),
            offset: 0,
            zone: std::ptr::null(),
        };
        let expected = unsafe { timegm(&mut native) };
        let (actual, normalized) = utc_seconds(dirty).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(fields(normalized), native.fields);
    }
}
