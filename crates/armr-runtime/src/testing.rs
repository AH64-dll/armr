//! A guest process for tests: flat memory at a fake guest address, a bump
//! heap, and the host C library as the reference.
use crate::{Host, Registers, Runtime, IMPORTS};
use std::ffi::{c_char, c_int, c_void};
use std::sync::Mutex;

const BASE: u64 = 0x7100_0000_0000;
const DATA: usize = 32 * 1024;
const HEAP: usize = 64 * 1024;

struct State {
    memory: Vec<u8>,
    heap_top: usize,
    live: Vec<u64>,
    errno: i32,
    /// Bytes of mappings.
    mapped: u64,
}
type Context = Mutex<State>;

pub struct Guest {
    _threads: Box<crate::threads::Threads>,
    _tls: Box<crate::tls::Tls>,
    pub runtime: Runtime,
    _files: Box<crate::files::Files>,
    pub data: u64,
    /// Bytes from `data` to the end of the readable data area. The heap is
    /// elsewhere, so the address after it is unreadable.
    pub size: usize,
    context: *mut Context,
}

/// # Safety
/// `context` is the `Context` that `Guest::new` leaked.
unsafe fn state<'a>(context: *mut c_void) -> std::sync::MutexGuard<'a, State> {
    unsafe { (*context.cast::<Context>()).lock().unwrap() }
}
/// Offset into `memory`: data area, then the heap one page later.
fn offset(address: u64, size: usize) -> Option<usize> {
    let at = usize::try_from(address.checked_sub(BASE)?).ok()?;
    let end = at.checked_add(size)?;
    let heap = DATA + 4096;
    (end <= DATA || (at >= heap && end <= heap + HEAP)).then_some(at)
}
unsafe extern "C" fn read(c: *mut c_void, a: u64, out: *mut u8, n: usize) -> c_int {
    let Some(at) = offset(a, n) else { return 0 };
    // SAFETY: `out` holds `n` bytes.
    unsafe { std::ptr::copy_nonoverlapping(state(c).memory[at..].as_ptr(), out, n) };
    1
}
unsafe extern "C" fn write(c: *mut c_void, a: u64, from: *const u8, n: usize) -> c_int {
    let Some(at) = offset(a, n) else { return 0 };
    // SAFETY: `from` holds `n` bytes.
    unsafe { std::ptr::copy_nonoverlapping(from, state(c).memory[at..].as_mut_ptr(), n) };
    1
}
unsafe extern "C" fn writable(_: *mut c_void, a: u64, n: usize) -> c_int {
    offset(a, n).is_some().into()
}
unsafe extern "C" fn copy(c: *mut c_void, to: u64, from: u64, n: usize) -> c_int {
    let mut bytes = vec![0; n];
    // SAFETY: `bytes` holds `n` bytes.
    unsafe {
        read(c, from, bytes.as_mut_ptr(), n);
        write(c, to, bytes.as_ptr(), n)
    }
}
unsafe extern "C" fn fill(c: *mut c_void, to: u64, value: u8, n: usize) -> c_int {
    // SAFETY: the vector holds `n` bytes.
    unsafe { write(c, to, vec![value; n].as_ptr(), n) }
}
unsafe extern "C" fn allocate(c: *mut c_void, size: u64, _: c_int) -> u64 {
    // SAFETY: the context is live.
    let mut state = unsafe { state(c) };
    let at = state.heap_top;
    state.heap_top += (size as usize).next_multiple_of(16);
    if state.heap_top > DATA + 4096 + HEAP {
        return 0;
    }
    let address = BASE + at as u64;
    state.live.push(address);
    address
}
unsafe extern "C" fn release(c: *mut c_void, address: u64) -> c_int {
    // SAFETY: the context is live.
    let mut state = unsafe { state(c) };
    let before = state.live.len();
    state.live.retain(|&a| a != address);
    if state.live.is_empty() {
        state.heap_top = DATA + 4096;
    }
    c_int::from(state.live.len() < before)
}
unsafe extern "C" fn set_errno(c: *mut c_void, value: c_int) -> c_int {
    // SAFETY: the context is live.
    unsafe { state(c) }.errno = value;
    1
}
unsafe extern "C" fn thread_id(_: *mut c_void, id: *mut u32) -> c_int {
    // SAFETY: `id` is valid for one write.
    unsafe { *id = 1 };
    1
}
unsafe extern "C" fn describe(
    _: *mut c_void,
    _: u64,
    _: usize,
    text: unsafe extern "C" fn(*mut c_void, *const c_char, usize),
    context: *mut c_void,
) {
    // SAFETY: a static string.
    unsafe { text(context, c"range".as_ptr(), 5) };
}

