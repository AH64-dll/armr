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
        (RGB, 0x8363) | (RGBA, 0x8033 | 0x8034) => return Some(2),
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
    let dim = |n| u64::try_from(n).ok();
    let w = dim(p.width)?;
    let h = dim(p.height)?;
    let d = dim(p.depth)?;
    let a = dim(p.alignment)?;
    if !matches!(a, 1 | 2 | 4 | 8) {
        return None;
    }
    let bpp = pixel_bytes(p.format, p.ty)?;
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
