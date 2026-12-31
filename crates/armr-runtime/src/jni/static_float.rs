//! Exact Java scalar methods supported by the offline native guest VM.
//! Do not return a plausible number for an unknown app/framework method.
use super::{members::Members, reference};
use armr_jni::abi::{method_signature, read_jvalues, read_varargs, ReadGuest};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// JNI float/double bits, including signed zero, reach V0 unchanged.
/// All overloads use the declaring class and full descriptor.
pub(super) fn evaluate(class: &str, name: &str, sig: &str, args: &[u64]) -> Option<u64> {
    let a = *args.first()?;
    match (class, name, sig) {
        ("java/lang/Float", "intBitsToFloat", "(I)F") => return Some(a & u32::MAX as u64),
        ("java/lang/Double", "longBitsToDouble", "(J)D") => return Some(a),
        ("java/lang/Math" | "java/lang/StrictMath", _, _) => {}
        _ => return None,
    }
    macro_rules! math {
        ($ty:ty, $bits:ty, $a:expr, $sign:expr) => {{
            let a = $a as $bits;
            let x = <$ty>::from_bits(a);
            let out = match (name, sig) {
                ("abs", "(F)F" | "(D)D") => a & !$sign,
                ("min" | "max", "(FF)F" | "(DD)D") => {
                    let b = *args.get(1)? as $bits;
                    let y = <$ty>::from_bits(b);
                    if x.is_nan() {
                        a
                    } else if y.is_nan() {
                        b
                    } else if x == 0.0 && y == 0.0 {
                        if name == "min" {
                            a | b
                        } else {
                            a & b
                        }
                    } else if (name == "min" && x <= y) || (name == "max" && x >= y) {
                        a
                    } else {
                        b
                    }
                }
                _ => return None,
            };
            Some(out as u64)
        }};
    }
    match sig {
        "(F)F" | "(FF)F" => math!(f32, u32, a, 1u32 << 31),
        "(D)D" | "(DD)D" => math!(f64, u64, a, 1u64 << 63),
        _ => None,
    }
}

// Native validates the JNIEnv, class handle and declaring method under
// its VM lock. A-form reads actual jvalues; only V/direct promote floats.
pub(crate) fn dispatch(
    methods: &Members,
    mem: &impl ReadGuest,
    method: u64,
    args: u64,
    a_form: i32,
    double_result: i32,
    out: &mut u64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(m) = methods.get(method) else {
            return 0;
        };
        if !m.key.is_static {
            return 0;
        }
        let (Ok(class), Ok(name), Ok(sig)) = (
            std::str::from_utf8(&m.class_name),
            std::str::from_utf8(&m.key.name),
            std::str::from_utf8(&m.key.signature),
        ) else {
            return 0;
        };
        let class = reference::normalize(class);
        let Ok(signature) = method_signature(sig, true) else {
            return 0;
        };
        if signature.returns != if double_result != 0 { "D" } else { "F" } {
            return 0;
        }
        // Restrict reads to supported signatures before borrowing guest data.
        if evaluate(class, name, sig, &[0, 0]).is_none() {
            return 0;
        }
        let raw = if a_form != 0 {
            read_jvalues(mem, args, &signature)
        } else {
            read_varargs(mem, args, &signature)
        };
        let Ok(raw) = raw else { return -1 };
        let mut bits = [0; 2];
        // The supported signatures are one/two primitives, selected above.
        if raw.len() > bits.len() {
            return -1;
        }
        for (slot, value) in bits.iter_mut().zip(raw) {
            *slot = value.bits;
        }
        match evaluate(class, name, sig, &bits) {
            Some(bits) => {
                *out = bits;
                1
            }
            None => 0,
        }
    }))
    .unwrap_or(-1)
}
