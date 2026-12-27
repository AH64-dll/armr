//! Shared output-only AAudio streams. The native shim only copies checked
//! guest memory and registers the named imports. No guest pointer is a host
//! address and no user callback, capture device, or direct hardware is exposed.
mod abi;
#[cfg(test)]
mod tests;

use crate::{BlockingWrite, Engine, PcmLayout, SampleKind, SourceId};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex, MutexGuard,
};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, i64>;
const DISCONNECTED: i64 = -899;
const ILLEGAL: i64 = -898;
const INVALID_STATE: i64 = -895;
const INVALID_HANDLE: i64 = -892;
const UNIMPLEMENTED: i64 = -890;
const UNAVAILABLE: i64 = -889;
const NO_MEMORY: i64 = -887;
const NULL: i64 = -886;
const TIMEOUT: i64 = -885;
const INVALID_FORMAT: i64 = -883;
const OUT_OF_RANGE: i64 = -882;
const INVALID_RATE: i64 = -880;
const OPEN: i32 = 2;
const STARTED: i32 = 4;
const PAUSED: i32 = 6;
const FLUSHED: i32 = 8;
const STOPPING: i32 = 9;
const STOPPED: i32 = 10;
const CLOSED: i32 = 12;
const LOST: i32 = 13;
const MAX_HANDLES: usize = 32;
// Limit memory per stream independently of channel count or untrusted parameters.
const MAX_RING_BYTES: usize = 4 * 1024 * 1024;
static NEXT_HANDLE: AtomicU64 = AtomicU64::new(0x6000_0000_0000);
fn nonce() -> Result<u64> {
    NEXT_HANDLE
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
            (v < 0x6100_0000_0000).then_some(v + 1)
        })
        .map_err(|_| NO_MEMORY)
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

mod exports;
use exports::{Op, IMPORTS};

