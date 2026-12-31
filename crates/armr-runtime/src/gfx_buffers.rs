//! Shared guest GPU buffer names and upload staging. Native GL is the
//! authority for realized bindings, storage, size and deferred references;
//! untrusted guest integers must never identify a private native buffer.
use std::collections::HashSet;
use std::ffi::{c_char, c_void};
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;
const OUT_OF_MEMORY: u32 = 0x0505;
const BAD_MEMORY: u32 = u32::MAX;
const MAX_NAMES: usize = 65536;
const MAX_DATA: u64 = 64 * 1024 * 1024;
const MAX_STORAGE: u64 = 256 * 1024 * 1024;
const NAMES: [&[u8]; 10] = [
    b"glGenBuffers\0",
    b"glDeleteBuffers\0",
    b"glIsBuffer\0",
    b"glBindBuffer\0",
    b"glBufferData\0",
    b"glBufferSubData\0",
    b"glBufferStorage\0",
    b"glCopyBufferSubData\0",
    b"glBindBufferBase\0",
    b"glBindBufferRange\0",
];

#[derive(Default)]
pub struct ArmrGlBuffers {
    names: HashSet<u32>,
    // The driver consumes upload bytes synchronously under the existing
    // share-group lease. Each share group retains at most this staging class.
    scratch: Vec<u8>,
    // Off by default. No payloads or guest addresses appear in the report.
    metrics: Option<UploadMetrics>,
}
const RETAIN_UPLOAD_BYTES: usize = 256 * 1024;

#[derive(Default)]
struct UploadMetrics {
    small_uploads: u64,
    growth_requests: u64,
    one_shot_uploads: u64,
}

impl ArmrGlBuffers {
    fn report_uploads(&mut self) {
        if let Some(m) = self.metrics.as_mut() {
            if m.small_uploads != 0 || m.one_shot_uploads != 0 {
                eprintln!("ARMR_UPLOAD_STAGING small_uploads={} growth_requests={} one_shot_uploads={} retained_capacity={}",
                    m.small_uploads, m.growth_requests, m.one_shot_uploads, self.scratch.capacity());
            }
            *m = UploadMetrics::default();
        }
    }
}
type Driver = unsafe extern "C" fn(*mut c_void, u32, *const u64, *mut c_void, *mut u64) -> u32;
type Read = unsafe extern "C" fn(*mut c_void, u64, *mut c_void, usize) -> i32;
type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> i32;
type Current = unsafe extern "C" fn(*mut c_void, u32, *mut Bound) -> u32;
type Retire = unsafe extern "C" fn(*mut c_void, u32);
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Bound {
    name: u32,
    mapped: u32,
    capacity: u64,
}

#[no_mangle]
pub extern "C" fn armr_gl_buffer_name_v1(op: u32) -> *const c_char {
    NAMES
        .get(op as usize)
        .map_or(std::ptr::null(), |s| s.as_ptr().cast())
}
#[no_mangle]
pub extern "C" fn armr_gl_buffers_new_v1() -> *mut ArmrGlBuffers {
    Box::into_raw(Box::new(ArmrGlBuffers {
        metrics: (std::env::var_os("ARMR_REPORT_UPLOAD_COST").as_deref()
            == Some(std::ffi::OsStr::new("1")))
        .then(UploadMetrics::default),
        ..Default::default()
    }))
}
/// # Safety
/// Null or sole native owner after its dispatches cease.
#[no_mangle]
pub unsafe extern "C" fn armr_gl_buffers_drop_v1(table: *mut ArmrGlBuffers) {
    if !table.is_null() {
        let mut table = unsafe { Box::from_raw(table) };
        table.report_uploads();
    }
}
/// # Safety
/// Exclusive ownership after real EGL share-group retirement.
#[no_mangle]
pub unsafe extern "C" fn armr_gl_buffers_forget_v1(table: *mut ArmrGlBuffers) {
    if let Some(t) = unsafe { table.as_mut() } {
        t.report_uploads();
        t.names.clear();
        t.scratch = Vec::new();
    }
}
/// # Safety
/// Live synchronized shared guest buffer registry.
#[no_mangle]
pub unsafe extern "C" fn armr_gl_buffer_has_v1(table: *const ArmrGlBuffers, name: u32) -> i32 {
    i32::from(unsafe { table.as_ref() }.is_some_and(|t| t.names.contains(&name)))
}

