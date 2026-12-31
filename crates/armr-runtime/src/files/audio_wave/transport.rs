//! File-backed OpenSL transport lives with the retained VFS file. Only
//! device operations cross the ABI. No guest function runs on this thread.
use super::Wave;
mod events;
use events::{Clock, Timeline, HEADATEND, SUPPORTED, UNKNOWN};
#[cfg(test)]
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

const STOPPED: i64 = 1;
const PAUSED: i64 = 2;
const PLAYING: i64 = 3;
const PARAM: i64 = -2;
const LOST: i64 = -5;
const CONTROL_GET_STATE: u32 = 0;
const CONTROL_SET_STATE: u32 = 1;
const CONTROL_POSITION: u32 = 2;
const CONTROL_DURATION: u32 = 3;
const CONTROL_SEEK: u32 = 4;
const CONTROL_SET_LOOP: u32 = 5;
const CONTROL_GET_LOOP: u32 = 6;
const CONTROL_SET_EVENTS: u32 = 7;
const CONTROL_GET_EVENTS: u32 = 8;
const CONTROL_SHUTDOWN: u32 = 9;
const CONTROL_SET_MARKER: u32 = 10;
const CONTROL_CLEAR_MARKER: u32 = 11;
const CONTROL_GET_MARKER: u32 = 12;
const CONTROL_SET_PERIOD: u32 = 13;
const CONTROL_GET_PERIOD: u32 = 14;
const UNSUPPORTED: i64 = -12;
const QUANTUM: Duration = Duration::from_millis(2);
use crate::opensl_queue::Sink;
struct State {
    mode: i64,
    epoch: u64,
    base: u64,
    next: u64,
    sink_base: u64,
    looping: bool,
    closed: bool,
    failed: bool,
    events: Clock,
}
struct Shared {
    wave: Wave,
    sink: Sink,
    state: Mutex<State>,
    wake: Condvar,
    #[cfg(test)]
    read_attempts: std::sync::atomic::AtomicU64,
}
pub struct Playback {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
impl Shared {
    fn timeline(&self, s: &State) -> Timeline {
        Timeline {
            rate: u64::from(self.wave.info.sample_rate),
            total: self.wave.info.frames,
            looping: s.looping,
        }
    }
    fn progress(&self, s: &State) -> u64 {
        let elapsed = self.sink.frames().saturating_sub(s.sink_base);
        let position = s.base.saturating_add(elapsed);
        if s.looping {
            position
        } else {
            position.min(self.wave.info.frames)
        }
    }
    fn frames(&self, s: &State) -> u64 {
        let progress = self.progress(s);
        if s.looping {
            progress % self.wave.info.frames
        } else {
            progress
        }
    }
    fn observe(&self, s: &mut State) {
        if s.mode == PLAYING {
            let t = self.timeline(s);
            let progress = self.progress(s);
            if s.events.advance(t, progress) {
                self.wake.notify_all();
            }
        }
    }
    fn reset(&self, s: &mut State, frame: u64) {
        s.epoch = s.epoch.wrapping_add(1);
        self.sink.clear();
        s.sink_base = self.sink.frames();
        s.next = frame;
        s.base = frame;
        let t = self.timeline(s);
        s.events.reset(t, frame);
    }
    fn callback(&self, function: u64, context: u64) -> i64 {
        let mut s = lock(&self.state);
        if s.closed || s.failed {
            return LOST;
        }
        if function & 3 != 0 {
            return PARAM;
        }
        self.observe(&mut s);
        let t = self.timeline(&s);
        s.events.set_callback(t, [function, context]);
        self.wake.notify_all();
        0
    }
    fn next_event(&self) -> std::result::Result<Option<[u64; 3]>, ()> {
        let mut s = lock(&self.state);
        loop {
            if s.closed {
                return Ok(None);
            }
            if s.failed {
                return Err(());
            }
            if let Some(event) = s.events.take() {
                return Ok(Some(event));
            }
            s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }
    fn shutdown(&self) {
        let mut s = lock(&self.state);
        self.end(&mut s);
    }
    fn end(&self, s: &mut State) {
        s.closed = true;
        s.events.clear_pending();
        self.sink.play(false);
        self.sink.clear();
        self.wake.notify_all();
    }
    fn command(&self, op: u32, arg: u32) -> i64 {
        let mut s = lock(&self.state);
        if op == CONTROL_SHUTDOWN {
            self.end(&mut s);
            return 0;
        }
        if s.closed {
            return LOST;
        }
        match op {
            CONTROL_GET_EVENTS => return i64::from(s.events.mask),
            CONTROL_GET_MARKER => return i64::from(s.events.marker),
            CONTROL_GET_PERIOD => return i64::from(s.events.period),
            _ => {}
        }
        if op == CONTROL_GET_LOOP {
            return i64::from(s.looping);
        }
        if op == CONTROL_GET_STATE {
            return s.mode;
        }
        let rate = u64::from(self.wave.info.sample_rate);
        if op == CONTROL_DURATION {
            return (self.wave.info.frames * 1000 / rate) as i64;
        }
        if op == CONTROL_POSITION {
            return (self.frames(&s) * 1000 / rate) as i64;
        }
        if s.failed || self.sink.lost() {
            return LOST;
        }
        // Position changes are observed before modifying subscriptions or
        // pausing, so PCM already consumed is not mistaken for prefetch.
        self.observe(&mut s);
        let t = self.timeline(&s);
        match op {
            CONTROL_SET_EVENTS => {
                if arg & !SUPPORTED != 0 {
                    return UNSUPPORTED;
                }
                s.events.set_mask(t, arg);
            }
            CONTROL_SET_MARKER if arg != UNKNOWN => s.events.set_marker(t, arg),
            CONTROL_CLEAR_MARKER => s.events.set_marker(t, UNKNOWN),
            CONTROL_SET_PERIOD if arg != 0 => s.events.set_period(t, arg),
            CONTROL_SET_STATE if (STOPPED..=PLAYING).contains(&i64::from(arg)) => {
                if s.mode == PLAYING && i64::from(arg) != PLAYING {
                    self.sink.play(false);
                    self.observe(&mut s);
                }
                s.mode = i64::from(arg);
                self.sink.play(s.mode == PLAYING);
                if s.mode == STOPPED {
                    self.reset(&mut s, 0);
                }
            }
            CONTROL_SET_LOOP if arg <= 1 => {
                let looping = arg != 0;
                if looping != s.looping {
                    // Prefetched samples might reflect an obsolete boundary.
                    // Preserve the *consumed* source frame, invalidate older
                    // in-flight reads, and refill from this same position.
                    self.sink.play(false);
                    let frame = self.frames(&s);
                    s.looping = looping;
                    self.reset(
                        &mut s,
                        if looping {
                            frame % self.wave.info.frames
                        } else {
                            frame
                        },
                    );
                    self.sink.play(s.mode == PLAYING);
                }
            }
            CONTROL_SEEK => {
                let frame = (u64::from(arg) * rate / 1000).min(self.wave.info.frames);
                self.reset(&mut s, frame);
            }
            _ => return PARAM,
        }
        self.wake.notify_all();
        0
    }
    fn fail(&self, s: &mut State) {
        s.failed = true;
        s.mode = PAUSED;
        self.sink.play(false);
        self.wake.notify_all();
    }
    fn run(&self) {
        let mut buf = [0u8; 4096];
        let mut cache = None;
        let frame_bytes = (self.wave.info.channels * self.wave.info.bits / 8) as usize;
        let total = self.wave.info.frames;
        let mut s = lock(&self.state);
        loop {
            while !s.closed && s.mode != PLAYING {
                s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            if s.closed {
                return;
            }
            if self.sink.lost() {
                self.fail(&mut s);
                return;
            }
            self.observe(&mut s);
            if s.looping && s.next == total {
                s.next = 0;
            }
            if s.next == total {
                if self.frames(&s) == total {
                    self.sink.play(false);
                    s.mode = PAUSED;
                    // Recheck after pausing the sink to cover frames
                    // consumed between the last poll and the drain test.
                    let t = self.timeline(&s);
                    let progress = self.progress(&s);
                    let crossed = s.events.advance(t, progress);
                    if s.events.end() || crossed {
                        self.wake.notify_all();
                    }
                    continue;
                }
            } else {
                let key = (s.epoch, s.next);
                let max = (buf.len() / frame_bytes) as u64;
                let n = (total - s.next).min(max);
                // A very short loop can be repeated many times in one
                // bounded submission. No allocation and no file read per frame.
                let repeated = n * if s.looping && s.next == 0 && total <= max {
                    max / total
                } else {
                    1
                };
                let bytes = repeated as usize * frame_bytes;
                let from_file = n as usize * frame_bytes;
                if cache != Some(key) {
                    drop(s);
                    #[cfg(test)]
                    self.read_attempts
                        .fetch_add(1, std::sync::atomic::Ordering::Release);
                    let read = self.wave.read(key.1, &mut buf[..from_file]);
                    s = lock(&self.state);
                    // A seek/stop can race the file read; never submit stale
                    // data to the device on returning from blocking I/O.
                    if s.closed || s.mode != PLAYING || (s.epoch, s.next) != key {
                        continue;
                    }
                    if read.is_none() {
                        self.fail(&mut s);
                        return;
                    }
                    let mut filled = from_file;
                    while filled < bytes {
                        let add = filled.min(bytes - filled);
                        buf.copy_within(..add, filled);
                        filled += add;
                    }
                    cache = Some(key);
                }
                match self.sink.write(&buf[..bytes]) {
                    1 => {
                        s.next += n;
                        // Drain pressure normally yields. Also let application
                        // control calls run even with a never-blocking endpoint.
                        if s.looping && s.next == total {
                            drop(s);
                            s = lock(&self.state);
                        }
                        continue;
                    }
                    0 => {}
                    _ => {
                        self.fail(&mut s);
                        return;
                    }
                }
            }
            (s, _) = self
                .wake
                .wait_timeout(s, QUANTUM)
                .unwrap_or_else(|e| e.into_inner());
        }
    }
}
impl Playback {
    pub(crate) fn control(&self, op: u32, arg: u32) -> Option<u32> {
        let value = self.shared.command(op, arg);
        u32::try_from(value).ok()
    }
    pub(crate) fn failed(&self) -> bool {
        let s = lock(&self.shared.state);
        s.failed || s.closed || self.shared.sink.lost()
    }
    pub(crate) fn new(wave: Wave, sink: Sink) -> Option<Self> {
        if sink.ctx.is_null() || sink.lost() {
            return None;
        }
        let state = State {
            mode: STOPPED,
            epoch: 0,
            base: 0,
            next: 0,
            sink_base: sink.frames(),
            looping: false,
            closed: false,
            failed: false,
            events: Clock::default(),
        };
        let shared = Arc::new(Shared {
            wave,
            sink,
            state: Mutex::new(state),
            wake: Condvar::new(),
            #[cfg(test)]
            read_attempts: std::sync::atomic::AtomicU64::new(0),
        });
        let worker = shared.clone();
        let thread = std::thread::Builder::new()
            .name("armr-opensl-media".into())
            .spawn(move || worker.run())
            .ok()?;
        Some(Self {
            shared,
            thread: Some(thread),
        })
    }
}
impl Drop for Playback {
    fn drop(&mut self) {
        self.shared.shutdown();
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
        self.shared.sink.play(false);
        self.shared.sink.clear();
    }
}
/// # Safety
/// The live, already-validated file view is cloned. The host owns all sink
/// callbacks and the sink context until after synchronous close returns.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_play_open_v1(
    w: *const Wave,
    sink: *const Sink,
) -> *mut Playback {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(w), Some(s)) = (unsafe { w.as_ref() }, unsafe { sink.as_ref() }) else {
            return std::ptr::null_mut();
        };
        Playback::new(w.clone(), *s).map_or(std::ptr::null_mut(), |p| Box::into_raw(Box::new(p)))
    }))
    .unwrap_or(std::ptr::null_mut())
}
/// # Safety
/// p is a live transport owned by the host for this entire call.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_play_command_v1(p: *const Playback, op: u32, arg: u32) -> i64 {
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { p.as_ref() }.map_or(PARAM, |p| p.shared.command(op, arg))
    }))
    .unwrap_or(LOST)
}
/// Rust owns SLSeekItf validation and its currently supported whole-file
/// loop semantics. The native bridge only copies the optional three result
/// scalars into checked guest buffers.
/// # Safety
/// p is a live owned transport for this entire call. For the getter,
/// result points to three writable u32 values on the host.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_play_seek_v1(
    p: *const Playback,
    slot: u32,
    a: u32,
    b: u32,
    c: u32,
    result: *mut u32,
) -> i64 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(p) = (unsafe { p.as_ref() }) else {
            return LOST;
        };
        match slot {
            0 if matches!(b, 1 | 2) => p.shared.command(CONTROL_SEEK, a),
            0 => PARAM,
            1 if a > 1 || b >= c => PARAM,
            1 if a != 0 && (b != 0 || c != UNKNOWN) => UNSUPPORTED,
            1 => p.shared.command(CONTROL_SET_LOOP, a),
            2 if result.is_null() => PARAM,
            2 => {
                let enabled = p.shared.command(CONTROL_GET_LOOP, 0);
                if enabled < 0 {
                    return enabled;
                }
                let values = [enabled as u32, 0, UNKNOWN];
                unsafe { std::ptr::copy_nonoverlapping(values.as_ptr(), result, 3) };
                0
            }
            _ => UNSUPPORTED,
        }
    }))
    .unwrap_or(LOST)
}
/// # Safety
/// p is live until callback registration returns. Function/context are guest
/// addresses interpreted only on the existing managed guest executor.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_play_callback_v1(
    p: *const Playback,
    function: u64,
    context: u64,
) -> i64 {
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { p.as_ref() }.map_or(PARAM, |p| p.shared.callback(function, context))
    }))
    .unwrap_or(LOST)
}
/// # Safety
/// Host retains p until its sole event consumer returns, then may close it.
/// out is writable for two u64s. CONTROL_SHUTDOWN wakes this waiter.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_play_next_v1(p: *const Playback, out: *mut u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(p) = (unsafe { p.as_ref() }) else {
            return -1;
        };
        if out.is_null() {
            return -1;
        }
        loop {
            match p.shared.next_event() {
                Ok(Some(value)) if value[2] == u64::from(HEADATEND) => {
                    unsafe { std::ptr::copy_nonoverlapping(value.as_ptr(), out, 2) };
                    return 1;
                }
                // Legacy two-word subscribers may only receive HEADATEND.
                Ok(Some(_)) => {}
                Ok(None) => return 0,
                Err(()) => return -1,
            }
        }
    }))
    .unwrap_or(-1)
}

