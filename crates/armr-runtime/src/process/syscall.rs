//! AArch64 syscall arguments occupy x1..x6. File operations share mounted
//! guest descriptors. No host syscall number or host pointer is accepted.
use super::*;
use std::collections::BTreeMap;
#[derive(Default)]
pub(super) struct Counts {
    total: u64,
    seen: BTreeMap<u64, u64>,
}
impl Counts {
    fn record(&mut self, n: u64) -> u64 {
        self.total = self.total.saturating_add(1);
        let count = self.seen.entry(n.min(1024)).or_default();
        *count = count.saturating_add(1);
        let result = *count;
        if self.total % 20000 == 0 {
            let mut line = format!("ISOMR_RAW_HIST total={}:", self.total);
            for (nr, n) in &self.seen {
                line.push_str(&format!(" {nr}={n}"))
            }
            crate::log(&line);
        }
        result
    }
}
fn vectors(h: &Host, addr: u64, count: u64) -> Result<(Vec<(u64, u64)>, u64)> {
    if count == 0 {
        return Ok((Vec::new(), 0));
    }
    let data = h.bytes(addr, count * 16).map_err(|_| 14)?;
    let mut total = 0u64;
    let mut v = Vec::new();
    for row in data.chunks_exact(16) {
        let base = u64::from_le_bytes(row[..8].try_into().unwrap());
        let size = u64::from_le_bytes(row[8..].try_into().unwrap());
        total = total
            .checked_add(size)
            .filter(|&n| n <= i64::MAX as u64)
            .ok_or(22)?;
        if size != 0 {
            v.push((base, size))
        }
    }
    Ok((v, total))
}
fn read_self(c: &Call) -> Result<u64> {
    if c.x(1) != u64::from(std::process::id()) {
        return Err(3);
    }
    if c.x(6) != 0 || c.x(3) > 1024 || c.x(5) > 1024 {
        return Err(22);
    }
    let (local, l) = vectors(c.host, c.x(2), c.x(3))?;
    let (remote, r) = vectors(c.host, c.x(4), c.x(5))?;
    let total = l.min(r);
    if total > crate::call::TRANSFER {
        return Err(22);
    }
    let mut buf = vec![0; total.min(65536) as usize];
    let (mut i, mut j, mut to, mut from, mut copied) = (0, 0, 0, 0, 0);
    while copied < total {
        let (dst, dl) = local[i];
        let (src, sl) = remote[j];
        let n = (dl - to).min(sl - from).min(buf.len() as u64);
        let b = &mut buf[..n as usize];
        if !src.checked_add(from).is_some_and(|p| c.host.read(p, b))
            || !dst.checked_add(to).is_some_and(|p| c.host.write(p, b))
        {
            return if copied == 0 { Err(14) } else { Ok(copied) };
        }
        copied += n;
        from += n;
        to += n;
        if from == sl {
            from = 0;
            j += 1
        }
        if to == dl {
            to = 0;
            i += 1
        }
    }
    Ok(copied)
}
fn files(c: &Call) -> Option<Result<u64>> {
    let [nr, a, b, d, e, ..] = c.registers.x;
    let args = [a, b, d, e];
    let op = match nr {
        19 => "eventfd",
        23 => "dup",
        24 => "dup3",
        25 => "fcntl",
        46 => "ftruncate",
        57 => "close",
        59 => "pipe2",
        62 => "lseek64",
        63 => "read",
        64 => "write",
        67 => "pread64",
        68 => "pwrite",
        78 => "readlinkat",
        80 => "fstat",
        82 => "fsync",
        83 => "fdatasync",
        85 => "timerfd_create",
        86 => "timerfd_settime",
        87 => "timerfd_gettime",
        34 => "mkdirat",
        35 => "unlinkat",
        38 => "renameat",
        48 => {
            return Some(
                c.host
                    .filesystem()
                    .ok_or(9)
                    .and_then(|fs| fs.operation(c.host, "faccessat", [a, b, d, 0])),
            )
        }
        56 => "openat",
        79 => "fstatat",
        _ => return None,
    };
    Some(
        c.host
            .filesystem()
            .ok_or(9)
            .and_then(|fs| fs.operation(c.host, op, args)),
    )
}
fn direct(c: &Call) -> Result<u64> {
    let [nr, a, b, d, e, ..] = c.registers.x;
    let h = c.host;
    match nr {
        98 => {
            if b != 128 && b != 129 {
                crate::log(&format!(
                    "ISOMR_FUTEX_REJECT op=0x{b:x} addr=0x{a:x} val=0x{d:x} timeout=0x{e:x}"
                ));
                return Err(22);
            }
            if b == 129 && d > u32::MAX as u64 {
                return Err(22);
            }
            h.futex(a, b == 129, d as u32, e)
        }
        122 | 123 => affinity(h, a, b, d, nr == 122),
        168 => {
            if a != 0 {
                write(h, a, &(h.system(3) as u32).to_le_bytes())?;
            }
            if b != 0 {
                write(h, b, &[0; 4])?;
            }
            Ok(0)
        }
        172 => Ok(std::process::id().into()),
        173 => Ok(1),
        174..=177 => Ok(UID),
        178 => h.thread_id().map(u64::from).ok_or(3),
        270 => read_self(c),
        278 => {
            if b > 1 << 20 || d & !7 != 0 {
                return Err(22);
            }
            if b == 0 {
                return Ok(0);
            }
            let mut bytes = vec![0; b as usize];
            getrandom::fill(&mut bytes).map_err(|_| 5)?;
            write(h, a, &bytes)?;
            Ok(b)
        }
        96 | 99 | 133 | 139 | 261 => Err(38),
        136 => {
            if b != 8 {
                return Err(22);
            }
            write(h, a, &[0; 8])
        }
        _ => Err(38),
    }
}
pub(super) fn dispatch(c: &mut Call) -> Outcome {
    let nr = c.x(0);
    let count = c
        .runtime
        .process
        .calls
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .record(nr);
    if let Some(result) = files(c) {
        return match result {
            Ok(n) => c.ret(n),
            Err(e) => c.errno_failure(e),
        };
    }
    // ppoll's raw in/out timespec differs from the named libc wrapper.
    if nr == 73 {
        let saved = c.registers.x;
        c.registers.x.copy_within(1..7, 0);
        let result = crate::files::kernel_ppoll(c);
        c.registers.x[1..].copy_from_slice(&saved[1..]);
        return result;
    }
    let name = match nr {
        20 => "epoll_create1",
        21 => "epoll_ctl",
        22 => "epoll_pwait",
        441 => "epoll_pwait2",
        222 => "mmap",
        215 => "munmap",
        226 => "mprotect",
        233 => "madvise",
        120 => "sched_getscheduler",
        121 => "sched_getparam",
        125 => "sched_get_priority_max",
        126 => "sched_get_priority_min",
        131 => "sigaltstack",
        134 => "sigaction",
        135 => "sigprocmask",
        160 => "uname",
        167 => "prctl",
        101 => "nanosleep",
        113 => "clock_gettime",
        93 | 94 => "_exit",
        _ => "",
    };
    if !name.is_empty() {
        let run = crate::IMPORTS
            .iter()
            .find(|i| i.name == name)
            .ok_or_else(|| format!("missing syscall service {name}"))?
            .run;
        let saved = c.registers.x;
        c.registers.x.copy_within(1..7, 0);
        let result = run(c);
        c.registers.x[1..].copy_from_slice(&saved[1..]);
        return result;
    }
    if nr == 278 && count <= 48 {
        crate::log(&format!(
            "ISOMR_GETRANDOM buf=0x{:x} len={} flags=0x{:x}",
            c.x(1),
            c.x(2),
            c.x(3)
        ))
    }
    match direct(c) {
        Ok(v) => c.ret(v),
        Err(38) if !matches!(nr, 96 | 99 | 133 | 139 | 261) => {
            if count <= 8 {
                crate::log(&format!("ISOMR_RAW_SYSCALL unsupported nr={nr}"))
            }
            Err(format!("unsupported raw AArch64 syscall: {nr}"))
        }
        Err(e) => c.errno_failure(e),
    }
}
