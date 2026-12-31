//! `FILE` streams over guest descriptors and application-owned bionic callbacks.
//!
//! Reads are buffered. Writes go to the file at once, so nothing is lost when
//! the player closes the window without the game shutting down.
use crate::call::{Call, Outcome, Stop};
use crate::{format, scan, Host};
#[path = "stdio_memory.rs"]
mod memory;
use std::collections::HashMap;
use std::io::Write as _;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Size of a 64-bit bionic `FILE`; `__sF` is an array of three.
const FILE: u64 = 152;
/// Guest layout: the variables `stdin`, `stdout`, `stderr`, then `__sF`.
const VARIABLES: u64 = 3 * 8;
const BUFFER: usize = 4096;
/// Largest piece handed to the file layer at once.
const PIECE: u64 = 1 << 20;
/// `fscanf` sees at most this much of the stream in one call.
const SCAN: usize = 64 * 1024;
const LONGEST_TEXT: u64 = 16 << 20;
const EOF: i32 = -1;

const EBADF: i32 = 9;
const ENOMEM: i32 = 12;
const EFAULT: i32 = 14;
const EINVAL: i32 = 22;
const EOVERFLOW: i32 = 75;

const O_WRONLY: u64 = 1;
const O_RDWR: u64 = 2;
const O_CREAT: u64 = 0x40;
const O_EXCL: u64 = 0x80;
const O_TRUNC: u64 = 0x200;
const O_APPEND: u64 = 0x400;
const O_CLOEXEC: u64 = 0x80000;

const SEEK_SET: i32 = 0;
const SEEK_CUR: i32 = 1;

// Android bionic callback FILEs (funopen) execute their readers, writers and
// seek/close functions inside the ARM64 guest, never as host function pointers.
#[derive(Clone, Copy)]
struct Cookie {
    value: u64,
    read: u64,
    write: u64,
    seek: u64,
    close: u64,
}
impl Cookie {
    fn call(self, host: &Host, pc: u64, b: u64, c: u64) -> i64 {
        if pc == 0 {
            host.set_errno(29);
            return -1;
        } // ESPIPE for missing seek
        match host
            .executor()
            .and_then(|mut ex| ex.invoke3(pc, self.value, b, c))
        {
            Ok(raw) => raw as i64,
            Err(_) => {
                host.set_errno(5);
                -1
            } // EIO, never report a failed guest call as successful
        }
    }
    fn transfer(self, host: &Host, pc: u64, buf: u64, len: u64) -> i64 {
        if len == 0 {
            return 0;
        }
        let n = self.call(host, pc, buf, len) as i32 as i64;
        if n < -1 || n > len as i64 {
            host.set_errno(5);
            -1
        } else {
            n
        }
    }
}
// A callback can use another stream. Do not deadlock on self-reference,
// cross-thread lock cycles, or a callback closing its current FILE.
thread_local! {static FILE_CALLS:std::cell::RefCell<Vec<u64>>=const{std::cell::RefCell::new(Vec::new())};}
struct StreamGuard;
impl StreamGuard {
    fn enter(p: u64) -> Option<(Self, bool)> {
        FILE_CALLS.with(|s| {
            let mut s = s.borrow_mut();
            let nested = !s.is_empty();
            if s.len() >= 8 || s.contains(&p) {
                None
            } else {
                s.push(p);
                Some((Self, nested))
            }
        })
    }
}
impl Drop for StreamGuard {
    fn drop(&mut self) {
        FILE_CALLS.with(|s| {
            s.borrow_mut().pop();
        });
    }
}
struct Stream {
    closed: bool,
    cookie: Option<Cookie>,
    fixed: Option<memory::Fixed>,
    descriptor: i32,
    readable: bool,
    writable: bool,
    /// Guest memory the file layer reads into; allocated by the first read.
    scratch: u64,
    /// `unread[at..]` was read from the file but not yet by the guest.
    unread: Vec<u8>,
    at: usize,
    end: bool,
    error: bool,
}

/// `Failed` means errno and the stream's error flag are set.
struct Failed;

