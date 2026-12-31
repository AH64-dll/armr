//! Process-local epoll over actual guest descriptor readiness. Supports
//! level-triggered and one-shot registration of owned counters and pipes.
//! No nested epoll, edge-triggered, wake-lock, arbitrary host fd or sockets.
use super::readiness::{self, Row};
use super::*;
use std::time::{Duration, Instant};

const CLOEXEC: u32 = 0x80000;
const ONESHOT: u32 = 1 << 30;
const MAX_WATCHES: usize = 4096;
const MAX_OUTPUT: usize = 4096;
const EVENTS: u32 = 0x1 | 0x4 | 0x8 | 0x10;
const SIZE: usize = 16; // Android AArch64 epoll_event: u32, padding, opaque u64
const SLICE: Duration = Duration::from_millis(4);
const OWNER_WAIT: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
struct Registration {
    watch: ReadinessWatch,
    requested: i16,
    data: u64,
    oneshot: bool,
    enabled: bool,
}
#[derive(Default)]
struct State {
    watches: BTreeMap<i32, Registration>,
    last: Option<i32>,
}
#[derive(Default)]
pub(super) struct Epoll {
    state: Mutex<State>,
}
impl Epoll {
    fn control(&self, files: &Files, host: &Host, op: i32, fd: i32, address: u64) -> Result<u64> {
        if !matches!(op, 1..=3) {
            return Err(22);
        }
        let watch = files.watch_epoll(fd)?;
        let registration = if op == 2 {
            None
        } else {
            let mut raw = [0; SIZE];
            if address == 0 || !host.read(address, &mut raw) {
                return Err(14);
            }
            let flags = u32::from_le_bytes(raw[..4].try_into().unwrap());
            if flags & !(EVENTS | ONESHOT) != 0 {
                return Err(95);
            }
            let data = u64::from_le_bytes(raw[8..16].try_into().unwrap());
            Some(Registration {
                watch,
                requested: (flags & EVENTS) as i16,
                data,
                oneshot: flags & ONESHOT != 0,
                enabled: true,
            })
        };
        let mut state = lock(&self.state);
        // A closed/replaced numeric descriptor never grants authority to the
        // previous registration. Exact duplicate/add and unknown mod/del
        // are reported (Linux-like for live registrations).
        if state
            .watches
            .get(&fd)
            .is_some_and(|r| r.watch.epoch != watch.epoch)
        {
            state.watches.remove(&fd);
        }
        match op {
            1 => {
                if state.watches.contains_key(&fd) {
                    return Err(17);
                }
                state.watches.retain(|_, r| files.watch_live(r.watch));
                if state.watches.len() >= MAX_WATCHES {
                    return Err(28);
                }
                state.watches.insert(fd, registration.unwrap());
            }
            2 => {
                if state.watches.remove(&fd).is_none() {
                    return Err(2);
                }
            }
            3 => {
                let Some(previous) = state.watches.get_mut(&fd) else {
                    return Err(2);
                };
                *previous = registration.unwrap();
            }
            _ => unreachable!(),
        }
        Ok(0)
    }
    fn query(files: &Files, registration: Registration) -> Result<Option<u32>> {
        if !registration.enabled {
            return Ok(Some(0));
        }
        let bits = files.poll_bits(Row {
            fd: registration.watch.fd,
            requested: registration.requested,
            watch: Some(registration.watch),
        })?;
        Ok((bits & readiness::NVAL == 0).then_some(bits as u32))
    }
    // poll(epoll_fd,...) is level readiness, not consumption or one-shot
    // disablement. Nested registrations are refused before this path.
    pub(super) fn ready(&self, files: &Files) -> Result<i32> {
        let mut state = lock(&self.state);
        state.watches.retain(|_, r| files.watch_live(r.watch));
        for registration in state.watches.values() {
            if Self::query(files, *registration)?.is_some_and(|bits| bits != 0) {
                return Ok(1);
            }
        }
        Ok(0)
    }
    fn wait(
        &self,
        files: &Files,
        host: &Host,
        address: u64,
        max: usize,
        timeout: Option<Duration>,
    ) -> Result<u64> {
        if max == 0 || max > MAX_OUTPUT {
            return Err(22);
        }
        if address == 0 || !host.writable(address, max * SIZE) {
            return Err(14);
        }
        let deadline = match timeout {
            Some(t) => Some(Instant::now().checked_add(t).ok_or(22)?),
            None => None,
        };
        let workers = host.workers().ok();
        let worker = workers.is_some_and(|w| w.is_current_worker());
        loop {
            if workers.is_some_and(|w| w.is_exiting()) {
                return Err(4);
            }
            {
                let mut state = lock(&self.state);
                state.watches.retain(|_, r| files.watch_live(r.watch));
                // Give every enabled watch a fair turn when maxevents truncates
                // simultaneous readiness. Readiness itself is nonconsuming.
                let mut order: Vec<i32> = state.watches.keys().copied().collect();
                if let Some(last) = state.last {
                    let split = order.partition_point(|&fd| fd <= last);
                    order.rotate_left(split);
                }
                let mut raw = Vec::new();
                let mut delivered = Vec::new();
                let mut stale = Vec::new();
                for fd in order {
                    let registration = state.watches[&fd];
                    let Some(bits) = Self::query(files, registration)? else {
                        stale.push(fd);
                        continue;
                    };
                    if bits != 0 {
                        raw.extend_from_slice(&bits.to_le_bytes());
                        raw.extend_from_slice(&[0; 4]);
                        raw.extend_from_slice(&registration.data.to_le_bytes());
                        delivered.push(fd);
                        if delivered.len() == max {
                            break;
                        }
                    }
                }
                for fd in stale {
                    state.watches.remove(&fd);
                }
                if !delivered.is_empty() {
                    // Leave the caller's remaining output rows intact. Only
                    // disarm one-shot after the successful guest copy.
                    write(host, address, &raw)?;
                    for &fd in &delivered {
                        if let Some(r) = state.watches.get_mut(&fd) {
                            if r.oneshot {
                                r.enabled = false;
                            }
                        }
                    }
                    state.last = delivered.last().copied();
                    return Ok(delivered.len() as u64);
                }
            }
            let current = Instant::now();
            if deadline.is_some_and(|d| current >= d) {
                return Ok(0);
            }
            if !worker && timeout.is_none_or(|t| t > OWNER_WAIT) {
                return Err(95);
            }
            std::thread::sleep(
                deadline.map_or(SLICE, |d| d.saturating_duration_since(current).min(SLICE)),
            );
        }
    }
}
impl Files {
    fn epoll_create(&self, flags: u32) -> Result<u64> {
        if flags & !CLOEXEC != 0 {
            return Err(22);
        }
        let mut table = lock(&self.table);
        if table.fds.len() >= 4096 {
            return Err(24);
        }
        let fd = table.add(Open::new(
            Source::Epoll(Arc::new(Epoll::default())),
            true,
            true,
        ))?;
        if flags & CLOEXEC != 0 {
            table.cloexec.insert(fd as i32);
        }
        Ok(fd)
    }
    fn epoll(&self, fd: i32) -> Result<Arc<Epoll>> {
        let record = self.record(fd)?;
        let file = lock(&record);
        match &file.source {
            Source::Epoll(epoll) => Ok(Arc::clone(epoll)),
            _ => Err(22),
        }
    }
    fn watch_live(&self, watch: ReadinessWatch) -> bool {
        lock(&self.table).fd_epochs.get(&watch.fd) == Some(&watch.epoch)
    }
    fn watch_epoll(&self, fd: i32) -> Result<ReadinessWatch> {
        let (record, epoch) = {
            let table = lock(&self.table);
            (
                table.fds.get(&fd).cloned().ok_or(9)?,
                *table.fd_epochs.get(&fd).ok_or(9)?,
            )
        };
        let file = record.try_lock().map_err(|e| match e {
            std::sync::TryLockError::WouldBlock => 11,
            std::sync::TryLockError::Poisoned(_) => 5,
        })?;
        let pipe = matches!(file.source, Source::Reader(_));
        match &file.source {
            Source::Reader(_) | Source::Event(_) | Source::Timer(_) | Source::ActivitySignal(_) => {
            }
            #[cfg(unix)]
            Source::Writer(_) => {}
            #[cfg(windows)]
            Source::Writer(_) => return Err(95),
            Source::Epoll(_) => return Err(95), // no nested watch graph
            _ => return Err(1),                 // regular file or unsupported device
        }
        drop(file);
        let watch = ReadinessWatch { fd, epoch, pipe };
        if !self.watch_live(watch) {
            return Err(9);
        }
        Ok(watch)
    }
}
pub(crate) fn epoll_dispatch(c: &mut Call, op: &str) -> Outcome {
    let result: Result<u64> = (|| {
        let files = c.host.filesystem().ok_or(9)?;
        let fd = c.x(0) as i32;
        match op {
            "epoll_create" => {
                if fd <= 0 {
                    return Err(22);
                }
                files.epoll_create(0)
            }
            "epoll_create1" => files.epoll_create(c.x(0) as u32),
            "epoll_ctl" => {
                if fd == c.x(2) as i32 {
                    return Err(22);
                }
                files
                    .epoll(fd)?
                    .control(files, c.host, c.x(1) as i32, c.x(2) as i32, c.x(3))
            }
            _ => {
                let max = usize::try_from(c.x(2) as i32).map_err(|_| 22)?;
                if op != "epoll_wait" && c.x(4) != 0 {
                    return Err(95);
                }
                let timeout = if matches!(op, "epoll_pwait2" | "epoll_pwait2_64") {
                    readiness::timespec(c.host, c.x(3))?
                } else {
                    let ms = c.x(3) as i32;
                    (ms >= 0).then(|| Duration::from_millis(ms as u64))
                };
                files.epoll(fd)?.wait(files, c.host, c.x(1), max, timeout)
            }
        }
    })();
    match result {
        Ok(value) => c.ret(value),
        Err(errno) => c.errno_failure(errno),
    }
}
