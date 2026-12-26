//! libm: register values in, register values out. The functions themselves
//! are shared with `armr-bionic`.
use crate::call::{Call, Outcome};
use armr_bionic::fpbits::{F32, F64};
use armr_bionic::math::{modf, modff};

pub fn d1(c: &mut Call, run: fn(f64) -> f64) -> Outcome {
    c.ret_d(run(c.d(0)))
}
pub fn f1(c: &mut Call, run: fn(f32) -> f32) -> Outcome {
    c.ret_s(run(c.s(0)))
}
pub fn d2(c: &mut Call, run: fn(f64, f64) -> f64) -> Outcome {
    c.ret_d(run(c.d(0), c.d(1)))
}
pub fn f2(c: &mut Call, run: fn(f32, f32) -> f32) -> Outcome {
    c.ret_s(run(c.s(0), c.s(1)))
}
fn store(c: &Call, register: usize, bytes: &[u8], name: &str) -> Outcome {
    if c.host.write(c.x(register), bytes) {
        Ok(())
    } else {
        Err(format!("{name} output pointer is invalid"))
    }
}
pub fn sincos(c: &mut Call) -> Outcome {
    let (sine, cosine) = c.d(0).sin_cos();
    store(c, 0, &sine.to_le_bytes(), "sincos")?;
    store(c, 1, &cosine.to_le_bytes(), "sincos")
}
pub fn sincosf(c: &mut Call) -> Outcome {
    let (sine, cosine) = c.s(0).sin_cos();
    store(c, 0, &sine.to_le_bytes(), "sincosf")?;
    store(c, 1, &cosine.to_le_bytes(), "sincosf")
}
pub fn frexp(c: &mut Call) -> Outcome {
    let (bits, exponent) = F64.frexp(c.d(0).to_bits());
    store(c, 0, &exponent.to_le_bytes(), "frexp")?;
    c.ret_d(f64::from_bits(bits))
}
pub fn modf_double(c: &mut Call) -> Outcome {
    let (fraction, whole) = modf(c.d(0));
    store(c, 0, &whole.to_le_bytes(), "modf")?;
    c.ret_d(fraction)
}
pub fn modf_float(c: &mut Call) -> Outcome {
    let (fraction, whole) = modff(c.s(0));
    store(c, 0, &whole.to_le_bytes(), "modff")?;
    c.ret_s(fraction)
}
fn scale(c: &mut Call, by: i64) -> Outcome {
    c.ret_d(f64::from_bits(F64.scale(c.d(0).to_bits(), by)))
}
fn scale_float(c: &mut Call, by: i64) -> Outcome {
    let bits = F32.scale(u64::from(c.s(0).to_bits()), by);
    c.ret_s(f32::from_bits(bits as u32))
}
/// `ldexp`, `scalbn`: the exponent is an `int`.
pub fn scalbn(c: &mut Call) -> Outcome {
    scale(c, i64::from(c.x(0) as i32))
}
pub fn scalbnf(c: &mut Call) -> Outcome {
    scale_float(c, i64::from(c.x(0) as i32))
}
/// `scalbln`: the exponent is a 64-bit `long`.
pub fn scalbln(c: &mut Call) -> Outcome {
    scale(c, c.x(0) as i64)
}
pub fn scalblnf(c: &mut Call) -> Outcome {
    scale_float(c, c.x(0) as i64)
}
pub fn nan(c: &mut Call) -> Outcome {
    c.ret_d(f64::NAN)
}
pub fn nanf(c: &mut Call) -> Outcome {
    c.ret_s(f32::NAN)
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::Guest;
    #[test]
    fn scales_and_splits() {
        let guest = Guest::new();
        let mut r = crate::Registers::default();
        r.v[0][0] = 3.0f64.to_bits();
        r.x[0] = 2;
        guest.run("ldexp", &mut r).unwrap();
        assert_eq!(f64::from_bits(r.v[0][0]), 12.0);
        r.v[0][0] = (-2.75f64).to_bits();
        r.x[0] = guest.data;
        guest.run("modf", &mut r).unwrap();
        assert_eq!(f64::from_bits(r.v[0][0]), -0.75);
        assert_eq!(guest.bytes(guest.data, 8), (-2.0f64).to_le_bytes());
        r.v[0][0] = 8.0f64.to_bits();
        guest.run("frexp", &mut r).unwrap();
        assert_eq!(f64::from_bits(r.v[0][0]), 0.5);
        assert_eq!(guest.bytes(guest.data, 4), 4i32.to_le_bytes());
        r.x[0] = 0;
        assert!(guest.run("frexp", &mut r).is_err());
    }
}