impl Stream {
    fn new(descriptor: i32, flags: u64) -> Self {
        Self {
            descriptor,
            cookie: None,
            fixed: None,
            closed: false,
            readable: flags & 3 != O_WRONLY,
            writable: flags & 3 != 0,
            scratch: 0,
            unread: Vec::new(),
            at: 0,
            end: false,
            error: false,
        }
    }
    fn read_backend(&mut self, h: &Host, to: u64, n: u64) -> i64 {
        if let Some(f) = &mut self.fixed {
            return f.read(h, to, n);
        }
        if let Some(c) = self.cookie {
            c.transfer(h, c.read, to, n)
        } else {
            h.file_read(self.descriptor, to, n)
        }
    }
    fn write_backend(&mut self, h: &Host, from: u64, n: u64) -> i64 {
        if let Some(f) = &mut self.fixed {
            return f.write(h, from, n);
        }
        if let Some(c) = self.cookie {
            c.transfer(h, c.write, from, n)
        } else {
            h.file_write(self.descriptor, from, n)
        }
    }
    fn seek_backend(&mut self, h: &Host, off: i64, whence: i32) -> i64 {
        if let Some(f) = &mut self.fixed {
            return f.seek(h, off, whence);
        }
        if let Some(c) = self.cookie {
            c.call(h, c.seek, off as u64, whence as u64)
        } else {
            h.file_seek(self.descriptor, off, whence)
        }
    }
    fn pending(&self) -> &[u8] {
        &self.unread[self.at..]
    }
    fn fail(&mut self, host: &Host, errno: Option<i32>) -> Failed {
        if let Some(errno) = errno {
            host.set_errno(errno);
        }
        self.error = true;
        Failed
    }
    /// Reads more of the file behind `pending`; false at its end.
    fn fill(&mut self, host: &Host) -> Result<bool, Failed> {
        if !self.readable {
            return Err(self.fail(host, Some(EBADF)));
        }
        if self.scratch == 0 {
            match host.allocate(BUFFER as u64, false) {
                Some(address) => self.scratch = address,
                None => return Err(self.fail(host, Some(ENOMEM))),
            }
        }
        let count = self.read_backend(host, self.scratch, BUFFER as u64);
        if count < 0 {
            return Err(self.fail(host, None));
        }
        if count == 0 {
            self.end = true;
            return Ok(false);
        }
        self.unread.drain(..self.at);
        self.at = 0;
        let old = self.unread.len();
        self.unread.resize(old + count as usize, 0);
        if !host.read(self.scratch, &mut self.unread[old..]) {
            self.unread.truncate(old);
            return Err(self.fail(host, Some(EFAULT)));
        }
        Ok(true)
    }
    fn byte(&mut self, host: &Host) -> Option<u8> {
        if self.pending().is_empty() && !matches!(self.fill(host), Ok(true)) {
            return None;
        }
        let byte = self.unread[self.at];
        self.at += 1;
        Some(byte)
    }
    /// Reads into guest memory; short at the end of the file or on an error.
    fn read(&mut self, host: &Host, to: u64, size: u64) -> u64 {
        let mut done = 0;
        while done < size {
            let left = size - done;
            if self.pending().is_empty() && size >= BUFFER as u64 && self.readable {
                // Keep a bulk fread in the caller's buffer after a short
                // callback. Staging each remaining transfer in guest scratch,
                // a host Vec and then the caller's buffer is unnecessary.
                let count = self.read_backend(host, to + done, left.min(PIECE));
                if count <= 0 {
                    self.end |= count == 0;
                    self.error |= count < 0;
                    break;
                }
                done += count as u64;
                continue;
            }
            if self.pending().is_empty() && !matches!(self.fill(host), Ok(true)) {
                break;
            }
            let count = self.pending().len().min(left as usize);
            if !host.write(to + done, &self.pending()[..count]) {
                self.fail(host, Some(EFAULT));
                break;
            }
            self.at += count;
            done += count as u64;
        }
        done
    }
    fn write(&mut self, host: &Host, from: u64, size: u64) -> u64 {
        if !self.writable {
            self.fail(host, Some(EBADF));
            return 0;
        }
        // The file position is past what the guest has read so far.
        if self.drop_unread(host).is_err() {
            return 0;
        }
        let mut done = 0;
        while done < size {
            let piece = (size - done).min(PIECE);
            let count = self.write_backend(host, from + done, piece);
            if count <= 0 {
                self.fail(host, None);
                break;
            }
            done += count as u64;
        }
        done
    }
    fn drop_unread(&mut self, host: &Host) -> Result<(), Failed> {
        let back = self.pending().len() as i64;
        if back != 0 && self.seek_backend(host, -back, SEEK_CUR) < 0 {
            return Err(self.fail(host, None));
        }
        self.unread.clear();
        self.at = 0;
        Ok(())
    }
    fn seek(&mut self, host: &Host, mut offset: i64, origin: i32) -> bool {
        if origin == SEEK_CUR {
            offset = offset.wrapping_sub(self.pending().len() as i64);
        }
        if self.seek_backend(host, offset, origin) < 0 {
            return false;
        }
        self.unread.clear();
        self.at = 0;
        self.end = false;
        true
    }
    fn tell(&mut self, host: &Host) -> i64 {
        let position = self.seek_backend(host, 0, SEEK_CUR);
        if position < 0 {
            return -1;
        }
        position - self.pending().len() as i64
    }
    fn unget(&mut self, byte: u8) {
        if self.at > 0 {
            self.at -= 1;
            self.unread[self.at] = byte;
        } else {
            self.unread.insert(0, byte);
        }
        self.end = false;
    }
    /// Appends to `line` up to and including `until`, `limit` bytes at most.
    fn until(&mut self, host: &Host, until: u8, limit: usize, line: &mut Vec<u8>) {
        while line.len() < limit {
            if self.pending().is_empty() && !matches!(self.fill(host), Ok(true)) {
                return;
            }
            let count = self.pending().len().min(limit - line.len());
            let part = &self.unread[self.at..self.at + count];
            let found = part.iter().position(|&b| b == until);
            let count = found.map_or(count, |at| at + 1);
            line.extend_from_slice(&part[..count]);
            self.at += count;
            if found.is_some() {
                return;
            }
        }
    }
    fn close(&mut self, host: &Host) -> bool {
        // Another descriptor may share the position (dup), as on Android.
        if self.cookie.is_none() && self.fixed.is_none() {
            let _ = self.drop_unread(host);
        }
        if self.scratch != 0 {
            host.release(self.scratch);
        }
        if let Some(f) = &self.fixed {
            return f.close(host);
        }
        if let Some(c) = self.cookie {
            c.close == 0 || c.call(host, c.close, 0, 0) as i32 == 0
        } else {
            host.file_close(self.descriptor) == 0
        }
    }
}

