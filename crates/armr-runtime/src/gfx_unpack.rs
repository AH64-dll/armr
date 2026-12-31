//! GLES3 client-memory unpack rules for 3D/array textures. Driver-specific
//! validity of an internal format, target or texel type remains with GLES.
//! Computes the minimal contiguous span; row/image padding is *between*
//! rows/images only. No host GL, guest pointer or OS-specific state here.
const MAX_TRANSFER: u64 = 64 << 20;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Unpack3d {
    width: i32,
    height: i32,
    depth: i32,
    format: u32,
    ty: u32,
    alignment: i32,
    row_length: i32,
    image_height: i32,
    skip_pixels: i32,
    skip_rows: i32,
    skip_images: i32,
}

fn pixel_bytes(format: u32, ty: u32) -> Option<u64> {
    const RGB: u32 = 0x1907;
    const RGBA: u32 = 0x1908;
    const DEPTH_STENCIL: u32 = 0x84f9;
    // A packed type is one word per pixel, not one word per component.
    match (format, ty) {
        (RGB, 0x8363) | (RGBA, 0x8033 | 0x8034) | (0x80e1, 0x8365 | 0x8366) => return Some(2),
        (RGB, 0x8c3b | 0x8c3e) | (RGBA | 0x8d99, 0x8368) | (DEPTH_STENCIL, 0x84fa) => {
            return Some(4)
        }
        (DEPTH_STENCIL, 0x8dad) => return Some(8),
        _ => {}
    }
    let components = match format {
        0x1902 | 0x1903 | 0x1906 | 0x1909 | 0x8d94 => 1, // depth/red/alpha/luminance/red integer
        0x190a | 0x8227 | 0x8228 => 2,                   // luminance-alpha/rg/rg integer
        RGB | 0x8d98 => 3,
        RGBA | 0x80e1 | 0x8d99 => 4, // rgba/bgra/rgba integer
        _ => return None,
    };
    let bytes = match ty {
        0x1400 | 0x1401 => 1,                   // byte, unsigned byte
        0x1402 | 0x1403 | 0x140b | 0x8d61 => 2, // shorts, half floats
        0x1404..=0x1406 => 4,                   // int, unsigned int, float
        _ => return None,
    };
    Some(components * bytes)
}

fn span(p: Unpack3d) -> Option<u64> {
    span_with_bpp(p, pixel_bytes(p.format, p.ty)?)
}

// Core GLES also permits driver-chosen read format/type pairs. A packed
// element still has a fixed size when the color pairing differs; leave
// acceptance and the exact GL_INVALID_OPERATION/ENUM to the driver.
fn read_pixel_bytes(format: u32, ty: u32) -> Option<u64> {
    pixel_bytes(format, ty).or_else(|| {
        if pixel_bytes(format, 0x1401).is_none() && format != 0x84f9 {
            return None;
        }
        match ty {
            0x8033 | 0x8034 | 0x8363 | 0x8365 | 0x8366 => Some(2),
            0x8368 | 0x8c3b | 0x8c3e | 0x84fa => Some(4),
            0x8dad => Some(8),
            _ => None,
        }
    })
}

fn span_with_bpp(p: Unpack3d, bpp: u64) -> Option<u64> {
    let dim = |n| u64::try_from(n).ok();
    let w = dim(p.width)?;
    let h = dim(p.height)?;
    let d = dim(p.depth)?;
    let a = dim(p.alignment)?;
    if !matches!(a, 1 | 2 | 4 | 8) {
        return None;
    }
    let row_width = match dim(p.row_length)? {
        0 => w,
        n => n,
    };
    let image_rows = match dim(p.image_height)? {
        0 => h,
        n => n,
    };
    let sx = dim(p.skip_pixels)?;
    let sy = dim(p.skip_rows)?;
    let sz = dim(p.skip_images)?;
    if w == 0 || h == 0 || d == 0 {
        return Some(0);
    }
    let row = row_width.checked_mul(bpp)?.checked_add(a - 1)? & !(a - 1);
    // Algebraically (skip_images + d - 1) * (row * image_rows), but
    // multiply the layer count first to avoid an irrelevant stride overflow
    // for a one-layer transfer.
    let last_row = sz
        .checked_add(d - 1)?
        .checked_mul(image_rows)?
        .checked_add(sy)?
        .checked_add(h - 1)?;
    let end = last_row
        .checked_mul(row)?
        .checked_add(sx.checked_add(w)?.checked_mul(bpp)?)?;
    (end <= MAX_TRANSFER).then_some(end)
}

