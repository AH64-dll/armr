//! Byte strings in the guest address space, not host UTF-8 strings. Buffered
//! reads shrink at mapping boundaries so a valid terminating byte is enough.
use crate::{memops, DispatchError, Errno, GuestMemory};
const SCAN_LIMIT: u64 = 64 * 1024 * 1024;
pub(crate) const NAMES: &[&str] = &[
    "strlen",
    "__strlen_chk",
    "strnlen",
    "strcmp",
    "strncmp",
    "strcasecmp",
    "strchr",
    "strrchr",
    "strcpy",
    "__strcpy_chk",
    "strlcpy",
];
struct Reader<'a, M> {
    mem: &'a M,
    base: u64,
    start: u64,
    buf: [u8; 256],
    filled: usize,
}
impl<'a, M: GuestMemory> Reader<'a, M> {
    fn new(mem: &'a M, base: u64) -> Self {
        Self {
            mem,
            base,
            start: 0,
            buf: [0; 256],
            filled: 0,
        }
    }
    fn byte(&mut self, i: u64, available: u64) -> Result<u8, DispatchError> {
        if i >= SCAN_LIMIT {
            return Err(DispatchError::StringScanLimit);
        }
        if i >= self.start && i - self.start < self.filled as u64 {
            return Ok(self.buf[(i - self.start) as usize]);
        }
        let addr = self
            .base
            .checked_add(i)
            .ok_or(DispatchError::GuestMemory(Errno::FAULT))?;
        let mut n = (self.buf.len() as u64).min(available).min(SCAN_LIMIT - i) as usize;
        debug_assert!(n > 0);
        loop {
            match self.mem.read(addr, &mut self.buf[..n]) {
                Ok(()) => {
                    self.start = i;
                    self.filled = n;
                    return Ok(self.buf[0]);
                }
                Err(_) if n > 1 => n /= 2,
                Err(e) => return Err(DispatchError::GuestMemory(e)),
            }
        }
    }
}
fn length(mem: &impl GuestMemory, ptr: u64, limit: u64) -> Result<u64, DispatchError> {
    let mut r = Reader::new(mem, ptr);
    for i in 0..limit {
        if r.byte(i, limit - i)? == 0 {
            return Ok(i);
        }
    }
    Ok(limit)
}
pub(crate) fn run(
    name: &str,
    a: [u64; 6],
    mem: &mut impl GuestMemory,
) -> Result<u64, DispatchError> {
    match name {
        "strlen" | "__strlen_chk" | "strnlen" => {
            let bound = if name == "strlen" { u64::MAX } else { a[1] };
            let len = length(mem, a[0], bound)?;
            if name == "__strlen_chk" && len == bound {
                Err(DispatchError::Fortify)
            } else {
                Ok(len)
            }
        }
        "strcmp" | "strncmp" | "strcasecmp" => {
            let n = if name == "strncmp" { a[2] } else { u64::MAX };
            let (mut left, mut right) = (Reader::new(&*mem, a[0]), Reader::new(&*mem, a[1]));
            for i in 0..n {
                let mut x = left.byte(i, n - i)?;
                let mut y = right.byte(i, n - i)?;
                if name == "strcasecmp" {
                    x = x.to_ascii_lowercase();
                    y = y.to_ascii_lowercase();
                }
                if x != y || x == 0 {
                    return Ok((i64::from(x) - i64::from(y)) as u64);
                }
            }
            Ok(0)
        }
        "strchr" | "strrchr" => {
            let mut r = Reader::new(mem, a[0]);
            let mut found = 0;
            for i in 0..=SCAN_LIMIT {
                let b = r.byte(i, u64::MAX - i)?;
                if b == a[1] as u8 {
                    found = a[0]
                        .checked_add(i)
                        .ok_or(DispatchError::GuestMemory(Errno::FAULT))?;
                    if name == "strchr" {
                        return Ok(found);
                    }
                }
                if b == 0 {
                    return Ok(found);
                }
            }
            Err(DispatchError::StringScanLimit)
        }
        "strcpy" | "__strcpy_chk" | "strlcpy" => {
            let len = length(mem, a[1], u64::MAX)?;
            if name == "__strcpy_chk" && len >= a[2] {
                return Err(DispatchError::Fortify);
            }
            if name != "strlcpy" {
                memops::run("memmove", [a[0], a[1], len + 1, 0, 0, 0], mem)?;
                return Ok(a[0]);
            }
            if a[2] != 0 {
                let copied = len.min(a[2] - 1);
                mem.check_write(a[0], (copied + 1) as usize)
                    .map_err(DispatchError::GuestMemory)?;
                memops::run("memmove", [a[0], a[1], copied, 0, 0, 0], mem)?;
                mem.write(
                    a[0].checked_add(copied)
                        .ok_or(DispatchError::GuestMemory(Errno::FAULT))?,
                    &[0],
                )
                .map_err(DispatchError::GuestMemory)?;
            }
            Ok(len)
        }
        _ => unreachable!(),
    }
}