#[derive(Default)]
struct Table {
    streams: HashMap<u64, Arc<Mutex<Stream>>>,
    /// Address of the variables and `__sF`; 0 before the first use.
    standard: u64,
}
#[derive(Default)]
pub struct Stdio(Mutex<Table>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

enum Target {
    Open(Arc<Mutex<Stream>>),
    /// `stdin`, `stdout` or `stderr`: the host console, and nothing to read.
    Standard,
}

impl Stdio {
    /// Data symbols: the three variables and `__sF`.
    pub fn symbol(&self, host: &Host, index: usize) -> Result<Option<(&'static str, u64)>, String> {
        let mut table = lock(&self.0);
        if table.standard == 0 {
            let base = host
                .allocate(VARIABLES + 3 * FILE, true)
                .ok_or("bionic stdio stream allocation failed")?;
            table.standard = base;
            for stream in 0..3 {
                if !host.write_u64(base + 8 * stream, base + VARIABLES + FILE * stream) {
                    return Err("bionic stdio stream variable write failed".into());
                }
            }
        }
        let base = table.standard;
        Ok([
            ("stdin", base),
            ("stdout", base + 8),
            ("stderr", base + 16),
            ("__sF", base + VARIABLES),
        ]
        .get(index)
        .copied())
    }
    pub fn count(&self) -> usize {
        lock(&self.0).streams.len()
    }
    pub fn shutdown(&self, host: &Host) -> Outcome {
        let mut draining = std::mem::take(&mut *lock(&self.0));
        for (address, stream) in draining.streams.drain() {
            // Teardown may occur after the guest executor has stopped. Release
            // all runtime-owned memory here, never invoke a destroyed guest.
            let mut owned = lock(&stream);
            let closed = if owned.cookie.is_some() {
                owned.scratch == 0 || host.release(owned.scratch)
            } else {
                owned.close(host)
            };
            if !closed || !host.release(address) {
                return Err("guest stdio descriptor cleanup failed".into());
            }
        }
        let standard = draining.standard;
        if standard != 0 && !host.release(standard) {
            return Err("guest stdio stream cleanup failed".into());
        }
        Ok(())
    }
    fn target(&self, address: u64) -> Option<Target> {
        let table = lock(&self.0);
        if let Some(stream) = table.streams.get(&address) {
            return Some(Target::Open(stream.clone()));
        }
        // Some engines pass &stdout instead of stdout, so take both.
        let block = table.standard..table.standard + VARIABLES + 3 * FILE;
        (table.standard != 0 && block.contains(&address)).then_some(Target::Standard)
    }
    fn insert(&self, host: &Host, stream: Stream) -> u64 {
        let mut table = lock(&self.0);
        if table.streams.len() >= 4096 {
            host.set_errno(24);
            return 0;
        }
        let Some(address) = host.allocate(FILE, true) else {
            host.set_errno(ENOMEM);
            return 0;
        };
        table.streams.insert(address, Arc::new(Mutex::new(stream)));
        address
    }
}

impl Call<'_> {
    /// Runs `body` on the open stream at `address`; None, with errno set for
    /// a pointer that is no stream, when there is none.
    fn stream<R>(&self, address: u64, body: impl FnOnce(&mut Stream, &Host) -> R) -> Option<R> {
        match self.runtime.stdio.target(address) {
            Some(Target::Open(stream)) => {
                let Some((_guard, nested)) = StreamGuard::enter(address) else {
                    self.host.set_errno(35);
                    return None;
                };
                let mut s = if nested {
                    match stream.try_lock() {
                        Ok(s) => s,
                        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
                        Err(_) => {
                            self.host.set_errno(11);
                            return None;
                        }
                    }
                } else {
                    lock(&stream)
                };
                if s.closed {
                    self.host.set_errno(EBADF);
                    return None;
                }
                Some(body(&mut s, self.host))
            }
            Some(Target::Standard) => None,
            None => {
                self.host.set_errno(EBADF);
                None
            }
        }
    }
    /// Writes host-side text to a stream; false when that failed.
    fn put(&self, address: u64, text: &[u8]) -> bool {
        if text.is_empty() {
            return true;
        }
        if matches!(self.runtime.stdio.target(address), Some(Target::Standard)) {
            console(text);
            return true;
        }
        let Some(copy) = self.host.allocate(text.len() as u64, false) else {
            self.host.set_errno(ENOMEM);
            return false;
        };
        let size = text.len() as u64;
        let done = self.host.write(copy, text)
            && self.stream(address, |s, host| s.write(host, copy, size)) == Some(size);
        self.host.release(copy);
        done
    }
}

