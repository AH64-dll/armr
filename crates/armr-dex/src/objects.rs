//! Per-launch bounded ordinary app object identity and typed primitive storage.
use crate::{control, invalid, unsupported, Frame, JavaException, Value};
use armr_package::{
    ManagedBody, ManagedFieldKind as K, ManagedObjectClass, ManagedObjectMethod,
    ManagedObjectType as T, ManagedProgram,
};
use armr_types::Result;

const MAX_OBJECTS: usize = 32;
const MAX_CELLS: usize = 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State {
    Allocated,
    Initializing,
    ParentReady,
    Ready,
    Failed,
}
struct Object {
    class: usize,
    state: State,
    cells: Vec<Value>,
}
#[derive(Default)]
pub(super) struct Heap {
    objects: Vec<Object>,
    cells: usize,
}
pub(super) fn is_null(value: Value) -> bool {
    matches!(value, Value::Int(0) | Value::NullBundle | Value::ObjectNull)
}
impl Heap {
    pub fn allocate(&mut self, class: usize, layout: &ManagedObjectClass) -> Result<Value> {
        let n = layout.instance_kinds.len();
        if n > 32 || self.objects.len() >= MAX_OBJECTS || n > MAX_CELLS - self.cells {
            return Err(unsupported("ordinary app object heap budget exhausted"));
        }
        let cells = layout
            .instance_kinds
            .iter()
            .map(|kind| match kind {
                K::Long => Ok(Value::Long(0)),
                K::Int | K::Boolean | K::Byte | K::Char | K::Short => Ok(Value::Int(0)),
                K::View => Err(invalid(
                    "unmodeled reference field in ordinary object layout",
                )),
            })
            .collect::<Result<Vec<_>>>()?;
        let id = self.objects.len();
        self.objects.push(Object {
            class,
            state: State::Allocated,
            cells,
        });
        self.cells += n;
        Ok(Value::Object(id))
    }
    fn object(&self, id: usize, class: usize) -> Result<&Object> {
        self.objects
            .get(id)
            .filter(|o| o.class == class)
            .ok_or_else(|| invalid("ordinary object receiver has wrong exact class or identity"))
    }
    fn object_mut(&mut self, id: usize, class: usize) -> Result<&mut Object> {
        self.objects
            .get_mut(id)
            .filter(|o| o.class == class)
            .ok_or_else(|| invalid("ordinary object receiver has wrong exact class or identity"))
    }
    pub fn begin(&mut self, id: usize, class: usize) -> Result<()> {
        let o = self.object_mut(id, class)?;
        if o.state != State::Allocated {
            return Err(invalid(
                "ordinary object constructor may execute once on an allocated receiver",
            ));
        }
        o.state = State::Initializing;
        Ok(())
    }
    pub fn parent(&mut self, id: usize, class: usize) -> Result<()> {
        let o = self.object_mut(id, class)?;
        if o.state != State::Initializing {
            return Err(invalid(
                "ordinary object Object.<init> requires current exact constructor receiver once",
            ));
        }
        o.state = State::ParentReady;
        Ok(())
    }
    pub fn finish(&mut self, id: usize, class: usize) -> Result<()> {
        let o = self.object_mut(id, class)?;
        if o.state != State::ParentReady {
            return Err(invalid(
                "ordinary object constructor did not execute its exact Object.<init>",
            ));
        }
        o.state = State::Ready;
        Ok(())
    }
    pub fn fail(&mut self, id: usize) {
        if let Some(o) = self.objects.get_mut(id) {
            o.state = State::Failed;
        }
    }
    pub fn ready(&self, id: usize, class: usize) -> Result<()> {
        if self.object(id, class)?.state != State::Ready {
            return Err(invalid("ordinary app object receiver is not initialized"));
        }
        Ok(())
    }
    pub fn class(&self, id: usize) -> Result<usize> {
        let o = self
            .objects
            .get(id)
            .ok_or_else(|| invalid("ordinary object identity is invalid"))?;
        if o.state != State::Ready {
            return Err(invalid("ordinary object reference is not initialized"));
        }
        Ok(o.class)
    }
    pub fn all_ready(&self) -> bool {
        self.objects.iter().all(|o| o.state == State::Ready)
    }

