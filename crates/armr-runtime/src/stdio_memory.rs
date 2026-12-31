//! Fixed-capacity Android libc memory streams; never unwrap a guest address
//! into a host pointer or invent a descriptor. Only runtime-owned guest
//! storage is freed when the FILE closes.
use super::{Call, Host, Outcome, Stream, EFAULT, EINVAL, ENOMEM, O_APPEND, O_RDWR, O_WRONLY};
const LIMIT: u64 = 64 << 20;
const ENOSPC: i32 = 28;
pub(super) struct Fixed {
    base: u64,
    cap: u64,
    pos: u64,
    end: u64,
    owned: bool,
    append: bool,
}
impl Fixed {
    fn initial_end(host: &Host, base: u64, cap: u64, first: u8, owned: bool) -> Option<u64> {
        if first == b'r' {
            return Some(cap);
        }
        if first == b'w' || owned || cap == 0 {
            return Some(0);
        }
        let mut chunk = [0u8; 4096];
        let mut at = 0;
        while at < cap {
            let n = (cap - at).min(chunk.len() as u64) as usize;
            if !host.read(base + at, &mut chunk[..n]) {
                return None;
            }
            if let Some(i) = chunk[..n].iter().position(|&b| b == 0) {
                return Some(at + i as u64);
            }
            at += n as u64;
        }
        Some(cap)
    }
    pub(super) fn read(&mut self, h: &Host, to: u64, n: u64) -> i64 {
        let take = n.min(self.end.saturating_sub(self.pos)).min(1 << 20) as usize;
        if take == 0 {
            return 0;
        }
        let mut buf = vec![0; take];
        if !h.read(self.base + self.pos, &mut buf) || !h.write(to, &buf) {
            h.set_errno(EFAULT);
            return -1;
        }
        self.pos += take as u64;
        take as i64
    }
    pub(super) fn write(&mut self, h: &Host, from: u64, n: u64) -> i64 {
        if n == 0 {
            return 0;
        }
        let pos = if self.append { self.end } else { self.pos };
        let remaining = self.cap.saturating_sub(pos);
        let mut take = n.min(remaining).min(1 << 20) as usize;
        if take == 0 {
            h.set_errno(ENOSPC);
            return -1;
        }
        let mut input = vec![0; take];
        if !h.read(from, &mut input) {
            h.set_errno(EFAULT);
            return -1;
        }
        // Android keeps one byte for the terminator when the payload hasn't
        // supplied one. Never address bytes beyond the caller's fixed region.
        if take as u64 == remaining && input.last() != Some(&0) {
            take -= 1;
            if take == 0 {
                h.set_errno(ENOSPC);
                return -1;
            }
        }
        let after = pos + take as u64;
        if !h.write(self.base + pos, &input[..take])
            || (after >= self.end
                && after < self.cap
                && input[take - 1] != 0
                && !h.write(self.base + after, &[0]))
        {
            h.set_errno(EFAULT);
            return -1;
        }
        self.pos = after;
        self.end = self.end.max(after);
        take as i64
    }
    pub(super) fn seek(&mut self, h: &Host, off: i64, origin: i32) -> i64 {
        let from = match origin {
            0 => 0,
            1 => self.pos,
            2 => self.end,
            _ => {
                h.set_errno(EINVAL);
                return -1;
            }
        };
        match from.checked_add_signed(off).filter(|&p| p <= self.cap) {
            Some(p) => {
                self.pos = p;
                p as i64
            }
            None => {
                h.set_errno(EINVAL);
                -1
            }
        }
    }
    pub(super) fn close(&self, h: &Host) -> bool {
        !self.owned || h.release(self.base)
    }
}
pub(super) fn open(c: &mut Call) -> Outcome {
    let cap = c.x(1);
    let mode = c.host.string(c.x(2), 8).unwrap_or_default();
    let valid = mode
        .first()
        .is_some_and(|c| matches!(*c, b'r' | b'w' | b'a'))
        && matches!(mode.get(1..), Some(b"" | b"b" | b"+" | b"b+" | b"+b"));
    if !valid {
        c.host.set_errno(EINVAL);
        return c.ret(0);
    }
    if cap > LIMIT {
        c.host.set_errno(ENOMEM);
        return c.ret(0);
    }
    let first = mode[0];
    let update = mode.contains(&b'+');
    let own = c.x(0) == 0 && cap != 0;
    let base = if own {
        match c.host.allocate(cap, true) {
            Some(p) => p,
            None => {
                c.host.set_errno(ENOMEM);
                return c.ret(0);
            }
        }
    } else {
        c.x(0)
    };
    let result = (|| {
        let writable = first != b'r' || update;
        if cap > 0
            && (base.checked_add(cap).is_none()
                || (writable && !c.host.writable(base, cap as usize))
                || (!writable
                    && (!c.host.read(base, &mut [0]) || !c.host.read(base + cap - 1, &mut [0]))))
        {
            c.host.set_errno(EFAULT);
            return 0;
        }
        let Some(end) = Fixed::initial_end(c.host, base, cap, first, own) else {
            c.host.set_errno(EFAULT);
            return 0;
        };
        if first == b'w' && cap != 0 && !c.host.write(base, &[0]) {
            c.host.set_errno(EFAULT);
            return 0;
        }
        let flags = if update {
            O_RDWR
        } else if first == b'r' {
            0
        } else {
            O_WRONLY
        };
        let mut stream = Stream::new(-1, flags | if first == b'a' { O_APPEND } else { 0 });
        stream.fixed = Some(Fixed {
            base,
            cap,
            end,
            pos: if first == b'a' { end } else { 0 },
            owned: own,
            append: first == b'a',
        });
        c.runtime.stdio.insert(c.host, stream)
    })();
    if result == 0 && own {
        c.host.release(base);
    }
    c.ret(result)
}
