//! `strtol`, `strtod` and relatives, and integer division pairs.
use crate::call::{Call, Outcome};
use armr_bionic::{numbers, GuestSlice};

const FAULT: i32 = 14;
const INVALID: i32 = 22;
const RANGE: i32 = 34;
/// Longest number text, including leading white space.
const TEXT: u64 = 4096;

/// A parsed number: its value, the characters used (0 when there is none),
/// and whether it was out of range.
#[derive(Debug)]
pub struct Parsed<T> {
    pub value: T,
    pub used: usize,
    pub range: bool,
}

/// `strtol`/`strtoul` on host-side text of `width`-byte characters. The base
/// has been checked.
pub fn integer(text: &[u8], width: u64, base: u32, unsigned: bool) -> Parsed<u64> {
    let mut data = text.to_vec();
    data.resize(text.len() + 2 * width as usize, 0);
    let memory = GuestSlice {
        base: 1,
        data: &mut data,
        writable: false,
    };
    let (value, end, range) =
        numbers::parse(&memory, 1, width, base, unsigned).unwrap_or((0, 1, false));
    Parsed {
        value,
        used: ((end - 1) / width) as usize,
        range,
    }
}

fn digits(text: &[u8], hex: bool) -> usize {
    text.iter()
        .take_while(|b| {
            if hex {
                b.is_ascii_hexdigit()
            } else {
                b.is_ascii_digit()
            }
        })
        .count()
}
/// Length of the number `[digits][.digits][exponent]` at the start of `text`.
fn float_length(text: &[u8], hex: bool) -> usize {
    let whole = digits(text, hex);
    let mut length = whole;
    if text.get(length) == Some(&b'.') {
        let fraction = digits(&text[length + 1..], hex);
        if whole + fraction == 0 {
            return 0;
        }
        length += 1 + fraction;
    }
    if length == 0 {
        return 0;
    }
    let marker = if hex { b'p' } else { b'e' };
    if text
        .get(length)
        .is_some_and(|b| b.eq_ignore_ascii_case(&marker))
    {
        let sign = usize::from(matches!(text.get(length + 1), Some(b'+' | b'-')));
        let exponent = digits(&text[length + 1 + sign..], false);
        if exponent > 0 {
            length += 1 + sign + exponent;
        }
    }
    length
}
fn hex_value(text: &[u8], mantissa: u32, least: i64) -> f64 {
    let lower = text.to_ascii_lowercase();
    let mut parts = lower.splitn(2, |&b| b == b'p');
    let number = parts.next().unwrap_or_default();
    let exponent = parts.next().map_or(0, |e| {
        let text = std::str::from_utf8(e).unwrap_or("0");
        text.parse::<i64>().unwrap_or(if text.starts_with('-') {
            -(1 << 40)
        } else {
            1 << 40
        })
    });
    // Collect 60 significant bits and remember whether anything was lost.
    let (mut bits, mut scale, mut sticky, mut fraction) = (0u64, exponent, false, false);
    for &digit in number {
        if digit == b'.' {
            fraction = true;
            continue;
        }
        let value = u64::from((digit as char).to_digit(16).unwrap_or(0));
        if bits >> 56 == 0 {
            bits = (bits << 4) | value;
            scale -= if fraction { 4 } else { 0 };
        } else {
            sticky |= value != 0;
            scale += if fraction { 0 } else { 4 };
        }
    }
    if bits == 0 {
        return 0.0;
    }
    // Round once, to the precision left at this magnitude.
    let top = 63 - i64::from(bits.leading_zeros());
    let keep = i64::from(mantissa).min(top + scale - least + 1);
    let drop = top + 1 - keep;
    if drop > 0 {
        if drop > 62 {
            return 0.0;
        }
        let rest = bits & ((1 << drop) - 1);
        let half = 1u64 << (drop - 1);
        bits >>= drop;
        if rest > half || (rest == half && (sticky || bits & 1 == 1)) {
            bits += 1;
        }
        scale += drop;
    }
    let scale = scale.clamp(-5000, 5000);
    f64::from_bits(armr_bionic::fpbits::F64.scale((bits as f64).to_bits(), scale))
}

