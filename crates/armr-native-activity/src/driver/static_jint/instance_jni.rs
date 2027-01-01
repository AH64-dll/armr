//! Exact standalone ARM64 object JNI bindings. No host/raw references cross
//! the managed VM boundary; session owns host-only identities.
use super::*;
use crate::jni::{Jni, ScopedFieldDispatch};
use armr_dex::{
    NativeFieldValue, NativeObjectCall, NativeObjectResult, OwnedArrayId, OwnedFieldId,
    OwnedFields, OwnedObjectId, OwnedStaticFieldId,
};
use armr_jni::vm::{OwnedArrayIdentity, OwnedInstanceIdentity};
use armr_memory::AddressSpace;
use armr_package::ManagedFieldKind as K;
use armr_package::{
    exact_owned_instance_native, owned_instance_catalog_export_addresses, owned_instance_signature,
};

pub struct OwnedInstanceJni {
    driver: Driver<NoMedia>,
    entries: Vec<(String, String, String, u64)>,
    identities: BTreeMap<OwnedObjectId, OwnedInstanceIdentity>,
    array_identities: BTreeMap<OwnedArrayId, OwnedArrayIdentity>,
    field_tokens: BTreeMap<u64, OwnedFieldId>,
    static_tokens: BTreeMap<u64, OwnedStaticFieldId>,
    calls_left: usize,
}

impl OwnedInstanceJni {
    pub fn open(
        parts: &[&[u8]],
        root: &str,
        elf: &[u8],
        methods: &[(String, String, String)],
    ) -> Result<Self, Fault> {
        if methods.is_empty()
            || methods.len() > OWNED_STATIC_JINT_MAX_METHODS
            || parts.is_empty()
            || parts.len() > MAX_DEX_PARTS
            || elf.is_empty()
            || elf.len() > MAX_ELF_BYTES
        {
            return Err(Fault::Bounds);
        }
        let one = parts.len() == 1;
        let mut total = 0usize;
        for part in parts {
            if part.is_empty()
                || part.len()
                    > if one {
                        MAX_DEX_BYTES
                    } else {
                        MAX_MULTI_DEX_PART_BYTES
                    }
            {
                return Err(Fault::Bounds);
            }
            total = total.checked_add(part.len()).ok_or(Fault::Bounds)?;
        }
        if total
            > if one {
                MAX_DEX_BYTES
            } else {
                MAX_MULTI_DEX_BYTES
            }
        {
            return Err(Fault::Bounds);
        }
        let mut metadata = parse_dex_metadata(parts[0]).map_err(|_| Fault::Input)?;
        for part in &parts[1..] {
            metadata
                .merge(parse_dex_metadata(part).map_err(|_| Fault::Input)?)
                .map_err(|_| Fault::Input)?;
        }
        metadata.validate_hierarchy().map_err(|_| Fault::Input)?;
        bounded_metadata(&metadata)?;
        for (index, (owner, name, desc)) in methods.iter().enumerate() {
            validate_names(owner, name)?;
            let class = metadata.class(owner).ok_or(Fault::MissingEntry)?;
            if !exact_owned_instance_native(class, name, desc)
                || methods[..index]
                    .iter()
                    .any(|m| m.0 == *owner && m.1 == *name)
            {
                return Err(Fault::Input);
            }
        }
        let exports =
            owned_instance_catalog_export_addresses(elf, methods).map_err(export_error)?;
        let catalog = BTreeMap::from([(root, elf)]);
        let driver = map_admitted_exports(root, &catalog, &exports)?;
        let entries = methods
            .iter()
            .cloned()
            .zip(exports)
            .map(|((o, n, d), (_, pc))| (o, n, d, pc))
            .collect();
        Ok(Self {
            driver,
            entries,
            identities: BTreeMap::new(),
            array_identities: BTreeMap::new(),
            field_tokens: BTreeMap::new(),
            static_tokens: BTreeMap::new(),
            calls_left: MAX_INPUTS,
        })
    }

