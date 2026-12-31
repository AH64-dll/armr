//! Portable AAPCS64 dispatch for the complete supported GLES clear-state,
//! depth, face, stencil and colour-blend setter family. GPU/context validity
//! is decided by the real GLES implementation, not an emulated success list.
use std::ffi::c_char;
#[derive(Clone, Copy)]
enum Lane {
    Word,
    F32,
    Bool,
}
use Lane::{Bool as B, Word as W, F32 as F};
// V1 ordinal values are shared with the native-GL adapter: append, never rearrange.
const OPS: &[(&[u8], &[Lane])] = &[
    (b"glBlendColor\0", &[F, F, F, F]),
    (b"glBlendEquation\0", &[W]),
    (b"glBlendEquationSeparate\0", &[W, W]),
    (b"glBlendFunc\0", &[W, W]),
    (b"glBlendFuncSeparate\0", &[W, W, W, W]),
    (b"glClearColor\0", &[F, F, F, F]),
    (b"glClearDepthf\0", &[F]),
    (b"glClearStencil\0", &[W]),
    (b"glColorMask\0", &[B, B, B, B]),
    (b"glCullFace\0", &[W]),
    (b"glDepthFunc\0", &[W]),
    (b"glDepthMask\0", &[B]),
    (b"glDepthRangef\0", &[F, F]),
    (b"glFrontFace\0", &[W]),
    (b"glStencilFunc\0", &[W, W, W]),
    (b"glStencilFuncSeparate\0", &[W, W, W, W]),
    (b"glStencilMask\0", &[W]),
    (b"glStencilMaskSeparate\0", &[W, W]),
    (b"glStencilOp\0", &[W, W, W]),
    (b"glStencilOpSeparate\0", &[W, W, W, W]),
    (b"glClear\0", &[W]),
    (b"glLineWidth\0", &[F]),
    (b"glPolygonOffset\0", &[F, F]),
    (b"glSampleCoverage\0", &[F, B]),
    (b"glScissor\0", &[W, W, W, W]),
    (b"glViewport\0", &[W, W, W, W]),
];
#[no_mangle]
pub extern "C" fn armr_raster_count_v1() -> u32 {
    OPS.len() as u32
}
#[no_mangle]
pub extern "C" fn armr_raster_name_v1(index: u32) -> *const c_char {
    OPS.get(index as usize)
        .map_or(std::ptr::null(), |(n, _)| n.as_ptr().cast())
}
/// # Safety
/// Both inputs expose four readable words of the indicated size. The native
/// callback must consume the normalized words synchronously without unwinding.
#[no_mangle]
pub unsafe extern "C" fn armr_raster_apply_v1(
    index: u32,
    x: *const [u64; 4],
    s: *const [u32; 4],
    issue: Option<unsafe extern "C" fn(u32, *const u32) -> u32>,
) -> u32 {
    let Some((_, shape)) = OPS.get(index as usize) else {
        return 0x502;
    };
    let (Some(x), Some(s), Some(issue)) = (unsafe { x.as_ref() }, unsafe { s.as_ref() }, issue)
    else {
        return 0x502;
    };
    let mut args = [0u32; 4];
    let (mut g, mut v) = (0, 0);
    for (out, lane) in args.iter_mut().zip(shape.iter()) {
        *out = match lane {
            F => {
                let bits = s[v];
                v += 1;
                bits
            }
            W | B => {
                let raw = x[g];
                g += 1;
                if matches!(lane, B) {
                    u32::from(raw as u8 != 0)
                } else {
                    raw as u32
                }
            }
        };
    }
    unsafe { issue(index, args.as_ptr()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    // The known low lanes are intentionally different from the integer words.
    unsafe extern "C" fn observe(op: u32, ptr: *const u32) -> u32 {
        let v = unsafe { std::slice::from_raw_parts(ptr, 4) };
        match op {
            0 => assert_eq!(v, &[0x80000000, 0x7fc000ab, 0x3f800000, 0x3e800000]),
            8 => assert_eq!(v, &[0, 1, 0, 1]),
            23 => assert_eq!(v, &[0x80000000, 0, 0, 0]),
            15 => assert_eq!(v, &[0x100, 0xff, 0x10000, 0xffffff01]),
            _ => unreachable!(),
        }
        0x500
    }
    #[test]
    fn type_shapes_preserve_float_bits_and_narrow_boolean_bytes() {
        let x = [0xaa00000100, 0xff, 0x10000, 0xffffff01];
        let f = [0x80000000, 0x7fc000ab, 0x3f800000, 0x3e800000];
        for i in [0, 8, 15, 23] {
            assert_eq!(
                unsafe { armr_raster_apply_v1(i, &x, &f, Some(observe)) },
                0x500
            );
        }
        assert_eq!(
            OPS.iter()
                .map(|(n, _)| n)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            OPS.len()
        );
        assert_eq!(
            unsafe { armr_raster_apply_v1(200, &x, &f, Some(observe)) },
            0x502
        );
    }
}
