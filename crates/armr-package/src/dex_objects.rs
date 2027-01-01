//! Exact ordinary app-object layouts, including bounded reference fields.
//! No platform identity, inheritance or reflection is inferred.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagedObjectType {
    Void,
    Int,
    Ref(usize),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedObjectClass {
    pub owner: String,
    /// Exact verified direct app-owned abstract interfaces (managed-only).
    pub interfaces: Vec<String>,
    pub instance_fields: Vec<ManagedObjectField>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedObjectField {
    pub name: String,
    pub descriptor: String,
    pub kind: ManagedFieldKind,
    pub access: u32,
}

/// A declaration-only JNI instance binding, not a fabricated DEX body.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedObjectNativeMethod {
    pub class: usize,
    pub access: u32,
    pub returns_ref: bool,
}

/// Initial native-object ABI admits precisely (Lowner;I)I or (Lowner;I)Lowner;.
pub fn owned_instance_signature(owner: &str, descriptor: &str) -> Option<bool> {
    if owner.is_empty()
        || ["java/", "javax/", "android/", "dalvik/"]
            .iter()
            .any(|p| owner.starts_with(p))
        || owner
            .split('/')
            .any(|p| p.is_empty() || p.bytes().any(|b| matches!(b, b';' | b'[' | b'.' | 0)))
    {
        return None;
    }
    let prefix = format!("(L{owner};I)");
    match descriptor.strip_prefix(&prefix)? {
        "I" => Some(false),
        tail if tail == format!("L{owner};") => Some(true),
        _ => None,
    }
}

pub fn exact_owned_instance_native(class: &DexClass, name: &str, descriptor: &str) -> bool {
    let mut methods = class.methods.iter().filter(|m| m.name == name);
    let Some(m) = methods.next() else {
        return false;
    };
    methods.next().is_none()
        && m.descriptor == descriptor
        && m.is_native()
        && !m.is_static()
        && m.code_offset == 0
        && m.access & !(NATIVE | 0x7 | 0x10 | 0x1000) == 0
        && (m.access & 7).count_ones() <= 1
        && owned_instance_signature(&class.name, descriptor).is_some()
        && class.access & 0x10 != 0
        && class.access & !(0x1 | 0x10 | 0x1000) == 0
        && class.superclass.as_deref() == Some("java/lang/Object")
        && class.interfaces.is_empty()
}

pub struct ManagedObjectMethod {
    pub class: usize,
    pub body: ManagedBody,
    pub access: u32,
    pub constructor: bool,
    pub params: Vec<ManagedObjectType>,
    pub result: ManagedObjectType,
}