    pub fn call(
        &mut self,
        call: NativeObjectCall<'_>,
        fields: &mut OwnedFields<'_>,
    ) -> Result<NativeObjectResult, Fault> {
        if self.driver.stopped {
            return Err(Fault::Stopped);
        }
        let result = self.call_checked(call, fields);
        if result.is_err() {
            self.driver.stop();
        }
        result
    }
    fn call_checked(
        &mut self,
        call: NativeObjectCall<'_>,
        fields: &mut OwnedFields<'_>,
    ) -> Result<NativeObjectResult, Fault> {
        let (owner, method, descriptor, receiver, argument, selector) = (
            call.owner(),
            call.method(),
            call.descriptor(),
            call.receiver(),
            call.argument(),
            call.selector(),
        );
        let entry = self
            .entries
            .iter()
            .find(|(o, n, d, _)| o == owner && n == method && d == descriptor)
            .map(|x| x.3)
            .ok_or(Fault::Input)?;
        let returns_ref = owned_instance_signature(owner, descriptor).ok_or(Fault::Input)?;
        if self.calls_left == 0
            || receiver.index() >= 32
            || argument.is_some_and(|id| id.index() >= 32)
        {
            return Err(Fault::Bounds);
        }
        if !self.driver.code.accepts(self.driver.cpu.memory(), entry) {
            return Err(Fault::MissingEntry);
        }
        if fields.owner(receiver).map_err(field_error)? != owner
            || argument.is_some_and(|id| !fields.owner(id).is_ok_and(|c| c == owner))
        {
            return Err(Fault::Ownership);
        }
        self.driver.jni.begin_owned_instance()?;
        let outcome = (|| {
            let mut context = FieldContext {
                fields,
                identities: &mut self.identities,
                array_identities: &mut self.array_identities,
                tokens: &mut self.field_tokens,
                static_tokens: &mut self.static_tokens,
            };
            let receiver_local = context.localize(&mut self.driver.jni, receiver)?;
            let argument_local = match argument {
                Some(id) => context.localize(&mut self.driver.jni, id)?,
                None => 0,
            };
            let registers = [
                crate::jni::ENV,
                receiver_local,
                argument_local,
                u64::from(selector as u32),
            ];
            self.calls_left -= 1;
            let raw = self
                .driver
                .call_inner_scoped(entry, &registers, Some(&mut context))
                .map_err(|error| {
                    self.driver
                        .last_fault
                        .take()
                        .unwrap_or_else(|| Fault::from(error))
                })?;
            if !returns_ref {
                return Ok(NativeObjectResult::Int(raw as u32 as i32));
            }
            if raw == 0 {
                return Ok(NativeObjectResult::Ref(None));
            }
            let id = context.resolve(&self.driver.jni, raw)?;
            if context.fields.owner(id).map_err(field_error)? != owner {
                return Err(Fault::Service(
                    "JNI instance return is not exact declared object class",
                ));
            }
            Ok(NativeObjectResult::Ref(Some(id)))
        })();
        let ended = self.driver.jni.end_owned_instance();
        match (outcome, ended) {
            (Ok(v), Ok(())) => Ok(v),
            (Err(call), Err(cleanup)) => Err(Fault::NativeBoundaryCleanup {
                call: Box::new(call),
                cleanup: Box::new(cleanup),
            }),
            (Err(e), Ok(())) | (Ok(_), Err(e)) => Err(e),
        }
    }
    pub fn jni_calls(&self) -> u64 {
        self.driver.jni.calls
    }
    pub fn finish(mut self) -> Result<(), Fault> {
        self.identities.clear();
        self.array_identities.clear();
        self.field_tokens.clear();
        self.static_tokens.clear();
        self.driver.finish_process().map(|_| ())
    }
}

