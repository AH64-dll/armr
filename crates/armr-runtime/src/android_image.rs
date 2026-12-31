//! API-30, bounded still PNG/JPEG subset of the NDK image decoder. Opaque identifiers
//! belong to a single guest process; they are never native decoder pointers.
use crate::{Call, Host, Outcome};
use png::{ColorType, Decoder, DecodingError, Limits, Transformations};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const BAD: i32 = -5;
const INVALID_INPUT: i32 = -6;
const INTERNAL: i32 = -8;
const UNSUPPORTED: i32 = -9;
const INCOMPLETE: i32 = -1;
const INVALID_CONVERSION: i32 = -3;
const PNG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const ENCODED_MAX: usize = 8 << 20;
const PIXELS_MAX: usize = 4 << 20;
const LIVE_MAX: usize = 32 << 20;
static NEXT: AtomicU64 = AtomicU64::new(0x4944_0000_0000_0002);

struct Picture {
    w: u32,
    h: u32,
    alpha: bool,
    rgba: Vec<u8>,
    mime: &'static [u8],
}
struct Entry {
    picture: Arc<Picture>,
    mime: u64,
    straight: bool,
    rgb565: bool,
    crop: Option<(u32, u32, u32, u32)>,
}
#[derive(Default)]
struct State {
    entries: BTreeMap<u64, Entry>,
    bytes: usize,
    stopped: bool,
}
#[derive(Default)]
pub struct Images(Mutex<State>);

impl Images {
    pub(crate) fn shutdown(&self, host: &Host) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        s.stopped = true;
        for (_, e) in std::mem::take(&mut s.entries) {
            host.release(e.mime);
        }
        s.bytes = 0;
    }
}
fn bytes(n: usize) -> Result<Vec<u8>, i32> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| INTERNAL)?;
    v.resize(n, 0);
    Ok(v)
}
fn classify(e: DecodingError) -> i32 {
    match e {
        DecodingError::IoError(x) if x.kind() == std::io::ErrorKind::UnexpectedEof => INCOMPLETE,
        DecodingError::LimitsExceeded => INTERNAL,
        _ => INVALID_INPUT,
    }
}
fn read_png(src: &[u8]) -> Result<Picture, i32> {
    if src.len() < PNG.len() {
        return Err(if PNG.starts_with(src) {
            INCOMPLETE
        } else {
            UNSUPPORTED
        });
    }
    if !src.starts_with(PNG) {
        return Err(UNSUPPORTED);
    }
    let mut dec = Decoder::new_with_limits(Cursor::new(src), Limits { bytes: 32 << 20 });
    dec.set_transformations(Transformations::normalize_to_color8());
    let mut reader = dec.read_info().map_err(classify)?;
    let info = reader.info();
    // No silent flattening of animation or unimplemented color transforms.
    if info.bit_depth == png::BitDepth::Sixteen
        || info.animation_control.is_some()
        || info.icc_profile.is_some()
        || info.coding_independent_code_points.is_some()
        || (info.srgb.is_none() && (info.gama_chunk.is_some() || info.chrm_chunk.is_some()))
    {
        return Err(UNSUPPORTED);
    }
    let (w, h) = (info.width, info.height);
    let count = (w as usize)
        .checked_mul(h as usize)
        .filter(|x| *x > 0 && *x <= PIXELS_MAX)
        .ok_or(UNSUPPORTED)?;
    let raw_len = reader
        .output_buffer_size()
        .filter(|n| *n <= count * 4)
        .ok_or(INTERNAL)?;
    let mut raw = bytes(raw_len)?;
    let out = reader.next_frame(&mut raw).map_err(classify)?;
    reader.finish().map_err(classify)?;
    if out.bit_depth != png::BitDepth::Eight || out.width != w || out.height != h {
        return Err(UNSUPPORTED);
    }
    let channels = match out.color_type {
        ColorType::Rgb => 3,
        ColorType::Rgba => 4,
        ColorType::Grayscale => 1,
        ColorType::GrayscaleAlpha => 2,
        _ => return Err(UNSUPPORTED),
    };
    if raw.len() != count * channels {
        return Err(INTERNAL);
    }
    let rgba = if channels == 4 {
        raw
    } else {
        let mut dst = bytes(count * 4)?;
        for (pixel, target) in raw.chunks_exact(channels).zip(dst.chunks_exact_mut(4)) {
            let (r, g, b, a) = match pixel {
                [r, g, b] => (*r, *g, *b, 255),
                [gray, a] => (*gray, *gray, *gray, *a),
                [gray] => (*gray, *gray, *gray, 255),
                _ => return Err(INTERNAL),
            };
            target.copy_from_slice(&[r, g, b, a]);
        }
        dst
    };
    Ok(Picture {
        w,
        h,
        alpha: matches!(channels, 2 | 4),
        rgba,
        mime: b"image/png\0",
    })
}

