//! Calendar conversion separated from Android's serialized struct tm.
//! UTC is deterministic proleptic Gregorian; local conversion uses actual
//! host timezone rules, never a fabricated Android timezone or a host pointer.
use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokenDown {
    pub sec: i32,
    pub min: i32,
    pub hour: i32,
    pub mday: i32,
    pub mon: i32,  // January = 0
    pub year: i32, // years since 1900
    pub wday: i32, // Sunday = 0
    pub yday: i32,
    pub isdst: i32,
    pub utc_offset: i64,
}
fn range_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "calendar outside representable range",
    )
}

/// Day number from 1970-01-01. Inputs are an actual year, month 1..12 and
/// arbitrary signed day; the day is relative to that month's first day.
fn days_from_civil(year: i128, month: i128, day: i128) -> i128 {
    let y = year - i128::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let shifted = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * shifted + 2) / 5 + day - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
fn civil_from_days(days: i128) -> (i128, i128, i128) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let shifted = (5 * doy + 2) / 153;
    let day = doy - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    (yoe + era * 400 + i128::from(month <= 2), month, day)
}
/// Convert signed POSIX seconds, refusing tm_year overflow rather than wrapping.
pub fn utc(seconds: i64) -> io::Result<BrokenDown> {
    let days = i128::from(seconds).div_euclid(86400);
    let clock = seconds.rem_euclid(86400);
    let (year, month, day) = civil_from_days(days);
    Ok(BrokenDown {
        sec: (clock % 60) as i32,
        min: (clock / 60 % 60) as i32,
        hour: (clock / 3600) as i32,
        mday: day as i32,
        mon: month as i32 - 1,
        year: i32::try_from(year - 1900).map_err(|_| range_error())?,
        wday: (days + 4).rem_euclid(7) as i32,
        yday: (days - days_from_civil(year, 1, 1)) as i32,
        isdst: 0,
        utc_offset: 0,
    })
}
/// timegm's calendar normalization including arbitrary signed month/day/hour.
/// Ignore caller's weekday/year-day/offset, recompute all values after conversion.
pub fn utc_seconds(value: BrokenDown) -> io::Result<(i64, BrokenDown)> {
    let months = i128::from(value.mon);
    let year = i128::from(value.year) + 1900 + months.div_euclid(12);
    let month = months.rem_euclid(12) + 1;
    let days = days_from_civil(year, month, i128::from(value.mday));
    let total = days * 86400
        + i128::from(value.hour) * 3600
        + i128::from(value.min) * 60
        + i128::from(value.sec);
    let seconds = i64::try_from(total).map_err(|_| range_error())?;
    Ok((seconds, utc(seconds)?))
}

#[cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]
mod native {
    use super::*;
    use std::os::raw::{c_char, c_long};
    #[repr(C)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        mday: i32,
        mon: i32,
        year: i32,
        wday: i32,
        yday: i32,
        isdst: i32,
        offset: c_long,
        zone: *const c_char,
    }
    const _: () = assert!(std::mem::size_of::<Tm>() == 56);
    impl From<BrokenDown> for Tm {
        fn from(v: BrokenDown) -> Self {
            Self {
                sec: v.sec,
                min: v.min,
                hour: v.hour,
                mday: v.mday,
                mon: v.mon,
                year: v.year,
                wday: v.wday,
                yday: v.yday,
                isdst: v.isdst,
                offset: 0,
                zone: std::ptr::null(),
            }
        }
    }
    impl From<Tm> for BrokenDown {
        fn from(v: Tm) -> Self {
            Self {
                sec: v.sec,
                min: v.min,
                hour: v.hour,
                mday: v.mday,
                mon: v.mon,
                year: v.year,
                wday: v.wday,
                yday: v.yday,
                isdst: v.isdst,
                utc_offset: v.offset,
            }
        }
    }
    impl Tm {
        fn zero() -> Self {
            Self {
                sec: 0,
                min: 0,
                hour: 0,
                mday: 0,
                mon: 0,
                year: 0,
                wday: 0,
                yday: 0,
                isdst: 0,
                offset: 0,
                zone: std::ptr::null(),
            }
        }
    }
    extern "C" {
        fn localtime_r(input: *const i64, result: *mut Tm) -> *mut Tm;
        fn mktime(input: *mut Tm) -> i64;
        fn __errno_location() -> *mut i32;
    }
    pub fn local(seconds: i64) -> io::Result<BrokenDown> {
        let mut result = Tm::zero();
        // libc's LP64 struct layout verified above; inputs and outputs are
        // uniquely borrowed host objects, tzname pointer never dereferenced.
        if unsafe { localtime_r(&seconds, &mut result) }.is_null() {
            Err(range_error())
        } else {
            Ok(result.into())
        }
    }
    pub fn local_seconds(value: BrokenDown) -> io::Result<(i64, BrokenDown)> {
        // Normalize wild signed fields before crossing into native code; libc
        // still decides local-time/DST ambiguity from the caller's DST request.
        let mut normalized = utc_seconds(value)?.1;
        normalized.isdst = value.isdst.signum();
        let mut v = Tm::from(normalized);
        // mktime uses -1 both for an error and the valid instant before epoch.
        // errno is thread-local native scratch; it is not a guest pointer.
        let (seconds, errno) = unsafe {
            let native_errno = __errno_location();
            let before = *native_errno;
            *native_errno = 0;
            let s = mktime(&mut v);
            let e = *native_errno;
            *native_errno = before;
            (s, e)
        };
        if seconds == -1 && errno != 0 {
            Err(range_error())
        } else {
            Ok((seconds, v.into()))
        }
    }
}

