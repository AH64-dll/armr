//! Core compressed texture transfer ABI. Explicit block geometry prevents
//! untrusted imageSize from substituting for the actual client-memory extent.
//! PBO offsets never touch the guest address space.
use std::ffi::c_void;
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;
const OUT_OF_MEMORY: u32 = 0x0505;
const BAD_MEMORY: u32 = u32::MAX;
const MAX_BYTES: u64 = 64 << 20;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CompressedCall {
    target: u32,
    level: i32,
    format: u32,
    width: i32,
    height: i32,
    depth: i32,
    x: i32,
    y: i32,
    z: i32,
    border: i32,
    image_size: i32,
}
type Read = unsafe extern "C" fn(*mut c_void, u64, *mut c_void, usize) -> i32;
type Driver =
    unsafe extern "C" fn(*mut c_void, u32, *const CompressedCall, *const u8, u64, u32) -> u32;
const NAMES: [&[u8]; 4] = [
    b"glCompressedTexImage2D\0",
    b"glCompressedTexSubImage2D\0",
    b"glCompressedTexImage3D\0",
    b"glCompressedTexSubImage3D\0",
];
#[no_mangle]
pub extern "C" fn armr_compressed_name_v1(op: u32) -> *const std::ffi::c_char {
    NAMES
        .get(op as usize)
        .map_or(std::ptr::null(), |s| s.as_ptr().cast())
}
// width,height,depth,bytes per block, minimum block columns/rows.
// Fixed-size block formats only. Actual driver determines extension support,
// legal target, block alignment, edge rules and texture completeness.
fn geometry(format: u32) -> Option<(u64, u64, u64, u64, u64, u64)> {
    let regular = |bytes| (4, 4, 1, bytes, 1, 1);
    Some(match format {
        // ETC1, ETC2/EAC and common fixed-size S3TC/RGTC/BPTC/ATC.
        0x8d64
        | 0x9270
        | 0x9271
        | 0x9274..=0x9277
        | 0x83f0
        | 0x83f1
        | 0x8c4c
        | 0x8c4d
        | 0x8dbb
        | 0x8dbc
        | 0x8c92 => regular(8),
        0x9272
        | 0x9273
        | 0x9278
        | 0x9279
        | 0x83f2
        | 0x83f3
        | 0x8c4e
        | 0x8c4f
        | 0x8dbd
        | 0x8dbe
        | 0x8e8c..=0x8e8f
        | 0x8c93
        | 0x87ee => regular(16),
        // PVRTC1 minimum footprint is 2 x 2 blocks; the native driver
        // still enforces dimensions and full-level-only subimage rules.
        0x8c00 | 0x8c02 | 0x8a55 | 0x8a57 => (4, 4, 1, 8, 2, 2),
        0x8c01 | 0x8c03 | 0x8a54 | 0x8a56 => (8, 4, 1, 8, 2, 2),
        // 2D ASTC LDR/sRGB, including array layers.
        0x93b0..=0x93bd | 0x93d0..=0x93dd => {
            const SHAPES: [(u64, u64); 14] = [
                (4, 4),
                (5, 4),
                (5, 5),
                (6, 5),
                (6, 6),
                (8, 5),
                (8, 6),
                (8, 8),
                (10, 5),
                (10, 6),
                (10, 8),
                (10, 10),
                (12, 10),
                (12, 12),
            ];
            let (w, h) = SHAPES[(format & 0xf) as usize];
            (w, h, 1, 16, 1, 1)
        }
        // OES volumetric ASTC block layouts are distinct from 2D layers.
        0x93c0..=0x93c9 | 0x93e0..=0x93e9 => {
            const SHAPES: [(u64, u64, u64); 10] = [
                (3, 3, 3),
                (4, 3, 3),
                (4, 4, 3),
                (4, 4, 4),
                (5, 4, 4),
                (5, 5, 4),
                (5, 5, 5),
                (6, 5, 5),
                (6, 6, 5),
                (6, 6, 6),
            ];
            let (w, h, d) = SHAPES[(format & 0xf) as usize];
            (w, h, d, 16, 1, 1)
        }
        _ => return None,
    })
}
fn decode(op: u32, a: &[u64; 11]) -> Option<(CompressedCall, u64)> {
    let i = |n: usize| a[n] as u32 as i32;
    let u = |n: usize| a[n] as u32;
    let mut c = CompressedCall {
        target: u(0),
        level: i(1),
        format: 0,
        width: 0,
        height: 0,
        depth: 1,
        x: 0,
        y: 0,
        z: 0,
        border: 0,
        image_size: 0,
    };
    let data = match op {
        0 => {
            c.format = u(2);
            c.width = i(3);
            c.height = i(4);
            c.border = i(5);
            c.image_size = i(6);
            a[7]
        }
        1 => {
            c.x = i(2);
            c.y = i(3);
            c.width = i(4);
            c.height = i(5);
            c.format = u(6);
            c.image_size = i(7);
            a[8]
        }
        2 => {
            c.format = u(2);
            c.width = i(3);
            c.height = i(4);
            c.depth = i(5);
            c.border = i(6);
            c.image_size = i(7);
            a[8]
        }
        3 => {
            c.x = i(2);
            c.y = i(3);
            c.z = i(4);
            c.width = i(5);
            c.height = i(6);
            c.depth = i(7);
            c.format = u(8);
            c.image_size = i(9);
            a[10]
        }
        _ => return None,
    };
    Some((c, data))
}
fn extent(c: &CompressedCall, op: u32) -> Result<u64, u32> {
    let volume = op >= 2;
    if (volume && !matches!(c.target, 0x806f | 0x8c1a | 0x9009))
        || (!volume && !matches!(c.target, 0x0de1 | 0x8515..=0x851a))
    {
        return Err(INVALID_ENUM);
    }
    if [
        c.width,
        c.height,
        c.depth,
        c.x,
        c.y,
        c.z,
        c.level,
        c.image_size,
    ]
    .iter()
    .any(|v| *v < 0)
        || c.border != 0
    {
        return Err(INVALID_VALUE);
    }
    let (w, h, d, n, mw, mh) = geometry(c.format).ok_or(INVALID_ENUM)?;
    if d > 1 && c.target != 0x806f {
        return Err(INVALID_OPERATION);
    }
    let bytes = if c.width == 0 || c.height == 0 || c.depth == 0 {
        0
    } else {
        (c.width as u64)
            .div_ceil(w)
            .max(mw)
            .checked_mul((c.height as u64).div_ceil(h).max(mh))
            .and_then(|v| v.checked_mul((c.depth as u64).div_ceil(d)))
            .and_then(|v| v.checked_mul(n))
            .ok_or(INVALID_VALUE)?
    };
    if bytes > MAX_BYTES || bytes != c.image_size as u64 {
        return Err(INVALID_VALUE);
    }
    Ok(bytes)
}
/// # Safety
/// regs points to eleven readable u64 slots (unused slots zero).
/// The current context's real unpack-buffer state and capacity are provided
/// under its owner lock. Callbacks are synchronous, do not retain scratch,
/// and the read callback can write only its supplied capacity.
#[no_mangle]
pub unsafe extern "C" fn armr_compressed_upload_v1(
    op: u32,
    regs: *const [u64; 11],
    pbo: u32,
    capacity: u64,
    ctx: *mut c_void,
    driver: Driver,
    read: Read,
) -> u32 {
    if ctx.is_null() || regs.is_null() {
        return BAD_MEMORY;
    }
    if pbo > 1 {
        return INVALID_VALUE;
    }
    let Some((call, guest)) = decode(op, unsafe { &*regs }) else {
        return INVALID_ENUM;
    };
    let bytes = match extent(&call, op) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if pbo != 0 {
        if guest > isize::MAX as u64 || guest.checked_add(bytes).is_none_or(|end| end > capacity) {
            return INVALID_OPERATION;
        }
        return unsafe { driver(ctx, op, &call, std::ptr::null(), guest, 1) };
    }
    // Null definition data allocates unspecified contents where the
    // driver permits. Empty transfers never dereference the pointer.
    if bytes == 0 || (op % 2 == 0 && guest == 0) {
        return unsafe { driver(ctx, op, &call, std::ptr::null(), 0, 0) };
    }
    if guest == 0 || guest.checked_add(bytes - 1).is_none() {
        return BAD_MEMORY;
    }
    let mut small = [0u64; 32];
    let mut big = Vec::<u64>::new();
    let words = (bytes as usize).div_ceil(8);
    let ptr = if words <= small.len() {
        small.as_mut_ptr()
    } else {
        if big.try_reserve_exact(words).is_err() {
            return OUT_OF_MEMORY;
        }
        big.resize(words, 0);
        big.as_mut_ptr()
    };
    if unsafe { read(ctx, guest, ptr.cast(), bytes as usize) } == 0 {
        return BAD_MEMORY;
    }
    unsafe { driver(ctx, op, &call, ptr.cast(), 0, 0) }
}
