//! Deterministic, non-cryptographic libc PRNG streams (session-owned). These are
//! distinct from true OS entropy used for /dev/urandom and stack guards.
pub(crate) const NAMES: &[&str] = &["srand", "rand", "srand48", "lrand48", "mrand48"];
pub(crate) struct Random {
    state: u32,
    state48: u64,
}
impl Default for Random {
    fn default() -> Self {
        Self {
            state: 1,
            state48: 0x330e,
        }
    }
}
impl Random {
    #[cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
    pub(crate) fn drand48(&mut self) -> f64 {
        self.state48 = self.state48.wrapping_mul(0x5deece66d).wrapping_add(0xb) & 0xffff_ffff_ffff;
        self.state48 as f64 / 281474976710656.0
    }
    pub(crate) fn next(&mut self, name: &str, seed: u64) -> u64 {
        match name {
            "srand" => {
                self.state = seed as u32;
                0
            }
            "rand" => {
                self.state = self.state.wrapping_mul(1103515245).wrapping_add(12345);
                u64::from(self.state >> 1)
            }
            "srand48" => {
                self.state48 = (u64::from(seed as u32) << 16) | 0x330e;
                0
            }
            "lrand48" | "mrand48" => {
                self.state48 =
                    self.state48.wrapping_mul(0x5deece66d).wrapping_add(0xb) & 0xffff_ffff_ffff;
                if name == "lrand48" {
                    self.state48 >> 17
                } else {
                    (self.state48 >> 16) as u32 as i32 as i64 as u64
                }
            }
            _ => unreachable!(),
        }
    }
}