    pub fn typed_value(&self, ty: T, value: Value) -> Result<Value> {
        match (ty, value) {
            (T::Int, v @ Value::Int(_)) => Ok(v),
            (T::Ref(class), Value::Object(id)) => {
                self.ready(id, class)?;
                Ok(value)
            }
            (T::Ref(_), v) if is_null(v) => Ok(Value::ObjectNull),
            _ => Err(invalid(
                "ordinary object argument or result has wrong exact declared type",
            )),
        }
    }

    pub fn field_step(
        &mut self,
        p: &ManagedProgram,
        frame: Frame,
        field: armr_package::ManagedField,
        op: u8,
        w: u16,
        regs: &mut [Value],
    ) -> Result<Option<JavaException>> {
        let armr_package::ManagedField::Object {
            class,
            slot,
            kind,
            access,
        } = field
        else {
            return Err(invalid("not an ordinary object field"));
        };
        let src = usize::from((w >> 8) & 15);
        let receiver = regs
            .get(usize::from(w >> 12))
            .copied()
            .ok_or_else(|| invalid("bad ordinary object field receiver register"))?;
        if is_null(receiver) {
            return Ok(Some(JavaException::NullPointer));
        }
        let Value::Object(id) = receiver else {
            return Err(invalid("ordinary object field needs exact object receiver"));
        };
        let layout = p
            .app_objects
            .get(class)
            .ok_or_else(|| invalid("bad ordinary object layout class"))?;
        if layout.instance_kinds.get(slot) != Some(&kind) {
            return Err(invalid("ordinary object field slot/descriptor mismatch"));
        }
        let o = self.object_mut(id, class)?;
        let constructor_here = frame == Frame::ObjectConstructor(id);
        if o.state != State::Ready && !(constructor_here && o.state == State::ParentReady) {
            return Err(invalid(
                "ordinary object field accessed before initialization",
            ));
        }
        let cell = o
            .cells
            .get_mut(slot)
            .ok_or_else(|| invalid("bad ordinary object field storage"))?;
        if op >= 0x59 {
            if access & 0x10 != 0 && !constructor_here {
                return Err(invalid(
                    "final ordinary object field write outside its exact receiver constructor",
                ));
            }
            let raw = regs
                .get(src)
                .copied()
                .ok_or_else(|| invalid("bad ordinary object field source"))?;
            *cell = match (kind, raw) {
                (K::Long, _) => Value::Long(control::get_long(regs, src as u16)?),
                (K::Int, Value::Int(n)) => Value::Int(n),
                (K::Boolean, Value::Int(n @ (0 | 1))) => Value::Int(n),
                (K::Byte, Value::Int(n)) => Value::Int(i32::from(n as i8)),
                (K::Char, Value::Int(n)) => Value::Int(i32::from(n as u16)),
                (K::Short, Value::Int(n)) => Value::Int(i32::from(n as i16)),
                _ => {
                    return Err(invalid(
                        "incompatible ordinary object primitive field value",
                    ))
                }
            };
        } else if let Value::Long(n) = *cell {
            control::put_long(regs, src as u16, n)?;
        } else {
            *regs
                .get_mut(src)
                .ok_or_else(|| invalid("bad ordinary object field destination"))? = *cell;
        }
        Ok(None)
    }
}

