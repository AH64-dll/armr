//! Stage A3 host-call services (not a guest CPU). All guest address access is
//! routed through checked memory; no C layout, pointer or errno is borrowed from the host.
#![forbid(unsafe_code)]
mod alloc;
mod assets;
pub mod atexit;
mod calendar;
pub use calendar::{decode as decode_tm, encode as encode_tm};
pub mod cnumfmt;
mod directories;
mod environment;
pub mod fd;
pub mod format;
pub mod fpbits;
pub mod futex;
pub mod grants;
pub mod imports;
mod mappings;
pub mod math;
mod memops;
mod memory;
pub mod numbers;
mod properties;
mod random;
mod security;
mod signals;
mod stat;
mod stdio;
mod strings;
mod sync;
pub mod tls;
#[cfg(feature = "thread-runtime")]
pub mod workers;
use armr_platform::{Clock, ClockSource, StopGate, Wait};
use fd::Fds;
use std::{sync::Mutex, time::Duration};
use tls::Threads;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct Errno(pub i32);
impl Errno {
    pub const NOENT: Self = Self(2);
    pub const INTR: Self = Self(4);
    pub const IO: Self = Self(5);
    pub const BADF: Self = Self(9);
    pub const AGAIN: Self = Self(11);
    pub const ACCES: Self = Self(13);
    pub const FAULT: Self = Self(14);
    pub const BUSY: Self = Self(16);
    pub const INVAL: Self = Self(22);
    pub const MFILE: Self = Self(24);
    pub const OVERFLOW: Self = Self(75);
    pub const NOTSUP: Self = Self(95);
}
/// Read/write mappings must remain stable for the duration of this exclusive
/// guest-memory borrow. Implementations check all bytes before copying any.
pub trait GuestMemory {
    fn check_read(&self, addr: u64, len: usize) -> Result<(), Errno>;
    fn check_write(&self, addr: u64, len: usize) -> Result<(), Errno>;
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Errno>;
    fn write(&mut self, addr: u64, buf: &[u8]) -> Result<(), Errno>;
}
/// Checked adapter for an exclusive contiguous guest mapping. Does not grant access
/// outside the slice. Split/permission-aware mappings can implement GuestMemory directly.
pub struct GuestSlice<'a> {
    pub base: u64,
    pub data: &'a mut [u8],
    pub writable: bool,
}
impl GuestSlice<'_> {
    fn range(&self, addr: u64, len: usize) -> Result<std::ops::Range<usize>, Errno> {
        if len == 0 {
            return Ok(0..0);
        }
        if addr == 0 || addr.checked_add((len - 1) as u64).is_none() {
            return Err(Errno::FAULT);
        }
        let start = addr
            .checked_sub(self.base)
            .and_then(|s| usize::try_from(s).ok())
            .ok_or(Errno::FAULT)?;
        let end = start
            .checked_add(len)
            .filter(|&e| e <= self.data.len())
            .ok_or(Errno::FAULT)?;
        Ok(start..end)
    }
}
impl GuestMemory for GuestSlice<'_> {
    fn check_read(&self, a: u64, n: usize) -> Result<(), Errno> {
        self.range(a, n).map(|_| ())
    }
    fn check_write(&self, a: u64, n: usize) -> Result<(), Errno> {
        if n > 0 && !self.writable {
            return Err(Errno::FAULT);
        }
        self.check_read(a, n)
    }
    fn read(&self, a: u64, out: &mut [u8]) -> Result<(), Errno> {
        out.copy_from_slice(&self.data[self.range(a, out.len())?]);
        Ok(())
    }
    fn write(&mut self, a: u64, input: &[u8]) -> Result<(), Errno> {
        self.check_write(a, input.len())?;
        let r = self.range(a, input.len())?;
        self.data[r].copy_from_slice(input);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Return {
    pub x0: u64,
    /// Some only for libc failure; preserve per-thread errno otherwise.
    pub set_errno: Option<Errno>,
}
impl Return {
    fn from_libc(r: Result<u64, Errno>) -> Self {
        match r {
            Ok(v) => Self {
                x0: v,
                set_errno: None,
            },
            Err(e) => Self {
                x0: u64::MAX,
                set_errno: Some(e),
            },
        }
    }
    fn from_pthread(r: Result<u64, Errno>) -> Self {
        Self {
            x0: r.unwrap_or_else(|e| e.0 as u64),
            set_errno: None,
        }
    }
}
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum DispatchError {
    UnknownImport,
    FrameRequired,
    UnsupportedFpMode,
    FormatUnsupported,
    FormatLimit,
    UnattachedThread,
    InvalidThreadStorage,
    ThreadBusy,
    GuestMemory(Errno),
    Fortify,
    /// Compiler-detected stack corruption. Terminal for this guest session.
    StackProtection,
    StringScanLimit,
    HeapUnavailable,
    SchedulerRequired,
    InvalidAsset,
    MappingsUnavailable,
    MemoryUnavailable,
    SharedMemoryRequired,
    HeapFault(armr_memory::Fault),
}
pub(crate) fn frame_required(name: &str) -> bool {
    math::NAMES.contains(&name) || format::NAMES.contains(&name)
}
pub const IMPORTS: &[&str] = &[
    "snprintf",
    "sprintf",
    "vsnprintf",
    "vsprintf",
    "__vsnprintf_chk",
    "__vsprintf_chk",
    "acos",
    "asin",
    "atan",
    "cos",
    "cosh",
    "exp",
    "exp2",
    "log",
    "log10",
    "log2",
    "logb",
    "sin",
    "sinh",
    "tan",
    "tanh",
    "acosf",
    "asinf",
    "atanf",
    "cbrtf",
    "cosf",
    "exp2f",
    "expf",
    "log10f",
    "log2f",
    "logf",
    "nearbyintf",
    "sinf",
    "sqrtf",
    "tanf",
    "atan2",
    "fmod",
    "hypot",
    "pow",
    "atan2f",
    "fmodf",
    "hypotf",
    "powf",
    "sincosf",
    "sincos",
    "frexp",
    "ldexp",
    "ldexpf",
    "scalbn",
    "scalbnf",
    "scalbln",
    "scalblnf",
    "modf",
    "modff",
    "nan",
    "nanf",
    "difftime",
    "drand48",
    "__stack_chk_fail",
    "mkdir",
    "unlink",
    "rmdir",
    "remove",
    "rename",
    "opendir",
    "readdir",
    "readdir64",
    "closedir",
    "rewinddir",
    "sigemptyset",
    "sigfillset",
    "sigaddset",
    "sigdelset",
    "sigismember",
    "sigaltstack",
    "pthread_sigmask",
    "sigprocmask",
    "pthread_kill",
    "sigaction",
    "gmtime",
    "gmtime_r",
    "localtime",
    "localtime_r",
    "mktime",
    "timegm",
    "__system_property_get",
    "strlen",
    "__strlen_chk",
    "strnlen",
    "strcmp",
    "strncmp",
    "strcasecmp",
    "strchr",
    "strrchr",
    "strcpy",
    "__strcpy_chk",
    "strlcpy",
    "syscall",
    "pthread_rwlock_init",
    "pthread_rwlock_destroy",
    "pthread_rwlock_rdlock",
    "pthread_rwlock_tryrdlock",
    "pthread_rwlock_wrlock",
    "pthread_rwlock_trywrlock",
    "pthread_rwlock_unlock",
    "sem_init",
    "sem_wait",
    "sem_trywait",
    "sem_timedwait",
    "sem_post",
    "sem_destroy",
    "pthread_mutex_init",
    "pthread_mutex_destroy",
    "pthread_mutex_lock",
    "pthread_mutex_trylock",
    "pthread_mutex_unlock",
    "pthread_mutexattr_init",
    "pthread_mutexattr_destroy",
    "pthread_mutexattr_settype",
    "pthread_mutexattr_setpshared",
    "pthread_cond_init",
    "pthread_cond_destroy",
    "pthread_cond_wait",
    "pthread_cond_timedwait",
    "pthread_cond_signal",
    "pthread_cond_broadcast",
    "pthread_condattr_init",
    "pthread_condattr_destroy",
    "pthread_condattr_setclock",
    "pthread_condattr_setpshared",
    "strtol",
    "strtoll",
    "strtoul",
    "strtoull",
    "wcstol",
    "wcstoll",
    "atoi",
    "atol",
    "atoll",
    "iswspace",
    "isascii",
    "toascii",
    "rand",
    "srand",
    "srand48",
    "lrand48",
    "mrand48",
    "__cxa_atexit",
    "mmap",
    "mmap64",
    "munmap",
    "mprotect",
    "madvise",
    "fopen",
    "fdopen",
    "fclose",
    "fread",
    "fwrite",
    "fgets",
    "fgets_unlocked",
    "fgetc",
    "fputc",
    "fputs",
    "fseek",
    "fseeko",
    "fseeko64",
    "ftell",
    "ftello",
    "ftello64",
    "rewind",
    "fflush",
    "feof",
    "ferror",
    "clearerr",
    "fileno",
    "getenv",
    "setenv",
    "unsetenv",
    "clearenv",
    "getpagesize",
    "sysconf",
    "getauxval",
    "getpid",
    "sched_yield",
    "usleep",
    "AAssetManager_open",
    "AAsset_getLength64",
    "AAsset_getRemainingLength64",
    "AAsset_read",
    "AAsset_seek64",
    "AAsset_getBuffer",
    "AAsset_close",
    "malloc",
    "calloc",
    "realloc",
    "memalign",
    "aligned_alloc",
    "posix_memalign",
    "free",
    "memcpy",
    "__memcpy_chk",
    "memmove",
    "memset",
    "memcmp",
    "memchr",
    "clock_gettime",
    "clock_getres",
    "clock",
    "gettimeofday",
    "time",
    "nanosleep",
    "pthread_attr_init",
    "pthread_attr_destroy",
    "pthread_attr_setdetachstate",
    "pthread_attr_setstacksize",
    "pthread_attr_getstack",
    "pthread_getattr_np",
    "pthread_once",
    "pthread_create",
    "pthread_join",
    "pthread_detach",
    "pthread_exit",
    "pthread_key_create",
    "pthread_key_delete",
    "pthread_getspecific",
    "pthread_setspecific",
    "gettid",
    "__errno",
    "pthread_self",
    "pthread_equal",
    "open",
    "open64",
    "__open_2",
    "fstat",
    "fstat64",
    "stat",
    "stat64",
    "lstat",
    "lstat64",
    "ftruncate",
    "ftruncate64",
    "fcntl",
    "fcntl64",
    "access",
    "getcwd",
    "read",
    "write",
    "pread64",
    "pwrite64",
    "lseek",
    "lseek64",
    "dup",
    "dup2",
    "dup3",
    "close",
    "fsync",
];

/// Guest-register ABI at the import boundary: six 64-bit argument slots, Android long
/// is 64 bits even on LLP64 Windows. Calls must run under the session's thread lease;
/// an attached ID cannot be detached while that thread is executing a dispatch.
pub struct Services<C> {
    pub clocks: C,
    pub stop: StopGate,
    pub futexes: futex::Futexes,
    synchronization: sync::SyncObjects,
    signals: Mutex<signals::Signals>,
    pub fds: Mutex<Fds>,
    streams: Mutex<stdio::Streams>,
    pub finalizers: Mutex<atexit::Finalizers>,
    heap: Mutex<Option<armr_memory::heap::GuestHeap>>,
    environment: Mutex<environment::Environment>,
    assets: Mutex<assets::Assets>,
    mappings: Mutex<Option<armr_memory::pages::AnonymousMappings>>,
    calendar: Mutex<calendar::Results>,
    snapshot_gate: Mutex<()>,
    directory_gate: Mutex<()>,
    directories: Mutex<directories::Directories>,
    random: Mutex<random::Random>,
    pub grants: Mutex<grants::Grants>,
    pub threads: Mutex<Threads>,
}
impl<C: ClockSource> Services<C> {
    pub fn new(clocks: C) -> Self {
        Self {
            clocks,
            stop: StopGate::default(),
            futexes: Default::default(),
            synchronization: Default::default(),
            signals: Mutex::default(),
            fds: Mutex::default(),
            streams: Mutex::default(),
            finalizers: Mutex::default(),
            heap: Mutex::default(),
            environment: Mutex::default(),
            assets: Mutex::default(),
            mappings: Mutex::default(),
            calendar: Mutex::default(),
            snapshot_gate: Mutex::default(),
            directory_gate: Mutex::default(),
            directories: Mutex::default(),
            random: Mutex::default(),
            grants: Mutex::default(),
            threads: Mutex::default(),
        }
    }
    /// Wake all host waits for this guest session. A stopped session is not reusable.
    pub fn request_stop(&self) {
        self.stop.stop();
        self.futexes.stop();
        self.synchronization.stop();
    }
    /// Unlike file/clock calls this may block. `load` must acquire/release the shared
    /// address-space lock for one checked little-endian u32; do not pass an exclusive
    /// guest mapping into this call. Caller decodes the relative timespec under lock.
    pub fn futex(
        &self,
        tid: u32,
        op: u32,
        addr: u64,
        value: u32,
        timeout: Option<Duration>,
        load: impl FnOnce(u64) -> Result<u32, Errno>,
    ) -> Result<Return, DispatchError> {
        if !self
            .threads
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .attached(tid)
        {
            return Err(DispatchError::UnattachedThread);
        }
        let result = match op {
            0x80 => self.futexes.wait(addr, value, timeout, load).map(|()| 0),
            0x81 => self.futexes.wake(addr, value, load).map(u64::from),
            _ => Err(Errno(38)),
        };
        Ok(Return::from_libc(result))
    }
    /// Low-level ABI routine for trusted fixture/dispatcher memory only. It
    /// does not establish a process ownership receipt or publish errno itself.
    /// Actual guest CPU execution must go through invoke/invoke_serial (or the
    /// runtime's checked scheduler dispatch) with a live attached thread lease.
    pub fn call(
        &self,
        tid: u32,
        name: &str,
        a: [u64; 6],
        mem: &mut impl GuestMemory,
    ) -> Result<Return, DispatchError> {
        let mut ts = self.threads.lock().unwrap_or_else(|p| p.into_inner());
        if !ts.attached(tid) {
            return Err(DispatchError::UnattachedThread);
        }
        if frame_required(name) {
            return Err(DispatchError::FrameRequired);
        }
        if name == "__stack_chk_fail" {
            drop(ts);
            // Android's noreturn stack-protector failure must never be
            // converted to normal libc success or errno. Session owners
            // stop the guest CPU and discard the failed process.
            self.request_stop();
            return Err(DispatchError::StackProtection);
        }
        if signals::NAMES.contains(&name) {
            return Ok(self
                .signals
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .call(tid, &mut ts, name, a, mem));
        }
        let tls = match name {
            "pthread_key_create" => Some((|| {
                mem.check_write(a[0], 4)?;
                let key = ts.create(a[1])?;
                if let Err(e) = mem.write(a[0], &key.to_le_bytes()) {
                    let _ = ts.delete(key);
                    return Err(e);
                }
                Ok(0)
            })()),
            "pthread_key_delete" => Some(ts.delete(a[0] as u32).map(|()| 0)),
            "pthread_setspecific" => Some(ts.set(tid, a[0] as u32, a[1]).map(|()| 0)),
            "pthread_getspecific" => Some(Ok(ts.get(tid, a[0] as u32))),
            "gettid" => Some(Ok(u64::from(tid))),
            "__errno" | "pthread_self" => Some(Ok(ts
                .storage(tid)
                .ok_or(DispatchError::InvalidThreadStorage)?)),
            "pthread_equal" => Some(Ok(u64::from(a[0] == a[1]))),
            _ => None,
        };
        if let Some(result) = tls {
            return Ok(Return::from_pthread(result));
        }
        drop(ts);
        if matches!(
            name,
            "pthread_once"
                | "pthread_create"
                | "pthread_join"
                | "pthread_detach"
                | "pthread_exit"
                | "pthread_attr_init"
                | "pthread_attr_destroy"
                | "pthread_attr_setdetachstate"
                | "pthread_attr_setstacksize"
                | "pthread_attr_getstack"
                | "pthread_getattr_np"
        ) {
            return Err(DispatchError::SchedulerRequired);
        }
        if stdio::NAMES.contains(&name) {
            return self
                .streams
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .run(self, tid, name, a, mem);
        }
        if numbers::NAMES.contains(&name) {
            return numbers::run(name, a, mem);
        }
        if random::NAMES.contains(&name) {
            return Ok(Return {
                x0: self
                    .random
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .next(name, a[0]),
                set_errno: None,
            });
        }
        if name == "syscall" || sync::NAMES.contains(&name) {
            return Err(DispatchError::SharedMemoryRequired);
        }
        if assets::NAMES.contains(&name) {
            return Err(DispatchError::HeapUnavailable);
        }
        if environment::NAMES.contains(&name) {
            return Err(DispatchError::HeapUnavailable);
        }
        if name == "__system_property_get" {
            return Ok(Return {
                x0: properties::get(a[0], a[1], mem)?,
                set_errno: None,
            });
        }
        if name == "getauxval" {
            let (x0, set_errno) = match a[0] {
                6 => (4096, None),
                17 => (100, None),
                16 | 26 => (0, None),
                _ => (0, Some(Errno::NOENT)),
            };
            return Ok(Return { x0, set_errno });
        }
        if directories::NAMES.contains(&name) {
            return Err(DispatchError::HeapUnavailable);
        }
        if calendar::NAMES.contains(&name) {
            // Calendar calls with returned static memory and native time-zone
            // work need the authoritative stopped CPU/shared dispatch path.
            return Err(DispatchError::HeapUnavailable);
        }
        if mappings::NAMES.contains(&name) {
            return Err(DispatchError::MappingsUnavailable);
        }
        if alloc::NAMES.contains(&name) {
            return Err(DispatchError::HeapUnavailable);
        }
        if name == "__cxa_atexit" {
            let registered = self
                .finalizers
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .register(atexit::Finalizer {
                    function: a[0],
                    argument: a[1],
                    dso: a[2],
                });
            return Ok(Return {
                x0: if registered { 0 } else { u64::MAX },
                set_errno: None,
            });
        }
        if strings::NAMES.contains(&name) {
            return Ok(Return {
                x0: strings::run(name, a, mem)?,
                set_errno: None,
            });
        }
        if memops::NAMES.contains(&name) {
            return Ok(Return {
                x0: memops::run(name, a, mem)?,
                set_errno: None,
            });
        }
        if !IMPORTS.contains(&name) {
            return Err(DispatchError::UnknownImport);
        }
        let r: Result<u64, Errno> = (|| {
            match name {
                "getpid" => Ok(u64::from(std::process::id())),
                "getpagesize" => Ok(4096),
                "sysconf" => match a[0] as i32 {
                    6 => Ok(100),
                    0x27 | 0x28 => Ok(4096),
                    _ => Err(Errno::INVAL),
                },
                "sched_yield" => {
                    std::thread::yield_now();
                    Ok(0)
                }
                "usleep" => {
                    let micros = a[0] as u32;
                    match self
                        .stop
                        .wait(Duration::from_micros(micros as u64))
                        .map_err(fd::map_io)?
                    {
                        Wait::Elapsed => Ok(0),
                        Wait::Interrupted(_) => Err(Errno::INTR),
                    }
                }
                "clock_gettime" | "clock_getres" => {
                    let id = Clock::try_from(a[0] as i32).map_err(|_| Errno::INVAL)?;
                    let val = if name == "clock_getres" {
                        self.clocks.resolution(id)
                    } else {
                        self.clocks.now(id)
                    }
                    .map_err(fd::map_io)?;
                    if a[1] != 0 || name == "clock_gettime" {
                        pair(mem, a[1], val.seconds, i64::from(val.nanoseconds))?;
                    }
                    Ok(0)
                }
                "clock" => {
                    let v = self.clocks.now(Clock::ProcessCpu).map_err(fd::map_io)?;
                    v.seconds
                        .checked_mul(1_000_000)
                        .and_then(|n| n.checked_add(i64::from(v.nanoseconds / 1000)))
                        .map(|v| v as u64)
                        .ok_or(Errno::OVERFLOW)
                }
                "time" | "gettimeofday" => {
                    let t = self.clocks.now(Clock::Realtime).map_err(fd::map_io)?;
                    if name == "time" {
                        if a[0] != 0 {
                            mem.write(a[0], &t.seconds.to_le_bytes())?;
                        }
                        return Ok(t.seconds as u64);
                    }
                    if a[1] != 0 {
                        mem.check_write(a[1], 8)?;
                    }
                    if a[0] != 0 {
                        pair(mem, a[0], t.seconds, i64::from(t.nanoseconds / 1000))?;
                    }
                    if a[1] != 0 {
                        mem.write(a[1], &[0; 8])?;
                    }
                    Ok(0)
                }
                "nanosleep" => {
                    let mut buf = [0; 16];
                    mem.read(a[0], &mut buf)?;
                    let sec = i64::from_le_bytes(buf[..8].try_into().unwrap());
                    let ns = i64::from_le_bytes(buf[8..].try_into().unwrap());
                    if sec < 0 || !(0..1_000_000_000).contains(&ns) {
                        return Err(Errno::INVAL);
                    }
                    if a[1] != 0 {
                        mem.check_write(a[1], 16)?;
                    }
                    let nanos = sec
                        .checked_mul(1_000_000_000)
                        .and_then(|n| n.checked_add(ns))
                        .ok_or(Errno::OVERFLOW)?;
                    let result = self
                        .stop
                        .wait(Duration::from_nanos(nanos as u64))
                        .map_err(fd::map_io)?;
                    let remaining = match result {
                        Wait::Elapsed => Duration::ZERO,
                        Wait::Interrupted(d) => d,
                    };
                    if a[1] != 0 {
                        pair(
                            mem,
                            a[1],
                            remaining.as_secs() as i64,
                            i64::from(remaining.subsec_nanos()),
                        )?;
                    }
                    if matches!(result, Wait::Interrupted(_)) {
                        Err(Errno::INTR)
                    } else {
                        Ok(0)
                    }
                }
                "stat" | "stat64" | "lstat" | "lstat64" | "access" => {
                    let path = grants::guest_name(mem, a[0])?;
                    let grants = self.grants.lock().unwrap_or_else(|p| p.into_inner());
                    if name == "access" {
                        grants.access(&path, a[1] as u32)?;
                        return Ok(0);
                    }
                    mem.check_write(a[1], 128)?;
                    let bytes = grants.stat(&path)?;
                    mem.write(a[1], &bytes)?;
                    Ok(0)
                }
                "mkdir" | "unlink" | "rmdir" | "remove" | "rename" => {
                    use armr_platform::contained::Remove;
                    let path = grants::guest_name(mem, a[0])?;
                    let second = if name == "rename" {
                        Some(grants::guest_name(mem, a[1])?)
                    } else {
                        None
                    };
                    let grants = self.grants.lock().unwrap_or_else(|p| p.into_inner());
                    match name {
                        "mkdir" => grants.mkdir(&path, a[1] as u32)?,
                        "unlink" => grants.remove(&path, Remove::File)?,
                        "rmdir" => grants.remove(&path, Remove::Directory)?,
                        "remove" => grants.remove(&path, Remove::Either)?,
                        "rename" => grants.rename(&path, second.as_ref().ok_or(Errno::INVAL)?)?,
                        _ => unreachable!(),
                    }
                    Ok(0)
                }
                "getcwd" => {
                    // Fixed virtual root; never expose the host working directory.
                    if a[0] == 0 {
                        return Err(Errno::INVAL);
                    }
                    if a[1] < 2 {
                        return Err(Errno(34));
                    }
                    mem.write(a[0], b"/\0")?;
                    Ok(a[0])
                }
                "open" | "open64" | "__open_2" => {
                    if name == "__open_2" && (a[1] as u32 & 0x40 != 0) {
                        return Err(Errno::INVAL);
                    }
                    let path = grants::guest_name(mem, a[0])?;
                    let grants = self.grants.lock().unwrap_or_else(|p| p.into_inner());
                    let mut fds = self.fds.lock().unwrap_or_else(|p| p.into_inner());
                    grants
                        .open(&path, a[1] as u32, a[2] as u32, &mut fds)
                        .map(|n| n as u64)
                }
                "close" | "dup" | "dup2" | "dup3" => {
                    let mut fd = self.fds.lock().unwrap_or_else(|p| p.into_inner());
                    let n = a[0] as i32;
                    match name {
                        "dup" => fd.dup(n).map(|i| i as u64),
                        "dup2" => fd.dup_to(n, a[1] as i32, None).map(|i| i as u64),
                        "dup3" => fd
                            .dup_to(n, a[1] as i32, Some(a[2] as u32))
                            .map(|i| i as u64),
                        _ => fd.close(n).map(|()| 0),
                    }
                }
                "lseek" | "lseek64" | "fsync" | "read" | "pread64" | "write" | "pwrite64"
                | "fstat" | "fstat64" | "ftruncate" | "ftruncate64" | "fcntl" | "fcntl64" => {
                    let fd = self
                        .fds
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(a[0] as i32)?;
                    let mut file = fd.lock().unwrap_or_else(|p| p.into_inner());
                    if matches!(name, "fcntl" | "fcntl64") {
                        let cmd = a[1] as i32;
                        if cmd != 5 && cmd != 6 {
                            return Err(Errno::INVAL);
                        }
                        let mut bytes = [0; 32];
                        mem.read(a[2], &mut bytes)?;
                        if cmd == 5 {
                            mem.check_write(a[2], 32)?;
                        }
                        file.file_control(cmd, &mut bytes)?;
                        if cmd == 5 {
                            mem.write(a[2], &bytes)?;
                        }
                        return Ok(0);
                    }
                    if matches!(name, "fstat" | "fstat64") {
                        mem.check_write(a[1], 128)?;
                        let bytes = file.stat()?;
                        mem.write(a[1], &bytes)?;
                        return Ok(0);
                    }
                    if matches!(name, "ftruncate" | "ftruncate64") {
                        return file.truncate(a[1] as i64).map(|()| 0);
                    }
                    if name == "fsync" {
                        return file.sync().map(|()| 0);
                    }
                    if name.starts_with("lseek") {
                        return file.seek(a[1] as i64, a[2] as i32);
                    }
                    let n = usize::try_from(a[2]).map_err(|_| Errno::INVAL)?;
                    let read = matches!(name, "read" | "pread64");
                    if n > u32::MAX as usize {
                        return Err(Errno::INVAL);
                    }
                    let at = if matches!(name, "pread64" | "pwrite64") {
                        if a[3] > i64::MAX as u64 {
                            return Err(Errno::INVAL);
                        }
                        Some(a[3])
                    } else {
                        None
                    };
                    if read {
                        mem.check_write(a[1], n)?;
                    } else {
                        mem.check_read(a[1], n)?;
                    }
                    // Small bounded scratch buffer; do not manufacture short reads on
                    // ordinary files. Return partial progress when a later transfer fails.
                    let mut buf = vec![0; n.min(64 * 1024)];
                    let mut total = 0usize;
                    loop {
                        let chunk = (n - total).min(buf.len());
                        let addr = a[1].checked_add(total as u64).ok_or(Errno::FAULT)?;
                        let offset = match at {
                            Some(p) => Some(p.checked_add(total as u64).ok_or(Errno::OVERFLOW)?),
                            None => None,
                        };
                        let moved = if read {
                            // The guest may have unmapped its destination during host I/O.
                            // Read positionally, advance the shared FD cursor only after a
                            // successful writeback into the original validated guest map.
                            let pos = offset.unwrap_or_else(|| file.cursor());
                            if file.is_random() {
                                file.read(&mut buf[..chunk], offset).and_then(|got| {
                                    mem.write(addr, &buf[..got])?;
                                    Ok(got)
                                })
                            } else {
                                file.read(&mut buf[..chunk], Some(pos)).and_then(|got| {
                                    mem.write(addr, &buf[..got])?;
                                    if offset.is_none() {
                                        file.seek((pos + got as u64) as i64, 0)?;
                                    }
                                    Ok(got)
                                })
                            }
                        } else {
                            mem.read(addr, &mut buf[..chunk])
                                .and_then(|()| file.write(&buf[..chunk], offset))
                        };
                        match moved {
                            Err(_) if total > 0 => return Ok(total as u64),
                            Err(e) => return Err(e),
                            Ok(got) => {
                                total += got;
                                if got < chunk || total == n {
                                    return Ok(total as u64);
                                }
                            }
                        }
                    }
                }
                _ => unreachable!("import table and dispatcher out of sync"),
            }
        })();
        Ok(Return::from_libc(r))
    }
}

fn pair(mem: &mut impl GuestMemory, addr: u64, sec: i64, sub: i64) -> Result<(), Errno> {
    let mut data = [0; 16];
    data[..8].copy_from_slice(&sec.to_le_bytes());
    data[8..].copy_from_slice(&sub.to_le_bytes());
    mem.write(addr, &data)
}
