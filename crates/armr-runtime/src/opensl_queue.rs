//! Host-owned, finite OpenSL PCM queue. Guest pointers are never retained;
//! callbacks are returned to the existing managed guest worker, not executed here.
use std::collections::VecDeque;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
#[repr(C)]
#[derive(Copy, Clone)]
pub struct Sink {
    pub(crate) ctx: *mut c_void,
    pub(crate) write: unsafe extern "C" fn(*mut c_void, *const u8, usize) -> i32,
    pub(crate) play: unsafe extern "C" fn(*mut c_void, i32),
    pub(crate) clear: unsafe extern "C" fn(*mut c_void),
    pub(crate) frames: unsafe extern "C" fn(*mut c_void) -> u64,
    pub(crate) lost: unsafe extern "C" fn(*mut c_void) -> i32,
}
// SAFETY: the C++ adapter owns the source until after its synchronous transport
// close/join. All functions refer to the same mutex-protected Rust audio source,
// not guest code or guest memory. Worker and control calls are serialized here.
unsafe impl Send for Sink {}
unsafe impl Sync for Sink {}
impl Sink {
    pub(crate) fn play(self, v: bool) {
        unsafe { (self.play)(self.ctx, i32::from(v)) }
    }
    pub(crate) fn clear(self) {
        unsafe { (self.clear)(self.ctx) }
    }
    pub(crate) fn frames(self) -> u64 {
        unsafe { (self.frames)(self.ctx) }
    }
    pub(crate) fn lost(self) -> bool {
        unsafe { (self.lost)(self.ctx) != 0 }
    }
    pub(crate) fn write(self, data: &[u8]) -> i32 {
        unsafe { (self.write)(self.ctx, data.as_ptr(), data.len()) }
    }
}
const PARAM: u32 = 2;
const MEM: u32 = 3;
const FULL: u32 = 7;
const INTERNAL: u32 = 13;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const STOPPED: u32 = 1;
const PLAYING: u32 = 3;
const SLICE_FRAMES: usize = 4096;