pub(super) fn validate_object_class(
    root: &str,
    c: &DexClass,
    meta: &DexMetadata,
    allow_interfaces: bool,
) -> Result<()> {
    if c.name == root
        || !in_same_package(root, &c.name)
        || c.superclass.as_deref() != Some("java/lang/Object")
        || (!allow_interfaces && !c.interfaces.is_empty())
        || c.access & 0x10 == 0
        || c.access & !(0x1 | 0x10 | 0x1000) != 0
        || c.methods
            .iter()
            .any(|m| m.name == "finalize" && m.descriptor == "()V")
    {
        return Err(unsupported("ordinary app object requires a final concrete same-package direct Object class without interfaces or finalizer"));
    }
    if !c.interfaces.is_empty() {
        interfaces::validate_object(meta,c).map_err(|e| ArmrError::new(ErrorKind::Unsupported,format!("ordinary app object requires a final concrete same-package class with exact supported APK-owned interfaces: {}",e.message)))?;
    }
    let mut count = 0usize;
    for f in &c.fields {
        let primitive = inherited_instance_kind(&f.descriptor).is_some();
        if f.access & STATIC != 0 {
            if (!primitive && !candidate_static_ref(root, &f.descriptor))
                || !static_field_modifiers_valid(f.access)
            {
                return Err(unsupported(
                    "unsupported ordinary object static field modifiers or reference type",
                ));
            }
        } else {
            let candidate = class_name(f.descriptor.strip_prefix('[').unwrap_or(&f.descriptor))
                .is_some_and(|owner| {
                    owner != root
                        && in_same_package(root, owner)
                        && !["java/", "javax/", "android/", "dalvik/"]
                            .iter()
                            .any(|p| owner.starts_with(p))
                });
            if !primitive && !candidate {
                return Err(unsupported("ordinary app object fields must be primitive or exact admitted ordinary app references"));
            }
            if f.access & !(0x7 | 0x10 | 0x1000) != 0 || (f.access & 7).count_ones() > 1 {
                return Err(unsupported(
                    "unsupported ordinary object instance field modifiers",
                ));
            }
            count += 1;
        }
    }
    if count > 32 {
        return Err(unsupported(
            "ordinary object class exceeds existing instance slot bound",
        ));
    }
    Ok(())
}
pub(super) fn object_class(
    root: &str,
    c: &DexClass,
    owners: &[&str],
    meta: &DexMetadata,
    allow_interfaces: bool,
) -> Result<ManagedObjectClass> {
    validate_object_class(root, c, meta, allow_interfaces)?;
    let mut fields = Vec::new();
    for f in c.fields.iter().filter(|f| f.access & STATIC == 0) {
        let kind = if let Some(kind) = inherited_instance_kind(&f.descriptor) {
            kind
        } else {
            let array = f.descriptor.strip_prefix('[');
            let owner = class_name(array.unwrap_or(&f.descriptor))
                .ok_or_else(|| bad("ordinary object field descriptor"))?;
            let index = owners.iter().position(|&c| c == owner)
                    .ok_or_else(|| unsupported("ordinary app reference field target is not an actually allocated admitted class"))?;
            if array.is_some() {
                ManagedFieldKind::ArrayRef(index)
            } else {
                ManagedFieldKind::ObjectRef(index)
            }
        };
        fields.push(ManagedObjectField {
            name: f.name.clone(),
            descriptor: f.descriptor.clone(),
            kind,
            access: f.access,
        });
    }
    Ok(ManagedObjectClass {
        owner: c.name.clone(),
        interfaces: c.interfaces.clone(),
        instance_fields: fields,
    })
}
pub(super) fn exact_instance_field(
    meta: &DexMetadata,
    classes: &[ManagedObjectClass],
    owner: &str,
    name: &str,
    ty: &str,
) -> Result<Option<ManagedField>> {
    let Some(class) = classes.iter().position(|c| c.owner == owner) else {
        return Ok(None);
    };
    let declaration = meta
        .class(owner)
        .ok_or_else(|| bad("ordinary object declaration missing"))?;
    let found = declaration
        .fields
        .iter()
        .filter(|f| f.access & STATIC == 0)
        .enumerate()
        .find(|(_, f)| f.name == name && f.descriptor == ty);
    let Some((slot, f)) = found else {
        return Err(bad(
            "ordinary object field has no exact instance declaration",
        ));
    };
    let field = classes[class]
        .instance_fields
        .get(slot)
        .filter(|field| field.name == name && field.descriptor == ty && field.access == f.access)
        .ok_or_else(|| bad("ordinary object field layout mismatch"))?;
    let kind = field.kind;
    Ok(Some(ManagedField::Object {
        class,
        slot,
        kind,
        access: f.access,
    }))
}

