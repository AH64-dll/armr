//! Android Rect / Point values. Mutable fields belong to object identity,
//! not the current JNI alias, class, or display. No arbitrary Java fields.
use super::{
    handles::{Entry, GLOBAL_CLASS, GLOBAL_OBJECT, LOCAL_CLASS, LOCAL_OBJECT},
    locals::Locals,
    members::Members,
    payload::{Payload, Store},
    reference,
};
use crate::heap::Heap;
use armr_jni::abi::{method_signature, read_jvalues, read_varargs, ReadGuest};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    Point,
    PointF,
    Rect,
    RectF,
}
impl Shape {
    fn from_type(name: &str) -> Option<Self> {
        Some(match reference::normalize(name) {
            "android/graphics/Point" => Self::Point,
            "android/graphics/PointF" => Self::PointF,
            "android/graphics/Rect" => Self::Rect,
            "android/graphics/RectF" => Self::RectF,
            _ => return None,
        })
    }
    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Point | Self::PointF => &["x", "y"],
            _ => &["left", "top", "right", "bottom"],
        }
    }
    fn float(self) -> bool {
        matches!(self, Self::PointF | Self::RectF)
    }
    fn coordinate_signature(self) -> &'static str {
        match self {
            Self::Point => "(II)V",
            Self::PointF => "(FF)V",
            Self::Rect => "(IIII)V",
            Self::RectF => "(FFFF)V",
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Value {
    shape: Shape,
    fields: [u32; 4],
}
fn lookup<'a>(
    store: &'a Store,
    locals: &Locals,
    thread: u64,
    handle: u64,
    class: bool,
) -> Option<&'a Entry<Payload>> {
    if thread == 0 || handle == 0 {
        return None;
    }
    let (local, global) = if class {
        (LOCAL_CLASS, GLOBAL_CLASS)
    } else {
        (LOCAL_OBJECT, GLOBAL_OBJECT)
    };
    store.handles.get(global, handle).or_else(|| {
        (locals.owner(handle) == thread)
            .then(|| store.handles.get(local, handle))
            .flatten()
    })
}
#[allow(clippy::too_many_arguments)]
fn initial_fields(
    store: &Store,
    locals: &Locals,
    mem: &impl ReadGuest,
    thread: u64,
    shape: Shape,
    sig: &str,
    args: u64,
    a_form: bool,
) -> Result<[u32; 4], &'static str> {
    let copy_shape = match (shape, sig) {
        (Shape::Point, "(Landroid/graphics/Point;)V") => Some(Shape::Point),
        (Shape::PointF, "(Landroid/graphics/Point;)V") => Some(Shape::Point),
        (Shape::Rect, "(Landroid/graphics/Rect;)V") => Some(Shape::Rect),
        (Shape::RectF, "(Landroid/graphics/Rect;)V") => Some(Shape::Rect),
        (Shape::RectF, "(Landroid/graphics/RectF;)V") => Some(Shape::RectF),
        _ => None,
    };
    let mut fields = [0; 4];
    if sig != "()V" {
        if copy_shape.is_none() && sig != shape.coordinate_signature() {
            return Err("unsupported value constructor");
        }
        let sig = method_signature(sig, false).map_err(|_| "invalid constructor signature")?;
        let raw = if a_form {
            read_jvalues(mem, args, &sig)
        } else {
            read_varargs(mem, args, &sig)
        }
        .map_err(|_| "unreadable constructor arguments")?;
        if let Some(source_shape) = copy_shape {
            let src =
                lookup(store, locals, thread, raw[0].bits, false).ok_or("invalid copy source")?;
            let Some(value) = store
                .geometry_values
                .get(&src.identity)
                .filter(|v| v.shape == source_shape)
            else {
                return Err("incompatible geometry copy");
            };
            fields = value.fields;
            if shape.float() && !source_shape.float() {
                for b in &mut fields {
                    *b = (*b as i32 as f32).to_bits();
                }
            }
        } else {
            for (to, from) in fields.iter_mut().zip(raw) {
                *to = from.bits as u32;
            }
        }
    }
    Ok(fields)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn construct(
    store: &mut Store,
    locals: &mut Locals,
    heap: &Heap,
    members: &Members,
    mem: &impl ReadGuest,
    thread: u64,
    class: u64,
    method: u64,
    args: u64,
    a_form: bool,
) -> Result<Option<u64>, &'static str> {
    let Some(m) = members.get(method) else {
        return Ok(None);
    };
    let ty = std::str::from_utf8(&m.class_name).map_err(|_| "invalid value class")?;
    let Some(shape) = Shape::from_type(ty) else {
        return Ok(None);
    };
    let class = lookup(store, locals, thread, class, true).ok_or("invalid class reference")?;
    if class.backend != 0
        || !reference::matches(std::str::from_utf8(&class.payload.name).unwrap_or(""), ty)
        || m.key.is_static
        || m.key.name.as_ref() != b"<init>"
    {
        return Err("invalid geometry constructor");
    }
    let sig = std::str::from_utf8(&m.key.signature).map_err(|_| "invalid constructor signature")?;
    let fields = initial_fields(store, locals, mem, thread, shape, sig, args, a_form)?;
    let handle = reference::local_object(store, locals, heap, thread, method, ty)
        .ok_or("geometry allocation failed")?;
    store
        .geometry_values
        .insert(handle, Value { shape, fields });
    Ok(Some(handle))
}

