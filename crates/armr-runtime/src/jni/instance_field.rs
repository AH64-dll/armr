//! Instance field provenance and supported mutable value state. JNI tokens
//! are metadata, not authority to read arbitrary DEX objects. Null receiver
//! raises NPE; foreign, wrong descriptor and wrong-class refs are refused.
use super::{
    call_target::{assignable, canonical},
    dispatch::Reply,
    handles::{GLOBAL_OBJECT, LOCAL_OBJECT},
    locals::Locals,
    members::Members,
    payload::Store,
};
use crate::files::Files;
type Result<T> = std::result::Result<T, &'static str>;
const UNAVAILABLE: Reply = Reply::Throw(
    "java/lang/UnsupportedOperationException",
    "No supported instance field value for this compatibility object",
);
pub(crate) struct FieldRequest {
    pub thread: u64,
    pub receiver: u64,
    pub field: u64,
    pub kind: u32,
    pub write: bool,
    pub bits: u64,
}
pub(crate) fn execute(
    store: &mut Store,
    locals: &Locals,
    fields: &Members,
    files: Option<&Files>,
    request: FieldRequest,
) -> Result<Reply> {
    let FieldRequest {
        thread,
        receiver,
        field,
        kind,
        write,
        bits,
    } = request;
    let member = fields.get(field).ok_or("Invalid JNI instance field ID")?;
    if thread == 0 || member.key.is_static || member.backend != 0 {
        return Err("Invalid JNI instance field or attachment");
    }
    let class =
        canonical(std::str::from_utf8(&member.class_name).map_err(|_| "Invalid field class")?);
    let name = std::str::from_utf8(&member.key.name).map_err(|_| "Invalid field name")?;
    let sig = std::str::from_utf8(&member.key.signature).map_err(|_| "Invalid field descriptor")?;
    let correct = if kind == 8 {
        sig.starts_with('L') || sig.starts_with('[')
    } else {
        ["Z", "B", "C", "S", "I", "J", "F", "D"]
            .get(kind as usize)
            .is_some_and(|s| *s == sig)
    };
    if !correct {
        return Err("Wrong JNI instance field descriptor");
    }
    if receiver == 0 {
        return Ok(Reply::Throw(
            "java/lang/NullPointerException",
            "Null JNI field receiver",
        ));
    }
    let object = store
        .handles
        .get(GLOBAL_OBJECT, receiver)
        .or_else(|| {
            (locals.owner(receiver) == thread)
                .then(|| store.handles.get(LOCAL_OBJECT, receiver))
                .flatten()
        })
        .filter(|e| e.backend == 0)
        .ok_or("Invalid or foreign JNI field receiver")?;
    let actual = std::str::from_utf8(&object.payload.name).map_err(|_| "Invalid object type")?;
    if !assignable(actual, &class) {
        return Err("JNI field receiver is not assignable to declaring class");
    }
    let identity = object.identity;
    if matches!(sig, "I" | "F") {
        let mut value = bits as u32;
        if super::value_geometry::field(
            store,
            locals,
            fields,
            thread,
            receiver,
            field,
            kind == 6,
            write,
            &mut value,
        )? {
            return Ok(Reply::Bits(u64::from(value)));
        }
    }
    if write {
        return Ok(UNAVAILABLE);
    }
    let package = super::package_info::field(store, files, identity, &class, name, sig)?;
    if !matches!(package, Reply::Unmatched) {
        return Ok(package);
    }
    if class == "android/content/res/Configuration" && name == "orientation" && sig == "I" {
        return Ok(match store.text(identity) {
            [b'C', b'F', b'G', 1, value @ (1 | 2)] => Reply::Bits(u64::from(*value)),
            _ => UNAVAILABLE,
        });
    }
    if class == "android/util/DisplayMetrics" {
        if sig == "I" {
            if let [b'D', b'M', b'1', w0, w1, w2, w3, h0, h1, h2, h3] = store.text(identity) {
                let value = match name {
                    "widthPixels" | "noncompatWidthPixels" => {
                        Some(u32::from_le_bytes([*w0, *w1, *w2, *w3]))
                    }
                    "heightPixels" | "noncompatHeightPixels" => {
                        Some(u32::from_le_bytes([*h0, *h1, *h2, *h3]))
                    }
                    _ => None,
                };
                if let Some(value) = value {
                    return Ok(Reply::Bits(u64::from(value)));
                }
            }
        }
        if let Some(value) = super::display_metrics::field(name, sig) {
            return Ok(Reply::Bits(u64::from(value)));
        }
    }
    // No arbitrary object construction or zero-valued getter fallback.
    // The known modeled field/value subset must be explicit.
    Ok(UNAVAILABLE)
}
