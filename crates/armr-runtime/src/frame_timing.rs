//! Bounded host-frame interval statistics for the ordinary present log.
const MAX: usize = 120;

// Both values use the same monotonic unit. It is the caller's job to sleep
// and release any script lock. An over-budget frame must never accrue debt.
#[no_mangle]
pub extern "C" fn armr_frame_delay(period: u64, elapsed: u64) -> u64 {
    period.saturating_sub(elapsed)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FrameTimings {
    mean_ns: u64,
    p50_ns: u64,
    p95_ns: u64,
    p99_ns: u64,
    max_ns: u64,
}

fn summarize(input: &[u64]) -> Option<FrameTimings> {
    let n = input.len();
    if !(1..=MAX).contains(&n) {
        return None;
    }
    let mut scratch = [0; MAX];
    scratch[..n].copy_from_slice(input);
    let values = &mut scratch[..n];
    values.sort_unstable();
    // Nearest-rank percentiles; include every consecutive interval even at the
    // boundary between reports. Widen before summing so long stalls cannot wrap.
    let rank = |p: usize| values[(p * n).div_ceil(100) - 1];
    let sum: u128 = values.iter().map(|&v| u128::from(v)).sum();
    Some(FrameTimings {
        mean_ns: (sum / n as u128) as u64,
        p50_ns: rank(50),
        p95_ns: rank(95),
        p99_ns: rank(99),
        max_ns: values[n - 1],
    })
}

#[no_mangle]
unsafe extern "C" fn armr_frame_timings(
    samples: *const u64,
    count: usize,
    out: *mut FrameTimings,
) -> i32 {
    if samples.is_null() || out.is_null() || !(1..=MAX).contains(&count) {
        return 0;
    }
    // SAFETY: the host owns a properly aligned array of count elements for this call.
    let input = unsafe { std::slice::from_raw_parts(samples, count) };
    let Some(stats) = summarize(input) else {
        return 0;
    };
    // SAFETY: out points to one writable, aligned C FrameTimings record.
    unsafe { out.write(stats) };
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_stalls_without_inventing_extra_intervals() {
        let data: Vec<u64> = (1..=120).rev().collect();
        let s = summarize(&data).unwrap();
        assert_eq!(
            (s.mean_ns, s.p50_ns, s.p95_ns, s.p99_ns, s.max_ns),
            (60, 60, 114, 119, 120)
        );
        assert_eq!(summarize(&[0]).unwrap().p99_ns, 0);
        assert_eq!(summarize(&[u64::MAX; 120]).unwrap().mean_ns, u64::MAX);
        assert_eq!(std::mem::size_of::<FrameTimings>(), 40);
    }
    #[test]
    fn invalid_input_does_not_modify_the_output() {
        let mut out = FrameTimings {
            max_ns: 42,
            ..Default::default()
        };
        for count in [0, 1, MAX + 1] {
            // SAFETY: the API explicitly permits null and invalid counts on refusal.
            assert_eq!(
                unsafe { armr_frame_timings(std::ptr::null(), count, &mut out) },
                0
            );
        }
        assert_eq!(out.max_ns, 42);
        assert!(summarize(&[1; MAX + 1]).is_none());
    }
}