/// Guest console output goes to the host's stderr, next to the runtime log.
fn console(text: &[u8]) {
    let _ = std::io::stderr().write_all(text);
}

/// Parses an `fopen` mode into open flags.
fn mode(host: &Host, address: u64) -> Option<u64> {
    let text = host.string(address, 16)?;
    let mut flags = match text.first()? {
        b'r' => 0,
        b'w' => O_WRONLY | O_CREAT | O_TRUNC,
        b'a' => O_WRONLY | O_CREAT | O_APPEND,
        _ => return None,
    };
    for option in &text[1..] {
        match option {
            b'+' => flags = flags & !3 | O_RDWR,
            b'e' => flags |= O_CLOEXEC,
            b'x' => flags |= O_EXCL,
            b'b' | b'm' | b's' | b't' | b'n' | b'c' => {}
            _ => return None,
        }
    }
    Some(flags)
}

pub fn fopen(c: &mut Call) -> Outcome {
    let Some(flags) = mode(c.host, c.x(1)) else {
        c.host.set_errno(EINVAL);
        return c.ret(0);
    };
    let descriptor = c.host.file_open(c.x(0), flags, 0o666);
    if descriptor < 0 {
        return c.ret(0);
    }
    let stream = c
        .runtime
        .stdio
        .insert(c.host, Stream::new(descriptor, flags));
    if stream == 0 {
        c.host.file_close(descriptor);
    }
    c.ret(stream)
}
/// A fixed FILE over the guest's own memory, with no host descriptor.
pub fn fmemopen(c: &mut Call) -> Outcome {
    memory::open(c)
}
/// A callback FILE never grants access to a host path or file descriptor.
pub fn funopen(c: &mut Call) -> Outcome {
    let (read, write) = (c.x(1), c.x(2));
    if read == 0 && write == 0 {
        c.host.set_errno(EINVAL);
        return c.ret(0);
    }
    let funcs = Cookie {
        value: c.x(0),
        read,
        write,
        seek: c.x(3),
        close: c.x(4),
    };
    let mode = if read == 0 {
        O_WRONLY
    } else if write == 0 {
        0
    } else {
        O_RDWR
    };
    let mut stream = Stream::new(-1, mode);
    stream.cookie = Some(funcs);
    let h = c.runtime.stdio.insert(c.host, stream);
    c.ret(h)
}
pub fn fdopen(c: &mut Call) -> Outcome {
    let descriptor = c.x(0) as i32;
    let Some(flags) = mode(c.host, c.x(1)) else {
        c.host.set_errno(EINVAL);
        return c.ret(0);
    };
    if descriptor < 0 {
        c.host.set_errno(EBADF);
        return c.ret(0);
    }
    let stream = c
        .runtime
        .stdio
        .insert(c.host, Stream::new(descriptor, flags));
    c.ret(stream)
}
/// `freopen(path, mode, stream)` for streams that `fopen` made.
pub fn freopen(c: &mut Call) -> Outcome {
    let (path, address) = (c.x(0), c.x(2));
    let Some(flags) = mode(c.host, c.x(1)) else {
        c.host.set_errno(EINVAL);
        return c.ret(0);
    };
    if matches!(c.runtime.stdio.target(address), Some(Target::Standard)) {
        // Redirected console output still shows up on the console.
        return c.ret(address);
    }
    let opened = c.stream(address, |stream, host| {
        let descriptor = host.file_open(path, flags, 0o666);
        if descriptor < 0 {
            return false;
        }
        stream.close(host);
        *stream = Stream::new(descriptor, flags);
        true
    });
    c.ret(if opened == Some(true) { address } else { 0 })
}
pub fn fclose(c: &mut Call) -> Outcome {
    let address = c.x(0);
    let Some((_guard, nested)) = StreamGuard::enter(address) else {
        c.host.set_errno(35);
        return c.ret_int(EOF);
    };
    let stream = match c.runtime.stdio.target(address) {
        Some(Target::Open(v)) => v,
        Some(Target::Standard) => return c.ret_int(0),
        None => {
            c.host.set_errno(EBADF);
            return c.ret_int(EOF);
        }
    };
    let mut state = if nested {
        match stream.try_lock() {
            Ok(s) => s,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(_) => {
                c.host.set_errno(11);
                return c.ret_int(EOF);
            }
        }
    } else {
        lock(&stream)
    };
    if state.closed {
        c.host.set_errno(EBADF);
        return c.ret_int(EOF);
    }
    state.closed = true;
    {
        let mut tab = lock(&c.runtime.stdio.0);
        if tab
            .streams
            .get(&address)
            .is_none_or(|v| !Arc::ptr_eq(&stream, v))
        {
            c.host.set_errno(EBADF);
            return c.ret_int(EOF);
        }
        tab.streams.remove(&address);
    }
    let closed = state.close(c.host);
    drop(state);
    if !c.host.release(address) {
        return Err("fclose could not release the guest FILE".into());
    }
    c.ret_int(if closed { 0 } else { EOF })
}
pub fn fflush(c: &mut Call) -> Outcome {
    let address = c.x(0);
    if address != 0 && c.runtime.stdio.target(address).is_none() {
        return Err(format!(
            "guest fflush stream token is invalid: stream={address}"
        ));
    }
    c.ret_int(0)
}