/// `strtod`, or `strtof` when `single` (the value is then an exact `f32`).
pub fn float(text: &[u8], single: bool) -> Parsed<f64> {
    let blank = text
        .iter()
        .take_while(|b| matches!(b, 9..=13 | b' '))
        .count();
    let signed = usize::from(matches!(text.get(blank), Some(b'+' | b'-')));
    let negative = text.get(blank) == Some(&b'-');
    let number = &text[blank + signed..];
    let starts =
        |word: &[u8]| number.len() >= word.len() && number[..word.len()].eq_ignore_ascii_case(word);
    let (value, length) = if starts(b"infinity") {
        (f64::INFINITY, 8)
    } else if starts(b"inf") {
        (f64::INFINITY, 3)
    } else if starts(b"nan") {
        // An optional "(characters)" belongs to the number.
        let tail = &number[3..];
        let inside = tail
            .iter()
            .skip(1)
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
            .count();
        let tagged = tail.first() == Some(&b'(') && tail.get(1 + inside) == Some(&b')');
        (f64::NAN, if tagged { 5 + inside } else { 3 })
    } else if starts(b"0x") && float_length(&number[2..], true) > 0 {
        let length = float_length(&number[2..], true);
        let digits = &number[2..2 + length];
        let value = if single {
            hex_value(digits, 24, -149)
        } else {
            hex_value(digits, 53, -1074)
        };
        let value = if single {
            f64::from(value as f32)
        } else {
            value
        };
        (value, 2 + length)
    } else {
        let length = float_length(number, false);
        let digits = std::str::from_utf8(&number[..length]).unwrap_or("");
        let value = if single {
            digits.parse::<f32>().map_or(0.0, f64::from)
        } else {
            digits.parse::<f64>().unwrap_or(0.0)
        };
        (value, length)
    };
    let infinite_text = starts(b"inf");
    let significand = number[..length]
        .split(|b| matches!(b, b'e' | b'E' | b'p' | b'P'))
        .next()
        .unwrap_or_default();
    let nonzero = significand.iter().any(|b| matches!(b, b'1'..=b'9'))
        || (starts(b"0x") && significand.iter().any(u8::is_ascii_hexdigit) && value != 0.0);
    Parsed {
        value: if negative && length > 0 {
            -value
        } else {
            value
        },
        used: if length == 0 {
            0
        } else {
            blank + signed + length
        },
        range: (value.is_infinite() && !infinite_text) || (value == 0.0 && nonzero),
    }
}

