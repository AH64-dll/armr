//! Per-launch bounded ordinary app identity and one typed primitive/reference heap.
use crate::{control, invalid, unsupported, Frame, JavaException, OwnedObjectId, Value};
use armr_package::{
    ManagedBody, ManagedFieldKind as K, ManagedObjectClass, ManagedObjectField,
    ManagedObjectMethod, ManagedObjectType as T, ManagedProgram,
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
    generation: u64,
}
pub(super) fn is_null(value: Value) -> bool {
    matches!(value, Value::Int(0) | Value::NullBundle | Value::ObjectNull)
}
impl Heap {
    pub(super) fn native_id(&mut self, index: usize) -> Result<OwnedObjectId> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.class(index)?;
        if self.generation == 0 {
            self.generation = NEXT
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |x| x.checked_add(1))
                .map_err(|_| unsupported("managed launch identity namespace exhausted"))?;
        }
        Ok(OwnedObjectId {
            index,
            generation: self.generation,
        })
    }
    pub fn allocate(&mut self, class: usize, layout: &ManagedObjectClass) -> Result<Value> {
        let n = layout.instance_fields.len();
        if n > 32 || self.objects.len() >= MAX_OBJECTS || n > MAX_CELLS - self.cells {
            return Err(unsupported("ordinary app object heap budget exhausted"));
        }
        let cells = layout
            .instance_fields
            .iter()
            .map(|field| match field.kind {
                K::Long => Ok(Value::Long(0)),
                K::Int | K::Boolean | K::Byte | K::Char | K::Short => Ok(Value::Int(0)),
                K::ObjectRef(_) => Ok(Value::ObjectNull),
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

    /// One shared cell location and type check for both DEX and scoped JNI.
    fn declared_field(
        p: &ManagedProgram,
        class: usize,
        slot: usize,
    ) -> Result<&ManagedObjectField> {
        p.app_objects
            .get(class)
            .and_then(|c| c.instance_fields.get(slot))
            .ok_or_else(|| invalid("bad ordinary object field declaration"))
    }
    fn validate_receiver(&self, id: usize, class: usize, constructor_here: bool) -> Result<()> {
        let object = self.object(id, class)?;
        if object.state != State::Ready && !(constructor_here && object.state == State::ParentReady)
        {
            return Err(invalid(
                "ordinary object field accessed before initialization",
            ));
        }
        Ok(())
    }
    fn normalize_cell(&self, kind: K, raw: Value) -> Result<Value> {
        match (kind, raw) {
            (K::Long, Value::Long(n)) => Ok(Value::Long(n)),
            (K::Int, Value::Int(n)) => Ok(Value::Int(n)),
            (K::Boolean, Value::Int(n @ (0 | 1))) => Ok(Value::Int(n)),
            (K::Byte, Value::Int(n)) => Ok(Value::Int(i32::from(n as i8))),
            (K::Char, Value::Int(n)) => Ok(Value::Int(i32::from(n as u16))),
            (K::Short, Value::Int(n)) => Ok(Value::Int(i32::from(n as i16))),
            (K::ObjectRef(class), value) => self.typed_value(T::Ref(class), value),
            _ => Err(invalid(
                "incompatible ordinary object field value or exact reference type",
            )),
        }
    }
    fn read_field(
        &self,
        p: &ManagedProgram,
        id: usize,
        field: OwnedFieldId,
        constructor_here: bool,
    ) -> Result<Value> {
        let declared = Self::declared_field(p, field.class, field.slot)?;
        if declared.kind != field.kind || field.generation != self.generation {
            return Err(invalid(
                "ordinary object field kind or launch identity mismatch",
            ));
        }
        self.validate_receiver(id, field.class, constructor_here)?;
        let raw = *self
            .object(id, field.class)?
            .cells
            .get(field.slot)
            .ok_or_else(|| invalid("bad ordinary object field storage"))?;
        self.normalize_cell(field.kind, raw)
    }
    fn write_field(
        &mut self,
        p: &ManagedProgram,
        id: usize,
        field: OwnedFieldId,
        raw: Value,
        constructor_here: bool,
    ) -> Result<()> {
        let declared = Self::declared_field(p, field.class, field.slot)?;
        if declared.kind != field.kind || field.generation != self.generation {
            return Err(invalid(
                "ordinary object field kind or launch identity mismatch",
            ));
        }
        self.validate_receiver(id, field.class, constructor_here)?;
        if declared.access & 0x10 != 0 && !constructor_here {
            return Err(invalid(
                "final ordinary object field write outside its exact receiver constructor",
            ));
        }
        // Validate referenced class/state before acquiring the mutable cell.
        let value = self.normalize_cell(field.kind, raw)?;
        *self
            .object_mut(id, field.class)?
            .cells
            .get_mut(field.slot)
            .ok_or_else(|| invalid("bad ordinary object field storage"))? = value;
        Ok(())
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
        let declared = Self::declared_field(p, class, slot)?;
        if declared.kind != kind || declared.access != access {
            return Err(invalid("ordinary object field slot/descriptor mismatch"));
        }
        let field = OwnedFieldId {
            class,
            slot,
            kind,
            generation: self.generation,
        };
        let constructor_here = frame == Frame::ObjectConstructor(id);
        if op >= 0x59 {
            let raw = if kind == K::Long {
                Value::Long(control::get_long(regs, src as u16)?)
            } else {
                *regs
                    .get(src)
                    .ok_or_else(|| invalid("bad ordinary object field source"))?
            };
            self.write_field(p, id, field, raw, constructor_here)?;
        } else {
            let raw = self.read_field(p, id, field, constructor_here)?;
            if let Value::Long(n) = raw {
                control::put_long(regs, src as u16, n)?;
            } else {
                *regs
                    .get_mut(src)
                    .ok_or_else(|| invalid("bad ordinary object field destination"))? = raw;
            }
        }
        Ok(None)
    }
}

/// Exact field identity, minted from selected declaration metadata. Never a
/// guest jfieldID or host address; the native scope maps its own opaque token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnedFieldId {
    generation: u64,
    class: usize,
    slot: usize,
    kind: K,
}
impl OwnedFieldId {
    pub fn kind(self) -> K {
        self.kind
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeFieldValue {
    Int(i32),
    Long(i64),
    Ref(Option<OwnedObjectId>),
}

/// Synchronous capability borrowed from the interpreter during one native
/// invocation. Its read/write methods are the very same heap cell methods
/// used by DEX. No native mirror, raw heap pointer or lifetime escape.
pub struct OwnedFields<'a> {
    program: &'a ManagedProgram,
    heap: &'a mut Heap,
    exposed: std::collections::BTreeSet<OwnedObjectId>,
}
impl<'a> OwnedFields<'a> {
    pub(super) fn new(
        program: &'a ManagedProgram,
        heap: &'a mut Heap,
        receiver: OwnedObjectId,
        argument: Option<OwnedObjectId>,
    ) -> Self {
        Self {
            program,
            heap,
            exposed: std::iter::once(receiver).chain(argument).collect(),
        }
    }
    pub fn exposed(&self) -> impl Iterator<Item = OwnedObjectId> + '_ {
        self.exposed.iter().copied()
    }
    pub fn owner(&self, id: OwnedObjectId) -> Result<&str> {
        if id.generation != self.heap.generation || !self.exposed.contains(&id) {
            return Err(invalid(
                "managed identity not exposed to current native call",
            ));
        }
        let class = self.heap.class(id.index())?;
        self.program
            .app_objects
            .get(class)
            .map(|c| c.owner.as_str())
            .ok_or_else(|| invalid("invalid exposed managed object class"))
    }
    pub fn lookup_limits(&self, owner: &str) -> Result<(usize, usize)> {
        if !self
            .exposed()
            .any(|id| self.owner(id).is_ok_and(|c| c == owner))
        {
            return Err(invalid(
                "JNI field owner not exposed in current native call",
            ));
        }
        let layout = self
            .program
            .app_objects
            .iter()
            .find(|c| c.owner == owner)
            .ok_or_else(|| invalid("JNI field owner not admitted"))?;
        fn mutf_len(s: &str) -> usize {
            s.encode_utf16()
                .map(|ch| match ch {
                    1..=0x7f => 1,
                    0 | 0x80..=0x7ff => 2,
                    _ => 3,
                })
                .sum()
        }
        Ok(layout
            .instance_fields
            .iter()
            .fold((0, 0), |(name, desc), f| {
                (
                    name.max(mutf_len(&f.name)),
                    desc.max(mutf_len(&f.descriptor)),
                )
            }))
    }
    pub fn declared_count(&self) -> usize {
        self.program
            .app_objects
            .iter()
            .map(|c| c.instance_fields.len())
            .sum()
    }
    pub fn lookup(&self, owner: &str, name: &str, descriptor: &str) -> Result<OwnedFieldId> {
        if !self
            .exposed()
            .any(|id| self.owner(id).is_ok_and(|c| c == owner))
        {
            return Err(invalid(
                "JNI field owner not exposed in current native call",
            ));
        }
        let (class, layout) = self
            .program
            .app_objects
            .iter()
            .enumerate()
            .find(|(_, c)| c.owner == owner)
            .ok_or_else(|| invalid("JNI field owner not admitted"))?;
        let (slot, field) = layout
            .instance_fields
            .iter()
            .enumerate()
            .find(|(_, f)| f.name == name && f.descriptor == descriptor)
            .ok_or_else(|| invalid("JNI exact instance field declaration not found"))?;
        Ok(OwnedFieldId {
            generation: self.heap.generation,
            class,
            slot,
            kind: field.kind,
        })
    }
    pub fn read(&mut self, id: OwnedObjectId, field: OwnedFieldId) -> Result<NativeFieldValue> {
        self.owner(id)?;
        match self
            .heap
            .read_field(self.program, id.index(), field, false)?
        {
            Value::Int(n) => Ok(NativeFieldValue::Int(n)),
            Value::Long(n) => Ok(NativeFieldValue::Long(n)),
            Value::ObjectNull => Ok(NativeFieldValue::Ref(None)),
            Value::Object(id) => {
                let id = self.heap.native_id(id)?;
                // read_field proved ready exact target class. Only actual
                // reference field reads can enlarge this call's exposure set.
                self.exposed.insert(id);
                Ok(NativeFieldValue::Ref(Some(id)))
            }
            _ => Err(invalid("unsupported managed field value in JNI")),
        }
    }
    pub fn write(
        &mut self,
        id: OwnedObjectId,
        field: OwnedFieldId,
        value: NativeFieldValue,
    ) -> Result<()> {
        self.owner(id)?;
        let raw = match (field.kind, value) {
            (K::ObjectRef(_), NativeFieldValue::Ref(Some(refid))) => {
                self.owner(refid)?;
                Value::Object(refid.index())
            }
            (K::ObjectRef(_), NativeFieldValue::Ref(None)) => Value::ObjectNull,
            (K::Long, NativeFieldValue::Long(n)) => Value::Long(n),
            (K::Int | K::Boolean | K::Byte | K::Char | K::Short, NativeFieldValue::Int(n)) => {
                Value::Int(n)
            }
            _ => {
                return Err(invalid(
                    "JNI field value type does not match exact field descriptor",
                ))
            }
        };
        self.heap
            .write_field(self.program, id.index(), field, raw, false)
    }
    pub(super) fn result_ready(&self, id: OwnedObjectId, class: usize) -> Result<()> {
        self.owner(id)?;
        self.heap.ready(id.index(), class)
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
            || c.instance_fields.iter().any(|f| f.kind == K::View)
        {
            return Err(invalid("inconsistent ordinary object class metadata"));
        }
        let mut field_names = std::collections::BTreeSet::new();
        for f in &c.instance_fields {
            let descriptor = match f.kind {
                K::Int => "I".to_owned(),
                K::Boolean => "Z".to_owned(),
                K::Byte => "B".to_owned(),
                K::Char => "C".to_owned(),
                K::Short => "S".to_owned(),
                K::Long => "J".to_owned(),
                K::ObjectRef(target) => format!(
                    "L{};",
                    p.app_objects
                        .get(target)
                        .ok_or_else(|| invalid("ordinary object reference field target missing"))?
                        .owner
                ),
                K::View => return Err(invalid("ordinary View field not modeled")),
            };
            if descriptor != f.descriptor
                || f.name.is_empty()
                || !field_names.insert((&f.name, &f.descriptor))
                || f.access & !(0x7 | 0x10 | 0x1000) != 0
                || (f.access & 7).count_ones() > 1
            {
                return Err(invalid("inconsistent exact ordinary object field metadata"));
            }
        }
        slots = slots
            .checked_add(c.instance_fields.len())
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
            instance_fields: vec![ManagedObjectField {
                name: "x".into(),
                descriptor: "I".into(),
                kind: K::Int,
                access: 1,
            }],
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
    fn one_heap_shared_fields_reject_wrong_class_final_and_prior_launch() {
        fn field(name: &str, desc: &str, kind: K, access: u32) -> ManagedObjectField {
            ManagedObjectField {
                name: name.into(),
                descriptor: desc.into(),
                kind,
                access,
            }
        }
        let mut p = crate::transparent_base_tests::program(None, false);
        p.app_objects = vec![
            ManagedObjectClass {
                owner: "test/Node".into(),
                instance_fields: vec![
                    field("next", "Ltest/Node;", K::ObjectRef(0), 1),
                    field("token", "Ltest/Token;", K::ObjectRef(1), 1),
                    field("count", "I", K::Int, 1),
                    field("fixed", "I", K::Int, 0x11),
                ],
            },
            ManagedObjectClass {
                owner: "test/Token".into(),
                instance_fields: vec![field("count", "I", K::Int, 1)],
            },
        ];
        fn make(heap: &mut Heap, p: &ManagedProgram, class: usize) -> usize {
            let Value::Object(id) = heap.allocate(class, &p.app_objects[class]).unwrap() else {
                panic!("object")
            };
            heap.begin(id, class).unwrap();
            heap.parent(id, class).unwrap();
            heap.finish(id, class).unwrap();
            id
        }
        let mut heap = Heap::default();
        let a = make(&mut heap, &p, 0);
        let b = make(&mut heap, &p, 0);
        let t = make(&mut heap, &p, 1);
        let aid = heap.native_id(a).unwrap();
        let bid = heap.native_id(b).unwrap();
        let n = OwnedFieldId {
            generation: heap.generation,
            class: 0,
            slot: 0,
            kind: K::ObjectRef(0),
        };
        let tok = OwnedFieldId {
            generation: heap.generation,
            class: 0,
            slot: 1,
            kind: K::ObjectRef(1),
        };
        let count = OwnedFieldId {
            generation: heap.generation,
            class: 0,
            slot: 2,
            kind: K::Int,
        };
        assert!(matches!(
            heap.read_field(&p, a, n, false).unwrap(),
            Value::ObjectNull
        ));
        heap.write_field(&p, a, n, Value::Object(b), false).unwrap();
        heap.write_field(&p, b, n, Value::Object(a), false).unwrap();
        heap.write_field(&p, a, tok, Value::Object(t), false)
            .unwrap();
        heap.write_field(&p, a, count, Value::Int(17), false)
            .unwrap();
        {
            let mut f = OwnedFields::new(&p, &mut heap, aid, Some(bid));
            assert_eq!(f.lookup("test/Node", "next", "Ltest/Node;").unwrap(), n);
            assert_eq!(f.read(aid, n).unwrap(), NativeFieldValue::Ref(Some(bid)));
            assert_eq!(f.read(bid, n).unwrap(), NativeFieldValue::Ref(Some(aid)));
            let NativeFieldValue::Ref(Some(tid)) = f.read(aid, tok).unwrap() else {
                panic!("ref")
            };
            assert_eq!(f.owner(tid).unwrap(), "test/Token");
            assert!(f.write(aid, n, NativeFieldValue::Ref(Some(tid))).is_err());
            assert!(f.write(tid, count, NativeFieldValue::Int(999)).is_err());
            let fixed = f.lookup("test/Node", "fixed", "I").unwrap();
            assert!(f.write(aid, fixed, NativeFieldValue::Int(999)).is_err());
            assert_eq!(f.read(aid, n).unwrap(), NativeFieldValue::Ref(Some(bid)));
            assert_eq!(f.read(aid, count).unwrap(), NativeFieldValue::Int(17));
            f.write(aid, count, NativeFieldValue::Int(31)).unwrap();
            f.write(aid, n, NativeFieldValue::Ref(None)).unwrap();
        }
        assert!(matches!(
            heap.read_field(&p, a, count, false).unwrap(),
            Value::Int(31)
        ));
        assert!(matches!(
            heap.read_field(&p, a, n, false).unwrap(),
            Value::ObjectNull
        ));
        let mut fresh = Heap::default();
        let other = make(&mut fresh, &p, 0);
        let other_id = fresh.native_id(other).unwrap();
        assert_eq!(aid.index(), other_id.index());
        assert_ne!(aid, other_id);
        let mut f = OwnedFields::new(&p, &mut fresh, other_id, None);
        assert!(f.owner(aid).is_err());
        assert!(f.read(other_id, count).is_err());
        let cur = f.lookup("test/Node", "count", "I").unwrap();
        assert_eq!(f.read(other_id, cur).unwrap(), NativeFieldValue::Int(0));
    }
    #[test]
    fn object_heap_is_bounded_and_failed_identity_never_reused() {
        let class = ManagedObjectClass {
            owner: "test/Counter".into(),
            instance_fields: (0..32)
                .map(|n| ManagedObjectField {
                    name: format!("x{n}"),
                    descriptor: "I".into(),
                    kind: K::Int,
                    access: 1,
                })
                .collect(),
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