/// Byte count of `size * count` elements; None means the result is 0.
fn elements(c: &Call) -> Option<u64> {
    let total = c.x(1).checked_mul(c.x(2));
    if total.is_none() {
        c.host.set_errno(EOVERFLOW);
    }
    total.filter(|&bytes| bytes != 0)
}
pub fn fread(c: &mut Call) -> Outcome {
    let (to, size) = (c.x(0), c.x(1));
    let Some(bytes) = elements(c) else {
        return c.ret(0);
    };
    let done = c.stream(c.x(3), |stream, host| stream.read(host, to, bytes));
    c.ret(done.unwrap_or(0) / size)
}
pub fn fwrite(c: &mut Call) -> Outcome {
    let (from, size) = (c.x(0), c.x(1));
    let Some(bytes) = elements(c) else {
        return c.ret(0);
    };
    let done = match c.runtime.stdio.target(c.x(3)) {
        Some(Target::Open(_)) => c
            .stream(c.x(3), |stream, host| stream.write(host, from, bytes))
            .unwrap_or(0),
        Some(Target::Standard) => {
            console(&c.host.bytes(from, bytes)?);
            bytes
        }
        None => return Err("non-empty guest fwrite requires a writable FILE stream".into()),
    };
    c.ret(done / size)
}

pub fn fgetc(c: &mut Call) -> Outcome {
    let byte = c.stream(c.x(0), |stream, host| stream.byte(host)).flatten();
    c.ret_int(byte.map_or(EOF, i32::from))
}
pub fn ungetc(c: &mut Call) -> Outcome {
    let value = c.x(0) as i32;
    if value == EOF {
        return c.ret_int(EOF);
    }
    let done = c.stream(c.x(1), |stream, _| stream.unget(value as u8));
    c.ret_int(done.map_or(EOF, |()| i32::from(value as u8)))
}
pub fn fgets(c: &mut Call) -> Outcome {
    let (to, size) = (c.x(0), c.x(1) as i32);
    if to == 0 || size <= 0 {
        return c.ret(0);
    }
    let mut line = Vec::new();
    let clean = c.stream(c.x(2), |stream, host| {
        stream.until(host, b'\n', size as usize - 1, &mut line);
        !stream.error
    });
    if clean.is_none() || (line.is_empty() && size > 1) {
        return c.ret(0);
    }
    line.push(0);
    if !c.host.write(to, &line) {
        c.host.set_errno(EFAULT);
        return c.ret(0);
    }
    c.ret(to)
}
/// `getdelim(char** line, size_t* capacity, int delimiter, FILE*)`.
fn delimited(c: &mut Call, delimiter: u8, stream: u64) -> Outcome {
    let (line_at, capacity_at) = (c.x(0), c.x(1));
    let (Some(old), Some(capacity)) = (c.host.read_u64(line_at), c.host.read_u64(capacity_at))
    else {
        c.host.set_errno(EINVAL);
        return c.ret_int(-1);
    };
    let mut line = Vec::new();
    c.stream(stream, |stream, host| {
        stream.until(host, delimiter, LONGEST_TEXT as usize, &mut line);
    });
    if line.is_empty() {
        return c.ret_int(-1);
    }
    let length = line.len() as u64;
    line.push(0);
    let mut to = old;
    if old == 0 || capacity <= length {
        let size = (length + 1).next_power_of_two().max(128);
        let Some(buffer) = c.host.allocate(size, false) else {
            c.host.set_errno(ENOMEM);
            return c.ret_int(-1);
        };
        if old != 0 {
            c.host.release(old);
        }
        to = buffer;
        if !c.host.write_u64(line_at, buffer) || !c.host.write_u64(capacity_at, size) {
            return Err("getline could not store the guest buffer".into());
        }
    }
    if !c.host.write(to, &line) {
        return Err("getline could not write the guest buffer".into());
    }
    c.ret(length)
}
pub fn getdelim(c: &mut Call) -> Outcome {
    delimited(c, c.x(2) as u8, c.x(3))
}
pub fn getline(c: &mut Call) -> Outcome {
    delimited(c, b'\n', c.x(2))
}