#[no_mangle]
pub extern "C" fn armr_gles_unpack3d_bytes_v1(p: Unpack3d) -> u64 {
    span(p).unwrap_or(u64::MAX)
}

const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const OUT_OF_MEMORY: u32 = 0x0505;
const BAD_GUEST_MEMORY: u32 = u32::MAX;

type ReadFn = unsafe extern "C" fn(*mut std::ffi::c_void, *mut u8, u64, u32) -> u32;
type WriteFn = unsafe extern "C" fn(*mut std::ffi::c_void, u64, *const u8, usize) -> i32;

/// Only alignment pnames are common to every ES2/ES3 context. Leave the
/// availability and value ranges of extension states to the current driver.
#[no_mangle]
pub extern "C" fn armr_gles_store_value_error_v1(pname: u32, value: i32) -> u32 {
    if matches!(pname, 0x0d05 | 0x0cf5) && !matches!(value, 1 | 2 | 4 | 8) {
        INVALID_VALUE
    } else {
        0
    }
}

/// Drive a bounded glReadPixels operation. Its packing rules are shared with
/// 3D unpack sizing: https://registry.khronos.org/OpenGL-Refpages/es3.0/html/glPixelStorei.xhtml
/// Guest prefix, padding and trailing bytes are not writable pixels.
///
/// # Safety
/// Callbacks and context must stay valid and synchronous until return.
/// `read` must use the supplied pointer only as a host destination for the
/// specified format/shape and pack state, not cache it. For PBO mode its
/// pointer is null and the separate offset is used. `write` must only inspect
/// or copy the provided bounded span and must not retain a pointer.
#[no_mangle]
pub unsafe extern "C" fn armr_gles_read_pixels_v1(
    p: Unpack3d,
    guest: u64,
    pbo: u32,
    ctx: *mut std::ffi::c_void,
    read: Option<ReadFn>,
    write: Option<WriteFn>,
) -> u32 {
    let (Some(read), Some(write)) = (read, write) else {
        return BAD_GUEST_MEMORY;
    };
    if ctx.is_null() || pbo > 1 || p.depth != 1 || p.image_height != 0 || p.skip_images != 0 {
        return INVALID_VALUE;
    }
    if p.width < 0 || p.height < 0 {
        return INVALID_VALUE;
    }
    if pbo != 0 {
        // The driver knows its accepted pixel formats, bound buffer size
        // and mapping state. A PBO never allocates staging memory.
        if guest > isize::MAX as u64 || p.width as u64 * p.height as u64 > MAX_TRANSFER / 4 {
            return INVALID_VALUE;
        }
        return unsafe { read(ctx, std::ptr::null_mut(), guest, 1) };
    }
    let Some(bpp) = read_pixel_bytes(p.format, p.ty) else {
        return INVALID_ENUM;
    };
    let Some(bytes) = span_with_bpp(p, bpp) else {
        return INVALID_VALUE;
    };
    if bytes == 0 {
        return unsafe { read(ctx, std::ptr::null_mut(), 0, 0) };
    }

    let bytes = bytes as usize; // span <= 64 MiB
    let row_bytes = p.width as u64 * bpp;
    let a = p.alignment as u64;
    let row_width = if p.row_length == 0 {
        p.width
    } else {
        p.row_length
    } as u64;
    let stride = (row_width * bpp + a - 1) & !(a - 1);
    // span(p) checked every product/sum up through the last byte in u64.
    let first = p.skip_rows as u64 * stride + p.skip_pixels as u64 * bpp;
    if guest != 0 && guest.checked_add((bytes - 1) as u64).is_none() {
        return BAD_GUEST_MEMORY;
    }
    // Contiguous or overlapping rows form one writable run, a common case.
    let scatter = |src: Option<&[u8]>| {
        if guest == 0 {
            return true;
        } // compatibility: accept a discarded read
        let run = |offset: u64, len: usize| {
            let data = src.map_or(std::ptr::null(), |v| v[offset as usize..].as_ptr());
            unsafe { write(ctx, guest + offset, data, len) != 0 }
        };
        if stride <= row_bytes || p.height == 1 {
            run(first, bytes - first as usize)
        } else {
            (0..p.height as u64).all(|y| run(first + stride * y, row_bytes as usize))
        }
    };
    if !scatter(None) {
        return BAD_GUEST_MEMORY;
    }
    let mut buffer = Vec::new();
    if buffer.try_reserve_exact(bytes).is_err() {
        return OUT_OF_MEMORY;
    }
    buffer.resize(bytes, 0);
    let error = unsafe { read(ctx, buffer.as_mut_ptr(), 0, 0) };
    if error != 0 {
        return error;
    } // failed reads leave guest bytes intact
    if !scatter(Some(&buffer)) {
        return BAD_GUEST_MEMORY;
    }
    0
}

