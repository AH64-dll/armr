//! Pure scheduling port of the optional native post-swap frame cap. Host code
//! waits on the returned deadline with its normal cancellation/message wakeup;
//! blind sleep on the window thread is not a requirement of this policy.
use std::time::Duration;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacingError {
    InvalidRate,
    RegressedClock,
    Overflow,
}
#[derive(Debug, Default)]
pub struct SwapPacer {
    period: Option<Duration>,
    next: Option<Duration>,
    last: Option<Duration>,
}
impl SwapPacer {
    /// Zero (including fractional rates below 1 FPS) disables the optional cap,
    /// as in the reference. NaN, infinity, negatives and sub-ns periods fail.
    pub fn from_fps(fps: f64) -> Result<Self, PacingError> {
        if !fps.is_finite() || !(0.0..=1e9).contains(&fps) {
            return Err(PacingError::InvalidRate);
        }
        Ok(Self {
            period: if fps < 1.0 {
                None
            } else {
                Some(Duration::from_nanos((1e9 / fps) as u64))
            },
            ..Self::default()
        })
    }
    pub fn reset(&mut self) {
        self.next = None;
        self.last = None;
    }
    /// Timestamps are monotonic durations from a single, per-session origin.
    /// A slow guest does not accrue a burst of missed frames; resync at now.
    pub fn after_swap(&mut self, now: Duration) -> Result<Option<Duration>, PacingError> {
        if matches!(self.last,Some(old) if now<old) {
            return Err(PacingError::RegressedClock);
        }
        let until = match self.period {
            None => None,
            Some(period) => {
                let anchor = self.next.unwrap_or(now).max(now);
                let next = anchor.checked_add(period).ok_or(PacingError::Overflow)?;
                self.next = Some(next);
                (anchor > now).then_some(anchor)
            }
        };
        self.last = Some(now);
        Ok(until)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ms(x: u64) -> Duration {
        Duration::from_millis(x)
    }
    #[test]
    fn fast_frames_wait_slow_frames_resync() {
        let mut p = SwapPacer::from_fps(50.).unwrap();
        assert_eq!(p.after_swap(ms(0)), Ok(None));
        assert_eq!(p.after_swap(ms(7)), Ok(Some(ms(20))));
        assert_eq!(p.after_swap(ms(23)), Ok(Some(ms(40))));
        assert_eq!(p.after_swap(ms(101)), Ok(None));
        assert_eq!(p.after_swap(ms(102)), Ok(Some(ms(121))));
        p.reset();
        assert_eq!(p.after_swap(ms(0)), Ok(None));
    }
    #[test]
    fn invalid_rate_and_clock() {
        let mut p = SwapPacer::from_fps(0.).unwrap();
        assert!(SwapPacer::from_fps(f64::NAN).is_err());
        assert!(SwapPacer::from_fps(-10.).is_err());
        assert_eq!(p.after_swap(ms(11)), Ok(None));
        assert_eq!(p.after_swap(ms(10)), Err(PacingError::RegressedClock));
        assert_eq!(
            SwapPacer::from_fps(60.).unwrap().after_swap(Duration::MAX),
            Err(PacingError::Overflow)
        );
    }
}