pub(super) fn same_package(left: &str, right: &str) -> bool {
    left.rsplit_once('/')
        .zip(right.rsplit_once('/'))
        .is_some_and(|(a, b)| a.0 == b.0)
}
pub(super) fn accessible(caller: &str, owner: &str, access: u32) -> bool {
    caller == owner || access & 1 != 0 || (access & 2 == 0 && same_package(caller, owner))
}
pub(super) fn body_method<'a>(
    p: &'a ManagedProgram,
    body: &ManagedBody,
) -> Option<&'a ManagedObjectMethod> {
    p.object_methods
        .values()
        .find(|m| std::ptr::eq(&m.body, body))
}
fn type_descriptor(p: &ManagedProgram, ty: T, target: &mut String) -> Result<()> {
    match ty {
        T::Void => target.push('V'),
        T::Int => target.push('I'),
        T::Ref(class) => {
            let c = p
                .app_objects
                .get(class)
                .ok_or_else(|| invalid("invalid exact app reference type"))?;
            target.push('L');
            target.push_str(&c.owner);
            target.push(';');
        }
    }
    Ok(())
}
pub(super) fn validate_metadata(p: &ManagedProgram, allow_jint: bool) -> Result<()> {
    if p.app_objects.is_empty() {
        if !p.object_methods.is_empty() || !p.native_objects.is_empty() {
            return Err(invalid("ordinary object method without object class"));
        }
        return Ok(());
    }
    if allow_jint == p.native_objects.is_empty()
        || !p.activity_bases.is_empty()
        || !p.native_jint.is_empty()
        || p.app_objects.len() > 7
    {
        return Err(invalid(
            "ordinary objects require the exact direct managed or instance-native provider route",
        ));
    }
    let mut names = std::collections::BTreeSet::new();
    let mut slots = p.instance_slots;
    for (class, c) in p.app_objects.iter().enumerate() {
        if c.owner == p.class
            || !same_package(&c.owner, &p.class)
            || !names.insert(&c.owner)
            || !p
                .object_methods
                .values()
                .any(|m| m.class == class && m.constructor)
            || c.instance_kinds.iter().any(|k| *k == K::View)
        {
            return Err(invalid("inconsistent ordinary object class metadata"));
        }
        slots = slots
            .checked_add(c.instance_kinds.len())
            .ok_or_else(|| invalid("ordinary object slot overflow"))?;
    }
    if slots > 32 {
        return Err(invalid(
            "ordinary object aggregate instance slot bound exceeded",
        ));
    }
    for (&id, m) in &p.object_methods {
        let c = p
            .app_objects
            .get(m.class)
            .ok_or_else(|| invalid("object method has invalid class"))?;
        let r = p
            .refs
            .get(id)
            .ok_or_else(|| invalid("object method has invalid reference"))?;
        if r.class != c.owner
            || m.body.owner != c.owner
            || m.body.is_static
            || m.body.private != (m.access & 2 != 0)
            || m.body.inputs != 1 + m.params.len()
            || m.params.len() > 4
            || m.params.contains(&T::Void)
            || m.constructor != (r.name == "<init>")
            || m.constructor && (m.result != T::Void || m.params.iter().any(|t| *t != T::Int))
            || p.helpers.contains_key(&id)
            || p.native_jint.contains(&id)
        {
            return Err(invalid(
                "inconsistent exact ordinary object method metadata",
            ));
        }
        let mut desc = String::from("(");
        for &ty in &m.params {
            type_descriptor(p, ty, &mut desc)?;
        }
        desc.push(')');
        type_descriptor(p, m.result, &mut desc)?;
        if desc != r.signature {
            return Err(invalid("ordinary object method descriptor mismatch"));
        }
        if m.constructor {
            armr_package::verify_managed_object_constructor(&m.body, &p.refs)?;
        }
    }
    if p.native_objects.len() > armr_package::OWNED_STATIC_JINT_MAX_METHODS {
        return Err(invalid("ordinary native binding count exceeded"));
    }
    let mut pairs = std::collections::BTreeSet::new();
    for (&id, m) in &p.native_objects {
        let class = p
            .app_objects
            .get(m.class)
            .ok_or_else(|| invalid("native object owner metadata"))?;
        let r = p
            .refs
            .get(id)
            .ok_or_else(|| invalid("native object method identity"))?;
        if r.class != class.owner
            || armr_package::owned_instance_signature(&r.class, &r.signature) != Some(m.returns_ref)
            || m.access & 0x100 == 0
            || m.access & !(0x100 | 0x7 | 0x10 | 0x1000) != 0
            || (m.access & 7).count_ones() > 1
            || r.name.is_empty()
            || r.name.starts_with('<')
            || !pairs.insert((&r.class, &r.name))
            || p.helpers.contains_key(&id)
            || p.object_methods.contains_key(&id)
        {
            return Err(invalid(
                "inconsistent exact ordinary native method metadata",
            ));
        }
    }
    Ok(())
}
pub(super) fn admit_native_call<'a>(
    p: &'a ManagedProgram,
    caller: &str,
    op: u8,
    id: usize,
    count: usize,
) -> Result<&'a armr_package::ManagedObjectNativeMethod> {
    let m = p
        .native_objects
        .get(&id)
        .ok_or_else(|| invalid("missing native instance declaration"))?;
    let r = p
        .refs
        .get(id)
        .ok_or_else(|| invalid("missing native instance reference"))?;
    let c = p
        .app_objects
        .get(m.class)
        .ok_or_else(|| invalid("missing native instance owner"))?;
    if r.class != c.owner
        || count != 3
        || op != if m.access & 2 != 0 { 0x70 } else { 0x6e }
        || !accessible(caller, &c.owner, m.access)
    {
        return Err(invalid(
            "native instance invocation requires exact owner, opcode, access and count",
        ));
    }
    Ok(m)
}

