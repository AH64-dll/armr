//! Locale-independent English calendar text, with Android LP64 tm values.
use crate::{Call, Outcome};
use armr_bionic::{decode_tm, encode_tm};
use armr_platform::calendar::{self, BrokenDown};
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
fn word(text: &[u8], names: &[&str]) -> Option<(i32, usize)> {
    for (i, name) in names.iter().enumerate() {
        for n in [name.len(), 3] {
            if text
                .get(..n)
                .is_some_and(|s| s.eq_ignore_ascii_case(&name.as_bytes()[..n]))
            {
                return Some((i as i32, n));
            }
        }
    }
    None
}
fn composite(code: u8) -> Option<&'static [u8]> {
    Some(match code {
        b'F' => b"%Y-%m-%d",
        b'T' | b'X' => b"%H:%M:%S",
        b'D' | b'x' => b"%m/%d/%y",
        b'R' => b"%H:%M",
        b'r' => b"%I:%M:%S %p",
        b'c' => b"%a %b %e %T %Y",
        _ => return None,
    })
}
fn parse(text: &[u8], fmt: &[u8], v: &mut BrokenDown) -> Option<usize> {
    let mut i = 0;
    let mut format = fmt.iter().copied();
    while let Some(f) = format.next() {
        if f.is_ascii_whitespace() {
            while text.get(i).is_some_and(u8::is_ascii_whitespace) {
                i += 1
            }
            continue;
        }
        if f != b'%' {
            if text.get(i) != Some(&f) {
                return None;
            }
            i += 1;
            continue;
        }
        let code = format.next()?;
        if let Some(sub) = composite(code) {
            i += parse(&text[i..], sub, v)?;
            continue;
        }
        match code {
            b'%' => {
                if text.get(i) != Some(&b'%') {
                    return None;
                }
                i += 1
            }
            b'n' | b't' => {
                while text.get(i).is_some_and(u8::is_ascii_whitespace) {
                    i += 1
                }
            }
            b'a' | b'A' => {
                let (n, len) = word(&text[i..], &DAYS)?;
                v.wday = n;
                i += len
            }
            b'b' | b'B' | b'h' => {
                let (n, len) = word(&text[i..], &MONTHS)?;
                v.mon = n;
                i += len
            }
            b'p' => {
                let suffix = text.get(i..i + 2)?;
                if suffix.eq_ignore_ascii_case(b"PM") {
                    v.hour = v.hour % 12 + 12
                } else if suffix.eq_ignore_ascii_case(b"AM") {
                    v.hour %= 12
                } else {
                    return None;
                }
                i += 2;
            }
            b'Z' => {
                while text.get(i).is_some_and(u8::is_ascii_alphabetic) {
                    i += 1
                }
            }
            _ => {
                if code == b'e' && text.get(i) == Some(&b' ') {
                    i += 1
                }
                let width = match code {
                    b'Y' => 4,
                    b'j' => 3,
                    b'w' => 1,
                    _ => 2,
                };
                let start = i;
                let mut n = 0;
                while i - start < width && text.get(i).is_some_and(u8::is_ascii_digit) {
                    n = n * 10 + i32::from(text[i] - b'0');
                    i += 1
                }
                if start == i {
                    return None;
                }
                match code {
                    b'Y' => v.year = n - 1900,
                    b'y' => v.year = if n < 69 { n + 100 } else { n },
                    b'm' if (1..=12).contains(&n) => v.mon = n - 1,
                    b'd' | b'e' if (1..=31).contains(&n) => v.mday = n,
                    b'H' if n < 24 => v.hour = n,
                    b'I' if (1..=12).contains(&n) => v.hour = n % 12,
                    b'M' if n < 60 => v.min = n,
                    b'S' if n <= 60 => v.sec = n,
                    b'j' if (1..=366).contains(&n) => v.yday = n - 1,
                    b'w' if n < 7 => v.wday = n,
                    _ => return None,
                }
            }
        }
    }
    Some(i)
}
fn format_time(fmt: &[u8], v: &BrokenDown) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut f = fmt.iter().copied();
    let year = i64::from(v.year) + 1900;
    while let Some(ch) = f.next() {
        if ch != b'%' {
            bytes.push(ch);
            continue;
        }
        let code = f.next()?;
        if let Some(sub) = composite(code) {
            bytes.extend(format_time(sub, v)?);
            continue;
        }
        let s = match code {
            b'%' => "%".into(),
            b't' => "\t".into(),
            b'n' => "\n".into(),
            b'a' => DAYS.get(v.wday as usize)?[..3].into(),
            b'A' => DAYS.get(v.wday as usize)?.to_string(),
            b'b' | b'h' => MONTHS.get(v.mon as usize)?[..3].into(),
            b'B' => MONTHS.get(v.mon as usize)?.to_string(),
            b'Y' => format!("{year:04}"),
            b'C' => format!("{:02}", year.div_euclid(100)),
            b'y' => format!("{:02}", year.rem_euclid(100)),
            b'm' => format!("{:02}", i64::from(v.mon) + 1),
            b'd' => format!("{:02}", v.mday),
            b'e' => format!("{:2}", v.mday),
            b'H' => format!("{:02}", v.hour),
            b'I' => format!("{:02}", (v.hour.rem_euclid(12) + 11) % 12 + 1),
            b'M' => format!("{:02}", v.min),
            b'S' => format!("{:02}", v.sec),
            b'p' => if v.hour < 12 { "AM" } else { "PM" }.into(),
            b'j' => format!("{:03}", i64::from(v.yday) + 1),
            b'w' => v.wday.to_string(),
            b'u' => if v.wday == 0 { 7 } else { v.wday }.to_string(),
            b'U' | b'W' => {
                let start = if code == b'U' { 0 } else { 1 };
                let day = (i64::from(v.wday) - start).rem_euclid(7);
                format!("{:02}", (i64::from(v.yday) + 7 - day) / 7)
            }
            b'z' => {
                let m = v.utc_offset.unsigned_abs() / 60;
                format!(
                    "{}{:02}{:02}",
                    if v.utc_offset < 0 { '-' } else { '+' },
                    m / 60,
                    m % 60
                )
            }
            b'Z' => if v.utc_offset == 0 { "UTC" } else { "" }.into(),
            _ => return None,
        };
        bytes.extend(s.as_bytes());
    }
    Some(bytes)
}
pub(super) fn dispatch(c: &mut Call, name: &str) -> Outcome {
    let (h, a, b, d) = (c.host, c.x(0), c.x(1), c.x(2));
    let mut data = [0; 56];
    match name {
        "strptime" => {
            let (Some(text), Some(fmt)) = (h.string(a, 4096), h.string(b, 4096)) else {
                return c.ret(0);
            };
            if d == 0 || !h.read(d, &mut data) {
                return c.ret(0);
            }
            let mut tm = decode_tm(&data);
            let Some(n) = parse(&text, &fmt, &mut tm) else {
                return c.ret(0);
            };
            data[..36].copy_from_slice(&encode_tm(tm)[..36]);
            if !h.write(d, &data) {
                return c.ret(0);
            }
            c.ret(a.checked_add(n as u64).unwrap_or(0))
        }
        "strftime" | "strftime_l" => {
            if a == 0 || b == 0 || !h.read(c.x(3), &mut data) {
                return c.ret(0);
            }
            let Some(mut bytes) = h
                .string(d, 4096)
                .and_then(|fmt| format_time(&fmt, &decode_tm(&data)))
            else {
                return c.ret(0);
            };
            let n = bytes.len() as u64;
            if n >= b {
                return c.ret(0);
            }
            bytes.push(0);
            if !h.write(a, &bytes) {
                return Err("bionic strftime output is invalid".into());
            }
            c.ret(n)
        }
        "mktime" => {
            if a == 0 || !h.read(a, &mut data) {
                return super::fail(c, 14);
            }
            let Ok((seconds, tm)) = calendar::local_seconds(decode_tm(&data)) else {
                return super::fail(c, 75);
            };
            if !h.write(a, &encode_tm(tm)) {
                return super::fail(c, 14);
            }
            c.ret(seconds as u64)
        }
        _ => {
            let mut input = [0; 8];
            if a == 0 || !h.read(a, &mut input) {
                h.set_errno(14);
                return c.ret(0);
            }
            let seconds = i64::from_le_bytes(input);
            let tm = if name == "localtime" {
                calendar::local(seconds)
            } else {
                calendar::utc(seconds)
            };
            let Ok(tm) = tm else {
                h.set_errno(75);
                return c.ret(0);
            };
            let id = h.thread_id().ok_or("thread not attached")?;
            let state = h
                .time()
                .ok_or("calendar unavailable")?
                .results
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let addr = *state
                .slots
                .get(&id)
                .ok_or("current thread has no guest localtime result")?;
            if !h.write(addr, &encode_tm(tm)) {
                h.set_errno(14);
                return Err("guest localtime result storage is invalid".into());
            }
            c.ret(addr)
        }
    }
}

#[cfg(all(test, unix))]
#[test]
fn year_and_meridiem_agree_with_libc() {
    use crate::testing::{oracle, Guest};
    let g = Guest::new();
    let p = g.data;
    for text in [
        "1969-12-31 11:59:59 PM",
        "2000-02-29 12:34:56 AM",
        "2024-03-01 12:00:00 PM",
    ] {
        let fmt = "%Y-%m-%d %I:%M:%S %p";
        g.write(p, format!("{text}!\0").as_bytes());
        g.write(p + 64, format!("{fmt}\0").as_bytes());
        assert_eq!(
            g.call("strptime", &[p, p + 64, p + 128]),
            p + text.len() as u64
        );
        let (year, hour) = oracle::parse_calendar(text, fmt);
        let tm = decode_tm(&g.bytes(p + 128, 56).try_into().unwrap());
        assert_eq!((tm.year, tm.hour), (year, hour));
        assert_eq!(
            g.call("strftime", &[p + 256, 64, p + 64, p + 128]),
            text.len() as u64
        );
        assert_eq!(g.bytes(p + 256, text.len() as u64), text.as_bytes());
    }
}