type UploadFn = unsafe extern "C" fn(*mut std::ffi::c_void, *const u8, usize, u64, u32) -> u32;
type GuestReadFn =
    unsafe extern "C" fn(*mut std::ffi::c_void, u64, *mut std::ffi::c_void, usize) -> i32;

/// Stage both ordinary 2D and 3D uploads. For a 2D upload the caller
/// supplies depth=1 and ignores volume-only pixel store settings.
/// Bound PBO mode never treats the integer offset as a guest address.
/// # Safety
/// Valid synchronous callbacks and context. The read callback writes no
/// more than its byte capacity, driver retains no temporary storage.
#[no_mangle]
pub unsafe extern "C" fn armr_gles_upload_pixels_v1(
    p: Unpack3d,
    guest: u64,
    pbo: u32,
    nullable: u32,
    ctx: *mut std::ffi::c_void,
    driver: Option<UploadFn>,
    read: Option<GuestReadFn>,
) -> u32 {
    let (Some(driver), Some(read)) = (driver, read) else {
        return BAD_GUEST_MEMORY;
    };
    if ctx.is_null() || pbo > 1 || nullable > 1 || p.width < 0 || p.height < 0 || p.depth < 0 {
        return INVALID_VALUE;
    }
    if pbo != 0 {
        if guest > isize::MAX as u64 {
            return INVALID_VALUE;
        }
        return unsafe { driver(ctx, std::ptr::null(), 0, guest, 1) };
    }
    if guest == 0 && nullable != 0 {
        return unsafe { driver(ctx, std::ptr::null(), 0, 0, 0) };
    }
    let Some(bpp) = pixel_bytes(p.format, p.ty) else {
        return INVALID_ENUM;
    };
    let Some(n) = span_with_bpp(p, bpp) else {
        return INVALID_VALUE;
    };
    if n == 0 {
        return unsafe { driver(ctx, std::ptr::null(), 0, 0, 0) };
    }
    if guest == 0 || guest.checked_add(n - 1).is_none() {
        return BAD_GUEST_MEMORY;
    }
    // All client-memory element types are at most 8-byte aligned.
    let mut local = [0u64; 32];
    let mut heap = Vec::<u64>::new();
    let words = (n as usize).div_ceil(8);
    let data = if words <= 32 {
        local.as_mut_ptr()
    } else {
        if heap.try_reserve_exact(words).is_err() {
            return OUT_OF_MEMORY;
        }
        heap.resize(words, 0);
        heap.as_mut_ptr()
    };
    if unsafe { read(ctx, guest, data.cast(), n as usize) } == 0 {
        return BAD_GUEST_MEMORY;
    }
    unsafe { driver(ctx, data.cast(), n as usize, 0, 0) }
}

/// GLES1 numeric aliases are translated to the actual GLES color enum.
#[no_mangle]
pub extern "C" fn armr_gles_internal_format_v1(format: i32) -> i32 {
    match format {
        1 => 0x1909,
        2 => 0x190a,
        3 => 0x1907,
        4 => 0x1908,
        _ => format,
    }
}