/// Only real supported value objects can be allocated with Java's default
/// zero fields before their explicit constructor; arbitrary DEX allocation
/// is not an executable backend.
pub(crate) fn allocate_value(
    store: &mut Store,
    locals: &mut Locals,
    heap: &Heap,
    thread: u64,
    class: u64,
) -> Result<super::dispatch::Reply, &'static str> {
    use super::dispatch::Reply;
    let entry = lookup(store, locals, thread, class, true).ok_or("invalid allocation class")?;
    if entry.backend != 0 {
        return Err("foreign allocation class");
    }
    let name = super::call_target::canonical(
        std::str::from_utf8(&entry.payload.name)
            .map_err(|_| "invalid allocation class metadata")?,
    );
    let shape = Shape::from_type(&name);
    if shape.is_none() && name != "java/lang/Object" {
        return Ok(Reply::Throw(
            "java/lang/UnsupportedOperationException",
            "AllocObject requires a modeled concrete value class",
        ));
    }
    let Some(handle) = reference::local_object(store, locals, heap, thread, 0, &name) else {
        return Ok(Reply::Throw(
            "java/lang/OutOfMemoryError",
            "AllocObject storage unavailable",
        ));
    };
    if let Some(shape) = shape {
        store.geometry_values.insert(
            handle,
            Value {
                shape,
                fields: [0; 4],
            },
        );
    }
    Ok(Reply::Bits(handle))
}
/// Exact geometry constructor on an already allocated/owned value. Changes
/// only the existing identity; copies and aliases remain normal Java values.
pub(crate) fn construct_existing<M: super::arrays::Memory + ReadGuest>(
    session: &mut super::stateful::Session<'_, M>,
    declared: &str,
    sig: &str,
    a_form: bool,
) -> Result<Option<super::dispatch::Reply>, &'static str> {
    use super::dispatch::Reply;
    let Some(shape) = Shape::from_type(declared) else {
        return Ok(None);
    };
    let entry = lookup(
        session.store,
        session.locals,
        session.thread,
        session.receiver,
        false,
    )
    .ok_or("invalid geometry receiver")?;
    if entry.backend != 0
        || !reference::matches(
            std::str::from_utf8(&entry.payload.name).unwrap_or(""),
            declared,
        )
    {
        return Err("invalid geometry constructor receiver");
    }
    let identity = entry.identity;
    if !session
        .store
        .geometry_values
        .get(&identity)
        .is_some_and(|v| v.shape == shape)
    {
        return Err("missing owned geometry value");
    }
    let fields = initial_fields(
        session.store,
        session.locals,
        session.mem,
        session.thread,
        shape,
        sig,
        session.args,
        a_form,
    )?;
    session
        .store
        .geometry_values
        .insert(identity, Value { shape, fields });
    Ok(Some(Reply::Bits(0)))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn field(
    store: &mut Store,
    locals: &Locals,
    members: &Members,
    thread: u64,
    receiver: u64,
    field: u64,
    float: bool,
    write: bool,
    bits: &mut u32,
) -> Result<bool, &'static str> {
    let Some(m) = members.get(field) else {
        return Err("unknown field");
    };
    let ty = std::str::from_utf8(&m.class_name).unwrap_or("");
    let Some(shape) = Shape::from_type(ty) else {
        return Ok(false);
    };
    if m.key.is_static
        || shape.float() != float
        || m.key.signature.as_ref() != if float { b"F" } else { b"I" }
    {
        return Err("wrong field kind");
    }
    let Some(index) = shape
        .fields()
        .iter()
        .position(|f| f.as_bytes() == m.key.name.as_ref())
    else {
        return Err("unknown geometry field");
    };
    let receiver =
        lookup(store, locals, thread, receiver, false).ok_or("invalid geometry receiver")?;
    if receiver.backend != 0
        || !reference::matches(
            std::str::from_utf8(&receiver.payload.name).unwrap_or(""),
            ty,
        )
    {
        return Err("incompatible geometry receiver");
    }
    let id = receiver.identity;
    let Some(value) = store
        .geometry_values
        .get_mut(&id)
        .filter(|v| v.shape == shape)
    else {
        return Err("missing geometry state");
    };
    if write {
        value.fields[index] = *bits;
    } else {
        *bits = value.fields[index];
    }
    Ok(true)
}