struct Buffer {
    pcm: Vec<u8>,
    sent: usize,
    silent_out: Duration,
}
#[derive(Default)]
struct State {
    queue: VecDeque<Buffer>,
    bytes: usize,
    pending: usize,
    reserved: usize,
    epoch: u64,
    index: u32,
    mode: u32,
    callback: [u64; 2],
    dead: bool,
    failed: bool,
    sink_epoch: u64,
    accepted_frames: u64,
    silent_frames: u64,
    // Marker is present only during playing, paced fallback on the head buffer.
    since: Option<Instant>,
}
pub struct Queue {
    sink: Option<Sink>,
    rate: u32,
    bpf: usize,
    capacity: usize,
    state: Mutex<State>,
    wake: Condvar,
}
impl Queue {
    fn new(rate: u32, bpf: u32, capacity: u32, sink: Option<Sink>) -> Option<Self> {
        if !(8000..=384000).contains(&rate)
            || !(1..=120).contains(&bpf)
            || !(1..=64).contains(&capacity)
        {
            return None;
        }
        let mut queue = VecDeque::new();
        queue.try_reserve_exact(capacity as usize).ok()?;
        Some(Self {
            sink,
            rate,
            bpf: bpf as usize,
            capacity: capacity as usize,
            state: Mutex::new(State {
                queue,
                mode: STOPPED,
                sink_epoch: sink.map_or(0, Sink::frames),
                ..Default::default()
            }),
            wake: Condvar::new(),
        })
    }
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn elapsed(&self, s: &mut State) {
        if let Some(t) = s.since.take() {
            if let Some(b) = s.queue.front_mut() {
                b.silent_out = b.silent_out.saturating_add(t.elapsed());
            }
        }
    }
    fn frames(&self, s: &State) -> u64 {
        if let Some(a) = self.sink.filter(|_| !s.failed) {
            return a.frames().saturating_sub(s.sink_epoch);
        }
        let partial = s.queue.front().map_or(0, |b| {
            let elapsed = b.silent_out + s.since.map_or(Duration::ZERO, |t| t.elapsed());
            ((elapsed.as_nanos() * u128::from(self.rate) / 1_000_000_000) as u64)
                .min(((b.pcm.len() - b.sent) / self.bpf) as u64)
        });
        s.silent_frames.saturating_add(partial)
    }
    fn set_mode(&self, v: u32) -> u32 {
        let mut s = self.lock();
        if s.dead {
            return INTERNAL;
        }
        if !(1..=3).contains(&v) {
            return PARAM;
        }
        self.elapsed(&mut s);
        s.mode = v;
        if let Some(sink) = self.sink.filter(|_| !s.failed) {
            sink.play(v == PLAYING);
        }
        if v == STOPPED {
            if let Some(a) = self.sink {
                a.clear();
                s.sink_epoch = a.frames();
            }
            s.silent_frames = 0;
            s.accepted_frames = 0;
            if let Some(b) = s.queue.front_mut() {
                b.sent = 0;
                b.silent_out = Duration::ZERO;
            }
        }
        self.wake.notify_all();
        0
    }
    fn clear(&self) -> u32 {
        let mut s = self.lock();
        if s.dead {
            return INTERNAL;
        }
        s.queue.clear();
        s.epoch = s.epoch.wrapping_add(1);
        s.bytes = 0;
        s.index = 0;
        s.since = None;
        s.silent_frames = 0;
        s.accepted_frames = 0;
        if let Some(a) = self.sink {
            a.clear();
            s.sink_epoch = a.frames();
        }
        self.wake.notify_all();
        0
    }
    fn enqueue(&self, addr: u64, len: u64, copy: impl FnOnce(&mut [u8]) -> bool) -> u32 {
        if addr == 0
            || len == 0
            || len > u64::from(u32::MAX)
            || addr.checked_add(len - 1).is_none()
            || len % self.bpf as u64 != 0
        {
            return PARAM;
        }
        let len = len as usize;
        // Reserve before touching guest memory. Do not block Stop, Clear or the
        // device feeder while validating/copying a potentially large guest buffer.
        let mut s = self.lock();
        if s.dead {
            return INTERNAL;
        }
        if s.queue.len() + s.pending >= self.capacity || len > MAX_BYTES - s.bytes - s.reserved {
            return FULL;
        }
        s.pending += 1;
        s.reserved += len;
        let epoch = s.epoch;
        drop(s);
        struct Reservation<'a>(&'a Queue, usize);
        impl Drop for Reservation<'_> {
            fn drop(&mut self) {
                if self.1 > 0 {
                    let mut s = self.0.lock();
                    s.pending -= 1;
                    s.reserved -= self.1;
                }
            }
        }
        let mut reservation = Reservation(self, len);
        let mut pcm = Vec::new();
        if pcm.try_reserve_exact(len).is_err() {
            return MEM;
        }
        pcm.resize(len, 0);
        if !copy(&mut pcm) {
            return PARAM;
        }
        let mut s = self.lock();
        s.pending -= 1;
        s.reserved -= len;
        reservation.1 = 0;
        if s.dead {
            return INTERNAL;
        }
        if s.epoch != epoch {
            return 1;
        } // Clear linearized during the copy.
        s.bytes += len;
        s.queue.push_back(Buffer {
            pcm,
            sent: 0,
            silent_out: Duration::ZERO,
        });
        self.wake.notify_all();
        0
    }
    fn shutdown(&self) {
        let mut s = self.lock();
        s.dead = true;
        s.queue.clear();
        s.epoch = s.epoch.wrapping_add(1);
        s.bytes = 0;
        s.since = None;
        if let Some(a) = self.sink {
            a.play(false);
            a.clear();
        }
        self.wake.notify_all();
    }
    fn next(&self) -> Option<[u64; 2]> {
        let mut s = self.lock();
        loop {
            while !s.dead && (s.mode != PLAYING || s.queue.is_empty()) {
                s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            if s.dead {
                return None;
            }
            if let Some(a) = self.sink.filter(|_| !s.failed) {
                let b = s.queue.front_mut()?;
                let end = (b.sent + SLICE_FRAMES * self.bpf).min(b.pcm.len());
                let n = end - b.sent;
                let result = if a.lost() {
                    -1
                } else {
                    a.write(&b.pcm[b.sent..end])
                };
                match result {
                    1 => {
                        b.sent = end;
                        let done = end == b.pcm.len();
                        s.accepted_frames = s.accepted_frames.saturating_add((n / self.bpf) as u64);
                        if !done {
                            drop(s);
                            s = self.lock();
                            continue;
                        }
                    }
                    0 => {
                        (s, _) = self
                            .wake
                            .wait_timeout(s, Duration::from_millis(2))
                            .unwrap_or_else(|e| e.into_inner());
                        continue;
                    }
                    _ => {
                        let played = self.frames(&s);
                        // Only confirmed mixer consumption counts. A partially written
                        // front buffer resumes fallback from its consumed prefix.
                        let accepted = s.accepted_frames;
                        let b = s.queue.front_mut()?;
                        let head = (b.sent / self.bpf) as u64;
                        b.sent = (played
                            .saturating_sub(accepted.saturating_sub(head))
                            .min(head) as usize)
                            * self.bpf;
                        s.silent_frames = played;
                        s.failed = true;
                        a.play(false);
                        continue;
                    }
                }
            } else {
                self.elapsed(&mut s);
                let b = s.queue.front()?;
                let remaining = ((b.pcm.len() - b.sent) / self.bpf) as u64;
                let duration = Duration::from_nanos(
                    (remaining * 1_000_000_000).div_ceil(u64::from(self.rate)),
                );
                if b.silent_out < duration {
                    let timeout = duration - b.silent_out;
                    s.since = Some(Instant::now());
                    (s, _) = self
                        .wake
                        .wait_timeout(s, timeout)
                        .unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                s.silent_frames = s.silent_frames.saturating_add(remaining);
            }
            let b = s.queue.pop_front()?;
            s.bytes -= b.pcm.len();
            s.index = s.index.wrapping_add(1);
            s.since = None;
            return Some(s.callback);
        }
    }
}
fn guarded<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}
/// # Safety
/// Optional sink callbacks are valid and thread-safe until all queue calls finish and it is dropped.
#[no_mangle]
pub unsafe extern "C" fn armr_slq_open_v1(
    rate: u32,
    bpf: u32,
    capacity: u32,
    sink: *const Sink,
) -> *mut Queue {
    guarded(std::ptr::null_mut(), || {
        Queue::new(rate, bpf, capacity, unsafe { sink.as_ref() }.copied())
            .map_or(std::ptr::null_mut(), |q| Box::into_raw(Box::new(q)))
    })
}
type ReadGuest = unsafe extern "C" fn(*mut c_void, u64, *mut u8, usize) -> i32;
#[repr(C)]
pub struct QueueFormat {
    rate: u32,
    channels: u32,
    container: u32,
    valid: u32,
    kind: u32,
    big: u32,
    bpf: u32,
    slots: u32,
}
/// # Safety
/// read synchronously copies bounded guest bytes. out is writable on successful parsing.
#[no_mangle]
pub unsafe extern "C" fn armr_slq_parse_pcm_v1(
    locator: u32,
    slots: u32,
    addr: u64,
    ctx: *mut c_void,
    read: Option<ReadGuest>,
    out: *mut QueueFormat,
) -> u32 {
    guarded(INTERNAL, || {
        let (Some(slots), Some(read), Some(out)) =
            (armr_audio::queue_capacity(locator, slots), read, unsafe {
                out.as_mut()
            })
        else {
            return PARAM;
        };
        let Ok(f) = armr_audio::PcmFormat::read_opensl(addr, |a, p| unsafe {
            read(ctx, a, p.as_mut_ptr(), p.len()) != 0
        }) else {
            return PARAM;
        };
        *out = QueueFormat {
            rate: f.rate_hz(),
            channels: f.channels,
            container: f.container_bits,
            valid: f.valid_bits,
            kind: f.kind as u32,
            big: u32::from(f.big_endian),
            bpf: f.bytes_per_frame(),
            slots,
        };
        0
    })
}
/// # Safety
/// q is live. The host callback may only copy the requested guest bytes into the provided destination synchronously.
#[no_mangle]
pub unsafe extern "C" fn armr_slq_enqueue_v1(
    q: *const Queue,
    addr: u64,
    len: u64,
    ctx: *mut c_void,
    read: Option<ReadGuest>,
) -> u32 {
    guarded(INTERNAL, || {
        let (Some(q), Some(read)) = (unsafe { q.as_ref() }, read) else {
            return PARAM;
        };
        q.enqueue(addr, len, |buf| unsafe {
            read(ctx, addr, buf.as_mut_ptr(), buf.len()) != 0
        })
    })
}
/// # Safety
/// q is live; callers must wake/finish the sole next() waiter before close.
#[no_mangle]
pub unsafe extern "C" fn armr_slq_control_v1(q: *const Queue, op: u32, v: u64, w: u64) -> i64 {
    guarded(-i64::from(INTERNAL), || {
        let Some(q) = (unsafe { q.as_ref() }) else {
            return -i64::from(PARAM);
        };
        match op {
            0 => i64::from(q.lock().mode),
            1 => -i64::from(u32::try_from(v).map_or(PARAM, |v| q.set_mode(v))),
            2 => {
                let s = q.lock();
                let ms = u128::from(q.frames(&s)) * 1000 / u128::from(q.rate);
                ms.min(u128::from(u32::MAX)) as i64
            }
            3 => -i64::from(q.clear()),
            4 => {
                let mut s = q.lock();
                s.callback = [v, w];
                0
            }
            5 => {
                let s = q.lock();
                ((u64::from(s.index) << 32) | s.queue.len() as u64) as i64
            }
            6 => {
                q.shutdown();
                0
            }
            7 => i64::from(q.lock().failed),
            _ => -i64::from(PARAM),
        }
    })
}
/// # Safety
/// q is live with only one waiter. out points to two writable u64 slots.
#[no_mangle]
pub unsafe extern "C" fn armr_slq_next_v1(q: *const Queue, out: *mut [u64; 2]) -> i32 {
    guarded(-1, || {
        let (Some(q), Some(out)) = (unsafe { q.as_ref() }, unsafe { out.as_mut() }) else {
            return -1;
        };
        match q.next() {
            Some(cb) => {
                *out = cb;
                1
            }
            None => 0,
        }
    })
}
/// # Safety
/// Exclusive pointer returned from open, after all calls and waiters finish.
#[no_mangle]
pub unsafe extern "C" fn armr_slq_close_v1(q: *mut Queue) {
    if !q.is_null() {
        guarded((), || {
            let q = unsafe { Box::from_raw(q) };
            q.shutdown();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{mpsc, Arc};
    use std::thread;
    #[test]
    fn refuse_oversize_overflow_and_capacity_before_guest_read() {
        let q = Queue::new(8000, 2, 1, None).unwrap();
        let refused = |_: &mut [u8]| panic!("read before limits were checked");
        assert_eq!(q.enqueue(u64::MAX, 2, refused), PARAM);
        assert_eq!(q.enqueue(1, (MAX_BYTES + 2) as u64, refused), FULL);
        assert_eq!(q.enqueue(1, 2, |_| false), PARAM);
        assert_eq!(
            q.enqueue(1, 2, |p| {
                p.copy_from_slice(&[1, 2]);
                true
            }),
            0
        );
        assert_eq!(q.enqueue(1, 2, refused), FULL);
        assert_eq!(q.lock().queue.front().unwrap().pcm, [1, 2]);
    }
    #[test]
    fn clear_during_copy_cannot_resurrect_or_exceed_budget() {
        let q = Arc::new(Queue::new(44100, 4, 1, None).unwrap());
        let copy = q.clone();
        let (started, wait) = mpsc::channel();
        let (resume, next) = mpsc::channel();
        let worker = thread::spawn(move || {
            copy.enqueue(12, 8, |buf| {
                started.send(()).unwrap();
                next.recv().unwrap();
                buf.fill(1);
                true
            })
        });
        wait.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(q.clear(), 0);
        assert_eq!(q.enqueue(20, 8, |_| panic!("reservation bypassed")), FULL);
        resume.send(()).unwrap();
        assert_eq!(worker.join().unwrap(), 1);
        assert_eq!(q.lock().queue.len(), 0);
        assert_eq!(q.enqueue(20, 4, |_| true), 0);
    }
    #[test]
    fn pause_stops_fallback_clock_and_shutdown_wakes_waiter() {
        let q = Arc::new(Queue::new(8000, 2, 1, None).unwrap());
        let run = q.clone();
        assert_eq!(q.enqueue(8, 8000 * 2, |_| true), 0);
        assert_eq!(q.set_mode(3), 0);
        let worker = thread::spawn(move || run.next());
        let until = Instant::now() + Duration::from_secs(2);
        while {
            let s = q.lock();
            q.frames(&s) < 8
        } {
            assert!(Instant::now() < until);
            thread::yield_now();
        }
        assert_eq!(q.set_mode(2), 0);
        let paused = {
            let s = q.lock();
            q.frames(&s)
        };
        thread::sleep(Duration::from_millis(4));
        let s = q.lock();
        assert_eq!(q.frames(&s), paused);
        drop(s);
        q.shutdown();
        assert!(worker.join().unwrap().is_none());
    }
}