/// Mappings are heap blocks here, and every page is readable and writable.
unsafe extern "C" fn map_reserve(c: *mut c_void, size: u64, _: u64, _: u64) -> u64 {
    // SAFETY: the context is live.
    unsafe {
        let mut heap = state(c);
        heap.heap_top = heap.heap_top.next_multiple_of(4096);
        drop(heap);
        let address = allocate(c, size, 1);
        if address != 0 {
            state(c).live.pop();
            state(c).mapped += size;
            fill(c, address, 0, size as usize);
        }
        address
    }
}
unsafe extern "C" fn map_release(c: *mut c_void, _: u64, size: u64) -> c_int {
    // SAFETY: the context is live.
    let mut state = unsafe { state(c) };
    let left = state.mapped.checked_sub(size);
    state.mapped = left.unwrap_or(0);
    left.is_some().into()
}
unsafe extern "C" fn map_protect(_: *mut c_void, a: u64, n: u64, _: u64) -> c_int {
    offset(a, n as usize).is_some().into()
}
unsafe extern "C" fn map_discard(c: *mut c_void, a: u64, n: u64) -> c_int {
    // SAFETY: the context is live.
    unsafe { fill(c, a, 0, n as usize) }
}
extern "C" fn map_private_file(_: *mut c_void, _: u64, _: u64, _: u64, _: c_int) -> c_int {
    0
}
extern "C" fn stack_top() -> u64 {
    0
}
extern "C" fn valid_manager(_: *mut c_void, env: u64, object: u64) -> c_int {
    i32::from(env == 1 && object == 2)
}

unsafe extern "C" fn jni_notes(
    _: *mut c_void,
    _: usize,
    _: unsafe extern "C" fn(*mut c_void, *const c_char, usize),
    _: *mut c_void,
) {
}

