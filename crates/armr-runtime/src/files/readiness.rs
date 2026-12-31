//! Bounded Android poll/ppoll over the process's real descriptor table.
//! Never offer host sockets, process descriptors or arbitrary OS handles.
//! Eventfd state and pipe readiness are nonconsuming, generations do not
//! follow a replaced guest descriptor, and worker waits observe cancellation.
use super::*;
use std::time::{Duration, Instant};

const MAX_FDS: usize = 4096;
const OWNER_WAIT: Duration = Duration::from_millis(250);
const SLICE: Duration = Duration::from_millis(4);
const IN: i16 = 0x0001;
const OUT: i16 = 0x0004;
const ERR: i16 = 0x0008;
const HUP: i16 = 0x0010;
pub(super) const NVAL: i16 = 0x0020;
const ALWAYS: i16 = ERR | HUP | NVAL;

#[derive(Clone, Copy)]
pub(super) struct Row {
    pub(super) fd: i32,
    pub(super) requested: i16,
    pub(super) watch: Option<ReadinessWatch>,
}
fn pipe_bits(ready: Readiness) -> i16 {
    match ready {
        Readiness::Pending => 0,
        Readiness::Stale => NVAL,
        Readiness::Ready(bits) => {
            (if bits & 1 != 0 { IN } else { 0 })
                | (if bits & 2 != 0 { OUT } else { 0 })
                | (if bits & 4 != 0 { ERR } else { 0 })
                | (if bits & 8 != 0 { HUP } else { 0 })
        }
    }
}
#[cfg(unix)]
fn writer_bits(writer: &os_pipe::PipeWriter) -> Result<i16> {
    use std::os::fd::AsRawFd;
    let mut p = libc::pollfd {
        fd: writer.as_raw_fd(),
        events: libc::POLLOUT,
        revents: 0,
    };
    // SAFETY: a borrowed real owned pipe, valid native pollfd, zero timeout.
    let rc = unsafe { libc::poll(&mut p, 1, 0) };
    if rc < 0 {
        return Err(errno(io::Error::last_os_error()));
    }
    // Translate rather than exposing platform-native flags to the guest.
    Ok((if p.revents & libc::POLLOUT != 0 {
        OUT
    } else {
        0
    }) | (if p.revents & libc::POLLERR != 0 {
        ERR
    } else {
        0
    }) | (if p.revents & libc::POLLHUP != 0 {
        HUP
    } else {
        0
    }) | (if p.revents & libc::POLLNVAL != 0 {
        NVAL
    } else {
        0
    }))
}
#[cfg(windows)]
fn writer_bits(_: &os_pipe::PipeWriter) -> Result<i16> {
    // Windows anonymous-pipe write capacity is not exposed by the existing
    // synchronous reader peek. Do not invent POLLOUT or probe by writing.
    Err(95)
}
impl Files {
    /// Keep Android looper bits distinct from Linux poll bits (notably OUT).
    /// Observation neither consumes bytes nor rearms one-shot epoll events.
    pub(crate) fn looper_ready(&self, watch: ReadinessWatch, interests: u32) -> Result<Readiness> {
        let requested =
            (if interests & 1 != 0 { IN } else { 0 }) | (if interests & 2 != 0 { OUT } else { 0 });
        let bits = self.poll_bits(Row {
            fd: watch.fd,
            requested,
            watch: Some(watch),
        })?;
        if bits & NVAL != 0 {
            return Ok(Readiness::Stale);
        }
        let flags = i32::from(bits & IN != 0)
            | (i32::from(bits & OUT != 0) << 1)
            | (i32::from(bits & ERR != 0) << 2)
            | (i32::from(bits & HUP != 0) << 3);
        Ok(if flags == 0 {
            Readiness::Pending
        } else {
            Readiness::Ready(flags)
        })
    }

    pub(super) fn poll_bits(&self, row: Row) -> Result<i16> {
        if row.fd < 0 {
            return Ok(0);
        }
        let Some(watch) = row.watch else {
            return Ok(NVAL);
        };
        let record = {
            let table = lock(&self.table);
            if table.fd_epochs.get(&watch.fd) != Some(&watch.epoch) {
                return Ok(NVAL);
            }
            table.fds.get(&watch.fd).cloned().ok_or(9)?
        };
        // A blocking guest pipe reader is holding this description. Readiness
        // queries must never get trapped behind that operation.
        let file = match record.try_lock() {
            Ok(file) => file,
            Err(std::sync::TryLockError::WouldBlock) => return Ok(0),
            Err(std::sync::TryLockError::Poisoned(_)) => return Err(5),
        };
        let bits = match &file.source {
            Source::ActivitySignal(v) => pipe_bits(input_signal::readiness(v)),
            Source::Event(event) => pipe_bits(Readiness::Ready(event.ready())),
            Source::Timer(timer) => pipe_bits(Readiness::Ready(timer.ready()?)),
            Source::Epoll(epoll) => pipe_bits(Readiness::Ready(epoll.ready(self)?)),
            Source::Reader(reader) => pipe_bits(pipe_readiness(reader)?),
            Source::Writer(writer) => writer_bits(writer)?,
            Source::Disk(_) | Source::Text(_) => IN | OUT, // regular file
            Source::Random => IN,
            // No ambient stdin/terminal/device/socket readiness claim.
            Source::Input | Source::Output | Source::Error => return Err(95),
        };
        drop(file);
        if lock(&self.table).fd_epochs.get(&watch.fd) != Some(&watch.epoch) {
            return Ok(NVAL);
        }
        // Error/hangup/invalid are returned regardless of requested events.
        Ok(bits & (row.requested | ALWAYS))
    }