// Both the MSVC and the LLVM-MinGW (gnullvm) targets use the Universal CRT.
#[cfg(all(
    windows,
    target_arch = "x86_64",
    any(target_env = "msvc", target_abi = "llvm")
))]
mod native {
    use super::*;
    #[repr(C)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        mday: i32,
        mon: i32,
        year: i32,
        wday: i32,
        yday: i32,
        isdst: i32,
    }
    const _: () = assert!(std::mem::size_of::<Tm>() == 36);
    impl From<BrokenDown> for Tm {
        fn from(v: BrokenDown) -> Self {
            Self {
                sec: v.sec,
                min: v.min,
                hour: v.hour,
                mday: v.mday,
                mon: v.mon,
                year: v.year,
                wday: v.wday,
                yday: v.yday,
                isdst: v.isdst,
            }
        }
    }
    impl From<Tm> for BrokenDown {
        fn from(v: Tm) -> Self {
            Self {
                sec: v.sec,
                min: v.min,
                hour: v.hour,
                mday: v.mday,
                mon: v.mon,
                year: v.year,
                wday: v.wday,
                yday: v.yday,
                isdst: v.isdst,
                utc_offset: 0,
            }
        }
    }
    #[link(name = "ucrt")]
    extern "C" {
        fn _localtime64_s(output: *mut Tm, input: *const i64) -> i32;
        fn _mktime64(input: *mut Tm) -> i64;
    }
    pub fn local(seconds: i64) -> io::Result<BrokenDown> {
        // UCRT localtime64 supports the platform's non-negative 64-bit range.
        // Pre-epoch UTC remains available through pure utc(); do not fake local.
        if seconds < 0 || utc(seconds)?.year > 1100 {
            return Err(range_error());
        }
        let mut tm = Tm::from(utc(0)?);
        if unsafe { _localtime64_s(&mut tm, &seconds) } != 0 {
            return Err(range_error());
        }
        let mut value = BrokenDown::from(tm);
        value.utc_offset = utc_seconds(value)?
            .0
            .checked_sub(seconds)
            .ok_or_else(range_error)?;
        Ok(value)
    }
    pub fn local_seconds(value: BrokenDown) -> io::Result<(i64, BrokenDown)> {
        let mut normalized = utc_seconds(value)?.1;
        if !(70..=1100).contains(&normalized.year) {
            return Err(range_error());
        }
        normalized.isdst = value.isdst.signum();
        let mut tm = Tm::from(normalized);
        let seconds = unsafe { _mktime64(&mut tm) };
        if seconds < 0 {
            return Err(range_error());
        }
        Ok((seconds, local(seconds)?))
    }
}

#[cfg(not(any(
    all(
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ),
    all(
        windows,
        target_arch = "x86_64",
        any(target_env = "msvc", target_abi = "llvm")
    )
)))]
mod native {
    use super::*;
    pub fn local(_: i64) -> io::Result<BrokenDown> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn local_seconds(_: BrokenDown) -> io::Result<(i64, BrokenDown)> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
pub use native::{local, local_seconds};