trait Memory {
    fn read(&self, address: u64, data: &mut [u8]) -> bool;
    fn write(&self, address: u64, data: &[u8]) -> bool;
    fn output(&self, address: u64, data: &[u8]) -> Result<()> {
        if address == 0 {
            Err(NULL)
        } else if !self.write(address, data) {
            Err(ILLEGAL)
        } else {
            Ok(())
        }
    }
}
#[derive(Copy, Clone)]
struct Builder {
    rate: i32,
    channels: i32,
    format: i32,
    direction: i32,
    sharing: i32,
    performance: i32,
    capacity: i32,
    device: i32,
    data_callback: bool,
    error_callback: bool,
}
impl Default for Builder {
    fn default() -> Self {
        Self {
            rate: 0,
            channels: 0,
            format: 0,
            direction: 0,
            sharing: 1,
            performance: 10,
            capacity: 0,
            device: 0,
            data_callback: false,
            error_callback: false,
        }
    }
}
impl Builder {
    fn validate(&self) -> Result<()> {
        if self.rate != 0 && !(8_000..=192_000).contains(&self.rate) {
            return Err(INVALID_RATE);
        }
        if !(0..=8).contains(&self.channels) || self.capacity < 0 || self.device < 0 {
            return Err(OUT_OF_RANGE);
        }
        if !(0..=2).contains(&self.format) {
            return Err(INVALID_FORMAT);
        }
        if !(0..=1).contains(&self.direction)
            || !(0..=1).contains(&self.sharing)
            || !(10..=13).contains(&self.performance)
        {
            return Err(ILLEGAL);
        }
        if self.direction != 0 || self.data_callback || self.error_callback {
            return Err(UNIMPLEMENTED);
        }
        if self.sharing != 1 || self.device != 0 || self.performance != 10 {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
}
struct Control {
    state: i32,
    written: i64,
    size: usize,
}
struct Stream {
    engine: Arc<Engine>,
    id: SourceId,
    layout: PcmLayout,
    format: i32,
    capacity: usize,
    control: Mutex<Control>,
}
impl Stream {
    fn refresh(&self, c: &mut Control) {
        if c.state == CLOSED {
            return;
        }
        if self.engine.device_lost() {
            c.state = LOST
        } else if c.state == STOPPING && self.engine.queued_frames(self.id) == 0 {
            self.engine.set_playing(self.id, false);
            c.state = STOPPED
        }
    }
    fn close(&self) {
        let mut c = lock(&self.control);
        if c.state != CLOSED {
            c.state = CLOSED;
            self.engine.close_source(self.id);
        }
    }
    fn write(&self, mem: &dyn Memory, a: [u64; 4], cancel: &AtomicBool) -> Result<i64> {
        let frames = a[2] as i32;
        let nanos = a[3] as i64;
        if frames < 0 || nanos < 0 {
            return Err(ILLEGAL);
        }
        if frames == 0 {
            return Ok(0);
        }
        if a[1] == 0 {
            return Err(NULL);
        }
        let start = Instant::now();
        let timeout = Duration::from_nanos(nanos as u64);
        let bpf = self.layout.bytes_per_frame();
        let bytes = (frames as usize).checked_mul(bpf).ok_or(ILLEGAL)?;
        a[1].checked_add(bytes as u64 - 1).ok_or(ILLEGAL)?;
        let mut scratch = [0u8; 4096];
        let mut done = 0usize;
        loop {
            let result = (|| {
                let mut c = lock(&self.control);
                self.refresh(&mut c);
                if cancel.load(Ordering::Acquire) || c.state == CLOSED {
                    return Err(INVALID_HANDLE);
                }
                if c.state == LOST {
                    return Err(DISCONNECTED);
                }
                if c.state == STOPPING {
                    return Err(INVALID_STATE);
                }
                let room = c.size.saturating_sub(self.engine.queued_frames(self.id));
                let n = (frames as usize - done).min(room).min(scratch.len() / bpf);
                if n == 0 {
                    return Ok(0);
                }
                let buf = &mut scratch[..n * bpf];
                let ptr = a[1] + (done * bpf) as u64;
                if !mem.read(ptr, buf) {
                    return Err(ILLEGAL);
                }
                match self.engine.write(self.id, buf, Duration::ZERO) {
                    BlockingWrite::Accepted => {
                        c.written = c.written.saturating_add(n as i64);
                        Ok(n)
                    }
                    BlockingWrite::TimedOut => Ok(0),
                    BlockingWrite::DeviceLost => Err(DISCONNECTED),
                    _ => Err(INVALID_STATE),
                }
            })();
            match result {
                Ok(0) if start.elapsed() >= timeout => return Ok(done as i64),
                Ok(0) => std::thread::sleep(
                    timeout
                        .saturating_sub(start.elapsed())
                        .min(Duration::from_millis(2)),
                ),
                Ok(n) => {
                    done += n;
                    if done == frames as usize || (!timeout.is_zero() && start.elapsed() >= timeout)
                    {
                        return Ok(done as i64);
                    }
                }
                Err(e) => return if done == 0 { Err(e) } else { Ok(done as i64) },
            }
        }
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.close()
    }
}
#[derive(Default)]
struct Entries {
    builders: HashMap<u64, Builder>,
    streams: HashMap<u64, Arc<Stream>>,
}
struct Session {
    entries: Mutex<Entries>,
    closed: AtomicBool,
    open_engine: Box<dyn Fn() -> Result<Arc<Engine>> + Send + Sync>,
}
impl Session {
    fn new(open_engine: impl Fn() -> Result<Arc<Engine>> + Send + Sync + 'static) -> Self {
        Self {
            entries: Mutex::default(),
            closed: AtomicBool::new(false),
            open_engine: Box::new(open_engine),
        }
    }
    fn cancel(&self) {
        self.closed.store(true, Ordering::Release);
        let mut e = lock(&self.entries);
        e.builders.clear();
        for (_, stream) in e.streams.drain() {
            stream.close()
        }
    }
    fn call(&self, op: Op, a: [u64; 4], m: &dyn Memory) -> Result<i64> {
        use Op::*;
        if self.closed.load(Ordering::Acquire) {
            return Err(INVALID_HANDLE);
        }
        match op {
            Create | Open => {
                let output = if matches!(op, Create) { a[0] } else { a[1] };
                m.output(output, &0u64.to_le_bytes())?;
                if matches!(op, Create) {
                    let mut e = lock(&self.entries);
                    if self.closed.load(Ordering::Acquire) {
                        return Err(INVALID_HANDLE);
                    }
                    if e.builders.len() >= MAX_HANDLES {
                        return Err(NO_MEMORY);
                    }
                    let id = nonce()?;
                    m.output(output, &id.to_le_bytes())?;
                    e.builders.insert(id, Builder::default());
                    return Ok(0);
                }
                let b = {
                    let e = lock(&self.entries);
                    if e.streams.len() >= MAX_HANDLES {
                        return Err(NO_MEMORY);
                    }
                    *e.builders.get(&a[0]).ok_or(INVALID_HANDLE)?
                };
                b.validate()?;
                let engine = (self.open_engine)()?;
                let rate = if b.rate == 0 {
                    engine.info().sample_rate
                } else {
                    b.rate as u32
                };
                let ch = if b.channels == 0 {
                    u32::from(engine.info().channels).clamp(1, 8)
                } else {
                    b.channels as u32
                };
                let fmt = if b.format == 0 { 2 } else { b.format };
                let (bits, kind) = if fmt == 1 {
                    (16, SampleKind::Signed)
                } else {
                    (32, SampleKind::Float)
                };
                let layout = PcmLayout::new(rate, ch, bits, bits, kind, false)
                    .map_err(|_| INVALID_FORMAT)?;
                let capacity = (b.capacity as usize).max(rate as usize * 80 / 1000).max(64);
                if capacity > MAX_RING_BYTES / (4 * ch as usize) {
                    return Err(OUT_OF_RANGE);
                }
                let mut e = lock(&self.entries);
                if self.closed.load(Ordering::Acquire) || !e.builders.contains_key(&a[0]) {
                    return Err(INVALID_HANDLE);
                }
                if e.streams.len() >= MAX_HANDLES {
                    return Err(NO_MEMORY);
                }
                let h = nonce()?;
                let id = engine.open_source(layout, capacity);
                let stream = Arc::new(Stream {
                    engine,
                    id,
                    layout,
                    format: fmt,
                    capacity,
                    control: Mutex::new(Control {
                        state: OPEN,
                        written: 0,
                        size: capacity,
                    }),
                });
                m.output(output, &h.to_le_bytes())?;
                e.streams.insert(h, stream);
                Ok(0)
            }
            Delete => lock(&self.entries)
                .builders
                .remove(&a[0])
                .map(|_| 0)
                .ok_or(INVALID_HANDLE),
            SampleRate | Channels | Samples | Format | Direction | Sharing | Performance
            | Capacity | Device | DataCallback | ErrorCallback => {
                let mut e = lock(&self.entries);
                let b = e.builders.get_mut(&a[0]).ok_or(INVALID_HANDLE)?;
                let value = a[1] as i32;
                match op {
                    SampleRate => b.rate = value,
                    Channels | Samples => b.channels = value,
                    Format => b.format = value,
                    Direction => b.direction = value,
                    Sharing => b.sharing = value,
                    Performance => b.performance = value,
                    Capacity => b.capacity = value,
                    Device => b.device = value,
                    DataCallback => b.data_callback = a[1] != 0,
                    ErrorCallback => b.error_callback = a[1] != 0,
                    _ => unreachable!(),
                };
                Ok(0)
            }
            Close => {
                let stream = lock(&self.entries)
                    .streams
                    .remove(&a[0])
                    .ok_or(INVALID_HANDLE)?;
                stream.close();
                Ok(0)
            }
            _ => {
                let s = lock(&self.entries)
                    .streams
                    .get(&a[0])
                    .cloned()
                    .ok_or(INVALID_HANDLE)?;
                if matches!(op, Write) {
                    return s.write(m, a, &self.closed);
                }
                if matches!(op, Wait) {
                    let nanos = a[3] as i64;
                    if nanos < 0 {
                        return Err(ILLEGAL);
                    }
                    let deadline = Duration::from_nanos(nanos as u64);
                    let start = Instant::now();
                    loop {
                        let state = {
                            let mut c = lock(&s.control);
                            s.refresh(&mut c);
                            c.state
                        };
                        m.output(a[2], &state.to_le_bytes())?;
                        if state != a[1] as i32 {
                            return Ok(0);
                        }
                        if state == CLOSED || self.closed.load(Ordering::Acquire) {
                            return Err(INVALID_HANDLE);
                        }
                        if start.elapsed() >= deadline {
                            return Err(TIMEOUT);
                        }
                        std::thread::sleep(
                            deadline
                                .saturating_sub(start.elapsed())
                                .min(Duration::from_millis(2)),
                        );
                    }
                }
                let mut c = lock(&s.control);
                s.refresh(&mut c);
                if matches!(op, State) {
                    return Ok(i64::from(c.state));
                }
                if c.state == CLOSED {
                    return Err(INVALID_HANDLE);
                }
                if c.state == LOST {
                    return Err(DISCONNECTED);
                }
                match op {
                    GetRate => Ok(i64::from(s.layout.sample_rate)),
                    GetChannels | GetSamples => Ok(i64::from(s.layout.channels)),
                    GetFormat => Ok(i64::from(s.format)),
                    GetDirection => Ok(0),
                    GetSharing => Ok(1),
                    GetPerformance => Ok(10),
                    GetCapacity => Ok(s.capacity as i64),
                    GetSize => Ok(c.size as i64),
                    SetSize => {
                        let n = a[1] as i32;
                        if n < 0 {
                            return Err(OUT_OF_RANGE);
                        }
                        c.size = if n == 0 {
                            s.capacity
                        } else {
                            (n as usize).clamp(1, s.capacity)
                        };
                        Ok(c.size as i64)
                    }
                    Written => Ok(c.written),
                    ReadFrames => Ok(s.engine.played_frames(s.id).min(i64::MAX as u64) as i64),
                    Start if matches!(c.state, OPEN | PAUSED | FLUSHED | STOPPED) => {
                        s.engine.set_playing(s.id, true);
                        c.state = STARTED;
                        Ok(0)
                    }
                    Pause if c.state == STARTED => {
                        s.engine.set_playing(s.id, false);
                        c.state = PAUSED;
                        Ok(0)
                    }
                    Flush if matches!(c.state, PAUSED | FLUSHED | OPEN | STOPPED) => {
                        s.engine.clear(s.id);
                        c.state = FLUSHED;
                        Ok(0)
                    }
                    Stop if matches!(c.state, STARTED | PAUSED) => {
                        c.state = STOPPING;
                        s.engine.set_playing(s.id, true);
                        s.refresh(&mut c);
                        Ok(0)
                    }
                    Read | Timestamp => Err(UNIMPLEMENTED),
                    _ => Err(INVALID_STATE),
                }
            }
        }
    }
}