/// Text at x0 for a number; sets `EFAULT` when it cannot be read.
fn text(c: &Call, width: u64) -> Option<Vec<u8>> {
    let text = if width == 1 {
        c.host.string(c.x(0), TEXT)
    } else {
        let mut text = Vec::new();
        loop {
            let at = c.x(0).checked_add(text.len() as u64);
            match at.and_then(|at| c.host.read_u32(at)) {
                Some(0) => break Some(text),
                Some(value) if (text.len() as u64) < TEXT * 4 => {
                    text.extend_from_slice(&value.to_le_bytes())
                }
                _ => break None,
            }
        }
    };
    if text.is_none() {
        c.host.set_errno(FAULT);
    }
    text
}
/// Stores the end pointer (x1) if the guest wants it, then the range error.
fn finish(c: &Call, used: usize, width: u64, range: bool) -> bool {
    if c.x(1) != 0 && !c.host.write_u64(c.x(1), c.x(0) + used as u64 * width) {
        c.host.set_errno(FAULT);
        return false;
    }
    if range {
        c.host.set_errno(RANGE);
    }
    true
}
fn to_integer(c: &mut Call, width: u64, unsigned: bool) -> Outcome {
    let base = c.x(2) as u32;
    if base == 1 || base > 36 {
        c.host.set_errno(INVALID);
        return c.ret(0);
    }
    let Some(text) = text(c, width) else {
        return c.ret(0);
    };
    let parsed = integer(&text, width, base, unsigned);
    if !finish(c, parsed.used, width, parsed.range) {
        return c.ret(0);
    }
    c.ret(parsed.value)
}
pub fn strtol(c: &mut Call) -> Outcome {
    to_integer(c, 1, false)
}
pub fn strtoul(c: &mut Call) -> Outcome {
    to_integer(c, 1, true)
}
pub fn wcstol(c: &mut Call) -> Outcome {
    to_integer(c, 4, false)
}
pub fn strtoll_l(c: &mut Call) -> Outcome {
    if !c.runtime.locales.contains(c.x(3)) {
        c.host.set_errno(INVALID);
        return c.ret(0);
    }
    strtol(c)
}
pub fn strtod(c: &mut Call) -> Outcome {
    let Some(text) = text(c, 1) else {
        return c.ret_d(0.0);
    };
    let parsed = float(&text, false);
    finish(c, parsed.used, 1, parsed.range);
    c.ret_d(parsed.value)
}
pub fn strtof(c: &mut Call) -> Outcome {
    let Some(text) = text(c, 1) else {
        return c.ret_s(0.0);
    };
    let parsed = float(&text, true);
    finish(c, parsed.used, 1, parsed.range);
    c.ret_s(parsed.value as f32)
}
pub fn atof(c: &mut Call) -> Outcome {
    let text = c.host.string(c.x(0), TEXT).unwrap_or_default();
    c.ret_d(float(&text, false).value)
}
fn decimal(c: &Call) -> u64 {
    let text = c.host.string(c.x(0), TEXT).unwrap_or_default();
    integer(&text, 1, 10, false).value
}
pub fn atoi(c: &mut Call) -> Outcome {
    let value = decimal(c);
    c.ret(u64::from(value as u32))
}
pub fn atol(c: &mut Call) -> Outcome {
    let value = decimal(c);
    c.ret(value)
}
/// Quotient and remainder in x0 and x1; zeros for a division by zero.
pub fn ldiv(c: &mut Call) -> Outcome {
    let (n, d) = (c.x(0) as i64, c.x(1) as i64);
    let (quotient, remainder) = if d == 0 {
        (0, 0)
    } else {
        (n.wrapping_div(d), n.wrapping_rem(d))
    };
    c.registers.x[1] = remainder as u64;
    c.ret(quotient as u64)
}
/// Both `int` halves of `div_t` in x0.
pub fn div(c: &mut Call) -> Outcome {
    let (n, d) = (c.x(0) as i32, c.x(1) as i32);
    if d == 0 {
        return c.ret(0);
    }
    let (quotient, remainder) = (n.wrapping_div(d) as u32, n.wrapping_rem(d) as u32);
    c.ret((u64::from(remainder) << 32) | u64::from(quotient))
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::{oracle, Guest, Rng};

    #[test]
    fn floats_match_the_c_library() {
        let mut rng = Rng(11);
        let mut texts: Vec<String> = [
            "",
            ".",
            "-",
            "+.",
            "0x",
            "0x.p1",
            "0x1p",
            "1e",
            "1e+",
            "infinit",
            "INFINITY",
            "-inf",
            "nan",
            "nan(ab_1)z",
            "nan(",
            "  \t\n-12.5e-3xyz",
            "1e400",
            "-1e400",
            "1e-400",
            "4.9e-324",
            "2.4e-324",
            "2.5e-324",
            "0e999999",
            "0x1.fffffffffffff8p+1023",
            "0x1p-1074",
            "0x1p-1075",
            "0x1.8p-1075",
            "0x0p99999",
            "0x1.00000000000008p0",
            "0x1.000000000000080000000001p0",
            "1.7976931348623159e308",
            "0x1p1024",
            "3.4028236e38",
            "1e-46",
            "0x1.000001p0",
            "0x1.000001000000000000001p0",
            "0x123456789abcdef01234p-3",
            "+5",
            "- 5",
            "00012",
            "1..2",
            "0x1p99999999999999999999",
        ]
        .map(String::from)
        .into();
        for _ in 0..30_000 {
            let mut text = String::new();
            let alphabet = [
                b"0123456789.e-+".as_slice(),
                b"x0123456789abcdef.p-+",
                b"0123456789",
            ][rng.below(3) as usize];
            if alphabet.len() > 20 {
                text += "0x";
            }
            for _ in 0..rng.below(24) {
                text.push(alphabet[rng.below(alphabet.len() as u64) as usize] as char);
            }
            texts.push(text);
            texts.push(format!("{:e}", rng.float()));
        }
        for text in &texts {
            for single in [false, true] {
                let ours = super::float(text.as_bytes(), single);
                let (value, used) = oracle::strtod(text, single);
                assert_eq!(ours.used, used, "{text:?} {single}");
                assert!(
                    ours.value.to_bits() == value.to_bits()
                        || (ours.value.is_nan() && value.is_nan()),
                    "{text:?} {single}: {:e} {value:e}",
                    ours.value
                );
            }
        }
    }
    #[test]
    fn integers_match_the_c_library() {
        let mut rng = Rng(5);
        for _ in 0..40_000 {
            let alphabet = b" -+0x19afzZ78";
            let mut text = String::new();
            for _ in 0..rng.below(26) {
                text.push(alphabet[rng.below(alphabet.len() as u64) as usize] as char);
            }
            let base = [0, 2, 8, 10, 16, 36][rng.below(6) as usize];
            for unsigned in [false, true] {
                let ours = super::integer(text.as_bytes(), 1, base, unsigned);
                let theirs = oracle::strtol(&text, base, unsigned);
                assert_eq!(
                    (ours.value, ours.used),
                    theirs,
                    "{text:?} {base} {unsigned}"
                );
            }
        }
    }
    #[test]
    fn errno_end_pointer_and_division() {
        let guest = Guest::new();
        let (text, end) = (guest.data, guest.data + 64);
        guest.write(text, b"99999999999999999999z\0");
        assert_eq!(guest.call("strtol", &[text, end, 10]), i64::MAX as u64);
        assert_eq!(guest.errno(), 34);
        assert_eq!(guest.bytes(end, 8), (text + 20).to_le_bytes());
        assert_eq!(guest.call("strtol", &[text, 0, 1]), 0);
        assert_eq!(guest.errno(), 22);
        assert_eq!(guest.call("strtoul", &[0, 0, 10]), 0);
        assert_eq!(guest.errno(), 14);
        guest.write(text, &[b'-', 0, 0, 0, b'7', 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(guest.call("wcstol", &[text, end, 0]) as i64, -7);
        assert_eq!(guest.bytes(end, 8), (text + 8).to_le_bytes());
        assert_eq!(guest.call("div", &[-7i64 as u64, 2]), 0xffff_ffff_ffff_fffd);
        assert_eq!(
            guest.call("ldiv", &[i64::MIN as u64, u64::MAX]),
            i64::MIN as u64
        );
        assert_eq!(guest.call("ldiv", &[5, 0]), 0);
    }
}