/// # Safety
/// Same lifetime contract as the legacy waiter, with three writable u64s:
/// callback, context, and the specific OpenSL play event flag.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_play_next_event_v1(p: *const Playback, out: *mut u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(p) = (unsafe { p.as_ref() }) else {
            return -1;
        };
        if out.is_null() {
            return -1;
        }
        match p.shared.next_event() {
            Ok(Some(value)) => {
                unsafe { std::ptr::copy_nonoverlapping(value.as_ptr(), out, 3) };
                1
            }
            Ok(None) => 0,
            Err(()) => -1,
        }
    }))
    .unwrap_or(-1)
}
/// # Safety
/// p is the unique owner; no concurrent commands; endpoint is still alive.
/// Joins the feeder before releasing the retained file and endpoint callbacks.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_play_close_v1(p: *mut Playback) {
    if !p.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(unsafe { Box::from_raw(p) })));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{install, wav, Tmp};
    use super::*;
    use crate::files::Files;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Instant;
    struct Output {
        bytes: Mutex<Vec<u8>>,
        played: AtomicU64,
    }
    fn sink(out: &Output) -> Sink {
        unsafe extern "C" fn write(p: *mut c_void, data: *const u8, n: usize) -> i32 {
            let o = unsafe { &*p.cast::<Output>() };
            lock(&o.bytes).extend_from_slice(unsafe { std::slice::from_raw_parts(data, n) });
            1
        }
        unsafe extern "C" fn frames(p: *mut c_void) -> u64 {
            unsafe { &*p.cast::<Output>() }
                .played
                .load(Ordering::Acquire)
        }
        unsafe extern "C" fn play(_: *mut c_void, _: i32) {}
        unsafe extern "C" fn clear(_: *mut c_void) {}
        unsafe extern "C" fn lost(_: *mut c_void) -> i32 {
            0
        }
        Sink {
            ctx: std::ptr::from_ref(out).cast_mut().cast(),
            write,
            play,
            clear,
            frames,
            lost,
        }
    }
    fn fixture() -> (Tmp, Wave) {
        let mut fs = Files::new(65536, 255);
        fs.mount("/wave-fixtures", &std::env::temp_dir(), false);
        let data = [vec![0x11; 160], vec![0x22; 160]].concat();
        let (tmp, fd) = install(&fs, &wav(1, 8000, &data));
        let w = Wave::open(&fs, fd, 0, -1).unwrap();
        (tmp, w)
    }
    fn until(mut cond: impl FnMut() -> bool) {
        let start = Instant::now();
        while !cond() {
            assert!(start.elapsed() < Duration::from_secs(4), "worker stalled");
            std::thread::yield_now();
        }
    }
    #[test]
    fn seek_invalidates_an_inflight_read_and_eof_waits_for_real_consumption() {
        let (_tmp, w) = fixture();
        let record = w.record.clone();
        let guard = lock(&record);
        let o = Output {
            bytes: Mutex::default(),
            played: AtomicU64::new(0),
        };
        let p = Playback::new(w, sink(&o)).unwrap();
        let s = &p.shared;
        assert_eq!(s.callback(0x4000, 0x6000), 0);
        assert_eq!(s.command(CONTROL_SET_EVENTS, HEADATEND), 0);
        assert_eq!(s.command(CONTROL_SET_STATE, PLAYING as u32), 0);
        until(|| s.read_attempts.load(Ordering::Acquire) > 0);
        assert_eq!(s.command(CONTROL_SEEK, 10), 0);
        drop(guard);
        until(|| !lock(&o.bytes).is_empty());
        assert_eq!(*lock(&o.bytes), vec![0x22; 160]); // not a single pre-seek frame
        assert_eq!(s.command(CONTROL_GET_STATE, 0), PLAYING);
        assert_eq!(s.command(CONTROL_POSITION, 0), 10); // queued, not yet consumed
        assert!(!lock(&s.state).events.pending()); // prefetched is NOT end of playback
        o.played.store(80, Ordering::Release);
        until(|| s.command(CONTROL_GET_STATE, 0) == PAUSED);
        assert_eq!(s.command(CONTROL_POSITION, 0), 20);
        assert_eq!(s.next_event(), Ok(Some([0x4000, 0x6000, 1])));
        assert!(!lock(&s.state).events.pending());
        assert_eq!(s.command(CONTROL_SET_STATE, STOPPED as u32), 0);
        assert_eq!(s.command(CONTROL_POSITION, 0), 0);
        // Start again, but stop before the output clock advances. Shutdown
        // must release an event waiter rather than report the discarded PCM.
        assert_eq!(s.command(CONTROL_SET_STATE, PLAYING as u32), 0);
        assert_eq!(s.command(CONTROL_SET_STATE, STOPPED as u32), 0);
        assert!(!lock(&s.state).events.pending());
        std::thread::scope(|threads| {
            let event = threads.spawn(|| s.next_event());
            assert_eq!(s.command(CONTROL_SHUTDOWN, 0), 0);
            assert_eq!(event.join().unwrap(), Ok(None));
        });
    }
    #[test]
    fn closing_during_disk_read_joins_worker_and_never_submits_its_pcm() {
        let (_tmp, w) = fixture();
        let record = w.record.clone();
        let guard = lock(&record);
        let out = Output {
            bytes: Mutex::default(),
            played: AtomicU64::new(0),
        };
        let p = Playback::new(w, sink(&out)).unwrap();
        let shared = p.shared.clone();
        assert_eq!(shared.command(CONTROL_SET_STATE, PLAYING as u32), 0);
        until(|| shared.read_attempts.load(Ordering::Acquire) > 0);
        std::thread::scope(|threads| {
            let end = threads.spawn(move || drop(p));
            until(|| lock(&shared.state).closed);
            assert_eq!(shared.command(CONTROL_SET_STATE, PLAYING as u32), LOST);
            drop(guard);
            end.join().unwrap();
        });
        assert!(lock(&out.bytes).is_empty());
    }
}
