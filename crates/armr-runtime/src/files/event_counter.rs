//! Process-local Android eventfd counters. The actual shared open description
//! owns the count, semaphore mode and status flags, never a host kernel fd.
//! Blocking waits release the descriptor lock and only run on a tracked
//! guest worker that can be canceled on process exit.
use super::*;
use std::{sync::Condvar, time::Duration};

const NONBLOCK: u32 = 0x800;
pub(super) const CLOEXEC: u32 = 0x80000;
const SEMAPHORE: u32 = 1;
const MAX_COUNTER: u64 = u64::MAX - 1;
const WAIT: Duration = Duration::from_millis(4);

struct State {
    counter: u64,
    nonblock: bool,
}
pub(super) struct EventCounter {
    state: Mutex<State>,
    changed: Condvar,
    semaphore: bool,
}
impl EventCounter {
    fn new(initial: u32, flags: u32) -> Result<Self> {
        if flags & !(NONBLOCK | CLOEXEC | SEMAPHORE) != 0 {
            return Err(22);
        }
        Ok(Self {
            state: Mutex::new(State {
                counter: u64::from(initial),
                nonblock: flags & NONBLOCK != 0,
            }),
            changed: Condvar::new(),
            semaphore: flags & SEMAPHORE != 0,
        })
    }
    // ALOOPER event bits; translate explicitly for libc poll.
    pub(super) fn ready(&self) -> i32 {
        let state = lock(&self.state);
        i32::from(state.counter != 0) | (i32::from(state.counter < MAX_COUNTER) << 1)
    }
    fn flags(&self) -> u64 {
        2 | if lock(&self.state).nonblock {
            u64::from(NONBLOCK)
        } else {
            0
        }
    }
    fn set_flags(&self, flags: u32) -> Result<u64> {
        if flags & !(NONBLOCK | 3) != 0 {
            return Err(22);
        }
        lock(&self.state).nonblock = flags & NONBLOCK != 0;
        self.changed.notify_all();
        Ok(0)
    }
    fn transact<T>(
        &self,
        host: &Host,
        mut attempt: impl FnMut(&mut State) -> Result<Option<T>>,
    ) -> Result<T> {
        let workers = host.workers().ok();
        loop {
            // Do not take the worker lock while holding event state.
            if workers.is_some_and(|w| w.is_exiting()) {
                return Err(4);
            }
            {
                let mut state = lock(&self.state);
                if let Some(value) = attempt(&mut state)? {
                    self.changed.notify_all();
                    return Ok(value);
                }
                if state.nonblock {
                    return Err(11);
                }
            }
            if !workers.is_some_and(|w| w.is_current_worker()) {
                // The Activity owner must continue pumping the real window.
                // Do not claim successful blocking reads on that thread.
                return Err(95);
            }
            let state = lock(&self.state);
            // A writer may have changed the state before this reacquire; the
            // short bounded wait prevents a lost notification or exit hang.
            let _guard = self
                .changed
                .wait_timeout(state, WAIT)
                .unwrap_or_else(|e| e.into_inner());
        }
    }
    pub(super) fn read(&self, host: &Host, address: u64) -> Result<u64> {
        if address == 0 || !host.writable(address, 8) {
            return Err(14);
        }
        self.transact(host, |state| {
            if state.counter == 0 {
                return Ok(None);
            }
            let count = if self.semaphore { 1 } else { state.counter };
            // No counter is consumed until all eight guest bytes publish.
            write(host, address, &count.to_le_bytes())?;
            state.counter -= count;
            Ok(Some(8))
        })
    }
    pub(super) fn write(&self, host: &Host, value: u64) -> Result<u64> {
        if value == u64::MAX {
            return Err(22);
        }
        self.transact(host, |state| {
            let Some(next) = state
                .counter
                .checked_add(value)
                .filter(|&count| count <= MAX_COUNTER)
            else {
                return Ok(None);
            };
            state.counter = next;
            Ok(Some(8))
        })
    }
    pub(super) fn transfer(
        &self,
        host: &Host,
        address: u64,
        size: u64,
        writing: bool,
        positional: bool,
    ) -> Result<u64> {
        if positional {
            return Err(29);
        }
        if size < 8 {
            return Err(22);
        }
        if writing {
            self.write(host, host.read_u64(address).ok_or(14)?)
        } else {
            self.read(host, address)
        }
    }
}
impl Files {
    pub(super) fn open_event_counter(&self, initial: u32, flags: u32) -> Result<u64> {
        let event = EventCounter::new(initial, flags)?;
        let mut table = lock(&self.table);
        if table.fds.len() >= 4096 {
            return Err(24);
        }
        let fd = table.add(Open::new(Source::Event(Arc::new(event)), true, true))?;
        if flags & CLOEXEC != 0 {
            table.cloexec.insert(fd as i32);
        }
        Ok(fd)
    }
    pub(super) fn event_counter(&self, fd: i32) -> Result<Arc<EventCounter>> {
        let record = self.record(fd)?;
        let file = lock(&record);
        match &file.source {
            Source::Event(event) => Ok(Arc::clone(event)),
            _ => Err(22),
        }
    }
    pub(super) fn special_control(&self, fd: i32, cmd: i32, arg: u64) -> Option<Result<u64>> {
        let record = match self.record(fd) {
            Ok(record) => record,
            Err(errno) => return Some(Err(errno)),
        };
        enum Special {
            Event(Arc<EventCounter>),
            Timer(Arc<super::timer_counter::TimerCounter>),
            Epoll,
            InputSignal,
        }
        let special = {
            let file = lock(&record);
            match &file.source {
                Source::Event(event) => Special::Event(Arc::clone(event)),
                Source::Timer(timer) => Special::Timer(Arc::clone(timer)),
                Source::Epoll(_) => Special::Epoll,
                Source::ActivitySignal(_) => Special::InputSignal,
                _ => return None,
            }
        };
        Some(match cmd {
            3 => Ok(match &special {
                Special::Event(event) => event.flags(),
                Special::Timer(timer) => timer.flags(),
                Special::Epoll => 2,
                Special::InputSignal => u64::from(NONBLOCK),
            }),
            4 => match &special {
                Special::Event(event) => event.set_flags(arg as u32),
                Special::Timer(timer) => timer.set_flags(arg as u32),
                Special::InputSignal => {
                    if (arg as u32) == NONBLOCK {
                        Ok(0)
                    } else {
                        Err(95)
                    }
                }
                Special::Epoll => {
                    if arg & !3 == 0 {
                        Ok(0)
                    } else {
                        Err(22)
                    }
                }
            },
            _ => Err(22),
        })
    }
}