struct Host {
    ctx: *mut c_void,
    driver: Driver,
    read: Read,
    write: Write,
    current: Current,
    retire: Retire,
}
impl Host {
    fn call(&self, op: u32, args: &[u64; 5], data: *mut c_void) -> Result<u64, u32> {
        let mut result = 0;
        let e = unsafe { (self.driver)(self.ctx, op, args.as_ptr(), data, &mut result) };
        if e == 0 {
            Ok(result)
        } else {
            Err(e)
        }
    }
    fn valid(address: u64, bytes: usize) -> bool {
        bytes == 0 || (address != 0 && address.checked_add((bytes - 1) as u64).is_some())
    }
    fn read(&self, address: u64, dst: *mut c_void, bytes: usize) -> Result<(), u32> {
        if bytes == 0 {
            return Ok(());
        }
        if Self::valid(address, bytes) && unsafe { (self.read)(self.ctx, address, dst, bytes) } != 0
        {
            Ok(())
        } else {
            Err(BAD_MEMORY)
        }
    }
    fn write(&self, address: u64, data: *const c_void, bytes: usize) -> Result<(), u32> {
        if bytes == 0 {
            return Ok(());
        }
        if Self::valid(address, bytes)
            && unsafe { (self.write)(self.ctx, address, data, bytes) } != 0
        {
            Ok(())
        } else {
            Err(BAD_MEMORY)
        }
    }
    fn bound(&self, target: u32) -> Result<Bound, u32> {
        let mut bound = Bound::default();
        let e = unsafe { (self.current)(self.ctx, target, &mut bound) };
        if e != 0 {
            return Err(e);
        }
        if bound.name == 0 {
            return Err(INVALID_OPERATION);
        }
        Ok(bound)
    }
    fn retire(&self, id: u32) {
        unsafe {
            (self.retire)(self.ctx, id);
        }
    }
}
fn count(value: u64) -> Result<usize, u32> {
    let n = value as u32 as i32;
    if n < 0 || n as usize > MAX_NAMES {
        Err(INVALID_VALUE)
    } else {
        Ok(n as usize)
    }
}
fn size(value: u64, max: u64) -> Result<u64, u32> {
    if value > max {
        Err(INVALID_VALUE)
    } else {
        Ok(value)
    }
}
fn words(n: usize) -> Result<Vec<u32>, u32> {
    let mut out = Vec::new();
    out.try_reserve_exact(n).map_err(|_| OUT_OF_MEMORY)?;
    out.resize(n, 0);
    Ok(out)
}
fn within(offset: u64, len: u64, bound: Bound) -> bool {
    offset <= i64::MAX as u64
        && offset
            .checked_add(len)
            .is_some_and(|end| end <= bound.capacity)
}
impl ArmrGlBuffers {
    fn has(&self, id: u64) -> bool {
        self.names.contains(&(id as u32))
    }
    fn named(&self, id: u64) -> Result<(), u32> {
        if id as u32 == 0 || self.has(id) {
            Ok(())
        } else {
            Err(INVALID_OPERATION)
        }
    }
    fn gen(&mut self, host: &Host, n: usize, output: u64) -> Result<u64, u32> {
        if n == 0 {
            return Ok(0);
        }
        // Probe before generating driver objects, including a null address.
        host.write(output, std::ptr::null(), n * 4)?;
        if self
            .names
            .len()
            .checked_add(n)
            .is_none_or(|q| q > MAX_NAMES)
        {
            return Err(OUT_OF_MEMORY);
        }
        self.names.try_reserve(n).map_err(|_| OUT_OF_MEMORY)?;
        let mut names = words(n)?;
        let args = [n as u64, 0, 0, 0, 0];
        // Preserve original driver order for guest publication without an
        // O(n²) duplicate scan on a large legitimate batch.
        let mut sorted = words(n)?;
        let result = host.call(0, &args, names.as_mut_ptr().cast());
        sorted.copy_from_slice(&names);
        sorted.sort_unstable();
        if result.is_err()
            || sorted.iter().any(|v| *v == 0 || self.names.contains(v))
            || sorted.windows(2).any(|pair| pair[0] == pair[1])
        {
            names.retain(|v| *v != 0 && !self.names.contains(v));
            names.sort_unstable();
            names.dedup();
            if !names.is_empty() {
                let _ = host.call(
                    1,
                    &[names.len() as u64, 0, 0, 0, 0],
                    names.as_mut_ptr().cast(),
                );
            }
            return result.and(Err(INVALID_OPERATION));
        }
        for n in &mut names {
            *n = n.to_le();
        }
        let written = host.write(output, names.as_ptr().cast(), n * 4);
        for n in &mut names {
            *n = u32::from_le(*n);
        }
        if written.is_err() {
            let _ = host.call(1, &args, names.as_mut_ptr().cast());
            return Err(BAD_MEMORY);
        }
        self.names.extend(names);
        Ok(0)
    }
    fn delete(&mut self, host: &Host, n: usize, address: u64) -> Result<u64, u32> {
        if n == 0 {
            return Ok(0);
        }
        let mut names = words(n)?;
        host.read(address, names.as_mut_ptr().cast(), n * 4)?;
        for v in &mut names {
            *v = u32::from_le(*v);
        }
        // GL ignores unknown names. Never forward a guessed host resource.
        names.retain(|v| self.names.contains(v));
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            return Ok(0);
        }
        host.call(
            1,
            &[names.len() as u64, 0, 0, 0, 0],
            names.as_mut_ptr().cast(),
        )?;
        for name in names {
            self.names.remove(&name);
            host.retire(name);
        }
        Ok(0)
    }
    fn execute(&mut self, op: u32, a: &[u64; 5], host: &Host) -> Result<u64, u32> {
        let mut args = *a;
        match op {
            0 => self.gen(host, count(a[0])?, a[1]),
            1 => self.delete(host, count(a[0])?, a[1]),
            2 => {
                if !self.has(a[0]) {
                    return Ok(0);
                }
                host.call(op, a, std::ptr::null_mut())
            }
            3 => {
                self.named(a[1])?;
                host.call(op, a, std::ptr::null_mut())
            }
            4..=6 => {
                let target = a[0] as u32;
                let (len, address) = match op {
                    5 => (size(a[2], MAX_DATA)?, a[3]),
                    6 => (size(a[1], MAX_STORAGE)?, a[2]),
                    _ => (size(a[1], MAX_DATA)?, a[2]),
                };
                // Standard usage/flag checks before touching guest bytes.
                if op == 4
                    && !matches!(
                        a[3] as u32,
                        0x88e0
                            | 0x88e1
                            | 0x88e2
                            | 0x88e4
                            | 0x88e5
                            | 0x88e6
                            | 0x88e8
                            | 0x88e9
                            | 0x88ea
                    )
                {
                    return Err(INVALID_ENUM);
                }
                if op == 6 {
                    let flags = a[3] as u32;
                    if len == 0
                        || flags & !0x3c3 != 0
                        || flags & 0x40 != 0 && flags & 3 == 0
                        || flags & 0x80 != 0 && flags & 0x40 == 0
                    {
                        return Err(INVALID_VALUE);
                    }
                }
                let bound = host.bound(target)?;
                if op == 5 {
                    if bound.mapped != 0 {
                        return Err(INVALID_OPERATION);
                    }
                    if !within(a[1], len, bound) {
                        return Err(INVALID_VALUE);
                    }
                    if len > 0 && address == 0 {
                        return Err(BAD_MEMORY);
                    }
                }
                // Common allocation/orphans with data==NULL do not allocate
                // or zero-fill any temporary CPU upload memory at all.
                let mut one_shot = Vec::<u8>::new();
                let n = len as usize;
                let data = if address == 0 || n == 0 {
                    std::ptr::null_mut()
                } else {
                    // No published length: the checked copy must succeed
                    // before the driver can observe the pointer. A failed
                    // partial copy cannot leak into a subsequent upload.
                    if let Some(m) = self.metrics.as_mut() {
                        if n <= RETAIN_UPLOAD_BYTES {
                            m.small_uploads = m.small_uploads.saturating_add(1);
                            if self.scratch.capacity() < n {
                                m.growth_requests = m.growth_requests.saturating_add(1);
                            }
                        } else {
                            m.one_shot_uploads = m.one_shot_uploads.saturating_add(1);
                        }
                    }
                    let buf = if n <= RETAIN_UPLOAD_BYTES {
                        &mut self.scratch
                    } else {
                        &mut one_shot
                    };
                    debug_assert_eq!(buf.len(), 0);
                    buf.try_reserve_exact(n).map_err(|_| OUT_OF_MEMORY)?;
                    let dst = buf.as_mut_ptr().cast();
                    host.read(address, dst, n)?;
                    dst
                };
                // No raw guest data VA passes through to the native driver.
                if op == 5 {
                    args[3] = 0;
                } else {
                    args[2] = 0;
                }
                let result = host.call(op, &args, data)?;
                if op != 5 {
                    host.retire(bound.name);
                }
                Ok(result)
            }
            7 => {
                let len = size(a[4], i64::MAX as u64)?;
                let source = host.bound(a[0] as u32)?;
                let dest = host.bound(a[1] as u32)?;
                if source.mapped != 0 || dest.mapped != 0 {
                    return Err(INVALID_OPERATION);
                }
                if !within(a[2], len, source) || !within(a[3], len, dest) {
                    return Err(INVALID_VALUE);
                }
                host.call(op, a, std::ptr::null_mut())
            }
            8 => {
                self.named(a[2])?;
                host.call(op, a, std::ptr::null_mut())
            }
            9 => {
                self.named(a[2])?;
                if a[2] as u32 != 0
                    && (a[3] > i64::MAX as u64
                        || a[4] == 0
                        || a[4] > i64::MAX as u64
                        || a[3].checked_add(a[4]).is_none())
                {
                    return Err(INVALID_VALUE);
                }
                host.call(op, a, std::ptr::null_mut())
            }
            _ => Err(INVALID_ENUM),
        }
    }
}
/// # Safety
/// The native caller exclusively holds the shared buffer/map lease lock
/// and a current actual guest GL context, with borrowed host and register
/// storage live throughout synchronous callbacks.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn armr_gl_buffer_dispatch_v1(
    table: *mut ArmrGlBuffers,
    op: u32,
    regs: *const u64,
    out: *mut u64,
    ctx: *mut c_void,
    driver: Driver,
    read: Read,
    write: Write,
    current: Current,
    retire: Retire,
) -> u32 {
    if table.is_null() || regs.is_null() || out.is_null() {
        return BAD_MEMORY;
    }
    let a = unsafe { &*(regs as *const [u64; 5]) };
    let host = Host {
        ctx,
        driver,
        read,
        write,
        current,
        retire,
    };
    unsafe {
        *out = 0;
    }
    match unsafe { &mut *table }.execute(op, a, &host) {
        Ok(result) => {
            unsafe {
                *out = result;
            }
            0
        }
        Err(e) => e,
    }
}
