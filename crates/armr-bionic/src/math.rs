//! Typed AAPCS64 libm services. Never pass guest pointers to host libraries.
pub(crate) const NAMES: &[&str] = &[
    "acos",
    "asin",
    "atan",
    "cos",
    "cosh",
    "exp",
    "exp2",
    "log",
    "log10",
    "log2",
    "logb",
    "sin",
    "sinh",
    "tan",
    "tanh",
    "acosf",
    "asinf",
    "atanf",
    "cbrtf",
    "cosf",
    "exp2f",
    "expf",
    "log10f",
    "log2f",
    "logf",
    "nearbyintf",
    "sinf",
    "sqrtf",
    "tanf",
    "atan2",
    "fmod",
    "hypot",
    "pow",
    "atan2f",
    "fmodf",
    "hypotf",
    "powf",
    "sincosf",
    "sincos",
    "frexp",
    "ldexp",
    "ldexpf",
    "scalbn",
    "scalbnf",
    "scalbln",
    "scalblnf",
    "modf",
    "modff",
    "nan",
    "nanf",
    "difftime",
    "drand48",
];
#[cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
mod typed {
    use crate::{DispatchError, GuestMemory};
    use armr_cpu::owned::Registers;
    use armr_memory::AddressSpace;
    struct Binary {
        fraction: u32,
        bias: i64,
        exponent: u32,
    }
    const F64: Binary = Binary {
        fraction: 52,
        bias: 1023,
        exponent: 11,
    };
    const F32: Binary = Binary {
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
        fn normalized(&self, bits: u64) -> Option<(u64, i64)> {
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
        fn scale(&self, bits: u64, n: i64) -> u64 {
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
        fn frexp(&self, bits: u64) -> (u64, i32) {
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
    /// Capture output allocation identity before computation. Cross-region
    /// ranges use conservative generation fallback, while pure arithmetic and
    /// same-allocation pointers survive unrelated sibling-thread mappings.
    pub(crate) struct Destinations {
        generation: u64,
        writes: Vec<(u64, usize, Option<armr_memory::MappingKey>)>,
    }
    impl Destinations {
        pub(crate) fn stage(
            name: &str,
            r: &Registers,
            m: &AddressSpace,
        ) -> Result<Self, DispatchError> {
            let p = r.x[0];
            let ranges = match name {
                "sincos" => [Some((p, 8)), Some((r.x[1], 8))],
                "sincosf" => [Some((p, 4)), Some((r.x[1], 4))],
                "frexp" | "modff" => [Some((p, 4)), None],
                "modf" => [Some((p, 8)), None],
                _ => [None, None],
            };
            let mut writes = Vec::new();
            for (a, n) in ranges.into_iter().flatten() {
                GuestMemory::check_write(m, a, n).map_err(DispatchError::GuestMemory)?;
                writes.push((a, n, m.mapping_key(a, n).ok()));
            }
            Ok(Self {
                generation: m.generation(),
                writes,
            })
        }
        pub(crate) fn check(&self, m: &AddressSpace) -> Result<(), DispatchError> {
            for (a, n, k) in &self.writes {
                if !k.as_ref().map_or_else(
                    || self.generation == m.generation(),
                    |key| key.matches(m, *a, *n),
                ) {
                    return Err(DispatchError::GuestMemory(crate::Errno::FAULT));
                }
                GuestMemory::check_write(m, *a, *n).map_err(DispatchError::GuestMemory)?;
            }
            Ok(())
        }
    }
    #[cfg(test)]
    #[test]
    fn exact_destination_receipts_survive_unrelated_but_not_reused_mapping() {
        use armr_memory::Permissions;
        let mut m = AddressSpace::new(16384, 16);
        m.map(0x1000, 64, Permissions::RW, &[]).unwrap();
        let mut r = Registers::default();
        r.x[0] = 0x1000;
        let p = Destinations::stage("frexp", &r, &m).unwrap();
        let pure = Destinations::stage("pow", &r, &m).unwrap();
        m.map(0x2000, 64, Permissions::RW, &[]).unwrap();
        assert!(p.check(&m).is_ok());
        assert!(pure.check(&m).is_ok());
        m.unmap(0x1000).unwrap();
        m.map(0x1000, 64, Permissions::RW, &[]).unwrap();
        assert!(p.check(&m).is_err());
        assert!(pure.check(&m).is_ok());
    }
    pub(crate) struct Prepared {
        result: Option<u64>,
        writes: Vec<(u64, Vec<u8>)>,
    }
    impl Prepared {
        fn double(v: f64) -> Self {
            Self {
                result: Some(v.to_bits()),
                writes: Vec::new(),
            }
        }
        fn float(v: f32) -> Self {
            Self {
                result: Some(u64::from(v.to_bits())),
                writes: Vec::new(),
            }
        }
        fn void() -> Self {
            Self {
                result: None,
                writes: Vec::new(),
            }
        }
        fn write(mut self, addr: u64, bytes: &[u8]) -> Self {
            self.writes.push((addr, bytes.to_vec()));
            self
        }
        pub(crate) fn publish(
            self,
            r: &mut Registers,
            map: &mut AddressSpace,
        ) -> Result<(), DispatchError> {
            // Preflight every output before any byte/register mutation.
            for (a, b) in &self.writes {
                GuestMemory::check_write(map, *a, b.len()).map_err(DispatchError::GuestMemory)?;
            }
            for (a, b) in &self.writes {
                GuestMemory::write(map, *a, b).map_err(DispatchError::GuestMemory)?;
            }
            if let Some(v) = self.result {
                r.v[0] = [v, 0];
            }
            Ok(())
        }
    }
    pub(crate) fn compute(
        name: &str,
        r: &Registers,
        drand: impl FnOnce() -> Result<f64, DispatchError>,
    ) -> Result<Prepared, DispatchError> {
        if r.fpcr != 0 {
            return Err(DispatchError::UnsupportedFpMode);
        }
        let a = f64::from_bits(r.v[0][0]);
        let b = f64::from_bits(r.v[1][0]);
        let x = f32::from_bits(r.v[0][0] as u32);
        let y = f32::from_bits(r.v[1][0] as u32);
        let i = r.x[0] as i32;
        let p = r.x[0];
        let d = Prepared::double;
        let f = Prepared::float;
        Ok(match name {
            "acos" => d(a.acos()),
            "asin" => d(a.asin()),
            "atan" => d(a.atan()),
            "cos" => d(a.cos()),
            "cosh" => d(a.cosh()),
            "exp" => d(a.exp()),
            "exp2" => d(a.exp2()),
            "log" => d(a.ln()),
            "log10" => d(a.log10()),
            "log2" => d(a.log2()),
            "logb" => d(if a == 0.0 {
                f64::NEG_INFINITY
            } else if !a.is_finite() {
                a.abs()
            } else {
                F64.normalized(a.to_bits()).unwrap().1 as f64
            }),
            "sin" => d(a.sin()),
            "sinh" => d(a.sinh()),
            "tan" => d(a.tan()),
            "tanh" => d(a.tanh()),
            "acosf" => f(x.acos()),
            "asinf" => f(x.asin()),
            "atanf" => f(x.atan()),
            "cbrtf" => f(x.cbrt()),
            "cosf" => f(x.cos()),
            "exp2f" => f(x.exp2()),
            "expf" => f(x.exp()),
            "log10f" => f(x.log10()),
            "log2f" => f(x.log2()),
            "logf" => f(x.ln()),
            "nearbyintf" => f(x.round_ties_even()),
            "sinf" => f(x.sin()),
            "sqrtf" => f(x.sqrt()),
            "tanf" => f(x.tan()),
            "atan2" => d(a.atan2(b)),
            "fmod" => d(a % b),
            "hypot" => d(a.hypot(b)),
            "pow" => d(a.powf(b)),
            "atan2f" => f(x.atan2(y)),
            "fmodf" => f(x % y),
            "hypotf" => f(x.hypot(y)),
            "powf" => f(x.powf(y)),
            "sincos" => Prepared::void()
                .write(p, &a.sin().to_le_bytes())
                .write(r.x[1], &a.cos().to_le_bytes()),
            "sincosf" => Prepared::void()
                .write(p, &x.sin().to_le_bytes())
                .write(r.x[1], &x.cos().to_le_bytes()),
            "frexp" => {
                let (bits, e) = F64.frexp(a.to_bits());
                d(f64::from_bits(bits)).write(p, &e.to_le_bytes())
            }
            "ldexp" | "scalbn" | "scalbln" => d(f64::from_bits(F64.scale(
                a.to_bits(),
                if name == "scalbln" {
                    p as i64
                } else {
                    i64::from(i)
                },
            ))),
            "ldexpf" | "scalbnf" | "scalblnf" => f(f32::from_bits(F32.scale(
                u64::from(x.to_bits()),
                if name == "scalblnf" {
                    p as i64
                } else {
                    i64::from(i)
                },
            ) as u32)),
            "modf" => {
                let whole = a.trunc();
                let frac = if a.is_nan() {
                    a
                } else if a == whole {
                    0.0f64.copysign(a)
                } else {
                    a - whole
                };
                d(frac).write(p, &whole.to_le_bytes())
            }
            "modff" => {
                let whole = x.trunc();
                let frac = if x.is_nan() {
                    x
                } else if x == whole {
                    0.0f32.copysign(x)
                } else {
                    x - whole
                };
                f(frac).write(p, &whole.to_le_bytes())
            }
            "nan" => d(f64::NAN),
            "nanf" => f(f32::NAN),
            "difftime" => d((i128::from(r.x[0] as i64) - i128::from(r.x[1] as i64)) as f64),
            "drand48" => d(drand()?),
            _ => return Err(DispatchError::UnknownImport),
        })
    }
}
#[cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
pub(crate) use typed::{compute, Destinations};
