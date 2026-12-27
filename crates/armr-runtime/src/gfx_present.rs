//! CPU-side operations on a *completed*, tightly packed host GL readback.
//! Channel-symmetric statistics take either RGBA or BGRA (alpha is last).
//! These helpers do not accept guest addresses or touch graphics contexts.

const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FrameStats {
    lit: u32,
    near_white: u32,
    nonzero_alpha: u32,
    max_rgb: u32,
}

fn valid_bytes(len: usize) -> bool {
    len != 0 && len <= MAX_FRAME_BYTES && len % 4 == 0
}

fn stats(pixels: &[u8]) -> FrameStats {
    let mut result = FrameStats::default();
    for p in pixels.chunks_exact(4) {
        let rgb = u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
        result.lit += u32::from(rgb > 12);
        result.near_white += u32::from(p[0] > 240 && p[1] > 240 && p[2] > 240);
        result.nonzero_alpha += u32::from(p[3] != 0);
        result.max_rgb = result.max_rgb.max(rgb);
    }
    result
}

/// Compute presentation diagnostics. Returns 1 on success, 0 for invalid
/// length or null pointers; leaves the output untouched on failure.
///
/// # Safety
/// For a valid length, `bytes` must point to `len` readable initialized host
/// bytes. `out` must be writable and aligned and must not overlap them.
#[no_mangle]
pub unsafe extern "C" fn armr_present_stats_v1(
    bytes: *const u8,
    len: usize,
    out: *mut FrameStats,
) -> i32 {
    if !valid_bytes(len) || bytes.is_null() || out.is_null() {
        return 0;
    }
    // SAFETY: caller owns both the readback vector and the separate result.
    let pixels = unsafe { std::slice::from_raw_parts(bytes, len) };
    unsafe { out.write(stats(pixels)) };
    1
}

/// Convert RGBA to BGRA or vice versa. Row orientation and alpha are
/// unchanged. Returns 0 without mutation for an invalid length or pointer.
///
/// # Safety
/// For a valid length, `bytes` must identify `len` initialized, exclusively
/// writable host bytes; no guest pointer may be passed directly.
#[no_mangle]
pub unsafe extern "C" fn armr_present_swap_rb_v1(bytes: *mut u8, len: usize) -> i32 {
    if !valid_bytes(len) || bytes.is_null() {
        return 0;
    }
    // SAFETY: caller has exclusive access to the checked host vector.
    let pixels = unsafe { std::slice::from_raw_parts_mut(bytes, len) };
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_order_alpha_and_round_trip() {
        let original = [
            0, 0, 12, 0, 0, 0, 13, 1, 240, 255, 255, 0, 241, 252, 249, 37,
        ];
        let expected = FrameStats {
            lit: 3,
            near_white: 1,
            nonzero_alpha: 2,
            max_rgb: 750,
        };
        let mut data = original;
        let mut out = FrameStats::default();
        unsafe {
            assert_eq!(
                armr_present_stats_v1(data.as_ptr(), data.len(), &mut out),
                1
            );
            assert_eq!(out, expected);
            assert_eq!(armr_present_swap_rb_v1(data.as_mut_ptr(), data.len()), 1);
            assert_eq!(
                data,
                [12, 0, 0, 0, 13, 0, 0, 1, 255, 255, 240, 0, 249, 252, 241, 37]
            );
            assert_eq!(
                armr_present_stats_v1(data.as_ptr(), data.len(), &mut out),
                1
            );
            assert_eq!(out, expected);
            assert_eq!(armr_present_swap_rb_v1(data.as_mut_ptr(), data.len()), 1);
            assert_eq!(data, original);
        }
    }

    #[test]
    fn bad_frames_do_not_write() {
        let mut data = [1, 2, 3, 4];
        let sentinel = FrameStats {
            max_rgb: 99,
            ..FrameStats::default()
        };
        let mut out = sentinel;
        unsafe {
            for len in [0, 1, 3, MAX_FRAME_BYTES + 4, usize::MAX] {
                assert_eq!(armr_present_stats_v1(data.as_ptr(), len, &mut out), 0);
                assert_eq!(armr_present_swap_rb_v1(data.as_mut_ptr(), len), 0);
            }
            assert_eq!(armr_present_stats_v1(std::ptr::null(), 4, &mut out), 0);
            assert_eq!(
                armr_present_stats_v1(data.as_ptr(), 4, std::ptr::null_mut()),
                0
            );
            assert_eq!(armr_present_swap_rb_v1(std::ptr::null_mut(), 4), 0);
        }
        assert_eq!(data, [1, 2, 3, 4]);
        assert_eq!(out, sentinel);
    }
}