fn jpeg_error(e: jpeg_decoder::Error) -> i32 {
    match e {
        jpeg_decoder::Error::Io(io) if io.kind() == std::io::ErrorKind::UnexpectedEof => INCOMPLETE,
        jpeg_decoder::Error::Format(_) | jpeg_decoder::Error::Io(_) => INVALID_INPUT,
        jpeg_decoder::Error::Unsupported(_) => UNSUPPORTED,
        jpeg_decoder::Error::Internal(_) => INTERNAL,
    }
}
fn read_picture(src: &[u8]) -> Result<Picture, i32> {
    if !src.starts_with(&[0xff, 0xd8]) {
        if src == [0xff] {
            return Err(INCOMPLETE);
        }
        return read_png(src);
    }
    let mut dec = jpeg_decoder::Decoder::new(Cursor::new(src));
    dec.set_max_decoding_buffer_size(32 << 20);
    dec.read_info().map_err(jpeg_error)?;
    let info = dec.info().ok_or(INVALID_INPUT)?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    let n = (w as usize)
        .checked_mul(h as usize)
        .filter(|x| *x != 0 && *x <= PIXELS_MAX)
        .ok_or(UNSUPPORTED)?;
    let channels = match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => 1,
        jpeg_decoder::PixelFormat::RGB24 => 3,
        _ => return Err(UNSUPPORTED),
    };
    if info.coding_process == jpeg_decoder::CodingProcess::Lossless {
        return Err(UNSUPPORTED);
    }
    // AImageDecoder respects orientation and colour profiles. Do not silently
    // flatten these into baseline sRGB when no matching transform exists.
    if dec.exif_data().is_some() || dec.xmp_data().is_some() || dec.icc_profile().is_some() {
        return Err(UNSUPPORTED);
    }
    let pixels = dec.decode().map_err(jpeg_error)?;
    if dec.exif_data().is_some() || dec.xmp_data().is_some() || dec.icc_profile().is_some() {
        return Err(UNSUPPORTED);
    }
    if pixels.len() != n * channels {
        return Err(INVALID_INPUT);
    }
    let mut rgba = bytes(n * 4)?;
    for (pixel, to) in pixels.chunks_exact(channels).zip(rgba.chunks_exact_mut(4)) {
        let (r, g, b) = match pixel {
            [v] => (*v, *v, *v),
            [r, g, b] => (*r, *g, *b),
            _ => return Err(INTERNAL),
        };
        to.copy_from_slice(&[r, g, b, 255]);
    }
    Ok(Picture {
        w,
        h,
        alpha: false,
        rgba,
        mime: b"image/jpeg\0",
    })
}
pub fn create(c: &mut Call) -> Outcome {
    let (address, length, out) = (c.x(0), c.x(1), c.x(2));
    if address == 0 || length == 0 || out == 0 || !c.host.writable(out, 8) {
        return c.ret_int(BAD);
    }
    if !c.host.write(out, &0u64.to_le_bytes()) {
        return c.ret_int(BAD);
    }
    let Some(len) = usize::try_from(length).ok().filter(|n| *n <= ENCODED_MAX) else {
        return c.ret_int(UNSUPPORTED);
    };
    create_with(c, out, |c| {
        let mut encoded = bytes(len)?;
        if !c.host.read(address, &mut encoded) {
            return Err(BAD);
        }
        Ok(encoded)
    })
}
pub fn create_asset(c: &mut Call) -> Outcome {
    let (asset, out) = (c.x(0), c.x(1));
    if asset == 0 || out == 0 || !c.host.writable(out, 8) {
        return c.ret_int(BAD);
    }
    if !c.host.write(out, &0u64.to_le_bytes()) {
        return c.ret_int(BAD);
    }
    create_with(c, out, |c| {
        c.runtime
            .assets
            .copy_encoded_image(c.host, asset, ENCODED_MAX)
    })
}
pub fn create_fd(c: &mut Call) -> Outcome {
    use crate::files::image_input::TailError;
    let (fd, out) = (c.x(0) as i32, c.x(1));
    if fd <= 0 || out == 0 || !c.host.writable(out, 8) {
        return c.ret_int(BAD);
    }
    create_with(c, out, |c| {
        c.host
            .filesystem()
            .ok_or(BAD)?
            .read_image_tail(fd, ENCODED_MAX)
            .map_err(|e| match e {
                TailError::BadFile => BAD,
                TailError::TooLarge => UNSUPPORTED,
                TailError::Memory => INTERNAL,
                TailError::Seek => -7,
                TailError::Incomplete => INCOMPLETE,
            })
    })
}
fn create_with(
    c: &mut Call,
    out: u64,
    snapshot: impl FnOnce(&Call) -> Result<Vec<u8>, i32>,
) -> Outcome {
    let images = &c.runtime.images;
    // Only one decompression per guest process at a time, with hard encoded,
    // working-allocation, dimensions and outstanding-handle limits.
    let mut s = images.0.lock().unwrap_or_else(|e| e.into_inner());
    if s.stopped || s.entries.len() >= 16 {
        return c.ret_int(INTERNAL);
    }
    let src = match snapshot(c) {
        Ok(v) => v,
        Err(e) => return c.ret_int(e),
    };
    let pic = match read_picture(&src) {
        Ok(p) => p,
        Err(e) => return c.ret_int(e),
    };
    if s.bytes.saturating_add(pic.rgba.len()) > LIVE_MAX {
        return c.ret_int(INTERNAL);
    }
    let Some(id) = NEXT
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
            (v < 0x4945_0000_0000_0000).then(|| v + 2)
        })
        .ok()
    else {
        return c.ret_int(INTERNAL);
    };
    let Some(mime) = c.host.allocate(pic.mime.len() as u64, false) else {
        return c.ret_int(INTERNAL);
    };
    if !c.host.write(mime, pic.mime) || !c.host.write(out, &id.to_le_bytes()) {
        c.host.release(mime);
        return c.ret_int(BAD);
    }
    s.bytes += pic.rgba.len();
    s.entries.insert(
        id,
        Entry {
            picture: Arc::new(pic),
            mime,
            straight: false,
            rgb565: false,
            crop: None,
        },
    );
    c.ret_int(0)
}

