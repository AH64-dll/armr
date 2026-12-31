//! Plan a guest AAudio callback before the adapter touches guest memory.
//! All input and output fields here are guest scalar values, not host pointers.

mod callback_scope;
mod pump;

const REJECT_DATA: u32 = 0;
const CALL_DATA: u32 = 1;
const CALL_ERROR: u32 = 2;
const IGNORE_ERROR: u32 = 3;
const MAX_FRAMES: u32 = 4096;
const MAX_FRAME_BYTES: u32 = 8 * 4; // eight channels, at most four bytes each

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuestPlan {
    args: [u64; 4],
    pcm_bytes: u32,
    kind: u32,
}

impl GuestPlan {
    const fn empty(kind: u32) -> Self {
        Self {
            args: [0; 4],
            pcm_bytes: 0,
            kind,
        }
    }
}

/// Scalar C ABI, synchronous, infallible and independent of host pointer width.
#[no_mangle]
pub extern "C" fn armr_aaudio_guest_plan_v1(
    stream: u64,
    function: u64,
    user: u64,
    frames: u32,
    bytes: u32,
) -> GuestPlan {
    let callable = stream != 0 && function != 0 && function & 3 == 0;
    if frames == 0 {
        // Error tickets encode the positive magnitude, not a PCM byte count.
        if callable && matches!(bytes, 896 | 899) {
            return GuestPlan {
                args: [stream, user, (-i64::from(bytes)) as u64, 0],
                pcm_bytes: 0,
                kind: CALL_ERROR,
            };
        }
        return GuestPlan::empty(IGNORE_ERROR);
    }
    if !callable
        || frames > MAX_FRAMES
        || bytes == 0
        || bytes % frames != 0
        || bytes / frames > MAX_FRAME_BYTES
    {
        return GuestPlan::empty(REJECT_DATA);
    }
    GuestPlan {
        args: [stream, user, 0, u64::from(frames)],
        pcm_bytes: bytes,
        kind: CALL_DATA,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_sign_extended_and_never_allocate_pcm() {
        let p = armr_aaudio_guest_plan_v1(2, 4, 9, 0, 899);
        assert_eq!(p.args, [2, 9, (-899_i64) as u64, 0]);
        assert_eq!((p.kind, p.pcm_bytes), (CALL_ERROR, 0));
        assert_eq!(
            armr_aaudio_guest_plan_v1(2, 4, 9, 0, 123).kind,
            IGNORE_ERROR
        );
    }

    #[test]
    fn valid_packed_samples_and_largest_callback_are_allowed() {
        let a = armr_aaudio_guest_plan_v1(2, 8, 9, 5, 30);
        assert_eq!(a.args, [2, 9, 0, 5]);
        assert_eq!((a.kind, a.pcm_bytes), (CALL_DATA, 30));
        assert_eq!(
            armr_aaudio_guest_plan_v1(2, 8, 9, 4096, 131072).kind,
            CALL_DATA
        );
    }

    #[test]
    fn partial_frames_and_impossible_frame_strides_do_not_reach_guest() {
        for (frames, bytes) in [(1, 33), (5, 4), (3, 8), (4097, 4097), (3, u32::MAX)] {
            assert_eq!(
                armr_aaudio_guest_plan_v1(2, 8, 9, frames, bytes).kind,
                REJECT_DATA
            );
        }
        assert_eq!(armr_aaudio_guest_plan_v1(2, 3, 9, 2, 4).kind, REJECT_DATA);
        assert_eq!(armr_aaudio_guest_plan_v1(0, 8, 9, 2, 4).kind, REJECT_DATA);
    }
}