impl Guest {
    pub fn new() -> Self {
        Self::with_transfer_limit(16 << 20)
    }
    pub fn with_transfer_limit(limit: u64) -> Self {
        let context = Box::into_raw(Box::new(Mutex::new(State {
            memory: vec![0; DATA + 4096 + HEAP],
            heap_top: DATA + 4096,
            live: Vec::new(),
            errno: 0,
            mapped: 0,
        })));
        let mut files = Box::new(crate::files::Files::new(limit, 32767));
        let tmp = std::env::temp_dir();
        files.mount(tmp.to_str().unwrap(), &tmp, true);
        files.configure("");
        let threads = Box::<crate::threads::Threads>::default();
        let tls = Box::new(crate::tls::Tls::new(128, false));
        let runtime = Runtime::new(Host {
            heap: std::ptr::null(),
            annotate,
            threads: &*threads,
            time: std::ptr::null(),
            tls: &*tls,
            context: context.cast(),
            system,
            request_exit,
            sync_domain,
            read,
            write,
            writable,
            copy,
            fill,
            allocate,
            release,
            set_errno,
            thread_id,
            describe,
            map_reserve,
            map_release,
            map_protect,
            map_discard,
            files: &*files,
            stack_top,
            stack_base: stack_top,
            workers: mock_workers,
            map_private_file,
            jni_notes,
            valid_asset_manager: valid_manager,
        });
        Self {
            runtime,
            _files: files,
            _threads: threads,
            _tls: tls,
            data: BASE,
            size: DATA,
            context,
        }
    }
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        // SAFETY: freed only in drop.
        unsafe { state(self.context.cast()) }
    }
    pub fn write(&self, address: u64, bytes: &[u8]) {
        assert!(self.runtime.host.write(address, bytes));
    }
    pub fn bytes(&self, address: u64, count: u64) -> Vec<u8> {
        self.runtime.host.bytes(address, count).unwrap()
    }
    pub fn errno(&self) -> i32 {
        self.state().errno
    }
    pub fn mapped(&self) -> u64 {
        self.state().mapped
    }
    pub fn live_allocations(&self) -> usize {
        self.state().live.len()
    }
    /// Runs one import through the C boundary.
    pub fn run(&self, name: &str, registers: &mut Registers) -> Result<(), String> {
        let index = IMPORTS.iter().position(|i| i.name == name).expect(name);
        let mut error = [0u8; 256];
        // SAFETY: all pointers are to live locals of the right size.
        let done = unsafe {
            crate::abi::armr_rt_call(
                &self.runtime,
                index,
                registers,
                std::ptr::null_mut(),
                error.as_mut_ptr().cast(),
                error.len(),
            )
        };
        if done == 1 {
            return Ok(());
        }
        let end = error.iter().position(|&b| b == 0).unwrap();
        Err(String::from_utf8_lossy(&error[..end]).into_owned())
    }
    fn with(&self, name: &str, arguments: &[u64]) -> Result<Registers, String> {
        let mut registers = Registers::default();
        registers.x[..arguments.len()].copy_from_slice(arguments);
        self.run(name, &mut registers)?;
        Ok(registers)
    }
    pub fn try_call(&self, name: &str, arguments: &[u64]) -> Result<u64, String> {
        self.with(name, arguments).map(|r| r.x[0])
    }
    pub fn call(&self, name: &str, arguments: &[u64]) -> u64 {
        self.try_call(name, arguments).unwrap()
    }
    pub fn call_d(&self, name: &str, arguments: &[u64]) -> f64 {
        f64::from_bits(self.with(name, arguments).unwrap().v[0][0])
    }
}
impl Drop for Guest {
    fn drop(&mut self) {
        // SAFETY: from Box::into_raw in `new`.
        drop(unsafe { Box::from_raw(self.context) });
    }
}

/// xorshift64*.
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    pub fn below(&mut self, limit: u64) -> u64 {
        (self.next() >> 16) % limit
    }
    /// Small and huge integers alike.
    pub fn integer(&mut self) -> u64 {
        let shift = self.below(64);
        self.next() >> shift
    }
    /// Any double: round, everyday, extreme, and not finite.
    pub fn float(&mut self) -> f64 {
        match self.below(5) {
            0 => f64::from_bits(self.next()),
            1 => (self.below(4000) as f64 - 2000.0) / 8.0,
            2 => self.below(100_000) as f64 / 100_000.0,
            3 => [
                0.0,
                -0.0,
                f64::INFINITY,
                f64::NAN,
                5e-324,
                f64::MAX,
                0.5,
                9.5,
            ][self.below(8) as usize],
            _ => (self.next() as i32) as f64 * 1e-4,
        }
    }
}

