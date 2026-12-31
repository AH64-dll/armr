//! Exact reads of supported immutable Java/Android static fields. JNI member
//! IDs are metadata tokens; possessing one does not establish that arbitrary
//! managed fields exist or authorize fabricated field values.
use super::{
    call_target::{assignable, canonical},
    dispatch::{Call, Reply},
    handles::{GLOBAL_CLASS, LOCAL_CLASS},
    members::Members,
};
type Result<T> = std::result::Result<T, &'static str>;

fn primitive(class: &str, name: &str, sig: &str) -> Option<u64> {
    let value = match (class, name, sig) {
        ("java/lang/Byte", "MIN_VALUE", "B") => i8::MIN as i32 as u32 as u64,
        ("java/lang/Byte", "MAX_VALUE", "B") => i8::MAX as u64,
        ("java/lang/Short", "MIN_VALUE", "S") => i16::MIN as i32 as u32 as u64,
        ("java/lang/Short", "MAX_VALUE", "S") => i16::MAX as u64,
        ("java/lang/Character", "MIN_VALUE", "C") => 0,
        ("java/lang/Character", "MAX_VALUE", "C") => 0xffff,
        ("java/lang/Character", "MIN_HIGH_SURROGATE" | "MIN_SURROGATE", "C") => 0xd800,
        ("java/lang/Character", "MAX_HIGH_SURROGATE", "C") => 0xdbff,
        ("java/lang/Character", "MIN_LOW_SURROGATE", "C") => 0xdc00,
        ("java/lang/Character", "MAX_LOW_SURROGATE" | "MAX_SURROGATE", "C") => 0xdfff,
        ("java/lang/Integer", "MIN_VALUE", "I") => i32::MIN as u32 as u64,
        ("java/lang/Integer", "MAX_VALUE", "I") => i32::MAX as u64,
        ("java/lang/Long", "MIN_VALUE", "J") => i64::MIN as u64,
        ("java/lang/Long", "MAX_VALUE", "J") => i64::MAX as u64,
        ("java/lang/Float", "MIN_VALUE", "F") => 1,
        ("java/lang/Float", "MIN_NORMAL", "F") => f32::MIN_POSITIVE.to_bits() as u64,
        ("java/lang/Float", "MAX_VALUE", "F") => f32::MAX.to_bits() as u64,
        ("java/lang/Float", "POSITIVE_INFINITY", "F") => f32::INFINITY.to_bits() as u64,
        ("java/lang/Float", "NEGATIVE_INFINITY", "F") => f32::NEG_INFINITY.to_bits() as u64,
        ("java/lang/Float", "NaN", "F") => 0x7fc00000,
        ("java/lang/Double", "MIN_VALUE", "D") => 1,
        ("java/lang/Double", "MIN_NORMAL", "D") => f64::MIN_POSITIVE.to_bits(),
        ("java/lang/Double", "MAX_VALUE", "D") => f64::MAX.to_bits(),
        ("java/lang/Double", "POSITIVE_INFINITY", "D") => f64::INFINITY.to_bits(),
        ("java/lang/Double", "NEGATIVE_INFINITY", "D") => f64::NEG_INFINITY.to_bits(),
        ("java/lang/Double", "NaN", "D") => 0x7ff8000000000000,
        ("java/lang/Math" | "java/lang/StrictMath", "PI", "D") => std::f64::consts::PI.to_bits(),
        ("java/lang/Math" | "java/lang/StrictMath", "E", "D") => std::f64::consts::E.to_bits(),
        ("java/lang/Float", "MAX_EXPONENT", "I") => 127,
        ("java/lang/Float", "MIN_EXPONENT", "I") => -126_i32 as u32 as u64,
        ("java/lang/Double", "MAX_EXPONENT", "I") => 1023,
        ("java/lang/Double", "MIN_EXPONENT", "I") => -1022_i32 as u32 as u64,
        ("java/lang/Byte", "SIZE", "I") => 8,
        ("java/lang/Byte", "BYTES", "I") => 1,
        ("java/lang/Short" | "java/lang/Character", "SIZE", "I") => 16,
        ("java/lang/Short" | "java/lang/Character", "BYTES", "I") => 2,
        ("java/lang/Integer" | "java/lang/Float", "SIZE", "I") => 32,
        ("java/lang/Integer" | "java/lang/Float", "BYTES", "I") => 4,
        ("java/lang/Long" | "java/lang/Double", "SIZE", "I") => 64,
        ("java/lang/Long" | "java/lang/Double", "BYTES", "I") => 8,
        (_, _, "I") => super::integer(class, name)? as u32 as u64,
        _ => return None,
    };
    Some(value)
}

pub(crate) fn read(call: &Call<'_>, fields: &Members, field: u64, kind: u32) -> Result<Reply> {
    let member = fields.get(field).ok_or("Invalid JNI static field ID")?;
    if call.thread == 0 || !member.key.is_static || member.backend != 0 {
        return Err("Invalid JNI static field or attachment");
    }
    let declared =
        canonical(std::str::from_utf8(&member.class_name).map_err(|_| "Invalid field class")?);
    let name = std::str::from_utf8(&member.key.name).map_err(|_| "Invalid field name")?;
    let sig = std::str::from_utf8(&member.key.signature).map_err(|_| "Invalid field descriptor")?;
    let token = call
        .store
        .handles
        .get(GLOBAL_CLASS, call.receiver)
        .or_else(|| {
            (call.locals.owner(call.receiver) == call.thread)
                .then(|| call.store.handles.get(LOCAL_CLASS, call.receiver))
                .flatten()
        })
        .filter(|e| e.backend == 0)
        .ok_or("Invalid JNI static class token")?;
    let class = canonical(
        std::str::from_utf8(&token.payload.name).map_err(|_| "Invalid JNI static class type")?,
    );
    if (class == declared && token.identity != member.key.class)
        || (class != declared && !assignable(&class, &declared))
    {
        return Err("JNI static field does not belong to supplied class");
    }
    if kind == 8 {
        if sig != "Ljava/lang/String;" {
            return Err("Unsupported or mismatched static object field");
        }
        return super::string(&declared, name)
            .map(|s| Reply::String(s.into_bytes()))
            .ok_or("Unsupported static String field");
    }
    let expected = ["Z", "B", "C", "S", "I", "J", "F", "D"]
        .get(kind as usize)
        .ok_or("Invalid static field slot")?;
    if *expected != sig {
        return Err("Wrong JNI static field descriptor");
    }
    primitive(&declared, name, sig)
        .map(Reply::Bits)
        .ok_or("Unsupported static primitive field")
}
