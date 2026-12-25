//! C-locale Android LP64 integer conversion. Host LLP64 strtol is not used.
use crate::{DispatchError, Errno, GuestMemory, Return};
const LIMIT: u64 = 1024 * 1024;
pub(crate) const NAMES: &[&str] = &[
    "strtol", "strtoll", "strtoul", "strtoull", "wcstol", "wcstoll", "atoi", "atol", "atoll",
    "iswspace", "isascii", "toascii",
];

fn whitespace(c: u32) -> bool {
    matches!(c, 9..=13 | 32)
}
fn digit(c: u32) -> Option<u32> {
    match c {
        48..=57 => Some(c - 48),
        65..=90 => Some(c - 65 + 10),
        97..=122 => Some(c - 97 + 10),
        _ => None,
    }
}
struct Input<'a, M> {
    m: &'a M,
    p: u64,
    width: u64,
}
impl<M: GuestMemory> Input<'_, M> {
    fn addr(&self, i: u64) -> Result<u64, DispatchError> {
        self.p
            .checked_add(
                i.checked_mul(self.width)
                    .ok_or(DispatchError::GuestMemory(Errno::FAULT))?,
            )
            .ok_or(DispatchError::GuestMemory(Errno::FAULT))
    }
    fn char(&self, i: u64) -> Result<u32, DispatchError> {
        if i >= LIMIT {
            return Err(DispatchError::StringScanLimit);
        }
        let mut b = [0; 4];
        self.m
            .read(self.addr(i)?, &mut b[..self.width as usize])
            .map_err(DispatchError::GuestMemory)?;
        Ok(u32::from_le_bytes(b))
    }
}
/// Integer at guest address `p` (`width` 1 or 4 bytes a character), as C's
/// `strtol` family reads it: value, address of the first unused character
/// (`p` when there is no number), and whether the value was out of range.
pub fn parse(
    m: &impl GuestMemory,
    p: u64,
    width: u64,
    base: u32,
    unsigned: bool,
) -> Result<(u64, u64, bool), DispatchError> {
    let s = Input { m, p, width };
    let mut i = 0;
    while whitespace(s.char(i)?) {
        i += 1;
    }
    let sign = s.char(i)?;
    let neg = sign == 45;
    if neg || sign == 43 {
        i += 1;
    }
    let first = s.char(i)?;
    let mut b = base;
    if first == 48 && (base == 0 || base == 16) {
        let prefix = s.char(i + 1)?;
        if (prefix == 120 || prefix == 88) && digit(s.char(i + 2)?).is_some_and(|n| n < 16) {
            i += 2;
            b = 16;
        }
    }
    if b == 0 {
        b = if first == 48 { 8 } else { 10 };
    }
    let start = i;
    let max = if unsigned {
        u64::MAX
    } else if neg {
        i64::MAX as u64 + 1
    } else {
        i64::MAX as u64
    };
    let mut value = 0u64;
    let mut overflow = false;
    loop {
        let Some(d) = digit(s.char(i)?) else {
            break;
        };
        if d >= b {
            break;
        }
        match value
            .checked_mul(u64::from(b))
            .and_then(|v| v.checked_add(u64::from(d)))
            .filter(|v| *v <= max)
        {
            Some(v) => value = v,
            None => overflow = true,
        }
        i += 1;
    }
    if i == start {
        return Ok((0, p, false));
    }
    let value = if overflow {
        if unsigned {
            u64::MAX
        } else if neg {
            i64::MIN as u64
        } else {
            i64::MAX as u64
        }
    } else if neg {
        value.wrapping_neg()
    } else {
        value
    };
    Ok((value, s.addr(i)?, overflow))
}
pub(crate) fn run(
    name: &str,
    a: [u64; 6],
    m: &mut impl GuestMemory,
) -> Result<Return, DispatchError> {
    let plain = |x0| Return {
        x0,
        set_errno: None,
    };
    if name == "iswspace" {
        return Ok(plain(u64::from(whitespace(a[0] as u32))));
    }
    if name == "isascii" {
        return Ok(plain(u64::from((a[0] as u32) <= 127)));
    }
    if name == "toascii" {
        return Ok(plain(a[0] & 127));
    }
    let atoi = matches!(name, "atoi" | "atol" | "atoll");
    let base = if atoi { 10 } else { a[2] as u32 };
    if base != 0 && !(2..=36).contains(&base) {
        return Ok(Return {
            x0: 0,
            set_errno: Some(Errno::INVAL),
        });
    }
    if !atoi && a[1] != 0 {
        m.check_write(a[1], 8).map_err(DispatchError::GuestMemory)?;
    }
    let (x, end, range) = parse(
        m,
        a[0],
        if name.starts_with("wcs") { 4 } else { 1 },
        base,
        matches!(name, "strtoul" | "strtoull"),
    )?;
    if !atoi && a[1] != 0 {
        m.write(a[1], &end.to_le_bytes())
            .map_err(DispatchError::GuestMemory)?;
    }
    Ok(Return {
        x0: if name == "atoi" {
            u64::from(x as u32)
        } else {
            x
        },
        set_errno: if range && !atoi {
            Some(Errno(34))
        } else {
            None
        },
    })
}