/// Preserve the existing implicit texture-level compatibility behavior
/// using the appropriate sized format where one is known. Otherwise let
/// the driver's actual format/type contract decide.
#[no_mangle]
pub extern "C" fn armr_gles_implicit_format_v1(format: u32, ty: u32) -> i32 {
    let color = match format {
        0x1903 => 0,
        0x8227 => 1,
        0x1907 => 2,
        0x1908 | 0x80e1 => 3,
        _ => return format as i32,
    };
    let formats = match ty {
        0x1401 => [0x8229, 0x822b, 0x8051, 0x8058],
        0x1403 => [0x822a, 0x822c, 0x804b, 0x805b],
        0x140b => [0x822d, 0x822f, 0x881b, 0x881a],
        0x1406 => [0x822e, 0x8230, 0x8815, 0x8814],
        _ => return format as i32,
    };
    formats[color]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rgb() -> Unpack3d {
        Unpack3d {
            width: 1,
            height: 2,
            depth: 2,
            format: 0x1907,
            ty: 0x1401,
            alignment: 4,
            row_length: 0,
            image_height: 0,
            skip_pixels: 0,
            skip_rows: 0,
            skip_images: 0,
        }
    }
    #[test]
    fn layers_keep_between_image_padding_not_trailing_padding() {
        assert_eq!(span(rgb()), Some(15)); // offsets 0, 4, 8, 12 (+3)
        assert_eq!(
            span(Unpack3d {
                alignment: 1,
                ..rgb()
            }),
            Some(12)
        );
    }
    #[test]
    fn row_image_and_skips() {
        assert_eq!(
            span(Unpack3d {
                row_length: 3,
                image_height: 4,
                skip_pixels: 1,
                skip_rows: 1,
                skip_images: 1,
                ..rgb()
            }),
            Some(126)
        ); // 10*12+6
    }
    #[test]
    fn readback_writes_only_texels_and_no_partial_output_on_host_or_memory_failure() {
        struct Rig {
            mem: [u8; 64],
            calls: u32,
            writes: u32,
            error: u32,
            deny: u64,
        }
        unsafe extern "C" fn read(ctx: *mut std::ffi::c_void, buf: *mut u8, _: u64, _: u32) -> u32 {
            let rig = unsafe { &mut *ctx.cast::<Rig>() };
            rig.calls += 1;
            // 1x2 RGBA8, row_length=3, alignment=8, skip 1 row and pixel.
            // The driver writes at offsets 20 and 36; 40 total bytes suffice.
            unsafe {
                std::ptr::write_bytes(buf.add(20), 0x11, 4);
                std::ptr::write_bytes(buf.add(36), 0x22, 4);
            }
            rig.error
        }
        unsafe extern "C" fn write(
            ctx: *mut std::ffi::c_void,
            guest: u64,
            data: *const u8,
            len: usize,
        ) -> i32 {
            let rig = unsafe { &mut *ctx.cast::<Rig>() };
            if guest == rig.deny {
                return 0;
            }
            let Some(dst) = rig.mem.get_mut(guest as usize..guest as usize + len) else {
                return 0;
            };
            if !data.is_null() {
                dst.copy_from_slice(unsafe { std::slice::from_raw_parts(data, len) });
                rig.writes += 1;
            }
            1
        }
        let p = Unpack3d {
            format: 0x1908,
            depth: 1,
            alignment: 8,
            row_length: 3,
            skip_rows: 1,
            skip_pixels: 1,
            ..rgb()
        };
        let run = |rig: &mut Rig| unsafe {
            armr_gles_read_pixels_v1(p, 4, 0, (rig as *mut Rig).cast(), Some(read), Some(write))
        };
        let mut rig = Rig {
            mem: [0xa5; 64],
            calls: 0,
            writes: 0,
            error: 0,
            deny: 40,
        };
        assert_eq!(run(&mut rig), BAD_GUEST_MEMORY);
        assert_eq!((rig.calls, rig.writes), (0, 0));
        rig.deny = u64::MAX;
        rig.error = 0x0502;
        assert_eq!(run(&mut rig), 0x0502);
        assert_eq!((rig.calls, rig.writes), (1, 0));
        assert_eq!(rig.mem, [0xa5; 64]);
        rig.error = 0;
        assert_eq!(run(&mut rig), 0);
        assert_eq!((rig.calls, rig.writes), (2, 2));
        let mut expected = [0xa5; 64];
        expected[24..28].fill(0x11);
        expected[40..44].fill(0x22);
        assert_eq!(rig.mem, expected);
    }

    #[test]
    fn store_alignment_and_format_table() {
        for pname in [0x0d05, 0x0cf5] {
            for n in [1, 2, 4, 8] {
                assert_eq!(armr_gles_store_value_error_v1(pname, n), 0);
            }
            for n in [-1, 0, 3, 5, 7, 16] {
                assert_eq!(armr_gles_store_value_error_v1(pname, n), INVALID_VALUE);
            }
        }
        assert_eq!(armr_gles_store_value_error_v1(0x0cf2, 3), 0); // handled by driver
        assert_eq!(pixel_bytes(0x80e1, 0x8365), Some(2));
        assert_eq!(pixel_bytes(0x80e1, 0x8366), Some(2));
        assert_eq!(read_pixel_bytes(0x1908, 0x8363), Some(2));
        assert_eq!(read_pixel_bytes(0xdead, 0x8363), None);
    }
    #[test]
    fn shared_upload_stages_exact_bytes_and_keeps_pbo_offsets_separate() {
        struct Rig {
            calls: u32,
            reads: u32,
            seen: usize,
            offset: u64,
            pbo: u32,
            fail: bool,
        }
        unsafe extern "C" fn read(
            ctx: *mut std::ffi::c_void,
            addr: u64,
            data: *mut std::ffi::c_void,
            n: usize,
        ) -> i32 {
            let r = unsafe { &mut *ctx.cast::<Rig>() };
            r.reads += 1;
            if addr != 17 || r.fail {
                return 0;
            }
            assert_eq!(data as usize % 8, 0);
            unsafe { std::ptr::write_bytes(data.cast::<u8>(), 0xab, n) };
            1
        }
        unsafe extern "C" fn upload(
            ctx: *mut std::ffi::c_void,
            data: *const u8,
            n: usize,
            offset: u64,
            pbo: u32,
        ) -> u32 {
            let r = unsafe { &mut *ctx.cast::<Rig>() };
            r.calls += 1;
            r.seen = n;
            r.offset = offset;
            r.pbo = pbo;
            if n != 0 {
                assert!(unsafe { std::slice::from_raw_parts(data, n) }
                    .iter()
                    .all(|&b| b == 0xab));
            } else {
                assert!(data.is_null());
            }
            0
        }
        let mut r = Rig {
            calls: 0,
            reads: 0,
            seen: 0,
            offset: 0,
            pbo: 0,
            fail: false,
        };
        let shape = Unpack3d {
            format: 0x1908,
            depth: 1,
            alignment: 8,
            row_length: 3,
            skip_rows: 1,
            skip_pixels: 1,
            ..rgb()
        };
        let go = |r: &mut Rig, p, g, b, null| unsafe {
            armr_gles_upload_pixels_v1(
                p,
                g,
                b,
                null,
                (r as *mut Rig).cast(),
                Some(upload),
                Some(read),
            )
        };
        assert_eq!(go(&mut r, shape, 17, 0, 0), 0);
        assert_eq!((r.seen, r.calls, r.reads), (40, 1, 1));
        assert_eq!(go(&mut r, shape, 0, 1, 0), 0);
        assert_eq!((r.offset, r.pbo, r.reads), (0, 1, 1));
        assert_eq!(go(&mut r, shape, 4, 1, 0), 0);
        assert_eq!((r.offset, r.pbo, r.reads), (4, 1, 1));
        assert_eq!(go(&mut r, shape, 0, 0, 1), 0);
        assert_eq!((r.seen, r.pbo, r.reads), (0, 0, 1));
        assert_eq!(
            go(&mut r, Unpack3d { height: 0, ..shape }, u64::MAX, 0, 0),
            0
        );
        let calls = r.calls;
        r.fail = true;
        assert_eq!(go(&mut r, shape, 17, 0, 0), BAD_GUEST_MEMORY);
        assert_eq!(r.calls, calls);
        assert_eq!(go(&mut r, shape, u64::MAX, 1, 0), INVALID_VALUE);
        assert_eq!(r.calls, calls);
        assert_eq!(armr_gles_internal_format_v1(4), 0x1908);
        assert_eq!(armr_gles_internal_format_v1(2), 0x190a);
        assert_eq!(armr_gles_implicit_format_v1(0x1908, 0x1401), 0x8058);
    }

    #[test]
    fn abi_is_fixed_width() {
        assert_eq!(std::mem::size_of::<Unpack3d>(), 44);
        assert_eq!(std::mem::align_of::<Unpack3d>(), 4);
    }
    #[test]
    fn packed_integer_depth_and_limits() {
        assert_eq!(pixel_bytes(0x1907, 0x8363), Some(2));
        assert_eq!(pixel_bytes(0x8d99, 0x1404), Some(16));
        assert_eq!(pixel_bytes(0x84f9, 0x8dad), Some(8));
        assert_eq!(pixel_bytes(0x1908, 0x8363), None);
        let full = Unpack3d {
            width: 4096,
            height: 4096,
            depth: 1,
            format: 0x1908,
            ..rgb()
        };
        assert_eq!(span(full), Some(MAX_TRANSFER));
        assert_eq!(
            armr_gles_unpack3d_bytes_v1(Unpack3d {
                skip_pixels: 1,
                ..full
            }),
            u64::MAX
        );
        assert_eq!(
            span(Unpack3d {
                width: i32::MAX,
                height: i32::MAX,
                depth: i32::MAX,
                ..rgb()
            }),
            None
        );
        assert_eq!(
            span(Unpack3d {
                alignment: 3,
                ..rgb()
            }),
            None
        );
        assert_eq!(span(Unpack3d { height: 0, ..rgb() }), Some(0));
        assert_eq!(
            span(Unpack3d {
                skip_rows: -1,
                ..rgb()
            }),
            None
        );
    }
}
