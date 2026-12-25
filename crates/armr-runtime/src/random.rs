//! `rand` and the `drand48` family: one generator state per guest process.
use crate::call::{Call, Outcome};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub struct Random(Mutex<(u32, u64)>);
impl Default for Random {
    fn default() -> Self {
        Self(Mutex::new((1, 0x330e)))
    }
}
impl Random {
    fn state(&self) -> MutexGuard<'_, (u32, u64)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The next 48-bit state of the POSIX linear congruential generator.
    fn next48(&self) -> u64 {
        let mut state = self.state();
        state.1 = state.1.wrapping_mul(0x5_deec_e66d).wrapping_add(0xb) & 0xffff_ffff_ffff;
        state.1
    }
}
pub fn srand(c: &mut Call) -> Outcome {
    c.runtime.random.state().0 = c.x(0) as u32;
    c.ret(0)
}
pub fn rand(c: &mut Call) -> Outcome {
    let mut state = c.runtime.random.state();
    state.0 = state.0.wrapping_mul(1_103_515_245).wrapping_add(12345);
    let value = u64::from(state.0 >> 1);
    drop(state);
    c.ret(value)
}
pub fn srand48(c: &mut Call) -> Outcome {
    c.runtime.random.state().1 = (u64::from(c.x(0) as u32) << 16) | 0x330e;
    c.ret(0)
}
pub fn lrand48(c: &mut Call) -> Outcome {
    let value = c.runtime.random.next48() >> 17;
    c.ret(value)
}
/// The top 32 bits as a signed number.
pub fn mrand48(c: &mut Call) -> Outcome {
    let value = (c.runtime.random.next48() >> 16) as u32 as i32;
    c.ret_int(value)
}
pub fn drand48(c: &mut Call) -> Outcome {
    let value = c.runtime.random.next48() as f64 / (1u64 << 48) as f64;
    c.ret_d(value)
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::Guest;
    #[test]
    fn matches_posix_drand48_sequence() {
        let guest = Guest::new();
        guest.call("srand48", &[1]);
        // glibc and bionic: srand48(1); mrand48(), mrand48(), lrand48().
        extern "C" {
            fn srand48(seed: std::ffi::c_long);
            fn mrand48() -> std::ffi::c_long;
            fn lrand48() -> std::ffi::c_long;
            fn drand48() -> f64;
        }
        #[cfg(unix)]
        // SAFETY: no pointers; the only test that uses this state.
        unsafe {
            srand48(1);
            for _ in 0..100 {
                assert_eq!(guest.call("mrand48", &[]) as i64, mrand48());
                assert_eq!(guest.call("lrand48", &[]) as i64, lrand48());
                assert_eq!(guest.call_d("drand48", &[]), drand48());
            }
        }
    }
}