pub(super) fn admit_call<'a>(
    p: &'a ManagedProgram,
    caller: &str,
    op: u8,
    id: usize,
    count: usize,
) -> Result<&'a ManagedObjectMethod> {
    let m = p
        .object_methods
        .get(&id)
        .ok_or_else(|| invalid("missing exact ordinary object method"))?;
    let c = p
        .app_objects
        .get(m.class)
        .ok_or_else(|| invalid("ordinary object method class missing"))?;
    let r = p
        .refs
        .get(id)
        .ok_or_else(|| invalid("ordinary object method reference missing"))?;
    let required = if m.constructor || m.access & 2 != 0 {
        0x70
    } else {
        0x6e
    };
    if r.class != c.owner
        || m.body.owner != c.owner
        || m.body.is_static
        || op != required
        || count != m.body.inputs
        || count != m.params.len() + 1
        || !accessible(caller, &c.owner, m.access)
    {
        return Err(invalid(
            "ordinary object call requires exact owner, opcode, access and argument count",
        ));
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_identity_and_exact_constructor_state() {
        let class = ManagedObjectClass {
            owner: "test/Counter".into(),
            instance_kinds: vec![K::Int],
        };
        let mut heap = Heap::default();
        let Value::Object(a) = heap.allocate(0, &class).unwrap() else {
            panic!("wrong kind");
        };
        let Value::Object(b) = heap.allocate(0, &class).unwrap() else {
            panic!("wrong kind");
        };
        assert_ne!(a, b);
        assert!(heap.ready(a, 0).is_err());
        assert!(heap.parent(a, 0).is_err());
        assert!(heap.begin(a, 1).is_err());
        heap.begin(a, 0).unwrap();
        heap.parent(a, 0).unwrap();
        heap.finish(a, 0).unwrap();
        assert!(heap.begin(a, 0).is_err());
        assert!(heap.ready(a, 1).is_err());
        assert!(
            matches!(heap.typed_value(T::Ref(0),Value::Object(a)).unwrap(),Value::Object(id) if id==a)
        );
        assert!(heap.typed_value(T::Ref(0), Value::Object(b)).is_err());
        assert!(matches!(
            heap.typed_value(T::Ref(0), Value::Int(0)).unwrap(),
            Value::ObjectNull
        ));
        assert!(!heap.all_ready());
        heap.begin(b, 0).unwrap();
        heap.parent(b, 0).unwrap();
        heap.finish(b, 0).unwrap();
        assert!(heap.all_ready());
    }
    #[test]
    fn object_heap_is_bounded_and_failed_identity_never_reused() {
        let class = ManagedObjectClass {
            owner: "test/Counter".into(),
            instance_kinds: vec![K::Int; 32],
        };
        let mut heap = Heap::default();
        for _ in 0..32 {
            heap.allocate(0, &class).unwrap();
        }
        heap.fail(0);
        assert!(heap.begin(0, 0).is_err());
        assert!(heap.allocate(0, &class).is_err());
        assert!(!heap.all_ready());
    }
}
