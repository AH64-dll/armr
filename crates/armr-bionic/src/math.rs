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
/// A libm function that only maps register values to a register value.
#[derive(Clone, Copy)]
pub enum Operation {
    Double(fn(f64) -> f64),
    Float(fn(f32) -> f32),
    Double2(fn(f64, f64) -> f64),
    Float2(fn(f32, f32) -> f32),
}
/// The pure libm function `name`; None when it uses pointers or integers.
pub fn operation(name: &str) -> Option<Operation> {
    use Operation::*;
    Some(match name {
        "acos" => Double(f64::acos),
        "asin" => Double(f64::asin),
        "atan" => Double(f64::atan),
        "cos" => Double(f64::cos),
        "cosh" => Double(f64::cosh),
        "exp" => Double(f64::exp),
        "exp2" => Double(f64::exp2),
        "log" => Double(f64::ln),
        "log10" => Double(f64::log10),
        "log2" => Double(f64::log2),
        "logb" => Double(logb),
        "sin" => Double(f64::sin),
        "sinh" => Double(f64::sinh),
        "tan" => Double(f64::tan),
        "tanh" => Double(f64::tanh),
        "acosf" => Float(f32::acos),
        "asinf" => Float(f32::asin),
        "atanf" => Float(f32::atan),
        "cbrtf" => Float(f32::cbrt),
        "cosf" => Float(f32::cos),
        "exp2f" => Float(f32::exp2),
        "expf" => Float(f32::exp),
        "log10f" => Float(f32::log10),
        "log2f" => Float(f32::log2),
        "logf" => Float(f32::ln),
        "nearbyintf" => Float(f32::round_ties_even),
        "sinf" => Float(f32::sin),
        "sqrtf" => Float(f32::sqrt),
        "tanf" => Float(f32::tan),
        "atan2" => Double2(f64::atan2),
        "fmod" => Double2(|a, b| a % b),
        "hypot" => Double2(f64::hypot),
        "pow" => Double2(f64::powf),
        "atan2f" => Float2(f32::atan2),
        "fmodf" => Float2(|a, b| a % b),
        "hypotf" => Float2(f32::hypot),
        "powf" => Float2(f32::powf),
        _ => return None,
    })
}
pub fn logb(a: f64) -> f64 {
    match crate::fpbits::F64.normalized(a.to_bits()) {
        Some((_, exponent)) => exponent as f64,
        None if a == 0.0 => f64::NEG_INFINITY,
        None => a.abs(),
    }
}
/// Fraction and whole part, both with the sign of `a`.
pub fn modf(a: f64) -> (f64, f64) {
    let whole = a.trunc();
    if a.is_nan() {
        (a, whole)
    } else if a == whole {
        (0.0f64.copysign(a), whole)
    } else {
        (a - whole, whole)
    }
}
pub fn modff(a: f32) -> (f32, f32) {
    let whole = a.trunc();
    if a.is_nan() {
        (a, whole)
    } else if a == whole {
        (0.0f32.copysign(a), whole)
    } else {
        (a - whole, whole)
    }
}
#[cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
mod typed {
    use super::{modf, modff, operation, Operation};
    use crate::fpbits::{F32, F64};
    use crate::{DispatchError, GuestMemory};
    use armr_cpu::owned::Registers;
    use armr_memory::AddressSpace;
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
        match operation(name) {
            Some(Operation::Double(run)) => return Ok(d(run(a))),
            Some(Operation::Float(run)) => return Ok(f(run(x))),
            Some(Operation::Double2(run)) => return Ok(d(run(a, b))),
            Some(Operation::Float2(run)) => return Ok(f(run(x, y))),
            None => {}
        }
        Ok(match name {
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
                let (frac, whole) = modf(a);
                d(frac).write(p, &whole.to_le_bytes())
            }
            "modff" => {
                let (frac, whole) = modff(x);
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
