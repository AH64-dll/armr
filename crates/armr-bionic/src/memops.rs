//! Guest byte operations; never inspect or return a host pointer. An invalid
//! pointer is a dispatch fault, not a successful guest destination/result.
use crate::{DispatchError, Errno, GuestMemory};
const CHUNK: usize = 4096;
pub(crate) const NAMES: &[&str] = &[
    "memcpy",
    "__memcpy_chk",
    "memmove",
    "memset",
    "memcmp",
    "memchr",
];
pub(crate) fn run(
    name: &str,
    a: [u64; 6],
    mem: &mut impl GuestMemory,
) -> Result<u64, DispatchError> {
    let n = usize::try_from(a[2]).map_err(|_| DispatchError::GuestMemory(Errno::OVERFLOW))?;
    if name == "__memcpy_chk" && a[2] > a[3] {
        return Err(DispatchError::Fortify);
    }
    let result = (|| {
        let mut x = [0; CHUNK];
        let mut y = [0; CHUNK];
        let pos = |a: u64, skip: usize| a.checked_add(skip as u64).ok_or(Errno::FAULT);
        match name {
            "memset" => {
                mem.check_write(a[0], n)?;
                x.fill(a[1] as u8);
                let mut i = 0;
                while i < n {
                    let chunk = (n - i).min(CHUNK);
                    mem.write(pos(a[0], i)?, &x[..chunk])?;
                    i += chunk;
                }
                Ok(a[0])
            }
            "memmove" | "memcpy" | "__memcpy_chk" => {
                mem.check_write(a[0], n)?;
                mem.check_read(a[1], n)?;
                // Also support overlapping memcpy like baseline Copy, without
                // allocating a temporary buffer proportional to guest input.
                let back = a[0] > a[1] && a[0] - a[1] < n as u64;
                let mut done = 0;
                while done < n {
                    let chunk = (n - done).min(CHUNK);
                    let offset = if back { n - done - chunk } else { done };
                    mem.read(pos(a[1], offset)?, &mut x[..chunk])?;
                    mem.write(pos(a[0], offset)?, &x[..chunk])?;
                    done += chunk;
                }
                Ok(a[0])
            }
            "memcmp" => {
                mem.check_read(a[0], n)?;
                mem.check_read(a[1], n)?;
                let mut i = 0;
                while i < n {
                    let chunk = (n - i).min(CHUNK);
                    mem.read(pos(a[0], i)?, &mut x[..chunk])?;
                    mem.read(pos(a[1], i)?, &mut y[..chunk])?;
                    for j in 0..chunk {
                        if x[j] != y[j] {
                            return Ok((i64::from(x[j]) - i64::from(y[j])) as u64);
                        }
                    }
                    i += chunk;
                }
                Ok(0)
            }
            "memchr" => {
                mem.check_read(a[0], n)?;
                let mut i = 0;
                while i < n {
                    let chunk = (n - i).min(CHUNK);
                    mem.read(pos(a[0], i)?, &mut x[..chunk])?;
                    if let Some(j) = x[..chunk].iter().position(|&v| v == a[1] as u8) {
                        return pos(a[0], i + j);
                    }
                    i += chunk;
                }
                Ok(0)
            }
            _ => unreachable!(),
        }
    })();
    result.map_err(DispatchError::GuestMemory)
}
