//! Narrow adapter to the host's already-linked libvorbisfile decoder.
//! Rust retains the guest mount capability, exact byte extent and cursor;
//! the native codec receives no host path or guest pointer.
use super::{lock, read_at, Info, Record};
use std::{
    ffi::c_void,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{Arc, Mutex},
};

const MAX_COMPRESSED: u64 = 64 * 1024 * 1024;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct InputApi {
    ctx: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, *mut u8, usize) -> usize,
    seek: unsafe extern "C" fn(*mut c_void, i64, i32) -> i32,
    tell: unsafe extern "C" fn(*mut c_void) -> i64,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DecoderApi {
    open: unsafe extern "C" fn(*const InputApi, *mut Info) -> *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u64, *mut u8, usize) -> i32,
    close: unsafe extern "C" fn(*mut c_void),
}
struct Input {
    record: Record,
    base: u64,
    length: u64,
    at: u64,
}
unsafe extern "C" fn input_read(ctx: *mut c_void, dst: *mut u8, n: usize) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(input) = (unsafe { ctx.cast::<Input>().as_mut() }) else {
            return 0;
        };
        if dst.is_null() || n == 0 || n > MAX_COMPRESSED as usize {
            return 0;
        }
        let n = n.min(input.length.saturating_sub(input.at) as usize);
        if n == 0 {
            return 0;
        }
        let Some(at) = input.base.checked_add(input.at) else {
            return 0;
        };
        let record = lock(&input.record);
        let Ok(file) = record.disk() else {
            return 0;
        };
        if read_at(file, at, unsafe { std::slice::from_raw_parts_mut(dst, n) }).is_none() {
            return 0;
        }
        input.at += n as u64;
        n
    }))
    .unwrap_or(0)
}
unsafe extern "C" fn input_seek(ctx: *mut c_void, delta: i64, origin: i32) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(input) = (unsafe { ctx.cast::<Input>().as_mut() }) else {
            return -1;
        };
        let base = match origin {
            0 => 0,
            1 => input.at,
            2 => input.length,
            _ => return -1,
        };
        let Some(next) = base
            .checked_add_signed(delta)
            .filter(|&n| n <= input.length)
        else {
            return -1;
        };
        input.at = next;
        0
    }))
    .unwrap_or(-1)
}
unsafe extern "C" fn input_tell(ctx: *mut c_void) -> i64 {
    unsafe { ctx.cast::<Input>().as_ref() }.map_or(-1, |input| input.at as i64)
}
pub struct Decoder {
    native: *mut c_void,
    api: DecoderApi,
    _input: Box<Input>,
}
// SAFETY: Rust owns the decoder and Input, and every native read/seek/callback
// is serialized by the surrounding Mutex; it may move to a feeder thread.
// The static host codec's functions never outlive the host process.
unsafe impl Send for Decoder {}
impl Decoder {
    pub fn open(
        record: Record,
        base: u64,
        length: u64,
        api: DecoderApi,
    ) -> Option<(Arc<Mutex<Self>>, Info)> {
        if !(4..=MAX_COMPRESSED).contains(&length) {
            return None;
        }
        {
            let open = lock(&record);
            let mut magic = [0; 4];
            read_at(open.disk().ok()?, base, &mut magic)?;
            if &magic != b"OggS" {
                return None;
            }
        }
        let mut input = Box::new(Input {
            record,
            base,
            length,
            at: 0,
        });
        let callbacks = InputApi {
            ctx: (&mut *input as *mut Input).cast(),
            read: input_read,
            seek: input_seek,
            tell: input_tell,
        };
        let mut info = Info::default();
        let native = unsafe { (api.open)(&callbacks, &mut info) };
        if native.is_null() {
            return None;
        }
        let decoder = Self {
            native,
            api,
            _input: input,
        };
        if !(1..=2).contains(&info.channels)
            || !(8_000..=192_000).contains(&info.sample_rate)
            || info.bits != 16 || info.is_float != 0 || info.frames == 0
            // Bound the duration exposed to the millisecond-based API.
            || info.frames > u64::from(info.sample_rate) * 60 * 60 * 24
        {
            return None;
        }
        Some((Arc::new(Mutex::new(decoder)), info))
    }

    pub fn read(&mut self, frame: u64, out: &mut [u8]) -> Option<()> {
        (unsafe { (self.api.read)(self.native, frame, out.as_mut_ptr(), out.len()) } == 1)
            .then_some(())
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { (self.api.close)(self.native) };
    }
}
