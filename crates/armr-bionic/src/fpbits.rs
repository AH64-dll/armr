//! Bit-exact floating-point decomposition and scaling. No host libm calls, so
//! results are the same on every host.
/// Layout of one IEEE 754 binary interchange format.
pub struct Binary {
    fraction: u32,
    bias: i64,
    exponent: u32,
}
pub const F64: Binary = Binary {
    fraction: 52,
    bias: 1023,
    exponent: 11,
};
pub const F32: Binary = Binary {
    fraction: 23,
    bias: 127,
    exponent: 8,
};
impl Binary {
    fn frac_mask(&self) -> u64 {
        (1 << self.fraction) - 1
    }
    fn exp_max(&self) -> u64 {
        (1 << self.exponent) - 1
    }
    fn sign(&self, bits: u64) -> u64 {
        bits & (1 << (self.fraction + self.exponent))
    }
    /// Significand with its leading one explicit, and the unbiased exponent.
    /// None for zero, infinity and NaN.
    pub fn normalized(&self, bits: u64) -> Option<(u64, i64)> {
        let e = (bits >> self.fraction) & self.exp_max();
        let f = bits & self.frac_mask();
        if e == self.exp_max() || (e == 0 && f == 0) {
            return None;
        }
        if e != 0 {
            Some((f | (1 << self.fraction), e as i64 - self.bias))
        } else {
            let sh = self.fraction + 1 - (64 - f.leading_zeros());
            Some((f << sh, 1 - self.bias - i64::from(sh)))
        }
    }
    // Integer-only significand normalization and one tie-even rounding
    // step at the final target width, including subnormal boundaries.
    pub fn scale(&self, bits: u64, n: i64) -> u64 {
        let Some((sig, exponent)) = self.normalized(bits) else {
            return bits;
        };
        let e = i128::from(exponent) + i128::from(n) + i128::from(self.bias);
        let sign = self.sign(bits);
        if e >= i128::from(self.exp_max()) {
            return sign | (self.exp_max() << self.fraction);
        }
        if e > 0 {
            return sign | ((e as u64) << self.fraction) | (sig & self.frac_mask());
        }
        let shift = 1 - e;
        if shift > i128::from(self.fraction + 1) {
            return sign;
        }
        let sh = shift as u32;
        let q = sig >> sh;
        let remainder = sig & ((1 << sh) - 1);
        let half = 1 << (sh - 1);
        sign | (q + u64::from(remainder > half || (remainder == half && q & 1 != 0)))
    }
    pub fn frexp(&self, bits: u64) -> (u64, i32) {
        match self.normalized(bits) {
            Some((sig, e)) => (
                self.sign(bits)
                    | (((self.bias - 1) as u64) << self.fraction)
                    | (sig & self.frac_mask()),
                (e + 1) as i32,
            ),
            None => (bits, 0),
        }
    }
}