/// The host C library.
pub mod oracle {
    pub fn parse_calendar(text: &str, fmt: &str) -> (i32, i32) {
        let text = std::ffi::CString::new(text).unwrap();
        let fmt = std::ffi::CString::new(fmt).unwrap();
        // SAFETY: valid C strings and initialized host tm output.
        unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            assert!(!libc::strptime(text.as_ptr(), fmt.as_ptr(), &mut tm).is_null());
            (tm.tm_year, tm.tm_hour)
        }
    }
    use std::ffi::{c_char, c_int, CString};
    extern "C" {
        fn snprintf(to: *mut c_char, size: usize, format: *const c_char, ...) -> c_int;
        #[link_name = "strtod"]
        fn c_strtod(text: *const c_char, end: *mut *mut c_char) -> f64;
        #[link_name = "strtof"]
        fn c_strtof(text: *const c_char, end: *mut *mut c_char) -> f32;
        fn strtoll(text: *const c_char, end: *mut *mut c_char, base: c_int) -> i64;
        fn strtoull(text: *const c_char, end: *mut *mut c_char, base: c_int) -> u64;
    }
    fn text(buffer: &[u8], length: c_int) -> String {
        String::from_utf8_lossy(&buffer[..length as usize]).into_owned()
    }
    pub fn integer(format: &str, value: u64) -> String {
        let (format, mut buffer) = (CString::new(format).unwrap(), vec![0u8; 4096]);
        // SAFETY: the format takes one 64-bit integer.
        let n = unsafe { snprintf(buffer.as_mut_ptr().cast(), 4096, format.as_ptr(), value) };
        text(&buffer, n)
    }
    pub fn double(format: &str, value: f64) -> String {
        let (format, mut buffer) = (CString::new(format).unwrap(), vec![0u8; 4096]);
        // SAFETY: the format takes one double.
        let n = unsafe { snprintf(buffer.as_mut_ptr().cast(), 4096, format.as_ptr(), value) };
        text(&buffer, n)
    }
    pub fn strtod(value: &str, single: bool) -> (f64, usize) {
        let value = CString::new(value).unwrap();
        let mut end = std::ptr::null_mut();
        // SAFETY: a terminated string and a valid end pointer.
        let result = unsafe {
            if single {
                f64::from(c_strtof(value.as_ptr(), &mut end))
            } else {
                c_strtod(value.as_ptr(), &mut end)
            }
        };
        (result, end as usize - value.as_ptr() as usize)
    }
    pub fn strtol(value: &str, base: u32, unsigned: bool) -> (u64, usize) {
        let value = CString::new(value).unwrap();
        let mut end = std::ptr::null_mut();
        // SAFETY: a terminated string and a valid end pointer.
        let result = unsafe {
            if unsigned {
                strtoull(value.as_ptr(), &mut end, base as c_int)
            } else {
                strtoll(value.as_ptr(), &mut end, base as c_int) as u64
            }
        };
        (result, end as usize - value.as_ptr() as usize)
    }
}
extern "C" fn system(_: u32) -> u64 {
    1
}
extern "C" fn request_exit(_: *mut c_void, _: i32) -> i32 {
    0
}
extern "C" fn sync_domain(_: *mut c_void) -> *const crate::sync::Domain {
    std::ptr::null()
}
extern "C" fn annotate(_: *mut c_void, _: u64, _: u64, _: u64, _: u64) {}

#[test]
fn guest_allocator_matches_posix_alignment_and_preserves_errno() {
    let heap = crate::heap::Heap::new(0x40000000, 65536, [0; 3]).unwrap();
    let mut guest = Guest::new();
    guest.runtime.host.heap = &heap;
    guest.runtime.host.set_errno(33);
    for alignment in [1, 4, 8, 16, 24, 32, 4096] {
        let mut native = std::ptr::null_mut();
        // SAFETY: native output slot lives through the call. Only a successful
        // allocation is freed, using the same C library that created it.
        let expected = unsafe { libc::posix_memalign(&mut native, alignment, 77) };
        if expected == 0 {
            unsafe { libc::free(native) };
        }
        guest.write(guest.data, &[0xab; 8]);
        let result = guest.call("posix_memalign", &[guest.data, alignment as u64, 77]);
        assert_eq!(result, expected as u64);
        assert_eq!(guest.errno(), 33);
        let output = guest.runtime.host.read_u64(guest.data).unwrap();
        if result == 0 {
            assert_ne!(output, 0);
            assert_eq!(output % alignment as u64, 0);
            guest.call("free", &[output]);
        } else {
            assert_eq!(output, 0xabababababababab);
        }
    }
    assert_eq!(guest.call("calloc", &[u64::MAX, 2]), 0);
    assert_eq!(guest.errno(), 12);
    assert_eq!(heap.read().count(), 0);
}
extern "C" fn mock_workers(
    _: *mut c_void,
) -> *const std::sync::Arc<crate::lifecycle::workers::Workers> {
    std::ptr::null()
}