pub fn delete(c: &mut Call) -> Outcome {
    let mut s = c.runtime.images.0.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = s.entries.remove(&c.x(0)) {
        s.bytes -= e.picture.rgba.len();
        c.host.release(e.mime);
    }
    c.ret(0)
}
pub fn header(c: &mut Call) -> Outcome {
    let id = c.x(0);
    let exists = c
        .runtime
        .images
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entries
        .contains_key(&id);
    c.ret(if exists { id | 1 } else { 0 })
}
pub fn info(c: &mut Call, field: u8) -> Outcome {
    let hdr = c.x(0);
    let s = c.runtime.images.0.lock().unwrap_or_else(|e| e.into_inner());
    let value = s
        .entries
        .get(&(hdr & !1))
        .filter(|_| hdr & 1 == 1)
        .map_or(0, |e| match field {
            0 => e.picture.w.into(),
            1 => e.picture.h.into(),
            2 => e.mime,
            3 => 1,
            4 => u64::from(!e.picture.alpha),
            _ => 0,
        });
    c.ret(value)
}
impl Entry {
    fn bounds(&self) -> (u32, u32, u32, u32) {
        self.crop.unwrap_or((0, 0, self.picture.w, self.picture.h))
    }
}
/// Android passes its 16-byte ARect by value in two AArch64 integer registers.
pub fn crop(c: &mut Call) -> Outcome {
    let xy = c.x(1);
    let rb = c.x(2);
    let (l, t, r, b) = (xy as i32, (xy >> 32) as i32, rb as i32, (rb >> 32) as i32);
    let mut s = c.runtime.images.0.lock().unwrap_or_else(|e| e.into_inner());
    let Some(entry) = s.entries.get_mut(&c.x(0)) else {
        return c.ret_int(BAD);
    };
    let new = if (l, t, r, b) == (0, 0, 0, 0) {
        None
    } else if l >= 0
        && t >= 0
        && l < r
        && t < b
        && (r as u32) <= entry.picture.w
        && (b as u32) <= entry.picture.h
    {
        Some((l as u32, t as u32, (r - l) as u32, (b - t) as u32))
    } else {
        return c.ret_int(BAD);
    };
    entry.crop = new;
    c.ret_int(0)
}
pub fn stride(c: &mut Call) -> Outcome {
    let s = c.runtime.images.0.lock().unwrap_or_else(|e| e.into_inner());
    c.ret(s.entries.get(&c.x(0)).map_or(0, |e| {
        u64::from(e.bounds().2) * if e.rgb565 { 2 } else { 4 }
    }))
}
pub fn option(c: &mut Call, unpremul: bool) -> Outcome {
    let (id, value) = (c.x(0), c.x(1) as u32);
    let mut s = c.runtime.images.0.lock().unwrap_or_else(|e| e.into_inner());
    let Some(e) = s.entries.get_mut(&id) else {
        return c.ret_int(BAD);
    };
    if unpremul {
        e.straight = value != 0;
        c.ret_int(0)
    } else {
        match value {
            1 => {
                e.rgb565 = false;
                c.ret_int(0)
            }
            4 if !e.picture.alpha => {
                e.rgb565 = true;
                c.ret_int(0)
            }
            _ => c.ret_int(INVALID_CONVERSION),
        }
    }
}
pub fn decode(c: &mut Call) -> Outcome {
    let (id, dst, stride, size) = (c.x(0), c.x(1), c.x(2), c.x(3));
    let (pic, straight, rgb565, (left, top, width, height)) = {
        let s = c.runtime.images.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(e) = s.entries.get(&id) else {
            return c.ret_int(BAD);
        };
        (e.picture.clone(), e.straight, e.rgb565, e.bounds())
    };
    let source_stride = (pic.w as usize) * 4;
    let bpp = if rgb565 { 2 } else { 4 };
    let row = width as usize * bpp;
    let span = stride
        .checked_mul(u64::from(height - 1))
        .and_then(|n| n.checked_add(row as u64));
    if dst == 0
        || stride < row as u64
        || stride % bpp as u64 != 0
        || !span.is_some_and(|n| n <= size && dst.checked_add(n - 1).is_some())
    {
        return c.ret_int(BAD);
    }
    // Neither validate nor write padding that is outside the pixel rows.
    for y in 0..height {
        if !c.host.writable(dst + u64::from(y) * stride, row) {
            return c.ret_int(BAD);
        }
    }
    let mut temp = if rgb565 || (pic.alpha && !straight) {
        match bytes(row) {
            Ok(v) => v,
            Err(e) => return c.ret_int(e),
        }
    } else {
        Vec::new()
    };
    for (y, full_row) in pic
        .rgba
        .chunks_exact(source_stride)
        .skip(top as usize)
        .take(height as usize)
        .enumerate()
    {
        let x = left as usize * 4;
        let source = &full_row[x..x + width as usize * 4];
        let data = if rgb565 {
            for (v, dst) in source.chunks_exact(4).zip(temp.chunks_exact_mut(2)) {
                let bits = ((u16::from(v[0]) >> 3) << 11)
                    | ((u16::from(v[1]) >> 2) << 5)
                    | (u16::from(v[2]) >> 3);
                dst.copy_from_slice(&bits.to_le_bytes());
            }
            &temp[..]
        } else if !temp.is_empty() {
            temp.copy_from_slice(source);
            for x in temp.chunks_exact_mut(4) {
                let alpha = u16::from(x[3]);
                for v in &mut x[..3] {
                    *v = ((u16::from(*v) * alpha + 127) / 255) as u8;
                }
            }
            &temp[..]
        } else {
            source
        };
        if !c.host.write(dst + y as u64 * stride, data) {
            return c.ret_int(BAD);
        }
    }
    c.ret_int(0)
}