fn take_type(
    s: &mut &str,
    classes: &[ManagedObjectClass],
    allow_void: bool,
) -> Option<ManagedObjectType> {
    match s.as_bytes().first()? {
        b'I' => {
            *s = &s[1..];
            Some(ManagedObjectType::Int)
        }
        b'V' if allow_void => {
            *s = &s[1..];
            Some(ManagedObjectType::Void)
        }
        b'L' => {
            let end = s.find(';')?;
            let owner = &s[1..end];
            let class = classes.iter().position(|c| c.owner == owner)?;
            *s = &s[end + 1..];
            Some(ManagedObjectType::Ref(class))
        }
        _ => None,
    }
}
pub(super) fn object_signature(
    m: &DexMethod,
    classes: &[ManagedObjectClass],
) -> Result<(Vec<ManagedObjectType>, ManagedObjectType)> {
    let (mut params, mut result) = m
        .descriptor
        .strip_prefix('(')
        .and_then(|x| x.split_once(')'))
        .ok_or_else(|| bad("malformed ordinary app method descriptor"))?;
    let mut args = Vec::new();
    while !params.is_empty() {
        if args.len() >= 4 {
            return Err(unsupported(
                "ordinary object method exceeds existing five argument words",
            ));
        }
        args.push(take_type(&mut params, classes, false).ok_or_else(|| {
            unsupported(
                "ordinary object method requires int or exact admitted app reference arguments",
            )
        })?);
    }
    let ret = take_type(&mut result, classes, true)
        .filter(|_| result.is_empty())
        .ok_or_else(|| unsupported("ordinary object method requires void, int or an exact admitted app reference result"))?;
    Ok((args, ret))
}

pub fn verify_managed_object_constructor(body: &ManagedBody, refs: &[ManagedRef]) -> Result<()> {
    if body.is_static
        || body.inputs == 0
        || body.inputs > body.registers
        || !body.tries.is_empty()
        || body.insns.len() < 4
    {
        return Err(unsupported(
            "ordinary object constructor has incompatible frame",
        ));
    }
    let this = body.registers - body.inputs;
    let w = &body.insns;
    if direct_constructor_receiver(w[0], w[2]) != Some(this as u16)
        || w.last() != Some(&0x000e)
        || !refs.get(usize::from(w[1])).is_some_and(|r| {
            r.class == "java/lang/Object" && r.name == "<init>" && r.signature == "()V"
        })
    {
        return Err(unsupported(
            "ordinary object constructor must first invoke exact Object.<init>()V on this",
        ));
    }
    let mut at = 3;
    while at < w.len() {
        let word = w[at];
        let (width, data) = crate::managed_item_span(w, at)?;
        if data
            || !(matches!(word as u8,
            0x01..=0x06 | 0x07..=0x09 | 0x12..=0x19 |
            0x52..=0x5f |
            0x7b..=0x7e | 0x81 | 0x84 | 0x8d..=0x8f |
            0x90..=0xa5 | 0xb0..=0xc5 | 0xd0..=0xe2)
                || (word == 0x000e && at + 1 == w.len()))
        {
            return Err(unsupported(
                "ordinary object constructor has unsupported non-primitive side effect",
            ));
        }
        at += width;
    }
    Ok(())
}

pub(super) fn object_method(
    m: &DexMethod,
    class: usize,
    body: ManagedBody,
    classes: &[ManagedObjectClass],
    refs: &[ManagedRef],
) -> Result<ManagedObjectMethod> {
    let constructor = m.name == "<init>";
    if m.is_static()
        || m.code_offset == 0
        || (m.access & 7).count_ones() > 1
        || m.access & !(0x7 | 0x10 | 0x1000 | CONSTRUCTOR) != 0
        || (m.name.starts_with('<') && !constructor)
        || ((m.access & CONSTRUCTOR != 0) != constructor)
    {
        return Err(unsupported(
            "unsupported ordinary object method declaration",
        ));
    }
    let (params, result) = object_signature(m, classes)?;
    if body.inputs != 1 + params.len() || body.owner != classes[class].owner {
        return Err(unsupported(
            "ordinary object method frame does not match exact declaration",
        ));
    }
    if constructor {
        if result != ManagedObjectType::Void || params.iter().any(|p| *p != ManagedObjectType::Int)
        {
            return Err(unsupported(
                "ordinary object constructor requires integer arguments and void result",
            ));
        }
        verify_managed_object_constructor(&body, refs)?;
    }
    Ok(ManagedObjectMethod {
        class,
        body,
        access: m.access,
        constructor,
        params,
        result,
    })
}