fn field_error(error: armr_types::ArmrError) -> Fault {
    Fault::ManagedField(error.message)
}
/// One synchronous call borrows precisely the managed interpreter cells and
/// the per-launch JNI identity/member catalog. No duplicated instance data.
struct FieldContext<'a, 'p> {
    fields: &'a mut OwnedFields<'p>,
    identities: &'a mut BTreeMap<OwnedObjectId, OwnedInstanceIdentity>,
    array_identities: &'a mut BTreeMap<OwnedArrayId, OwnedArrayIdentity>,
    tokens: &'a mut BTreeMap<u64, OwnedFieldId>,
    static_tokens: &'a mut BTreeMap<u64, OwnedStaticFieldId>,
}
impl FieldContext<'_, '_> {
    fn localize(&mut self, jni: &mut Jni, id: OwnedObjectId) -> Result<u64, Fault> {
        let owner = self.fields.owner(id).map_err(field_error)?;
        if let std::collections::btree_map::Entry::Vacant(slot) = self.identities.entry(id) {
            slot.insert(jni.owned_instance_identity(owner)?);
        }
        jni.localize_owned_instance(&self.identities[&id], owner)
    }
    fn localize_array(&mut self, jni: &mut Jni, id: OwnedArrayId) -> Result<u64, Fault> {
        let component = self.fields.array_component(id).map_err(field_error)?;
        if let std::collections::btree_map::Entry::Vacant(slot) = self.array_identities.entry(id) {
            slot.insert(jni.owned_array_identity(component)?);
        }
        jni.localize_owned_array(&self.array_identities[&id], component)
    }
    fn resolve_array(&self, jni: &Jni, raw: u64) -> Result<OwnedArrayId, Fault> {
        if raw == 0 {
            return Err(Fault::Service("JNI managed array receiver is null"));
        }
        for id in self.fields.exposed_arrays() {
            if let Some(identity) = self.array_identities.get(&id) {
                let component = self.fields.array_component(id).map_err(field_error)?;
                if jni.owned_array_matches(raw, identity, component)? {
                    return Ok(id);
                }
            }
        }
        Err(Fault::Service(
            "JNI reference is not an exposed managed array identity",
        ))
    }
    fn resolve(&self, jni: &Jni, raw: u64) -> Result<OwnedObjectId, Fault> {
        if raw == 0 {
            return Err(Fault::Service("JNI instance field receiver is null"));
        }
        for id in self.fields.exposed() {
            if let Some(identity) = self.identities.get(&id) {
                let owner = self.fields.owner(id).map_err(field_error)?;
                if jni.owned_instance_matches(raw, identity, owner)? {
                    return Ok(id);
                }
            }
        }
        Err(Fault::Service(
            "JNI instance return is not an exact input identity or admitted field identity",
        ))
    }
}
fn cstring(mem: &AddressSpace, at: u64, cap: usize) -> Result<String, Fault> {
    if at == 0 {
        return Err(Fault::Memory);
    }
    let mut bytes = Vec::new();
    for i in 0..=cap {
        let mut b = [0];
        mem.read(at.checked_add(i as u64).ok_or(Fault::Memory)?, &mut b)
            .map_err(|_| Fault::Memory)?;
        if b[0] == 0 {
            let text =
                armr_jni::text::JavaString::from_modified_utf8(&bytes).map_err(|_| Fault::Input)?;
            return String::from_utf16(text.units()).map_err(|_| Fault::Input);
        }
        if i == cap {
            // No admitted declaration can match a longer name/descriptor.
            return Err(Fault::Service(
                "JNI exact instance field declaration not found",
            ));
        }
        bytes.push(b[0]);
    }
    Err(Fault::Bounds)
}
fn slot_get(kind: K) -> Option<u16> {
    Some(match kind {
        K::ObjectRef(_) | K::ArrayRef(_) => 95,
        K::Boolean => 96,
        K::Byte => 97,
        K::Char => 98,
        K::Short => 99,
        K::Int => 100,
        K::Long => 101,
        K::View | K::ActivityReference(_) => return None,
    })
}
impl ScopedFieldDispatch for FieldContext<'_, '_> {
    fn call(
        &mut self,
        jni: &mut Jni,
        slot: u16,
        raw: [u64; 3],
        mem: &AddressSpace,
    ) -> Result<u64, Fault> {
        // Official JNI GetArrayLength 171, GetObjectArrayElement 173,
        // SetObjectArrayElement 174. No native allocation or VM array mirror.
        if matches!(slot, 171 | 173 | 174) {
            let array = self.resolve_array(jni, raw[0])?;
            return match slot {
                171 => Ok(self.fields.array_length(array).map_err(field_error)? as u64),
                173 => match self
                    .fields
                    .array_read(array, raw[1] as u32 as i32)
                    .map_err(field_error)?
                {
                    Some(id) => self.localize(jni, id),
                    None => Ok(0),
                },
                174 => {
                    let value = if raw[2] == 0 {
                        None
                    } else {
                        Some(self.resolve(jni, raw[2])?)
                    };
                    self.fields
                        .array_write(array, raw[1] as u32 as i32, value)
                        .map_err(field_error)?;
                    Ok(0)
                }
                _ => unreachable!(),
            };
        }
        // Official JNI table slots: GetStaticFieldID 144,
        // GetStaticObjectField 145, SetStaticObjectField 154.
        if slot == 144 {
            let owner = jni.current_field_class(raw[0])?;
            let (name_cap, desc_cap) = self
                .fields
                .static_lookup_limits(&owner)
                .map_err(field_error)?;
            let name = cstring(mem, raw[1], name_cap)?;
            let descriptor = cstring(mem, raw[2], desc_cap)?;
            let field = self
                .fields
                .lookup_static(&owner, &name, &descriptor)
                .map_err(field_error)?;
            if let Some((&token, _)) = self.static_tokens.iter().find(|(_, f)| **f == field) {
                return Ok(token);
            }
            if self.static_tokens.len() >= self.fields.static_declared_count() {
                return Err(Fault::Bounds);
            }
            let token = jni.new_field_token()?;
            self.static_tokens.insert(token, field);
            return Ok(token);
        }
        if matches!(slot, 145 | 154) {
            let owner = jni.current_field_class(raw[0])?;
            let field = *self
                .static_tokens
                .get(&raw[1])
                .ok_or(Fault::Service("invalid or foreign JNI static field ID"))?;
            if slot == 145 {
                return match self
                    .fields
                    .read_static(&owner, field)
                    .map_err(field_error)?
                {
                    Some(id) => self.localize(jni, id),
                    None => Ok(0),
                };
            }
            let value = if raw[2] == 0 {
                None
            } else {
                Some(self.resolve(jni, raw[2])?)
            };
            self.fields
                .write_static(&owner, field, value)
                .map_err(field_error)?;
            return Ok(0);
        }
        if slot == 94 {
            let owner = jni.current_field_class(raw[0])?;
            let (name_cap, descriptor_cap) =
                self.fields.lookup_limits(&owner).map_err(field_error)?;
            let name = cstring(mem, raw[1], name_cap)?;
            let descriptor = cstring(mem, raw[2], descriptor_cap)?;
            let field = self
                .fields
                .lookup(&owner, &name, &descriptor)
                .map_err(field_error)?;
            if let Some((&token, _)) = self.tokens.iter().find(|(_, f)| **f == field) {
                return Ok(token);
            }
            // At most the existing aggregate admitted field declarations.
            if self.tokens.len() >= self.fields.declared_count() {
                return Err(Fault::Bounds);
            }
            let id = jni.new_field_token()?;
            self.tokens.insert(id, field);
            return Ok(id);
        }
        let field = *self
            .tokens
            .get(&raw[1])
            .ok_or(Fault::Service("invalid or foreign JNI field ID"))?;
        let get =
            slot_get(field.kind()).ok_or(Fault::Service("unsupported exact JNI field kind"))?;
        if slot != get && slot != get + 9 {
            return Err(Fault::Service(
                "JNI field opcode does not match exact descriptor",
            ));
        }
        let receiver = self.resolve(jni, raw[0])?;
        if slot == get {
            match self.fields.read(receiver, field).map_err(field_error)? {
                NativeFieldValue::Int(n) => Ok(u64::from(n as u32)),
                NativeFieldValue::Long(n) => Ok(n as u64),
                NativeFieldValue::Ref(None) => Ok(0),
                NativeFieldValue::Ref(Some(id)) => self.localize(jni, id),
                NativeFieldValue::Array(None) => Ok(0),
                NativeFieldValue::Array(Some(id)) => self.localize_array(jni, id),
            }
        } else {
            let value = match field.kind() {
                K::ObjectRef(_) => NativeFieldValue::Ref(if raw[2] == 0 {
                    None
                } else {
                    Some(self.resolve(jni, raw[2])?)
                }),
                K::ArrayRef(_) => NativeFieldValue::Array(if raw[2] == 0 {
                    None
                } else {
                    Some(self.resolve_array(jni, raw[2])?)
                }),
                K::Long => NativeFieldValue::Long(raw[2] as i64),
                K::Int => NativeFieldValue::Int(raw[2] as u32 as i32),
                K::Boolean => NativeFieldValue::Int(i32::from(raw[2] as u8)),
                K::Byte => NativeFieldValue::Int(i32::from(raw[2] as i8)),
                K::Char => NativeFieldValue::Int(i32::from(raw[2] as u16)),
                K::Short => NativeFieldValue::Int(i32::from(raw[2] as i16)),
                K::View | K::ActivityReference(_) => {
                    return Err(Fault::Service("unsupported Activity field in native scope"))
                }
            };
            self.fields
                .write(receiver, field, value)
                .map_err(field_error)?;
            Ok(0)
        }
    }
}