pub fn fputc(c: &mut Call) -> Outcome {
    let byte = c.x(0) as u8;
    let done = c.put(c.x(1), &[byte]);
    c.ret_int(if done { i32::from(byte) } else { EOF })
}
fn text(c: &Call, address: u64) -> Result<Vec<u8>, String> {
    match c.host.string_length(address, LONGEST_TEXT) {
        (length, Stop::Terminator) => c.host.bytes(address, length),
        _ => Err("guest output string is not readable".into()),
    }
}
pub fn fputs(c: &mut Call) -> Outcome {
    let text = text(c, c.x(0))?;
    let done = c.put(c.x(1), &text);
    c.ret_int(if done { 1 } else { EOF })
}
pub fn puts(c: &mut Call) -> Outcome {
    let mut text = text(c, c.x(0))?;
    text.push(b'\n');
    console(&text);
    c.ret_int(1)
}
pub fn putchar(c: &mut Call) -> Outcome {
    let byte = c.x(0) as u8;
    console(&[byte]);
    c.ret_int(byte.into())
}

fn printed(c: &mut Call, done: bool, length: usize) -> Outcome {
    c.ret_int(if done { length as i32 } else { -1 })
}
pub fn fprintf(c: &mut Call) -> Outcome {
    let text = format::variadic(c.host, c.registers, 2, c.x(1))?;
    let done = c.put(c.x(0), &text);
    printed(c, done, text.len())
}
pub fn vfprintf(c: &mut Call) -> Outcome {
    let text = format::va_list(c.host, c.x(1), c.x(2))?;
    let done = c.put(c.x(0), &text);
    printed(c, done, text.len())
}
pub fn printf(c: &mut Call) -> Outcome {
    let text = format::variadic(c.host, c.registers, 1, c.x(0))?;
    console(&text);
    printed(c, true, text.len())
}
pub fn vprintf(c: &mut Call) -> Outcome {
    let text = format::va_list(c.host, c.x(0), c.x(1))?;
    console(&text);
    printed(c, true, text.len())
}
/// `dprintf(int fd, format, ...)`.
fn descriptor(c: &mut Call, text: &[u8]) -> Outcome {
    // A short-lived stream; the descriptor stays open.
    let size = text.len() as u64;
    let mut done = size == 0;
    if let Some(copy) = c.host.allocate(size.max(1), false) {
        done = c.host.write(copy, text)
            && Stream::new(c.x(0) as i32, O_WRONLY).write(c.host, copy, size) == size;
        c.host.release(copy);
    }
    printed(c, done, text.len())
}
pub fn dprintf(c: &mut Call) -> Outcome {
    let text = format::variadic(c.host, c.registers, 2, c.x(1))?;
    descriptor(c, &text)
}
pub fn vdprintf(c: &mut Call) -> Outcome {
    let text = format::va_list(c.host, c.x(1), c.x(2))?;
    descriptor(c, &text)
}

pub fn fscanf(c: &mut Call) -> Outcome {
    let format = c
        .host
        .string(c.x(1), 4097)
        .ok_or("guest fscanf format is invalid")?;
    let registers = c.registers.clone();
    let scanned = c.stream(c.x(0), |stream, host| {
        if stream.pending().len() < SCAN / 2 {
            while stream.pending().len() < SCAN && matches!(stream.fill(host), Ok(true)) {}
        }
        let whole = stream.end;
        let scanned = scan::scan(host, &registers, stream.pending(), &format)?;
        stream.at += scanned.consumed;
        // The end counts as seen only once the guest has read up to it.
        stream.end = whole && stream.pending().is_empty();
        Ok::<_, String>(scanned.result)
    });
    // Nothing comes from the console or from a pointer that is no stream.
    let result = scanned.unwrap_or(Ok(-1i64 as u64))?;
    c.ret(result)
}

