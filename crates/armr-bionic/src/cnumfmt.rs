//! C number formatting without a host `printf`: the digits of integer and
//! floating conversions, exact on every host.
const MAX_DIGITS: usize = 4096;

/// `n` in `base` (2..=16) without prefix; at least one digit.
pub fn digits(mut n: u64, base: u64, upper: bool) -> Vec<u8> {
    let table = if upper {
        b"0123456789ABCDEF"
    } else {
        b"0123456789abcdef"
    };
    let mut b = [0; 64];
    let mut i = 64;
    loop {
        i -= 1;
        b[i] = table[(n % base) as usize];
        n /= base;
        if n == 0 {
            break;
        }
    }
    b[i..].to_vec()
}
fn trim(mut s: String) -> String {
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}
fn scientific(x: f64, p: usize) -> Option<(String, i32)> {
    let s = format!("{:.*e}", p, x);
    let (m, e) = s.rsplit_once('e')?;
    Some((m.into(), e.parse().ok()?))
}
fn exponent(m: String, e: i32, upper: bool) -> String {
    format!(
        "{}{}{}{:02}",
        m,
        if upper { 'E' } else { 'e' },
        if e < 0 { '-' } else { '+' },
        e.unsigned_abs()
    )
}
/// The body of a `%f %e %g %a` conversion of `|x|` (upper-case letters for
/// upper-case conversions), without sign or padding. None when the conversion
/// is unknown or needs more than `MAX_DIGITS` fraction digits.
pub fn float(x: f64, conv: u8, p: Option<usize>, alt: bool) -> Option<String> {
    let x = x.abs();
    let upper = conv.is_ascii_uppercase();
    if x.is_nan() {
        return Some(if upper { "NAN" } else { "nan" }.into());
    }
    if x.is_infinite() {
        return Some(if upper { "INF" } else { "inf" }.into());
    }
    match conv.to_ascii_lowercase() {
        b'f' => {
            let p = p.unwrap_or(6);
            let mut s = format!("{:.*}", p, x);
            if alt && p == 0 {
                s.push('.')
            }
            Some(s)
        }
        b'e' => {
            let p = p.unwrap_or(6);
            let (mut m, e) = scientific(x, p)?;
            if alt && p == 0 {
                m.push('.')
            }
            Some(exponent(m, e, upper))
        }
        b'g' => {
            let p = p.unwrap_or(6).max(1);
            let (mut m, e) = scientific(x, p - 1)?;
            if e < -4 || e >= p as i32 {
                if alt && p == 1 {
                    m.push('.')
                } else if !alt {
                    m = trim(m)
                }
                Some(exponent(m, e, upper))
            } else {
                let n = (p as i32 - (e + 1)).max(0) as usize;
                if n > MAX_DIGITS {
                    return None;
                }
                let mut s = format!("{:.*}", n, x);
                if alt && n == 0 {
                    s.push('.')
                } else if !alt {
                    s = trim(s)
                }
                Some(s)
            }
        }
        b'a' => hex(x, p, alt, upper),
        _ => None,
    }
}
/// `%a`, the way bionic prints it: subnormals are normalized (`0x1p-1074`).
fn hex(x: f64, p: Option<usize>, alt: bool, upper: bool) -> Option<String> {
    let (mut significand, exponent) = match crate::fpbits::F64.normalized(x.to_bits()) {
        Some((s, e)) => (s, e),
        None => (0, 0),
    };
    // One leading digit and 13 fraction digits.
    if let Some(p) = p.filter(|p| *p < 13) {
        let drop = 4 * (13 - p) as u32;
        let rest = significand & ((1 << drop) - 1);
        let half = 1 << (drop - 1);
        significand >>= drop;
        if rest > half || (rest == half && significand & 1 != 0) {
            significand += 1;
        }
        significand <<= drop;
    }
    let mut fraction = format!("{:013x}", significand & ((1 << 52) - 1));
    match p {
        None => fraction.truncate(fraction.trim_end_matches('0').len()),
        Some(p) if p <= 13 => fraction.truncate(p),
        Some(p) if p <= MAX_DIGITS => fraction.push_str(&"0".repeat(p - 13)),
        Some(_) => return None,
    }
    let point = if alt || !fraction.is_empty() { "." } else { "" };
    let text = format!("0x{}{point}{fraction}p{exponent:+}", significand >> 52);
    Some(if upper { text.to_uppercase() } else { text })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_floats() {
        let f = |x, p| float(x, b'a', p, false).unwrap();
        assert_eq!(f(1.0, None), "0x1p+0");
        assert_eq!(f(0.0, None), "0x0p+0");
        assert_eq!(f(3.25, None), "0x1.ap+1");
        assert_eq!(f(1.999, Some(1)), "0x2.0p+0");
        assert_eq!(f(f64::from_bits(1), None), "0x1p-1074");
        assert_eq!(f(0.5, Some(15)), "0x1.000000000000000p-1");
        assert_eq!(float(3.25, b'A', None, false).unwrap(), "0X1.AP+1");
    }
}