    pub(super) fn poll_guest(
        &self,
        host: &Host,
        address: u64,
        count: usize,
        timeout: Option<Duration>,
    ) -> Result<u64> {
        if count > MAX_FDS {
            return Err(22);
        }
        let bytes = count * 8; // AArch64 Android struct pollfd: i32, i16, i16
        if bytes != 0 && (address == 0 || !host.writable(address, bytes)) {
            return Err(14);
        }
        let mut raw = vec![0; bytes];
        if !host.read(address, &mut raw) {
            return Err(14);
        }
        let rows: Vec<Row> = {
            let table = lock(&self.table);
            raw.chunks_exact(8)
                .map(|row| {
                    let fd = i32::from_le_bytes(row[..4].try_into().unwrap());
                    let requested = i16::from_le_bytes(row[4..6].try_into().unwrap());
                    Row {
                        fd,
                        requested,
                        watch: table.fd_epochs.get(&fd).map(|&epoch| ReadinessWatch {
                            fd,
                            epoch,
                            pipe: false,
                        }),
                    }
                })
                .collect()
        };
        let start = Instant::now();
        let deadline = match timeout {
            Some(timeout) => Some(start.checked_add(timeout).ok_or(22)?),
            None => None,
        };
        let workers = host.workers().ok();
        let worker = workers.is_some_and(|w| w.is_current_worker());
        loop {
            if workers.is_some_and(|w| w.is_exiting()) {
                return Err(4);
            }
            let mut ready = 0;
            for (row, out) in rows.iter().zip(raw.chunks_exact_mut(8)) {
                let bits = self.poll_bits(*row)?;
                ready += u64::from(bits != 0);
                out[6..8].copy_from_slice(&bits.to_le_bytes());
            }
            let now = Instant::now();
            if ready != 0 || deadline.is_some_and(|deadline| now >= deadline) {
                write(host, address, &raw)?;
                return Ok(ready);
            }
            if !worker && timeout.is_none_or(|t| t > OWNER_WAIT) {
                return Err(95);
            }
            let wait = deadline.map_or(SLICE, |end| end.saturating_duration_since(now).min(SLICE));
            std::thread::sleep(wait);
        }
    }
}

pub(super) fn timespec(host: &Host, address: u64) -> Result<Option<Duration>> {
    if address == 0 {
        return Ok(None);
    }
    let mut bytes = [0; 16];
    if !host.read(address, &mut bytes) {
        return Err(14);
    }
    let seconds = i64::from_le_bytes(bytes[..8].try_into().unwrap());
    let nanos = i64::from_le_bytes(bytes[8..].try_into().unwrap());
    if seconds < 0 || !(0..1_000_000_000).contains(&nanos) {
        return Err(22);
    }
    Ok(Some(Duration::new(seconds as u64, nanos as u32)))
}
pub(crate) fn poll_dispatch(c: &mut Call, op: &str) -> Outcome {
    let result: Result<u64> = (|| {
        let count = c.x(1) as u32 as usize;
        if count > MAX_FDS {
            return Err(22);
        }
        let timeout = if matches!(op, "poll" | "__poll_chk") {
            if op == "__poll_chk" && (count * 8) as u64 > c.x(3) {
                return Err(22);
            }
            let ms = c.x(2) as i32;
            (ms >= 0).then(|| Duration::from_millis(ms as u64))
        } else {
            // No real signal-delivery mask backend: explicit refusal.
            if c.x(3) != 0 {
                return Err(95);
            }
            if matches!(op, "__ppoll_chk" | "__ppoll64_chk") && (count * 8) as u64 > c.x(4) {
                return Err(22);
            }
            timespec(c.host, c.x(2))?
        };
        c.host
            .filesystem()
            .ok_or(9)?
            .poll_guest(c.host, c.x(0), count, timeout)
    })();
    match result {
        Ok(value) => c.ret(value),
        Err(errno) => c.errno_failure(errno),
    }
}

/// The Linux ppoll syscall, unlike the named Bionic ppoll function, writes
/// the remaining interval back to the caller's timespec. This is a modeled
/// syscall service with either libc syscall() or native SVC error encoding.
pub(crate) fn kernel_ppoll(c: &mut Call) -> Outcome {
    let result: Result<u64> = (|| {
        let count = c.x(1) as u32 as usize;
        if count > MAX_FDS {
            return Err(22);
        }
        if c.x(3) != 0 {
            return Err(95);
        }
        let address = c.x(2);
        let timeout = timespec(c.host, address)?;
        if address != 0 && !c.host.writable(address, 16) {
            return Err(14);
        }
        let started = Instant::now();
        let result = c
            .host
            .filesystem()
            .ok_or(9)?
            .poll_guest(c.host, c.x(0), count, timeout);
        if result.is_ok() || result == Err(4) {
            if let Some(timeout) = timeout {
                let remaining = timeout.saturating_sub(started.elapsed());
                let mut raw = [0; 16];
                raw[..8].copy_from_slice(&(remaining.as_secs() as i64).to_le_bytes());
                raw[8..].copy_from_slice(&i64::from(remaining.subsec_nanos()).to_le_bytes());
                write(c.host, address, &raw)?;
            }
        }
        result
    })();
    match result {
        Ok(value) => c.ret(value),
        Err(errno) => c.errno_failure(errno),
    }
}
