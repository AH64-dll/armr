//! A queue-owned, nonblocking guest read descriptor. A newly nonempty
//! Android input queue marks it readable, draining the queue clears it.
//! Duplicates share readiness. Closing/reusing its numerical guest fd cannot
//! close or notify a replacement when the queue is torn down.
use super::*;
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Weak,
};
const EMPTY: u8 = 0;
const BYTE: u8 = 1;
const CLOSED: u8 = 2;
pub(crate) struct InputSignal {
    state: Arc<AtomicU8>,
    table: Weak<Mutex<Table>>,
    watch: ReadinessWatch,
}
impl InputSignal {
    pub(crate) fn watch(&self) -> ReadinessWatch {
        self.watch
    }
    pub(crate) fn set(&self, value: bool) {
        self.state
            .store(if value { BYTE } else { EMPTY }, Ordering::Release);
    }
}
impl Drop for InputSignal {
    fn drop(&mut self) {
        self.state.store(CLOSED, Ordering::Release);
        if let Some(table) = self.table.upgrade() {
            let mut t = lock(&table);
            if t.fd_epochs.get(&self.watch.fd) == Some(&self.watch.epoch) {
                t.remove(self.watch.fd);
            }
        }
    }
}
pub(super) fn read(value: &AtomicU8, bytes: &mut [u8]) -> io::Result<usize> {
    if bytes.is_empty() {
        return Ok(0);
    }
    match value.compare_exchange(BYTE, EMPTY, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => {
            bytes[0] = 0;
            Ok(1)
        }
        Err(CLOSED) => Ok(0),
        _ => Err(io::ErrorKind::WouldBlock.into()),
    }
}
pub(super) fn readiness(value: &AtomicU8) -> Readiness {
    match value.load(Ordering::Acquire) {
        BYTE => Readiness::Ready(1),
        CLOSED => Readiness::Ready(8),
        _ => Readiness::Pending,
    }
}
impl Files {
    pub(crate) fn new_input_signal(&self) -> Result<InputSignal> {
        let state = Arc::new(AtomicU8::new(EMPTY));
        let mut table = lock(&self.table);
        let fd = table.add(Open::new(
            Source::ActivitySignal(state.clone()),
            true,
            false,
        ))? as i32;
        table.cloexec.insert(fd);
        let watch = ReadinessWatch {
            fd,
            epoch: table.fd_epochs[&fd],
            pipe: false,
        };
        Ok(InputSignal {
            state,
            table: Arc::downgrade(&self.table),
            watch,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Exercise the real queue descriptor table on Windows as well as Unix.
    // The additional import-level oracle below uses the Unix libc guest harness.
    #[test]
    fn signal_duplicate_drains_once_and_replacement_fd_survives_drop() {
        let files = Files::new(4096, 1024);
        let signal = files.new_input_signal().unwrap();
        let fd = signal.watch().fd();
        let original = files.record(fd).unwrap();
        let dup = lock(&files.table).insert(original.clone()).unwrap() as i32;
        let dup_record = files.record(dup).unwrap();
        let flag = match &lock(&dup_record).source {
            Source::ActivitySignal(s) => Arc::clone(s),
            _ => panic!("duplicate lost input signal"),
        };
        assert_eq!(readiness(&flag), Readiness::Pending);
        signal.set(true);
        let mut byte = [7];
        assert_eq!(read(&flag, &mut []).unwrap(), 0);
        assert_eq!(read(&flag, &mut byte).unwrap(), 1);
        assert_eq!(byte, [0]);
        assert_eq!(
            read(&flag, &mut byte).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        lock(&files.table).remove(fd).unwrap();
        let replacement = files.new_input_signal().unwrap();
        assert_eq!(replacement.watch().fd(), fd);
        drop(signal);
        assert_eq!(read(&flag, &mut byte).unwrap(), 0);
        assert_eq!(readiness(&flag), Readiness::Ready(8));
        assert!(!Arc::ptr_eq(&files.record(fd).unwrap(), &original));
        assert_eq!(
            files.watch_looper(fd).unwrap().epoch,
            replacement.watch().epoch
        );
    }

    #[cfg(unix)]
    #[test]
    fn queue_readiness_shares_duplicates_and_drop_never_closes_a_reused_fd() {
        let g = crate::testing::Guest::new();
        let files = g.runtime.host.filesystem().unwrap();
        let signal = files.new_input_signal().unwrap();
        let fd = signal.watch().fd() as u64;
        let duplicate = g.call("dup", &[fd]);
        assert_ne!(duplicate, u64::MAX);
        assert_eq!(g.call("fcntl", &[fd, 3, 0]), 0x800);
        assert_eq!(g.call("read", &[fd, g.data, 1]), u64::MAX);
        signal.set(true);
        assert_eq!(g.call("read", &[duplicate, g.data, 0]), 0);
        assert_eq!(g.call("read", &[duplicate, g.data, 1]), 1);
        assert_eq!(g.bytes(g.data, 1), [0]);
        assert_eq!(g.call("read", &[fd, g.data, 1]), u64::MAX);
        assert_eq!(g.call("close", &[fd]), 0);
        let new_fd = g.call("eventfd", &[2, 0]);
        assert_eq!(new_fd, fd);
        drop(signal);
        assert_eq!(g.call("read", &[duplicate, g.data, 1]), 0);
        assert_eq!(g.call("read", &[new_fd, g.data, 8]), 8);
        assert_eq!(g.bytes(g.data, 8), 2u64.to_le_bytes());
    }
}