pub fn fseek(c: &mut Call) -> Outcome {
    let (offset, origin) = (c.x(1) as i64, c.x(2) as i32);
    let done = c.stream(c.x(0), |stream, host| stream.seek(host, offset, origin));
    c.ret_int(if done == Some(true) { 0 } else { -1 })
}
pub fn rewind(c: &mut Call) -> Outcome {
    c.stream(c.x(0), |stream, host| {
        stream.seek(host, 0, SEEK_SET);
        stream.error = false;
    });
    c.ret(0)
}
pub fn ftell(c: &mut Call) -> Outcome {
    let position = c.stream(c.x(0), |stream, host| stream.tell(host));
    c.ret(position.unwrap_or(-1) as u64)
}
pub fn fgetpos(c: &mut Call) -> Outcome {
    let position = c.stream(c.x(0), |stream, host| stream.tell(host));
    let done = position.is_some_and(|p| p >= 0 && c.host.write_u64(c.x(1), p as u64));
    c.ret_int(if done { 0 } else { -1 })
}
pub fn fsetpos(c: &mut Call) -> Outcome {
    let done = c.host.read_u64(c.x(1)).is_some_and(|position| {
        c.stream(c.x(0), |s, host| s.seek(host, position as i64, SEEK_SET)) == Some(true)
    });
    c.ret_int(if done { 0 } else { -1 })
}
pub fn feof(c: &mut Call) -> Outcome {
    let end = c.stream(c.x(0), |stream, _| {
        stream.end && stream.pending().is_empty()
    });
    c.ret_int(end.unwrap_or(false).into())
}
pub fn ferror(c: &mut Call) -> Outcome {
    let error = c.stream(c.x(0), |stream, _| stream.error);
    c.ret_int(error.unwrap_or(false).into())
}
pub fn clearerr(c: &mut Call) -> Outcome {
    c.stream(c.x(0), |stream, _| {
        stream.end = false;
        stream.error = false;
    });
    c.ret(0)
}
pub fn fileno(c: &mut Call) -> Outcome {
    let address = c.x(0);
    let base = lock(&c.runtime.stdio.0).standard + VARIABLES;
    if let Some(offset) = address.checked_sub(base).filter(|o| *o < 3 * FILE) {
        return c.ret(offset / FILE);
    }
    let descriptor = c.stream(address, |stream, _| stream.descriptor);
    if descriptor == Some(-1) {
        c.host.set_errno(EBADF);
    }
    c.ret_int(descriptor.unwrap_or(-1))
}
/// Buffering and locking calls: every call here is already whole, and writes
/// are never held back.
pub fn nothing(c: &mut Call) -> Outcome {
    c.ret(0)
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::{Guest, Rng};
    use std::ffi::{c_char, c_int, c_void};

    extern "C" {
        fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
        fn fclose(file: *mut c_void) -> c_int;
        fn fread(to: *mut c_void, size: usize, count: usize, file: *mut c_void) -> usize;
        fn fwrite(from: *const c_void, size: usize, count: usize, file: *mut c_void) -> usize;
        fn fseek(file: *mut c_void, offset: i64, origin: c_int) -> c_int;
        fn ftell(file: *mut c_void) -> i64;
        fn fgetc(file: *mut c_void) -> c_int;
        fn ungetc(value: c_int, file: *mut c_void) -> c_int;
        fn fgets(to: *mut c_char, size: c_int, file: *mut c_void) -> *mut c_char;
        fn feof(file: *mut c_void) -> c_int;
        fn clearerr(file: *mut c_void);
    }

    fn open(guest: &Guest, path: &str, mode: &str) -> u64 {
        guest.write(guest.data, format!("{path}\0").as_bytes());
        guest.write(guest.data + 512, format!("{mode}\0").as_bytes());
        guest.call("fopen", &[guest.data, guest.data + 512])
    }

    /// Random operations on one file give what the host C library gives.
    #[test]
    fn matches_the_c_library() {
        let directory = tempfile();
        let mut rng = Rng(0x51d1_0000_0001);
        for (round, mode) in ["w+", "a+", "r+", "w", "r"]
            .iter()
            .cycle()
            .take(60)
            .enumerate()
        {
            let guest = Guest::new();
            let start: Vec<u8> = (0..rng.below(20_000))
                .map(|_| b"ab\n"[rng.below(3) as usize])
                .collect();
            let (ours, theirs) = (directory.join("ours"), directory.join("theirs"));
            std::fs::write(&ours, &start).unwrap();
            std::fs::write(&theirs, &start).unwrap();
            let file = open(&guest, ours.to_str().unwrap(), mode);
            let path = std::ffi::CString::new(theirs.to_str().unwrap()).unwrap();
            let mode_c = std::ffi::CString::new(*mode).unwrap();
            // SAFETY: C library calls on an open stream and live buffers.
            unsafe {
                let real = fopen(path.as_ptr(), mode_c.as_ptr());
                assert!(file != 0 && !real.is_null());
                let to = guest.data + 1024;
                let mut buffer = vec![0u8; 16 * 1024];
                let mut reading = false;
                for step in 0..200 {
                    let at = format!("round {round} mode {mode} step {step}");
                    let size = 1 + rng.below(6000) as usize;
                    // C needs a seek between reads and writes.
                    let action = rng.below(7);
                    let reads = matches!(action, 1..=4);
                    if reads != reading {
                        let offset = rng.below(4000);
                        assert_eq!(guest.call("fseek", &[file, offset, 0]), 0, "{at}");
                        assert_eq!(fseek(real, offset as i64, 0), 0);
                        reading = reads;
                    }
                    let readable = *mode != "w";
                    match action {
                        0 if *mode != "r" => {
                            let bytes: Vec<u8> = (0..size).map(|i| (i * 7) as u8).collect();
                            guest.write(to, &bytes);
                            assert_eq!(
                                guest.call("fwrite", &[to, 1, size as u64, file]),
                                size as u64
                            );
                            assert_eq!(fwrite(bytes.as_ptr().cast(), 1, size, real), size);
                        }
                        1 if readable => {
                            let got = guest.call("fread", &[to, 3, size as u64 / 3, file]);
                            let want = fread(buffer.as_mut_ptr().cast(), 3, size / 3, real);
                            assert_eq!(got, want as u64, "{at}");
                            assert_eq!(guest.bytes(to, got * 3), buffer[..want * 3], "{at}");
                        }
                        2 if readable => {
                            let got = guest.call("fgetc", &[file]) as i32;
                            assert_eq!(got, fgetc(real), "{at}");
                            if got >= 0 {
                                assert_eq!(guest.call("ungetc", &[b'!'.into(), file]), b'!'.into());
                                ungetc(b'!'.into(), real);
                                assert_eq!(guest.call("fgetc", &[file]) as i32, fgetc(real));
                            }
                        }
                        3 | 4 if readable => {
                            let size = 1 + rng.below(40);
                            let got = guest.call("fgets", &[to, size, file]) != 0;
                            let want = fgets(buffer.as_mut_ptr().cast(), size as c_int, real);
                            // glibc returns null for size 1 only on old versions.
                            if size > 1 {
                                assert_eq!(got, !want.is_null(), "{at}");
                            }
                            if got && !want.is_null() {
                                let end = buffer.iter().position(|b| *b == 0).unwrap();
                                assert_eq!(guest.bytes(to, end as u64 + 1), buffer[..=end], "{at}");
                            }
                        }
                        5 => {
                            let offset = (rng.below(200) as i64 - 100) as u64;
                            let got = guest.call("fseek", &[file, offset, 1]) as i32;
                            assert_eq!(got, fseek(real, offset as i64, 1), "{at}");
                        }
                        _ => {
                            guest.call("clearerr", &[file]);
                            clearerr(real);
                        }
                    }
                    assert_eq!(guest.call("ftell", &[file]) as i64, ftell(real), "{at}");
                    let end = guest.call("feof", &[file]) != 0;
                    assert_eq!(end, feof(real) != 0, "{at} feof");
                }
                assert_eq!(guest.call("fclose", &[file]), 0);
                fclose(real);
            }
            assert_eq!(
                std::fs::read(&ours).unwrap(),
                std::fs::read(&theirs).unwrap()
            );
            assert_eq!(guest.live_allocations(), 0);
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn text_output_and_input() {
        let directory = tempfile();
        let path = directory.join("text");
        let path = path.to_str().unwrap();
        let guest = Guest::new();
        let file = open(&guest, path, "w");
        guest.write(guest.data + 1024, b"n=%d %s\n\0abc\0");
        guest.call("fprintf", &[file, guest.data + 1024, 5, guest.data + 1033]);
        guest.call("fputs", &[guest.data + 1033, file]);
        guest.call("fputc", &[b'\n'.into(), file]);
        // Visible before the stream is closed or flushed.
        assert_eq!(std::fs::read(path).unwrap(), b"n=5 abc\nabc\n");
        // A write-only stream does not read, and says so.
        assert_eq!(guest.call("fgetc", &[file]) as i32, -1);
        assert_eq!(guest.call("ferror", &[file]), 1);
        assert_eq!(guest.errno(), 9);
        guest.call("fclose", &[file]);

        let file = open(&guest, path, "r");
        guest.write(guest.data + 1024, b"n=%d\0");
        let out = guest.data + 2048;
        assert_eq!(guest.call("fscanf", &[file, guest.data + 1024, out]), 1);
        assert_eq!(guest.bytes(out, 4), 5i32.to_le_bytes());
        assert_eq!(guest.call("ftell", &[file]), 3);
        guest.write(out, &[0; 16]);
        assert_eq!(guest.call("getline", &[out, out + 8, file]), 5);
        assert_eq!(guest.call("getline", &[out, out + 8, file]), 4);
        let line = guest.runtime.host.read_u64(out).unwrap();
        assert_eq!(guest.bytes(line, 5), b"abc\n\0");
        assert_eq!(guest.call("feof", &[file]), 0);
        assert_eq!(guest.call("getline", &[out, out + 8, file]) as i32, -1);
        assert_eq!(guest.call("feof", &[file]), 1);
        guest.runtime.host.release(line);
        guest.call("fclose", &[file]);
        assert_eq!(guest.call("fclose", &[file]) as i32, -1);
        assert_eq!(open(&guest, path, "wx"), 0);
        assert_eq!(open(&guest, path, "q"), 0);
        assert_eq!(guest.errno(), 22);
        assert_eq!(guest.live_allocations(), 0);
        std::fs::remove_dir_all(directory).unwrap();
    }

    fn tempfile() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "armr-stdio-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).unwrap();
        path
    }
}
