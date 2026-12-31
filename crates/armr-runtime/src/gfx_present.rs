//! CPU-side operations on a *completed*, tightly packed host GL readback.
//! Channel-symmetric statistics take either RGBA or BGRA (alpha is last).
//! These helpers do not accept guest addresses or touch graphics contexts.

const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

/// Pack the Android LP64 ANativeWindow_Buffer without exposing a host pointer.
/// # Safety
/// A non-null output must point to 48 writable host bytes.
#[no_mangle]
pub unsafe extern "C" fn armr_cpu_window_layout_v1(
    w: i32,
    h: i32,
    format: i32,
    bits: u64,
    out: *mut u8,
) -> usize {
    if !(1..=4096).contains(&w)
        || !(1..=4096).contains(&h)
        || !matches!(format, 1 | 2 | 4)
        || bits == 0
        || out.is_null()
    {
        return 0;
    }
    let n = w as usize * h as usize * if format == 4 { 2 } else { 4 };
    let mut layout = [0u8; 48];
    for (slot, value) in layout[..16].chunks_exact_mut(4).zip([w, h, w, format]) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
    layout[16..24].copy_from_slice(&bits.to_le_bytes());
    unsafe {
        std::ptr::copy_nonoverlapping(layout.as_ptr(), out, layout.len());
    }
    n
}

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

/// Rust owns frame deadline state per renderer, not globally. Multiple
/// presentation threads reserve ordered deadlines; none waits under the lock.
pub struct PresentPacer {
    origin: std::time::Instant,
    state: std::sync::Mutex<(u64, armr_gfx::pacing::SwapPacer)>,
}
#[no_mangle]
pub extern "C" fn armr_present_pacer_new_v1() -> *mut PresentPacer {
    Box::into_raw(Box::new(PresentPacer {
        origin: std::time::Instant::now(),
        state: std::sync::Mutex::new((0, Default::default())),
    }))
}
/// # Safety
/// Caller exclusively owns the live handle; all active calls have returned.
#[no_mangle]
pub unsafe extern "C" fn armr_present_pacer_drop_v1(p: *mut PresentPacer) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) });
    }
}
/// # Safety
/// p is null or a live per-renderer handle. May run concurrently.
#[no_mangle]
pub unsafe extern "C" fn armr_present_pacer_delay_ns_v1(p: *const PresentPacer, fps: f64) -> u64 {
    let Some(p) = (unsafe { p.as_ref() }) else {
        return 0;
    };
    let mut state = p.state.lock().unwrap_or_else(|e| e.into_inner());
    if state.0 != fps.to_bits() {
        let Ok(pacing) = armr_gfx::pacing::SwapPacer::from_fps(fps) else {
            *state = (0, Default::default());
            return 0;
        };
        *state = (fps.to_bits(), pacing);
    }
    // Timestamp inside the lock: a descheduled thread cannot hand the
    // monotonic scheduler an older timestamp than a thread which overtook it.
    let now = p.origin.elapsed();
    state.1.after_swap(now).ok().flatten().map_or(0, |end| {
        end.saturating_sub(p.origin.elapsed())
            .as_nanos()
            .min(u128::from(u64::MAX)) as u64
    })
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
