//! Per-launch bounded ordinary app identity and one typed primitive/reference heap.
use crate::{
    control, invalid, unsupported, Frame, JavaException, OwnedObjectId, StaticInitState, Value,
};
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
struct ObjectArray {
    component: usize,
    elements: Vec<Value>,
}
struct Object {
    class: usize,
    /// Exact declared base class and number of base cells, if inherited.
    parent: Option<(usize, usize)>,
    state: State,
    cells: Vec<Value>,
}
#[derive(Default)]
pub(super) struct Heap {
    objects: Vec<Object>,
    arrays: Vec<ObjectArray>,
    cells: usize,
    generation: u64,
}
pub(super) fn is_null(value: Value) -> bool {
    matches!(value, Value::Int(0) | Value::NullBundle | Value::ObjectNull)
}
impl Heap {
    fn ensure_generation(&mut self) -> Result<()> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if self.generation == 0 {
            self.generation = NEXT
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |x| x.checked_add(1))
                .map_err(|_| unsupported("managed launch identity namespace exhausted"))?;
        }
        Ok(())
    }
    pub(super) fn native_id(&mut self, index: usize) -> Result<OwnedObjectId> {
        self.class(index)?;
        self.ensure_generation()?;
        Ok(OwnedObjectId {
            index,
            generation: self.generation,
        })
    }
    fn native_array_id(&mut self, index: usize) -> Result<OwnedArrayId> {
        self.array(index)?;
        self.ensure_generation()?;
        Ok(OwnedArrayId {
            index,
            generation: self.generation,
        })
    }
    pub fn allocate(&mut self, class: usize, layout: &ManagedObjectClass) -> Result<Value> {
        if layout.parent.is_some() || layout.access & 0x10 == 0 {
            return Err(invalid(
                "ordinary object allocation requires exact final leaf layout",
            ));
        }
        self.allocate_layers(class, layout, None)
    }
    pub fn allocate_in_program(
        &mut self,
        class: usize,
        classes: &[ManagedObjectClass],
    ) -> Result<Value> {
        let layout = classes
            .get(class)
            .ok_or_else(|| invalid("ordinary object layout missing"))?;
        let Some(parent) = layout.parent else {
            return self.allocate(class, layout);
        };
        let base = classes
            .get(parent)
            .ok_or_else(|| invalid("ordinary object base layout missing"))?;
        if layout.access & 0x10 == 0 || base.access & 0x400 == 0 || base.parent.is_some() {
            return Err(invalid(
                "ordinary object allocation requires exact final leaf and abstract base layout",
            ));
        }
        self.allocate_layers(class, layout, Some((parent, base)))
    }
    fn allocate_layers(
        &mut self,
        class: usize,
        layout: &ManagedObjectClass,
        parent: Option<(usize, &ManagedObjectClass)>,
    ) -> Result<Value> {
        let base_fields = parent.map_or(&[][..], |(_, base)| base.instance_fields.as_slice());
        let n = base_fields
            .len()
            .checked_add(layout.instance_fields.len())
            .ok_or_else(|| unsupported("ordinary app object layout size overflow"))?;
        if n > 32
            || self.objects.len() + self.arrays.len() >= MAX_OBJECTS
            || n > MAX_CELLS - self.cells
        {
            return Err(unsupported("ordinary app object heap budget exhausted"));
        }
        let cells = base_fields
            .iter()
            .chain(&layout.instance_fields)
            .map(|field| match field.kind {
                K::Long => Ok(Value::Long(0)),
                K::Int | K::Boolean | K::Byte | K::Char | K::Short => Ok(Value::Int(0)),
                K::ObjectRef(_) | K::ArrayRef(_) => Ok(Value::ObjectNull),
                K::View | K::ActivityReference(_) => Err(invalid(
                    "unmodeled reference field in ordinary object layout",
                )),
            })
            .collect::<Result<Vec<_>>>()?;
        let id = self.objects.len();
        self.objects.push(Object {
            class,
            parent: parent.map(|(index, base)| (index, base.instance_fields.len())),
            state: State::Allocated,
            cells,
        });
        self.cells += n;
        Ok(Value::Object(id))
    }
    // Arrays own only typed nullable object IDs, not a second object heap.
    // Both allocation kinds consume the same existing object/cell budget.
    fn allocate_array(
        &mut self,
        component: usize,
        size: i32,
    ) -> std::result::Result<Value, crate::arrays::Fault> {
        use crate::arrays::Fault;
        let n = usize::try_from(size).map_err(|_| Fault::Java(JavaException::NegativeArraySize))?;
        if self.objects.len() + self.arrays.len() >= MAX_OBJECTS || n > MAX_CELLS - self.cells {
            return Err(unsupported("ordinary app object/array heap budget exhausted").into());
        }
        let mut elements = Vec::new();
        elements
            .try_reserve_exact(n)
            .map_err(|_| unsupported("ordinary reference array storage unavailable"))?;
        elements.resize(n, Value::ObjectNull);
        let id = self.arrays.len();
        self.arrays.push(ObjectArray {
            component,
            elements,
        });
        self.cells += n;
        Ok(Value::ObjectArray(id))
    }
    fn array(&self, id: usize) -> Result<&ObjectArray> {
        self.arrays
            .get(id)
            .ok_or_else(|| invalid("bad reference array identity"))
    }
    fn array_slot(
        &self,
        id: usize,
        index: i32,
    ) -> std::result::Result<usize, crate::arrays::Fault> {
        let a = self.array(id)?;
        usize::try_from(index)
            .ok()
            .filter(|&i| i < a.elements.len())
            .ok_or(crate::arrays::Fault::Java(JavaException::ArrayBounds))
    }
    fn array_read(
        &self,
        id: usize,
        index: i32,
    ) -> std::result::Result<Value, crate::arrays::Fault> {
        let at = self.array_slot(id, index)?;
        let a = self.array(id)?;
        if let Value::Object(object) = a.elements[at] {
            self.ready(object, a.component)?;
        }
        Ok(self.typed_value(T::Ref(a.component), a.elements[at])?)
    }
    fn array_write(
        &mut self,
        id: usize,
        index: i32,
        source: Value,
    ) -> std::result::Result<(), crate::arrays::Fault> {
        let at = self.array_slot(id, index)?;
        let component = self.array(id)?.component;
        let value = match source {
            Value::Object(object) if self.class(object)? != component => {
                return Err(crate::arrays::Fault::Java(JavaException::ArrayStore))
            }
            _ => self.typed_value(T::Ref(component), source)?,
        };
        self.arrays[id].elements[at] = value;
        Ok(())
    }
    pub(super) fn array_step(
        &mut self,
        p: &ManagedProgram,
        w: u16,
        regs: &mut [Value],
        code: &[u16],
        pos: &mut usize,
    ) -> std::result::Result<bool, crate::arrays::Fault> {
        use crate::arrays::Fault;
        let op = w as u8;
        let reg = |i: u16| {
            regs.get(usize::from(i))
                .copied()
                .ok_or_else(|| invalid("bad ordinary array register"))
        };
        let out = w >> 8;
        let (dst, value) = match op {
            0x23 => {
                let ty = *code
                    .get(*pos)
                    .ok_or_else(|| invalid("truncated array operand"))?;
                let Some(component) = p.object_array_type(usize::from(ty)) else {
                    return Ok(false);
                };
                *pos += 1;
                let Value::Int(size) = reg(out >> 4)? else {
                    return Err(invalid("reference array size must be int").into());
                };
                if regs.get(usize::from(out & 15)).is_none() {
                    return Err(invalid("bad reference array destination").into());
                }
                (out & 15, self.allocate_array(component, size)?)
            }
            0x21 => {
                let Value::ObjectArray(id) = reg(out >> 4)? else {
                    return Ok(false);
                };
                let a = self.array(id)?;
                (out & 15, Value::Int(a.elements.len() as i32))
            }
            0x46 | 0x4d => {
                let spec = *code
                    .get(*pos)
                    .ok_or_else(|| invalid("truncated reference array operand"))?;
                *pos += 1;
                let array = reg(spec & 0xff)?;
                if is_null(array) {
                    return Err(Fault::Java(JavaException::NullPointer));
                }
                let Value::ObjectArray(id) = array else {
                    return Err(
                        invalid("reference array opcode requires actual reference array").into(),
                    );
                };
                let Value::Int(index) = reg(spec >> 8)? else {
                    return Err(invalid("reference array index must be int").into());
                };
                if op == 0x46 {
                    (out, self.array_read(id, index)?)
                } else {
                    self.array_write(id, index, reg(out)?)?;
                    return Ok(true);
                }
            }
            _ => return Ok(false),
        };
        *regs
            .get_mut(usize::from(dst))
            .ok_or_else(|| invalid("bad reference array destination"))? = value;
        Ok(true)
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
    fn layer_object(&self, id: usize, class: usize) -> Result<&Object> {
        self.objects
            .get(id)
            .filter(|o| o.class == class || o.parent.is_some_and(|p| p.0 == class))
            .ok_or_else(|| invalid("ordinary object receiver has wrong exact class or identity"))
    }
    fn field_offset(&self, id: usize, class: usize, slot: usize) -> Result<usize> {
        let object = self.layer_object(id, class)?;
        let offset = if object.class == class {
            object.parent.map_or(0, |p| p.1)
        } else {
            0
        };
        offset
            .checked_add(slot)
            .ok_or_else(|| invalid("ordinary declared field offset overflow"))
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
    /// Nested this(...) may only reuse the exact still-initializing object.
    pub fn require_initializing(&self, id: usize, class: usize) -> Result<()> {
        if self.layer_object(id, class)?.state != State::Initializing {
            return Err(invalid(
                "delegated constructor requires exact still-initializing receiver",
            ));
        }
        Ok(())
    }
    pub fn require_parent_ready(&self, id: usize, class: usize) -> Result<()> {
        if self.layer_object(id, class)?.state != State::ParentReady {
            return Err(invalid(
                "ordinary object constructor did not execute its exact Object.<init>",
            ));
        }
        Ok(())
    }
    pub fn parent(&mut self, id: usize, class: usize) -> Result<()> {
        let o = self.layer_object(id, class)?;
        if o.state != State::Initializing || o.parent.is_some_and(|p| p.0 != class) {
            return Err(invalid(
                "ordinary object Object.<init> requires current exact constructor receiver once",
            ));
        }
        self.objects[id].state = State::ParentReady;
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
            if matches!(
                o.state,
                State::Allocated | State::Initializing | State::ParentReady
            ) {
                o.state = State::Failed;
            }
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
    /// Runtime type test, without retagging or allocating a base object.
    /// An unready or stale object is a model fault, not a failed Java cast.
    pub fn reference_is(&self, id: usize, target: usize) -> Result<bool> {
        let actual = self.class(id)?;
        Ok(actual == target || self.objects[id].parent.is_some_and(|p| p.0 == target))
    }

    pub fn typed_value(&self, ty: T, value: Value) -> Result<Value> {
        match (ty, value) {
            (T::Int, v @ Value::Int(_)) => Ok(v),
            (T::Ref(class), Value::Object(id)) => {
                let object = self.layer_object(id, class)?;
                if object.state != State::Ready {
                    return Err(invalid("ordinary app object receiver is not initialized"));
                }
                Ok(value)
            }
            (T::ArrayRef(component), Value::ObjectArray(id))
                if self.array(id)?.component == component =>
            {
                Ok(value)
            }
            (T::Ref(_) | T::ArrayRef(_), v) if is_null(v) => Ok(Value::ObjectNull),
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
        let object = self.layer_object(id, class)?;
        if object.state != State::Ready && !(constructor_here && object.state == State::ParentReady)
        {
            return Err(invalid(
                "ordinary object field accessed before initialization",
            ));
        }
        Ok(())
    }
    pub(super) fn normalize_cell(&self, kind: K, raw: Value) -> Result<Value> {
        match (kind, raw) {
            (K::Long, Value::Long(n)) => Ok(Value::Long(n)),
            (K::Int, Value::Int(n)) => Ok(Value::Int(n)),
            (K::Boolean, Value::Int(n @ (0 | 1))) => Ok(Value::Int(n)),
            (K::Byte, Value::Int(n)) => Ok(Value::Int(i32::from(n as i8))),
            (K::Char, Value::Int(n)) => Ok(Value::Int(i32::from(n as u16))),
            (K::Short, Value::Int(n)) => Ok(Value::Int(i32::from(n as i16))),
            (K::ObjectRef(class), value) => self.typed_value(T::Ref(class), value),
            (K::ArrayRef(component), Value::ObjectArray(id))
                if self.array(id)?.component == component =>
            {
                Ok(raw)
            }
            (K::ArrayRef(_), value) if is_null(value) => Ok(Value::ObjectNull),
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
        let offset = self.field_offset(id, field.class, field.slot)?;
        let raw = *self
            .layer_object(id, field.class)?
            .cells
            .get(offset)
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
        let offset = self.field_offset(id, field.class, field.slot)?;
        *self.objects[id]
            .cells
            .get_mut(offset)
            .ok_or_else(|| invalid("bad ordinary object field storage"))? = value;
        Ok(())
    }
    pub fn field_step(
        &mut self,
        p: &ManagedProgram,
        context: (Frame, &ManagedBody),
        field_id: usize,
        op: u8,
        w: u16,
        regs: &mut [Value],
    ) -> Result<Option<JavaException>> {
        let (frame, body) = context;
        let armr_package::ManagedField::Object {
            class,
            slot,
            kind,
            access,
        } = *p
            .fields
            .get(field_id)
            .ok_or_else(|| invalid("bad symbolic ordinary field reference"))?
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
        let symbolic = p
            .field_symbolic_owners
            .get(field_id)
            .and_then(|name| p.app_objects.iter().position(|c| &c.owner == name))
            .ok_or_else(|| invalid("missing exact symbolic ordinary field class"))?;
        // A symbolic LeafA field may not be used on LeafB even if both
        // contain the same underlying base declaration.
        self.layer_object(id, symbolic)?;
        if frame == Frame::ObjectConstructor(id) {
            let active = body_method(p, body)
                .filter(|m| m.constructor)
                .ok_or_else(|| invalid("missing exact active ordinary field constructor"))?;
            if p.app_objects[active.class].access & 0x400 != 0
                && (symbolic != active.class || class != active.class)
            {
                return Err(invalid(
                    "ordinary abstract base constructor cannot access an unfinished leaf field",
                ));
            }
        }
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
/// Launch-bound token for an exact admitted static ordinary reference.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnedStaticFieldId {
    generation: u64,
    class: usize,
    slot: usize,
}
/// Separate launch-branded reference array namespace, never an object ID.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct OwnedArrayId {
    index: usize,
    generation: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeFieldValue {
    Int(i32),
    Long(i64),
    Ref(Option<OwnedObjectId>),
    Array(Option<OwnedArrayId>),
}

/// Synchronous capability borrowed from the interpreter during one native
/// invocation. Its read/write methods are the very same heap cell methods
/// used by DEX. No native mirror, raw heap pointer or lifetime escape.
pub struct OwnedFields<'a> {
    program: &'a ManagedProgram,
    heap: &'a mut Heap,
    static_values: &'a mut [Value],
    static_states: &'a std::collections::BTreeMap<String, StaticInitState>,
    exposed: std::collections::BTreeSet<OwnedObjectId>,
    exposed_arrays: std::collections::BTreeSet<OwnedArrayId>,
}
impl<'a> OwnedFields<'a> {
    pub(super) fn new(
        program: &'a ManagedProgram,
        heap: &'a mut Heap,
        static_values: &'a mut [Value],
        static_states: &'a std::collections::BTreeMap<String, StaticInitState>,
        receiver: OwnedObjectId,
        argument: Option<OwnedObjectId>,
    ) -> Self {
        Self {
            program,
            heap,
            static_values,
            static_states,
            exposed: std::iter::once(receiver).chain(argument).collect(),
            exposed_arrays: std::collections::BTreeSet::new(),
        }
    }
    pub fn exposed(&self) -> impl Iterator<Item = OwnedObjectId> + '_ {
        self.exposed.iter().copied()
    }
    pub fn exposed_arrays(&self) -> impl Iterator<Item = OwnedArrayId> + '_ {
        self.exposed_arrays.iter().copied()
    }
    fn validate_array(&self, id: OwnedArrayId) -> Result<&ObjectArray> {
        if id.generation != self.heap.generation || !self.exposed_arrays.contains(&id) {
            return Err(invalid(
                "managed array identity not exposed to current native call",
            ));
        }
        self.heap.array(id.index)
    }
    pub fn array_component(&self, id: OwnedArrayId) -> Result<&str> {
        self.program
            .app_objects
            .get(self.validate_array(id)?.component)
            .map(|c| c.owner.as_str())
            .ok_or_else(|| invalid("invalid exposed array component"))
    }
    pub fn array_length(&self, id: OwnedArrayId) -> Result<usize> {
        Ok(self.validate_array(id)?.elements.len())
    }
    pub fn array_read(&mut self, id: OwnedArrayId, index: i32) -> Result<Option<OwnedObjectId>> {
        self.validate_array(id)?;
        match self.heap.array_read(id.index, index).map_err(array_fault)? {
            Value::ObjectNull => Ok(None),
            Value::Object(obj) => {
                let token = self.heap.native_id(obj)?;
                self.exposed.insert(token);
                Ok(Some(token))
            }
            _ => Err(invalid("invalid reference array element")),
        }
    }
    pub fn array_write(
        &mut self,
        id: OwnedArrayId,
        index: i32,
        value: Option<OwnedObjectId>,
    ) -> Result<()> {
        self.validate_array(id)?;
        let raw = if let Some(obj) = value {
            self.owner(obj)?;
            Value::Object(obj.index())
        } else {
            Value::ObjectNull
        };
        self.heap
            .array_write(id.index, index, raw)
            .map_err(array_fault)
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
    fn ready_static_owner(&self, owner: &str) -> Result<usize> {
        if !self
            .exposed()
            .any(|id| self.owner(id).is_ok_and(|class| class == owner))
            || self.static_states.get(owner) != Some(&StaticInitState::Ready)
        {
            // A native call cannot re-enter the DEX initializer or infer a type from a string.
            return Err(invalid(
                "JNI static field requires exposed initialized exact class",
            ));
        }
        self.program
            .app_objects
            .iter()
            .position(|c| c.owner == owner)
            .ok_or_else(|| invalid("JNI static field class not admitted"))
    }
    pub fn static_lookup_limits(&self, owner: &str) -> Result<(usize, usize)> {
        self.ready_static_owner(owner)?;
        Ok(self
            .program
            .static_slots
            .iter()
            .filter(|f| f.owner == owner && matches!(f.kind, K::ObjectRef(_)))
            .fold((0, 0), |(a, b), f| {
                (a.max(mutf_len(&f.name)), b.max(mutf_len(&f.descriptor)))
            }))
    }
    pub fn static_declared_count(&self) -> usize {
        self.program
            .static_slots
            .iter()
            .filter(|f| matches!(f.kind, K::ObjectRef(_)))
            .count()
    }
    pub fn lookup_static(
        &self,
        owner: &str,
        name: &str,
        descriptor: &str,
    ) -> Result<OwnedStaticFieldId> {
        let class = self.ready_static_owner(owner)?;
        let (slot, _) = self
            .program
            .static_slots
            .iter()
            .enumerate()
            .find(|(_, f)| {
                f.owner == owner
                    && f.name == name
                    && f.descriptor == descriptor
                    && matches!(f.kind, K::ObjectRef(_))
            })
            .ok_or_else(|| invalid("JNI exact static reference declaration not found"))?;
        Ok(OwnedStaticFieldId {
            generation: self.heap.generation,
            class,
            slot,
        })
    }
    fn static_field(
        &self,
        owner: &str,
        field: OwnedStaticFieldId,
    ) -> Result<&armr_package::ManagedStaticSlot> {
        let class = self.ready_static_owner(owner)?;
        if field.generation != self.heap.generation || field.class != class {
            return Err(invalid(
                "JNI static field class or launch identity mismatch",
            ));
        }
        self.program
            .static_slots
            .get(field.slot)
            .filter(|s| s.owner == owner && matches!(s.kind, K::ObjectRef(_)))
            .ok_or_else(|| invalid("JNI exact static reference field identity mismatch"))
    }
    pub fn read_static(
        &mut self,
        owner: &str,
        field: OwnedStaticFieldId,
    ) -> Result<Option<OwnedObjectId>> {
        let s = self.static_field(owner, field)?;
        let raw = *self
            .static_values
            .get(field.slot)
            .ok_or_else(|| invalid("invalid static reference storage"))?;
        match self.heap.normalize_cell(s.kind, raw)? {
            Value::ObjectNull => Ok(None),
            Value::Object(id) => {
                let id = self.heap.native_id(id)?;
                self.exposed.insert(id);
                Ok(Some(id))
            }
            _ => Err(invalid("invalid static reference storage")),
        }
    }
    pub fn write_static(
        &mut self,
        owner: &str,
        field: OwnedStaticFieldId,
        value: Option<OwnedObjectId>,
    ) -> Result<()> {
        let s = self.static_field(owner, field)?;
        if s.access & 0x10 != 0 {
            return Err(invalid(
                "final static field write outside its declaring class initializer",
            ));
        }
        let raw = if let Some(id) = value {
            self.owner(id)?;
            Value::Object(id.index())
        } else {
            Value::ObjectNull
        };
        let normalized = self.heap.normalize_cell(s.kind, raw)?;
        *self
            .static_values
            .get_mut(field.slot)
            .ok_or_else(|| invalid("invalid static reference storage"))? = normalized;
        Ok(())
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
        let raw = self
            .heap
            .read_field(self.program, id.index(), field, false)?;
        match (field.kind, raw) {
            (K::Int | K::Boolean | K::Byte | K::Char | K::Short, Value::Int(n)) => {
                Ok(NativeFieldValue::Int(n))
            }
            (K::Long, Value::Long(n)) => Ok(NativeFieldValue::Long(n)),
            (K::ArrayRef(_), Value::ObjectNull) => Ok(NativeFieldValue::Array(None)),
            (K::ObjectRef(_), Value::ObjectNull) => Ok(NativeFieldValue::Ref(None)),
            (K::ArrayRef(_), Value::ObjectArray(id)) => {
                let id = self.heap.native_array_id(id)?;
                self.exposed_arrays.insert(id);
                Ok(NativeFieldValue::Array(Some(id)))
            }
            (K::ObjectRef(_), Value::Object(id)) => {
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
            (K::ArrayRef(_), NativeFieldValue::Array(Some(id))) => {
                self.validate_array(id)?;
                Value::ObjectArray(id.index)
            }
            (K::ArrayRef(_), NativeFieldValue::Array(None)) => Value::ObjectNull,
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

fn array_fault(fault: crate::arrays::Fault) -> armr_types::ArmrError {
    match fault {
        crate::arrays::Fault::Model(error) => error,
        crate::arrays::Fault::Java(exception) => {
            invalid(&format!("JNI managed array: {}", exception.class()))
        }
    }
}
fn mutf_len(s: &str) -> usize {
    s.encode_utf16()
        .map(|ch| match ch {
            1..=0x7f => 1,
            0 | 0x80..=0x7ff => 2,
            _ => 3,
        })
        .sum()
}
pub(super) fn same_package(left: &str, right: &str) -> bool {
    left.rsplit_once('/')
        .zip(right.rsplit_once('/'))
        .is_some_and(|(a, b)| a.0 == b.0)
}
pub(super) fn class_accessible(caller: &str, class: &ManagedObjectClass) -> bool {
    class.access & 1 != 0 || caller == class.owner || same_package(caller, &class.owner)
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
        T::String => target.push_str("Ljava/lang/String;"),
        T::Ref(class) | T::ArrayRef(class) => {
            if matches!(ty, T::ArrayRef(_)) {
                target.push('[');
            }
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
    let mut static_names = std::collections::BTreeSet::new();
    for s in &p.static_slots {
        if matches!(s.kind, K::ArrayRef(_)) {
            return Err(invalid("static array fields not modeled"));
        }
        if let K::ObjectRef(class) = s.kind {
            let target = p
                .app_objects
                .get(class)
                .ok_or_else(|| invalid("static reference target not admitted"))?;
            if s.descriptor != format!("L{};", target.owner)
                || target.access & 0x10 == 0
                || s.initial != 0
                || s.name.is_empty()
                || !same_package(&p.class, &s.owner)
                || s.access & 8 == 0
                || s.access & !(8 | 7 | 0x10 | 0x80 | 0x1000) != 0
                || (s.access & 7).count_ones() > 1
                || !static_names.insert((&s.owner, &s.name, &s.descriptor))
            {
                return Err(invalid("inconsistent exact static reference declaration"));
            }
        }
    }
    if p.static_slots.len() > 32 {
        return Err(invalid("static field bound exceeded"));
    }
    if p.app_objects.is_empty() {
        if !p.object_methods.is_empty()
            || !p.native_objects.is_empty()
            || !p.ordinary_virtual_dispatch.is_empty()
            || !p.ordinary_super_dispatch.is_empty()
            || !p.ordinary_static_dispatch.is_empty()
        {
            return Err(invalid("ordinary object method without object class"));
        }
        return Ok(());
    }
    if allow_jint == p.native_objects.is_empty()
        || (!p.activity_bases.is_empty() && (allow_jint || p.family_dispatch.is_none()))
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
        let base = c.access & 0x400 != 0;
        if base {
            let mut declared = std::collections::BTreeSet::new();
            for slot in p.static_slots.iter().filter(|s| s.owner == c.owner) {
                let descriptor = match slot.kind {
                    K::Int => "I",
                    K::Long => "J",
                    K::Boolean => "Z",
                    K::Byte => "B",
                    K::Char => "C",
                    K::Short => "S",
                    _ => {
                        return Err(invalid(
                            "ordinary abstract base static field must be primitive",
                        ))
                    }
                };
                if slot.descriptor != descriptor
                    || slot.name.is_empty()
                    || slot.access & 8 == 0
                    || slot.access & !(8 | 7 | 0x10 | 0x80 | 0x1000) != 0
                    || (slot.access & 7).count_ones() > 1
                    || !declared.insert((&slot.name, &slot.descriptor))
                {
                    return Err(invalid(
                        "inconsistent ordinary abstract base primitive static metadata",
                    ));
                }
            }
            if declared.len() + c.instance_fields.len() > 32 {
                return Err(invalid("ordinary abstract base field bound exceeded"));
            }
        }
        let valid_kind = if base {
            !allow_jint
                && c.parent.is_none()
                && c.interfaces.is_empty()
                && c.access & !(0x1 | 0x400 | 0x1000) == 0
                && p.app_objects.iter().any(|leaf| leaf.parent == Some(class))
        } else {
            c.access & 0x10 != 0
                && c.access & !(0x1 | 0x10 | 0x1000) == 0
                && c.parent.is_none_or(|parent| {
                    !allow_jint
                        && c.interfaces.is_empty()
                        && p.app_objects.get(parent).is_some_and(|base| {
                            base.access & 0x400 != 0
                                && base.parent.is_none()
                                && same_package(&base.owner, &c.owner)
                        })
                })
        };
        if c.owner == p.class
            || (p.family_dispatch.is_none() && !same_package(&c.owner, &p.class))
            || p.family_index(&c.owner).is_some()
            || !valid_kind
            || ["java/", "javax/", "android/", "dalvik/"]
                .iter()
                .any(|prefix| c.owner.starts_with(prefix))
            || !names.insert(&c.owner)
            || !p
                .object_methods
                .values()
                .any(|m| m.class == class && m.constructor)
            || c.instance_fields
                .iter()
                .any(|f| matches!(f.kind, K::View | K::ActivityReference(_)))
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
                K::ArrayRef(target) => format!(
                    "[L{};",
                    p.app_objects
                        .get(target)
                        .ok_or_else(|| invalid("ordinary array field component missing"))?
                        .owner
                ),
                K::View | K::ActivityReference(_) => {
                    return Err(invalid("ordinary Activity reference field not modeled"))
                }
            };
            if descriptor != f.descriptor
                || (base
                    && matches!(f.kind, K::ObjectRef(i) | K::ArrayRef(i) if allow_jint || !class_accessible(&c.owner, &p.app_objects[i])))
                || matches!(f.kind, K::ArrayRef(i) if p.app_objects[i].access & 0x10 == 0)
                || matches!(f.kind, K::ObjectRef(i) if allow_jint && p.app_objects[i].access & 0x10 == 0)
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
            || m.params
                .iter()
                .chain(std::iter::once(&m.result))
                .any(|t| match t {
                    T::Ref(i) => p
                        .app_objects
                        .get(*i)
                        .is_none_or(|c| allow_jint && c.access & 0x10 == 0),
                    T::ArrayRef(i) => {
                        allow_jint
                            || p.app_objects.get(*i).is_none_or(|target| {
                                target.access & 0x10 == 0 || !class_accessible(&c.owner, target)
                            })
                    }
                    _ => false,
                })
            || (allow_jint && (m.params.contains(&T::String) || m.result == T::String))
            || (r.name == "clone" && r.signature.starts_with("()["))
            || m.constructor != (r.name == "<init>")
            || (c.access & 0x400 != 0
                && !m.constructor
                && (m.access & 1 == 0 || m.access & !(1 | 0x10 | 0x1000) != 0))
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
            let immediate_parent = c.parent.map(|i| p.app_objects[i].owner.as_str());
            let plan = armr_package::managed_object_constructor_plan(
                &m.body,
                &p.refs,
                &p.types,
                immediate_parent,
                !allow_jint,
            )?;
            if m.constructor_plan.as_ref() != Some(&plan) {
                return Err(invalid("inconsistent exact ordinary constructor witness"));
            }
            if plan.delegated {
                let callee = p
                    .object_methods
                    .get(&plan.target)
                    .ok_or_else(|| invalid("delegated constructor missing exact selected body"))?;
                let exact_edge = if plan.super_call {
                    c.parent == Some(callee.class)
                } else {
                    callee.class == m.class && callee.body.owner == m.body.owner
                };
                if !callee.constructor
                    || !exact_edge
                    || callee.params.iter().any(|t| *t != T::Int)
                    || callee.result != T::Void
                {
                    return Err(invalid(
                        "delegated constructor must target exact same-class integer constructor",
                    ));
                }
            }
            for child in &plan.children {
                let callee = p.object_methods.get(&child.target).ok_or_else(|| {
                    invalid("ordinary child constructor missing exact selected body")
                })?;
                if !callee.constructor
                    || p.object_type(child.allocation_type) != Some(callee.class)
                    || callee.params.iter().any(|t| *t != T::Int)
                    || callee.result != T::Void
                {
                    return Err(invalid(
                        "ordinary child constructor must match exact allocated app class",
                    ));
                }
            }
        } else if m.constructor_plan.is_some() {
            return Err(invalid(
                "ordinary non-constructor has initialization witness",
            ));
        }
    }
    // Every edge is an existing selected exact constructor identity. A
    // deterministic cycle is invalid before staging, whether it reuses a
    // receiver or initializes an unbounded chain of distinct children.
    fn visit(
        p: &ManagedProgram,
        id: usize,
        active: &mut std::collections::BTreeSet<usize>,
        done: &mut std::collections::BTreeSet<usize>,
    ) -> Result<()> {
        if done.contains(&id) {
            return Ok(());
        }
        if !active.insert(id) {
            return Err(invalid(
                "ordinary constructor delegation cycle or child composition cycle",
            ));
        }
        let plan = p
            .object_methods
            .get(&id)
            .and_then(|m| m.constructor_plan.as_ref())
            .ok_or_else(|| invalid("missing exact ordinary constructor witness"))?;
        if plan.delegated {
            visit(p, plan.target, active, done)?;
        }
        for child in &plan.children {
            visit(p, child.target, active, done)?;
        }
        active.remove(&id);
        done.insert(id);
        Ok(())
    }
    let mut done = std::collections::BTreeSet::new();
    let mut active = std::collections::BTreeSet::new();
    for (&id, m) in &p.object_methods {
        if m.constructor {
            visit(p, id, &mut active, &mut done)?;
        }
    }
    validate_ordinary_virtuals(p, allow_jint)?;
    validate_ordinary_supers(p, allow_jint)?;
    validate_ordinary_statics(p, allow_jint)?;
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
fn validate_ordinary_statics(p: &ManagedProgram, allow_jint: bool) -> Result<()> {
    if allow_jint && !p.ordinary_static_dispatch.is_empty() {
        return Err(invalid(
            "ordinary inherited static requires managed-only route",
        ));
    }
    let valid_access = |access: u32| access & 9 == 9 && access & !(8 | 1 | 0x10 | 0x1000) == 0;
    let valid_name = |r: &armr_package::ManagedRef| {
        !(r.name.starts_with('<')
            || (r.signature.starts_with("()")
                && matches!(
                    r.name.as_str(),
                    "clone"
                        | "hashCode"
                        | "toString"
                        | "getClass"
                        | "notify"
                        | "notifyAll"
                        | "finalize"
                        | "wait"
                )))
    };
    for (&id, (body, sig)) in &p.helpers {
        if p.is_ordinary_abstract(&body.owner)
            && (allow_jint
                || !body.is_static
                || !sig.is_primitive()
                || p.helper_access.get(&id).is_none_or(|&a| !valid_access(a))
                || p.refs
                    .get(id)
                    .is_none_or(|r| !valid_name(r) || r.class != body.owner))
        {
            return Err(invalid(
                "invalid ordinary base exact primitive static helper metadata",
            ));
        }
    }
    for (&id, (body, _)) in &p.helpers {
        if !p.is_ordinary_abstract(&body.owner) {
            continue;
        }
        let base = p
            .refs
            .get(id)
            .ok_or_else(|| invalid("missing ordinary base static method"))?;
        let params = base.signature.split_once(')').map(|(args, _)| args);
        if p.object_methods.iter().any(|(&other, m)| {
            (m.body.owner == body.owner
                || p.is_ordinary_static_ancestor(&m.body.owner, &body.owner))
                && p.refs.get(other).is_some_and(|r| {
                    r.name == base.name
                        && r.signature.split_once(')').map(|(args, _)| args) == params
                })
        }) {
            return Err(invalid(
                "ordinary static cannot be hidden by selected instance method",
            ));
        }
        for (&other, (callee, _)) in &p.helpers {
            if id == other
                || (callee.owner != body.owner
                    && !p.is_ordinary_static_ancestor(&callee.owner, &body.owner))
            {
                continue;
            }
            let r = p
                .refs
                .get(other)
                .ok_or_else(|| invalid("missing ordinary static helper reference"))?;
            if r.name == base.name
                && r.signature.split_once(')').map(|(args, _)| args) == params
                && (r.signature != base.signature
                    || callee.owner == body.owner
                    || p.helper_access.get(&id).is_some_and(|a| a & 0x10 != 0))
            {
                return Err(invalid("ordinary static helper has inconsistent return-only or final hiding declaration"));
            }
        }
    }
    for (&id, &target) in &p.ordinary_static_dispatch {
        let r = p
            .refs
            .get(id)
            .ok_or_else(|| invalid("missing ordinary static symbolic reference"))?;
        let tr = p
            .refs
            .get(target)
            .ok_or_else(|| invalid("missing ordinary static declaring reference"))?;
        let symbolic = p
            .app_objects
            .iter()
            .position(|c| c.owner == r.class)
            .ok_or_else(|| invalid("ordinary static symbol is not an admitted ordinary class"))?;
        let declaring = p
            .app_objects
            .iter()
            .position(|c| c.owner == tr.class)
            .ok_or_else(|| {
                invalid("ordinary static declaration is not an admitted ordinary class")
            })?;
        let (body, sig) = p
            .helpers
            .get(&target)
            .ok_or_else(|| invalid("ordinary static exact declaring helper missing"))?;
        let access = p
            .helper_access
            .get(&target)
            .copied()
            .ok_or_else(|| invalid("ordinary static exact access metadata missing"))?;
        if !p.used_calls.contains(&id)
            || !valid_name(r)
            || r.name != tr.name
            || r.signature != tr.signature
            || tr.class != body.owner
            || !body.is_static
            || !sig.is_primitive()
            || body.private
            || body.inputs != sig.params.len()
            || !valid_access(access)
            || armr_package::managed_call_signature(&r.signature, &p.app_objects, 5, false).as_ref()
                != Some(sig)
            || (symbolic == declaring && id != target)
            || (symbolic != declaring
                && (p.app_objects[symbolic].parent != Some(declaring)
                    || p.app_objects[declaring].access & 0x400 == 0
                    || p.helpers.contains_key(&id)
                    || p.object_methods.contains_key(&id)))
            || p.native_objects.contains_key(&id)
            || p.native_jint.contains(&id)
            || p.object_methods.contains_key(&target)
            || p.native_jint.contains(&target)
            || p.interface_dispatch.contains_key(&id)
            || p.ordinary_virtual_dispatch.contains_key(&id)
            || p.ordinary_super_dispatch.contains_key(&id)
        {
            return Err(invalid(
                "ordinary static witness does not match exact primitive declaration",
            ));
        }
        // If the symbolic class is a leaf with a selected own method, it
        // must not hide an exact selected final base method.
        if symbolic == declaring {
            if let Some(parent) = p.app_objects[symbolic].parent {
                if p.helpers.iter().any(|(&key, (b, _))| {
                    b.owner == p.app_objects[parent].owner
                        && p.refs
                            .get(key)
                            .is_some_and(|r2| r2.name == r.name && r2.signature == r.signature)
                        && p.helper_access.get(&key).is_some_and(|a| a & 0x10 != 0)
                }) {
                    return Err(invalid(
                        "ordinary static witness hides selected final parent declaration",
                    ));
                }
            }
        }
    }
    Ok(())
}

fn validate_ordinary_virtuals(p: &ManagedProgram, allow_jint: bool) -> Result<()> {
    if allow_jint && !p.ordinary_virtual_dispatch.is_empty() {
        return Err(invalid(
            "ordinary inherited virtual dispatch requires managed-only route",
        ));
    }
    for (&id, call) in &p.ordinary_virtual_dispatch {
        let r = p
            .refs
            .get(id)
            .ok_or_else(|| invalid("missing ordinary virtual symbolic reference"))?;
        let symbolic = p
            .app_objects
            .get(call.symbolic)
            .ok_or_else(|| invalid("missing ordinary virtual symbolic class"))?;
        let declaring = p
            .app_objects
            .get(call.declaring)
            .ok_or_else(|| invalid("missing ordinary virtual declaring class"))?;
        let expected_signature =
            armr_package::ordinary_call_signature(&r.signature, &p.app_objects, 4, true)
                .ok_or_else(|| {
                    invalid(
                        "ordinary virtual signature must be bounded exact admitted ordinary types",
                    )
                })?;
        let symbolic_base = symbolic.access & 0x400 != 0;
        if symbolic.owner != r.class
            || r.name.starts_with('<')
            || r.name == "finalize"
            || (r.name == "clone"
                && (r.signature.starts_with("()L") || r.signature.starts_with("()[")))
            || expected_signature != call.signature
            || call.access & 1 == 0
            || call.access & !(1 | 0x10 | 0x1000) != 0
            || (call.symbolic != call.declaring && symbolic.parent != Some(call.declaring))
            || (!symbolic_base && symbolic.parent.is_none())
            || p.helpers.contains_key(&id)
            || p.native_jint.contains(&id)
            || p.native_objects.contains_key(&id)
            || p.interface_dispatch.contains_key(&id)
            || call.targets.is_empty()
        {
            return Err(invalid(
                "ordinary virtual has invalid exact declaring or symbolic witness",
            ));
        }
        let mut expected_count = 0;
        for (class, concrete) in p.app_objects.iter().enumerate() {
            let compatible = concrete.access & 0x10 != 0
                && if symbolic_base {
                    concrete.parent == Some(call.symbolic)
                } else {
                    class == call.symbolic
                };
            let selected = call.targets.get(&class);
            if compatible != selected.is_some() {
                return Err(invalid(
                    "ordinary virtual concrete target set is incomplete or unrelated",
                ));
            }
            let Some(&target) = selected else {
                continue;
            };
            expected_count += 1;
            let m = p
                .object_methods
                .get(&target)
                .ok_or_else(|| invalid("ordinary virtual exact implementation missing"))?;
            let tr = p.refs.get(target).ok_or_else(|| {
                invalid("ordinary virtual exact implementation reference missing")
            })?;
            let selected_override = p.object_methods.iter().find(|(mid, method)| {
                method.class == class
                    && p.refs
                        .get(**mid)
                        .is_some_and(|r2| r2.name == r.name && r2.signature == r.signature)
            });
            if selected_override.is_some_and(|(&mid, _)| mid != target) {
                return Err(invalid(
                    "ordinary virtual target bypasses selected exact leaf override",
                ));
            }
            if m.constructor
                || m.access & 1 == 0
                || m.access & !(1 | 0x10 | 0x1000) != 0
                || tr.name != r.name
                || tr.signature != r.signature
                || m.params != call.signature.params
                || m.result != call.signature.result
                || (m.class != class && concrete.parent != Some(m.class))
                || (declaring.access & 0x10 != 0 && m.class != call.declaring)
                || (call.access & 0x10 != 0 && m.class != call.declaring)
                || (m.class == call.declaring && m.access != call.access)
            {
                return Err(invalid(
                    "ordinary virtual target is not exact accessible concrete implementation",
                ));
            }
        }
        if expected_count != call.targets.len() {
            return Err(invalid(
                "ordinary virtual contains out-of-range concrete target",
            ));
        }
    }
    Ok(())
}

fn validate_ordinary_supers(p: &ManagedProgram, allow_jint: bool) -> Result<()> {
    if allow_jint && !p.ordinary_super_dispatch.is_empty() {
        return Err(invalid("ordinary super requires managed-only route"));
    }
    for (&id, callers) in &p.ordinary_super_dispatch {
        let target = p
            .object_methods
            .get(&id)
            .ok_or_else(|| invalid("ordinary super exact parent body missing"))?;
        let parent = p
            .app_objects
            .get(target.class)
            .ok_or_else(|| invalid("ordinary super exact parent class missing"))?;
        let r = p
            .refs
            .get(id)
            .ok_or_else(|| invalid("ordinary super exact parent reference missing"))?;
        let sig = armr_package::ordinary_call_signature(&r.signature, &p.app_objects, 4, true)
            .ok_or_else(|| invalid("ordinary super requires exact ordinary signature"))?;
        if parent.access & 0x400 == 0
            || parent.parent.is_some()
            || r.class != parent.owner
            || r.name.starts_with('<')
            || r.name == "finalize"
            || (r.name == "clone"
                && (r.signature.starts_with("()L") || r.signature.starts_with("()[")))
            || target.constructor
            || target.body.is_static
            || target.access & 1 == 0
            || target.access & !(1 | 0x10 | 0x1000) != 0
            || target.params != sig.params
            || target.result != sig.result
            || callers.is_empty()
            || p.helpers.contains_key(&id)
            || p.native_jint.contains(&id)
            || p.native_objects.contains_key(&id)
            || p.interface_dispatch.contains_key(&id)
        {
            return Err(invalid(
                "ordinary super requires exact concrete nonconstructor parent body",
            ));
        }
        for &leaf in callers {
            let c = p
                .app_objects
                .get(leaf)
                .ok_or_else(|| invalid("ordinary super selected caller class missing"))?;
            if c.access & 0x10 == 0
                || c.parent != Some(target.class)
                || !same_package(&c.owner, &parent.owner)
                || !c.interfaces.is_empty()
            {
                return Err(invalid(
                    "ordinary super caller is not the exact ordinary direct leaf",
                ));
            }
        }
    }
    Ok(())
}

pub(super) fn admit_ordinary_super(
    p: &ManagedProgram,
    body: &ManagedBody,
    op: u8,
    id: usize,
    count: usize,
    receiver_slot: usize,
) -> Result<usize> {
    let caller = body_method(p, body)
        .filter(|m| !m.constructor && !body.is_static)
        .ok_or_else(|| {
            invalid("ordinary super requires an exact nonconstructor ordinary leaf method")
        })?;
    let target = admit_call(p, &body.owner, 0x6e, id, count)?;
    let leaf = p
        .app_objects
        .get(caller.class)
        .ok_or_else(|| invalid("ordinary super exact caller class missing"))?;
    if op != 0x6f
        || target.constructor
        || leaf.parent != Some(target.class)
        || !p
            .ordinary_super_dispatch
            .get(&id)
            .is_some_and(|s| s.contains(&caller.class))
        || count == 0
        || receiver_slot != body.registers - body.inputs
    {
        return Err(invalid(
            "ordinary super requires exact direct parent, caller and this register",
        ));
    }
    Ok(caller.class)
}

pub(super) fn admit_ordinary_virtual<'a>(
    p: &'a ManagedProgram,
    caller: &str,
    op: u8,
    id: usize,
    count: usize,
) -> Result<&'a armr_package::ManagedOrdinaryVirtual> {
    let call = p
        .ordinary_virtual_dispatch
        .get(&id)
        .ok_or_else(|| invalid("missing ordinary virtual dispatch witness"))?;
    let symbolic = p
        .app_objects
        .get(call.symbolic)
        .ok_or_else(|| invalid("missing ordinary virtual symbolic class"))?;
    let declaring = p
        .app_objects
        .get(call.declaring)
        .ok_or_else(|| invalid("missing ordinary virtual declaring class"))?;
    if op != 0x6e
        || count != call.signature.params.len() + 1
        || !class_accessible(caller, symbolic)
        || !class_accessible(caller, declaring)
        || !accessible(caller, &declaring.owner, call.access)
    {
        return Err(invalid(
            "ordinary inherited virtual requires exact opcode, access and argument count",
        ));
    }
    Ok(call)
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
        || !class_accessible(caller, c)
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
        || !class_accessible(caller, c)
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
    fn scalar_base_assignability_keeps_ready_leaf_and_exact_array_identity() {
        let layout = |owner: &str, access, parent| ManagedObjectClass {
            owner: owner.into(),
            access,
            parent,
            interfaces: vec![],
            instance_fields: vec![],
        };
        let classes = [
            layout("test/Base", 0x401, None),
            layout("test/Leaf", 0x11, Some(0)),
            layout("test/Sibling", 0x11, Some(0)),
            layout("test/Unrelated", 0x11, None),
        ];
        let mut heap = Heap::default();
        assert!(heap.allocate_in_program(0, &classes).is_err());
        let Value::Object(a) = heap.allocate_in_program(1, &classes).unwrap() else {
            panic!("wrong kind");
        };
        let Value::Object(b) = heap.allocate_in_program(2, &classes).unwrap() else {
            panic!("wrong kind");
        };
        let Value::Object(u) = heap.allocate_in_program(3, &classes).unwrap() else {
            panic!("wrong kind");
        };
        assert!(heap.typed_value(T::Ref(0), Value::Object(a)).is_err());
        assert!(heap.reference_is(a, 0).is_err());
        heap.begin(a, 1).unwrap();
        heap.parent(a, 0).unwrap();
        assert!(heap.typed_value(T::Ref(0), Value::Object(a)).is_err());
        heap.finish(a, 1).unwrap();
        heap.begin(b, 2).unwrap();
        heap.parent(b, 0).unwrap();
        heap.finish(b, 2).unwrap();
        heap.begin(u, 3).unwrap();
        heap.parent(u, 3).unwrap();
        heap.finish(u, 3).unwrap();
        assert_eq!(heap.class(a).unwrap(), 1);
        assert!(heap.ready(a, 0).is_err());
        assert!(heap.typed_value(T::Ref(0), Value::Object(a)).unwrap() == Value::Object(a));
        assert!(heap.typed_value(T::Ref(0), Value::Object(b)).unwrap() == Value::Object(b));
        assert!(heap.typed_value(T::Ref(0), Value::ObjectNull).unwrap() == Value::ObjectNull);
        assert!(heap.typed_value(T::Ref(0), Value::Object(u)).is_err());
        assert!(heap.typed_value(T::Ref(2), Value::Object(a)).is_err());
        assert!(heap.reference_is(a, 0).unwrap());
        assert!(!heap.reference_is(a, 2).unwrap());
        assert!(!heap.reference_is(u, 0).unwrap());
        let Ok(Value::ObjectArray(array)) = heap.allocate_array(1, 1) else {
            panic!("wrong array kind");
        };
        assert!(heap.array_write(array, 0, Value::Object(a)).is_ok());
        assert!(heap.array_write(array, 0, Value::Object(b)).is_err());
        assert!(matches!(heap.array_read(array,0),Ok(Value::Object(id)) if id==a));
    }

    #[test]
    fn distinct_identity_and_exact_constructor_state() {
        let class = ManagedObjectClass {
            parent: None,
            owner: "test/Counter".into(),
            access: 0x11,
            interfaces: Vec::new(),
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
    fn exact_reference_arrays_share_object_ids_and_budget_without_mutating_on_fault() {
        use crate::arrays::Fault;
        let mut p = crate::transparent_base_tests::program(None, false);
        p.app_objects = vec![
            ManagedObjectClass {
                parent: None,
                owner: "test/Node".into(),
                access: 0x11,
                interfaces: Vec::new(),
                instance_fields: vec![],
            },
            ManagedObjectClass {
                parent: None,
                owner: "test/Token".into(),
                access: 0x11,
                interfaces: Vec::new(),
                instance_fields: vec![],
            },
        ];
        p.types = vec![
            "[Ltest/Node;".into(),
            "[Ltest/Token;".into(),
            "[[Ltest/Node;".into(),
        ];
        assert_eq!(p.object_array_type(0), Some(0));
        assert_eq!(p.object_array_type(2), None);
        let mut heap = Heap::default();
        let ready = |heap: &mut Heap, class: usize| {
            let Value::Object(id) = heap.allocate(class, &p.app_objects[class]).unwrap() else {
                panic!()
            };
            heap.begin(id, class).unwrap();
            heap.parent(id, class).unwrap();
            heap.finish(id, class).unwrap();
            Value::Object(id)
        };
        let a = ready(&mut heap, 0);
        let wrong = ready(&mut heap, 1);
        let mut regs = [
            Value::Unset,
            Value::Int(2),
            Value::Unset,
            a,
            wrong,
            Value::Int(-1),
            Value::Int(0),
        ];
        let mut pos = 0;
        assert!(matches!(
            heap.array_step(&p, 0x1023, &mut regs, &[0], &mut pos),
            Ok(true)
        ));
        let arr = regs[0];
        assert_eq!(pos, 1);
        assert!(arr == Value::ObjectArray(0));
        // len from 4-bit object array register; get default null at index zero.
        pos = 0;
        assert!(matches!(
            heap.array_step(&p, 0x0221, &mut regs, &[], &mut pos),
            Ok(true)
        ));
        assert!(regs[2] == Value::Int(2));
        pos = 0;
        assert!(matches!(
            heap.array_step(&p, 0x0246, &mut regs, &[0x0600], &mut pos),
            Ok(true)
        ));
        assert!(regs[2] == Value::ObjectNull);
        pos = 0;
        assert!(matches!(
            heap.array_step(&p, 0x034d, &mut regs, &[0x0600], &mut pos),
            Ok(true)
        ));
        pos = 0;
        assert!(matches!(
            heap.array_step(&p, 0x044d, &mut regs, &[0x0600], &mut pos),
            Err(Fault::Java(JavaException::ArrayStore))
        ));
        pos = 0;
        assert!(matches!(
            heap.array_step(&p, 0x034d, &mut regs, &[0x0500], &mut pos),
            Err(Fault::Java(JavaException::ArrayBounds))
        ));
        pos = 0;
        assert!(matches!(
            heap.array_step(&p, 0x0246, &mut regs, &[0x0600], &mut pos),
            Ok(true)
        ));
        assert!(regs[2] == a);
        regs[0] = Value::ObjectNull;
        pos = 0;
        assert!(matches!(
            heap.array_step(&p, 0x0246, &mut regs, &[0x0600], &mut pos),
            Err(Fault::Java(JavaException::NullPointer))
        ));
        let cells = heap.cells;
        let arrays = heap.arrays.len();
        assert!(matches!(
            heap.allocate_array(0, -1),
            Err(Fault::Java(JavaException::NegativeArraySize))
        ));
        assert!(heap
            .allocate_array(0, (MAX_CELLS - cells + 1) as i32)
            .is_err());
        assert_eq!((heap.cells, heap.arrays.len()), (cells, arrays));
        assert!(heap.allocate_array(0, (MAX_CELLS - cells) as i32).is_ok());
        assert_eq!(heap.cells, MAX_CELLS);
    }

    #[test]
    fn native_array_fields_and_elements_share_heap_and_reject_foreign_or_unexposed_ids() {
        let mut p = crate::transparent_base_tests::program(None, false);
        let field = |name: &str, descriptor: &str, kind: K, access: u32| ManagedObjectField {
            name: name.into(),
            descriptor: descriptor.into(),
            kind,
            access,
        };
        p.app_objects = vec![
            ManagedObjectClass {
                parent: None,
                owner: "test/Node".into(),
                access: 0x11,
                interfaces: Vec::new(),
                instance_fields: vec![
                    field("items", "[Ltest/Node;", K::ArrayRef(0), 1),
                    field("tokens", "[Ltest/Token;", K::ArrayRef(1), 1),
                    field("fixed", "[Ltest/Node;", K::ArrayRef(0), 0x11),
                    field("link", "Ltest/Node;", K::ObjectRef(0), 1),
                ],
            },
            ManagedObjectClass {
                parent: None,
                owner: "test/Token".into(),
                access: 0x11,
                interfaces: Vec::new(),
                instance_fields: vec![],
            },
        ];
        let make = |h: &mut Heap, c: usize| {
            let Value::Object(i) = h.allocate(c, &p.app_objects[c]).unwrap() else {
                panic!()
            };
            h.begin(i, c).unwrap();
            h.parent(i, c).unwrap();
            h.finish(i, c).unwrap();
            h.native_id(i).unwrap()
        };
        let mut h = Heap::default();
        let a = make(&mut h, 0);
        let b = make(&mut h, 0);
        let third = make(&mut h, 0);
        let wrong = make(&mut h, 1);
        let Ok(Value::ObjectArray(arr)) = h.allocate_array(0, 3) else {
            panic!()
        };
        let Ok(Value::ObjectArray(tokens)) = h.allocate_array(1, 1) else {
            panic!()
        };
        assert!(h.array_write(arr, 2, Value::Object(third.index())).is_ok());
        assert!(h
            .array_write(tokens, 0, Value::Object(wrong.index()))
            .is_ok());
        let arr_id = h.native_array_id(arr).unwrap();
        let slot = OwnedFieldId {
            generation: h.generation,
            class: 0,
            slot: 0,
            kind: K::ArrayRef(0),
        };
        let tok_slot = OwnedFieldId {
            generation: h.generation,
            class: 0,
            slot: 1,
            kind: K::ArrayRef(1),
        };
        h.write_field(&p, a.index(), slot, Value::ObjectArray(arr), false)
            .unwrap();
        h.write_field(&p, a.index(), tok_slot, Value::ObjectArray(tokens), false)
            .unwrap();
        let states = std::collections::BTreeMap::new();
        {
            let mut f = OwnedFields::new(&p, &mut h, &mut [], &states, a, Some(b));
            assert!(f.array_length(arr_id).is_err());
            assert_eq!(
                f.read(a, slot).unwrap(),
                NativeFieldValue::Array(Some(arr_id))
            );
            let NativeFieldValue::Array(Some(tok_id)) = f.read(a, tok_slot).unwrap() else {
                panic!()
            };
            assert_ne!(arr_id, tok_id);
            assert_eq!(f.array_component(arr_id).unwrap(), "test/Node");
            assert_eq!(f.array_length(arr_id).unwrap(), 3);
            assert_eq!(f.array_read(arr_id, 2).unwrap(), Some(third));
            assert_eq!(f.array_read(tok_id, 0).unwrap(), Some(wrong));
            assert!(f.result_ready(third, 0).is_ok());
            assert!(f.array_write(arr_id, 2, Some(wrong)).is_err());
            assert!(f.array_write(arr_id, -1, Some(b)).is_err());
            assert!(f.array_write(arr_id, 3, None).is_err());
            assert_eq!(f.array_read(arr_id, 2).unwrap(), Some(third));
            assert!(f
                .write(a, slot, NativeFieldValue::Array(Some(tok_id)))
                .is_err());
            assert!(f
                .write(a, slot, NativeFieldValue::Ref(Some(third)))
                .is_err());
            let fixed = f.lookup("test/Node", "fixed", "[Ltest/Node;").unwrap();
            assert!(f
                .write(a, fixed, NativeFieldValue::Array(Some(arr_id)))
                .is_err());
            f.write(b, slot, NativeFieldValue::Array(Some(arr_id)))
                .unwrap();
            f.write(a, slot, NativeFieldValue::Array(None)).unwrap();
            assert_eq!(f.read(a, slot).unwrap(), NativeFieldValue::Array(None));
            assert_eq!(
                f.read(b, slot).unwrap(),
                NativeFieldValue::Array(Some(arr_id))
            );
            f.write(a, slot, NativeFieldValue::Array(Some(arr_id)))
                .unwrap();
            f.array_write(arr_id, 0, Some(third)).unwrap();
            f.array_write(arr_id, 2, None).unwrap();
        }
        assert!(
            matches!(h.read_field(&p,b.index(),slot,false).unwrap(),Value::ObjectArray(id) if id==arr)
        );
        assert!(matches!(h.array_read(arr,0),Ok(Value::Object(i)) if i==third.index()));
        assert!(matches!(h.array_read(arr, 2), Ok(Value::ObjectNull)));
        let mut fresh = Heap::default();
        let fresh_obj = make(&mut fresh, 0);
        let Ok(Value::ObjectArray(fresh_index)) = fresh.allocate_array(0, 3) else {
            panic!()
        };
        let fresh_id = fresh.native_array_id(fresh_index).unwrap();
        let mut f = OwnedFields::new(&p, &mut fresh, &mut [], &states, fresh_obj, None);
        f.exposed_arrays.insert(fresh_id);
        assert_ne!(arr_id, fresh_id);
        assert!(f.array_length(arr_id).is_err());
    }
    #[test]
    fn ordinary_static_witness_rejects_wrong_parent_shadow_opcode_and_native_route() {
        use armr_package::{ManagedCallSignature, ManagedRef};
        let mut p = crate::transparent_base_tests::program(None, false);
        let class = |owner: &str, parent, access| ManagedObjectClass {
            owner: owner.into(),
            parent,
            access,
            interfaces: vec![],
            instance_fields: vec![],
        };
        p.app_objects = vec![
            class("test/Base", None, 0x401),
            class("test/Leaf", Some(0), 0x11),
            class("test/Other", None, 0x11),
        ];
        let first = p.refs.len();
        let reference = |owner: &str| ManagedRef {
            class: owner.into(),
            name: "score".into(),
            signature: "(I)I".into(),
        };
        p.refs.extend([
            reference("test/Base"),
            reference("test/Leaf"),
            reference("test/Other"),
        ]);
        let helper = |owner: &str| {
            (
                ManagedBody {
                    owner: owner.into(),
                    is_static: true,
                    private: false,
                    registers: 1,
                    inputs: 1,
                    outputs: 0,
                    insns: vec![0x000f],
                    tries: vec![],
                },
                ManagedCallSignature {
                    params: vec![T::Int],
                    result: T::Int,
                },
            )
        };
        p.helpers.insert(first, helper("test/Base"));
        p.helper_access.insert(first, 9);
        p.used_calls.insert(first + 1);
        p.ordinary_static_dispatch.insert(first + 1, first);
        assert!(validate_ordinary_statics(&p, false).is_ok());
        assert_eq!(
            crate::resolve_app_helper(&p, "test/App", 0x71, first + 1).unwrap(),
            Some(first)
        );
        assert!(crate::resolve_app_helper(&p, "test/App", 0x6e, first + 1).is_err());
        assert!(crate::resolve_app_helper(&p, "test/App", 0x71, first).is_err()); // no direct witness
        assert!(validate_ordinary_statics(&p, true).is_err());
        p.helpers.insert(first + 2, helper("test/Other"));
        p.helper_access.insert(first + 2, 9);
        p.ordinary_static_dispatch.insert(first + 1, first + 2);
        assert!(validate_ordinary_statics(&p, false).is_err());
        p.ordinary_static_dispatch.insert(first + 1, first);
        p.helpers.insert(first + 1, helper("test/Leaf"));
        p.helper_access.insert(first + 1, 9);
        assert!(validate_ordinary_statics(&p, false).is_err()); // cannot bypass own hide
        p.ordinary_static_dispatch.insert(first + 1, first + 1);
        assert!(validate_ordinary_statics(&p, false).is_ok());
        p.helper_access.insert(first, 0x19);
        assert!(validate_ordinary_statics(&p, false).is_err()); // final base
    }

    #[test]
    fn static_reference_native_borrow_validates_ready_owner_target_and_final() {
        use armr_package::ManagedStaticSlot;
        let mut p = crate::transparent_base_tests::program(None, false);
        p.app_objects = vec![
            ManagedObjectClass {
                parent: None,
                owner: "test/Node".into(),
                access: 0x11,
                interfaces: Vec::new(),
                instance_fields: vec![],
            },
            ManagedObjectClass {
                parent: None,
                owner: "test/Token".into(),
                access: 0x11,
                interfaces: Vec::new(),
                instance_fields: vec![],
            },
        ];
        p.static_slots = vec![
            ManagedStaticSlot {
                owner: "test/Node".into(),
                name: "shared".into(),
                descriptor: "Ltest/Node;".into(),
                kind: K::ObjectRef(0),
                access: 9,
                initial: 0,
            },
            ManagedStaticSlot {
                owner: "test/Node".into(),
                name: "fixed".into(),
                descriptor: "Ltest/Node;".into(),
                kind: K::ObjectRef(0),
                access: 0x19,
                initial: 0,
            },
        ];
        let mut h = Heap::default();
        let ready = |h: &mut Heap, c: usize| {
            let Value::Object(id) = h.allocate(c, &p.app_objects[c]).unwrap() else {
                panic!()
            };
            h.begin(id, c).unwrap();
            h.parent(id, c).unwrap();
            h.finish(id, c).unwrap();
            h.native_id(id).unwrap()
        };
        let a = ready(&mut h, 0);
        let b = ready(&mut h, 0);
        let third = ready(&mut h, 0);
        let wrong = ready(&mut h, 1);
        let mut states = std::collections::BTreeMap::from([
            ("test/Node".into(), StaticInitState::Ready),
            ("test/Token".into(), StaticInitState::Ready),
        ]);
        let mut cells = [Value::Object(third.index()), Value::Object(a.index())];
        let field;
        {
            let mut f = OwnedFields::new(&p, &mut h, &mut cells, &states, a, Some(b));
            field = f
                .lookup_static("test/Node", "shared", "Ltest/Node;")
                .unwrap();
            let fixed = f
                .lookup_static("test/Node", "fixed", "Ltest/Node;")
                .unwrap();
            assert_eq!(f.read_static("test/Node", field).unwrap(), Some(third));
            assert!(f.result_ready(third, 0).is_ok());
            f.exposed.insert(wrong);
            assert!(f.write_static("test/Node", field, Some(wrong)).is_err());
            assert_eq!(f.read_static("test/Node", field).unwrap(), Some(third));
            assert!(f.write_static("test/Node", fixed, Some(b)).is_err());
            assert!(f.read_static("test/Token", field).is_err());
            f.write_static("test/Node", field, Some(b)).unwrap();
        }
        assert!(cells[0] == Value::Object(b.index()));
        states.insert("test/Node".into(), StaticInitState::Failed);
        let mut f = OwnedFields::new(&p, &mut h, &mut cells, &states, a, Some(b));
        assert!(f.read_static("test/Node", field).is_err());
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
                parent: None,
                owner: "test/Node".into(),
                access: 0x11,
                interfaces: Vec::new(),
                instance_fields: vec![
                    field("next", "Ltest/Node;", K::ObjectRef(0), 1),
                    field("token", "Ltest/Token;", K::ObjectRef(1), 1),
                    field("count", "I", K::Int, 1),
                    field("fixed", "I", K::Int, 0x11),
                ],
            },
            ManagedObjectClass {
                parent: None,
                owner: "test/Token".into(),
                access: 0x11,
                interfaces: Vec::new(),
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
            let states = std::collections::BTreeMap::new();
            let mut f = OwnedFields::new(&p, &mut heap, &mut [], &states, aid, Some(bid));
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
        let states = std::collections::BTreeMap::new();
        let mut f = OwnedFields::new(&p, &mut fresh, &mut [], &states, other_id, None);
        assert!(f.owner(aid).is_err());
        assert!(f.read(other_id, count).is_err());
        let cur = f.lookup("test/Node", "count", "I").unwrap();
        assert_eq!(f.read(other_id, cur).unwrap(), NativeFieldValue::Int(0));
    }
    #[test]
    fn object_heap_is_bounded_and_failed_identity_never_reused() {
        let class = ManagedObjectClass {
            parent: None,
            owner: "test/Counter".into(),
            access: 0x11,
            interfaces: Vec::new(),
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
        heap.begin(1, 0).unwrap();
        heap.parent(1, 0).unwrap();
        heap.finish(1, 0).unwrap();
        heap.fail(1);
        assert!(heap.ready(1, 0).is_ok());
        heap.fail(0);
        assert!(heap.begin(0, 0).is_err());
        assert!(heap.allocate(0, &class).is_err());
        assert!(!heap.all_ready());
    }
}
