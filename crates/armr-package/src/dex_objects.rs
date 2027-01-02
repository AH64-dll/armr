//! Exact ordinary app-object layouts, including bounded reference fields.
//! No platform identity, inheritance or reflection is inferred.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagedObjectType {
    Void,
    Int,
    String,
    Ref(usize),
    /// Exact one-dimensional array of an admitted final ordinary component.
    ArrayRef(usize),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedObjectClass {
    pub owner: String,
    /// Exact checked source class access flags.
    pub access: u32,
    /// One exact app-owned abstract direct-Object parent (managed-only).
    /// Layout slots remain declared on each layer; only final leaves allocate.
    pub parent: Option<usize>,
    /// Exact verified transitive app-owned abstract interfaces (managed-only).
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
        || owner.split('/').any(|p| {
            p.is_empty()
                || p.bytes()
                    .any(|b| matches!(b, b';' | b'[' | b'.' | b'(' | b')' | 0))
        })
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
    pub constructor_plan: Option<ManagedConstructorPlan>,
    pub params: Vec<ManagedObjectType>,
    pub result: ManagedObjectType,
}

/// Exact source-resolved public ordinary virtual declaration and concrete
/// targets. This table is distinct from interface and Activity dispatch.
pub struct ManagedOrdinaryVirtual {
    pub symbolic: usize,
    pub declaring: usize,
    pub access: u32,
    pub signature: ManagedCallSignature,
    pub targets: BTreeMap<usize, usize>,
}

fn ordinary_platform_method_collision(m: &DexMethod) -> bool {
    // A reference-returning clone override can have a covariant descriptor
    // (with a bridge in normal compiler output); this runtime does not model
    // Object.clone or its covariant entry points.
    (m.name == "clone" && (m.descriptor.starts_with("()L") || m.descriptor.starts_with("()[")))
        || matches!(
            (m.name.as_str(), m.descriptor.as_str()),
            ("hashCode", "()I")
                | ("wait", "()V" | "(J)V" | "(JI)V")
                | ("notify" | "notifyAll" | "finalize", "()V")
                | ("getClass", "()Ljava/lang/Class;")
                | ("equals", "(Ljava/lang/Object;)Z")
                | ("toString", "()Ljava/lang/String;")
                | ("clone", "()Ljava/lang/Object;")
        )
}
// A source declaration is only a candidate. The selected executable body's
// signature is later resolved against exact admitted object identities; this
// check never activates a class merely because its descriptor is mentioned.
fn ordinary_virtual_source_type(meta: &DexMetadata, descriptor: &str) -> bool {
    if matches!(descriptor, "I" | "V" | "Ljava/lang/String;") {
        return true;
    }
    let Some(owner) = class_name(descriptor) else {
        return false;
    };
    if ["java/", "javax/", "android/", "dalvik/"]
        .iter()
        .any(|p| owner.starts_with(p))
    {
        return false;
    }
    let Some(c) = meta.class(owner) else {
        return false;
    };
    if c.is_interface() {
        return false;
    }
    if c.access & 0x400 != 0 {
        return c.access & !(0x1 | 0x400 | 0x1000) == 0
            && c.superclass.as_deref() == Some("java/lang/Object")
            && c.interfaces.is_empty();
    }
    c.access & 0x10 != 0
        && c.access & !(0x1 | 0x10 | 0x1000) == 0
        && (c.superclass.as_deref() == Some("java/lang/Object")
            || (c.interfaces.is_empty()
                && object_parent(c, meta).is_some_and(|p| {
                    p.access & 0x400 != 0
                        && p.access & !(0x1 | 0x400 | 0x1000) == 0
                        && p.superclass.as_deref() == Some("java/lang/Object")
                        && p.interfaces.is_empty()
                        && in_same_package(&c.name, &p.name)
                })))
}
fn same_method_parameters(a: &DexMethod, b: &DexMethod) -> bool {
    a.name == b.name
        && a.descriptor
            .split_once(')')
            .zip(b.descriptor.split_once(')'))
            .is_some_and(|((left, _), (right, _))| left == right)
}

/// First ordinary inherited static ABI is deliberately primitive-only.
pub(super) fn ordinary_public_static(m: &DexMethod) -> bool {
    m.is_static()
        && m.access & 1 != 0
        && m.access & !(STATIC | 1 | 0x10 | 0x1000) == 0
        && m.code_offset != 0
        && !m.name.starts_with('<')
        && !ordinary_platform_method_collision(m)
        && !(m.descriptor.starts_with("()")
            && matches!(
                m.name.as_str(),
                "clone"
                    | "hashCode"
                    | "toString"
                    | "getClass"
                    | "notify"
                    | "notifyAll"
                    | "finalize"
                    | "wait"
            ))
        && method_word_shape(&m.descriptor, 5, false)
}

fn ordinary_public_virtual(meta: &DexMetadata, m: &DexMethod) -> bool {
    !m.name.starts_with('<')
        && !ordinary_platform_method_collision(m)
        && m.access & 1 != 0
        && m.access & !(1 | 0x10 | 0x1000) == 0
        && m.code_offset != 0
        && method_descriptor(&m.descriptor, 4, true).is_some_and(|(params, result)| {
            params.into_iter().chain(std::iter::once(result)).all(|d| {
                if let Some(component) = d.strip_prefix('[') {
                    class_name(component).is_some_and(|owner| {
                        ordinary_virtual_source_type(meta, component)
                            && meta.class(owner).is_some_and(|c| c.access & 0x10 != 0)
                    })
                } else {
                    ordinary_virtual_source_type(meta, d)
                }
            })
        })
}

// Candidate only: a base instance reference field can name an ordinary
// APK-owned scalar class or a one-dimensional array of an exact final
// ordinary class already handled by the managed-only heap. An actual
// selected field resolves against the admitted owners, not this candidate,
// and no class is activated/allocated because a descriptor mentions it.
fn ordinary_base_reference_field(
    root: &str,
    c: &DexClass,
    meta: &DexMetadata,
    descriptor: &str,
    allow_family: bool,
) -> bool {
    let array = descriptor.strip_prefix('[');
    let component = array.unwrap_or(descriptor);
    class_name(component).is_some_and(|owner| {
        owner != root
            && component != "Ljava/lang/String;"
            && ordinary_virtual_source_type(meta, component)
            && (array.is_none()
                || meta
                    .class(owner)
                    .is_some_and(|target| target.access & 0x10 != 0))
            && (in_same_package(&c.name, owner)
                || (allow_family
                    && meta
                        .class(owner)
                        .is_some_and(|target| target.access & 1 != 0)))
    })
}

/// A bounded ordinary inherited layout: an abstract same-package direct-
/// Object base with constructors, bounded public concrete typed ordinary virtual
/// methods and primitive, exact scalar reference or exact concrete-component
/// reference array instance fields. It is never allocatable or an admitted
/// array component.
pub(super) fn validate_object_base(
    root: &str,
    c: &DexClass,
    meta: &DexMetadata,
    allow_family: bool,
) -> Result<()> {
    if c.name == root
        || (!allow_family && !in_same_package(root, &c.name))
        || ["java/", "javax/", "android/", "dalvik/"]
            .iter()
            .any(|p| c.name.starts_with(p))
        || c.access & 0x400 == 0
        || c.access & !(0x1 | 0x400 | 0x1000) != 0
        || c.superclass.as_deref() != Some("java/lang/Object")
        || !c.interfaces.is_empty()
        || c.methods.is_empty()
        || !c.methods.iter().any(|m| m.name == "<init>")
        || c.methods.iter().any(|m| {
            if m.name == "<init>" {
                m.is_static() || m.code_offset == 0
            } else if m.name == "<clinit>" {
                m.descriptor != "()V"
                    || !m.is_static()
                    || m.code_offset == 0
                    || m.access & !(STATIC | CONSTRUCTOR | 0x1000) != 0
            } else if m.is_static() {
                !ordinary_public_static(m)
            } else {
                !ordinary_public_virtual(meta, m)
            }
        })
        || c.methods
            .iter()
            .filter(|m| ordinary_public_static(m))
            .any(|m| {
                c.methods.iter().any(|other| {
                    same_method_parameters(m, other) && m.descriptor != other.descriptor
                })
            })
        || c.fields.len() > 32
        || c.fields.iter().any(|f| {
            if f.access & STATIC != 0 {
                inherited_instance_kind(&f.descriptor).is_none()
                    || !static_field_modifiers_valid(f.access)
            } else {
                (inherited_instance_kind(&f.descriptor).is_none()
                    && !ordinary_base_reference_field(root, c, meta, &f.descriptor, allow_family))
                    || f.access & !(0x7 | 0x10 | 0x1000) != 0
                    || (f.access & 7).count_ones() > 1
            }
        })
    {
        return Err(unsupported("ordinary inherited base requires an exact abstract direct Object class with constructors, bounded public concrete virtual or primitive static methods and exact fields"));
    }
    Ok(())
}

pub(super) fn object_parent<'a>(c: &DexClass, meta: &'a DexMetadata) -> Option<&'a DexClass> {
    let parent = c.superclass.as_deref()?;
    (parent != "java/lang/Object")
        .then(|| meta.class(parent))
        .flatten()
}

/// Candidate exact ordinary static ancestor. This does not activate either
/// class or bypass actual allocated-object layout admission.
pub(super) fn ordinary_static_parent<'a>(
    c: &DexClass,
    meta: &'a DexMetadata,
) -> Option<&'a DexClass> {
    if c.access & 0x10 == 0 || c.access & !(0x1 | 0x10 | 0x1000) != 0 || !c.interfaces.is_empty() {
        return None;
    }
    object_parent(c, meta).filter(|p| {
        p.access & 0x400 != 0
            && p.access & !(0x1 | 0x400 | 0x1000) == 0
            && p.superclass.as_deref() == Some("java/lang/Object")
            && p.interfaces.is_empty()
            && in_same_package(&c.name, &p.name)
            && ![&c.name, &p.name].iter().any(|name| {
                ["java/", "javax/", "android/", "dalvik/"]
                    .iter()
                    .any(|prefix| name.starts_with(prefix))
            })
    })
}

/// Exact source candidate for ordinary static calls. A leaf alias may use
/// its actual direct abstract parent's method, or its own exact legal hiding
/// declaration. This does not make a symbolic class an allocated owner.
pub(super) fn ordinary_static_declaration<'a>(
    meta: &'a DexMetadata,
    r: &ManagedRef,
) -> Result<Option<(&'a DexClass, &'a DexMethod)>> {
    if r.name.starts_with('<') {
        return Ok(None);
    }
    let Some(symbolic) = meta.class(&r.class) else {
        return Ok(None);
    };
    let base = if symbolic.access & 0x400 != 0
        && symbolic.access & !(0x1 | 0x400 | 0x1000) == 0
        && symbolic.superclass.as_deref() == Some("java/lang/Object")
        && symbolic.interfaces.is_empty()
        && !["java/", "javax/", "android/", "dalvik/"]
            .iter()
            .any(|p| symbolic.name.starts_with(p))
    {
        symbolic
    } else if let Some(parent) = ordinary_static_parent(symbolic, meta) {
        parent
    } else {
        return Ok(None);
    };
    let exact = |c: &'a DexClass| {
        c.methods
            .iter()
            .find(|m| m.name == r.name && m.descriptor == r.signature)
    };
    let Some(base_method) = exact(base) else {
        return Ok(None);
    };
    if !ordinary_public_static(base_method) {
        return Err(unsupported("ordinary inherited static call requires exact public concrete primitive static declaration"));
    }
    if symbolic.name != base.name {
        if let Some(own) = exact(symbolic) {
            if base_method.access & 0x10 != 0 || !ordinary_public_static(own) {
                return Err(unsupported(
                    "ordinary inherited static has illegal final or inexact hiding declaration",
                ));
            }
            return Ok(Some((symbolic, own)));
        }
    }
    Ok(Some((base, base_method)))
}

/// Select the actual declaration for the original symbolic owner in the
/// existing one-layer ordinary hierarchy. A leaf-only method without a
/// matching base declaration stays on the legacy exact-leaf call path.
type OrdinaryVirtualDeclaration<'a> = (&'a DexClass, &'a DexMethod, &'a DexClass, &'a DexMethod);
pub(super) fn ordinary_virtual_declaration<'a>(
    meta: &'a DexMetadata,
    r: &ManagedRef,
) -> Result<Option<OrdinaryVirtualDeclaration<'a>>> {
    if r.name.starts_with('<') {
        return Ok(None);
    }
    let Some(symbolic) = meta.class(&r.class) else {
        return Ok(None);
    };
    let base = if symbolic.access & 0x400 != 0
        && symbolic.superclass.as_deref() == Some("java/lang/Object")
        && !symbolic.is_interface()
    {
        symbolic
    } else if symbolic.access & 0x10 != 0 {
        let Some(parent) = object_parent(symbolic, meta).filter(|p| {
            p.access & 0x400 != 0
                && p.superclass.as_deref() == Some("java/lang/Object")
                && !p.is_interface()
        }) else {
            return Ok(None);
        };
        parent
    } else {
        return Ok(None);
    };
    let exact = |c: &'a DexClass| {
        c.methods
            .iter()
            .find(|m| m.name == r.name && m.descriptor == r.signature)
    };
    let Some(base_method) = exact(base) else {
        if symbolic.name == base.name {
            return Err(unsupported(
                "ordinary virtual base has no exact method declaration",
            ));
        }
        return Ok(None);
    };
    if !ordinary_public_virtual(meta, base_method) {
        return Err(unsupported(
            "ordinary inherited virtual requires public concrete exact typed ordinary declaration",
        ));
    }
    let (declaring, declaration) = if symbolic.name != base.name {
        if let Some(own) = exact(symbolic) {
            if base_method.access & 0x10 != 0 || !ordinary_public_virtual(meta, own) {
                return Err(unsupported(
                    "ordinary inherited virtual has illegal final or inexact override",
                ));
            }
            (symbolic, own)
        } else {
            (base, base_method)
        }
    } else {
        (base, base_method)
    };
    Ok(Some((declaring, declaration, base, base_method)))
}

/// Exact resolved target for an actual allocated concrete leaf, never a
/// fabricated base allocation or another sibling.
pub(super) fn ordinary_virtual_target<'a>(
    meta: &'a DexMetadata,
    r: &ManagedRef,
    leaf: &'a DexClass,
) -> Result<Option<(&'a DexClass, &'a DexMethod)>> {
    let Some((_, _, base, base_method)) = ordinary_virtual_declaration(meta, r)? else {
        return Ok(None);
    };
    if leaf.access & 0x10 == 0
        || leaf.superclass.as_deref() != Some(base.name.as_str())
        || (r.class != base.name && r.class != leaf.name)
    {
        return Ok(None);
    }
    if let Some(own) = leaf
        .methods
        .iter()
        .find(|m| m.name == r.name && m.descriptor == r.signature)
    {
        if base_method.access & 0x10 != 0 || !ordinary_public_virtual(meta, own) {
            return Err(unsupported(
                "ordinary inherited virtual has illegal final or inexact override",
            ));
        }
        Ok(Some((leaf, own)))
    } else {
        Ok(Some((base, base_method)))
    }
}

/// An ordinary invoke-super is deliberately separate from virtual dispatch.
/// The symbolic owner must be the exact direct admitted base of the concrete
/// executing leaf, and selects that base's own public concrete method body.
/// No constructor, static method, Object/host method, or inherited hierarchy
/// search is admitted by this bounded route.
pub(super) fn ordinary_super_declaration<'a>(
    meta: &'a DexMetadata,
    caller: &str,
    caller_method: &DexMethod,
    r: &ManagedRef,
) -> Result<(&'a DexClass, &'a DexMethod)> {
    let leaf = meta
        .class(caller)
        .ok_or_else(|| unsupported("ordinary super requires exact selected leaf caller"))?;
    let parent = object_parent(leaf, meta)
        .filter(|p| {
            p.name == r.class
                && p.access & 0x400 != 0
                && p.superclass.as_deref() == Some("java/lang/Object")
                && p.interfaces.is_empty()
                && in_same_package(&leaf.name, &p.name)
        })
        .ok_or_else(|| {
            unsupported("ordinary super requires exact direct admitted parent declaration")
        })?;
    if leaf.access & 0x10 == 0
        || leaf.access & !(0x1 | 0x10 | 0x1000) != 0
        || !leaf.interfaces.is_empty()
        || caller_method.is_static()
        || caller_method.name.starts_with('<')
        || r.name.starts_with('<')
    {
        return Err(unsupported(
            "ordinary super requires exact nonconstructor ordinary leaf method",
        ));
    }
    let method = parent
        .methods
        .iter()
        .find(|m| m.name == r.name && m.descriptor == r.signature)
        .filter(|m| ordinary_public_virtual(meta, m))
        .ok_or_else(|| {
            unsupported("ordinary super requires exact public concrete parent method")
        })?;
    Ok((parent, method))
}

pub(super) fn validate_object_class(
    root: &str,
    c: &DexClass,
    meta: &DexMetadata,
    allow_interfaces: bool,
    allow_family: bool,
) -> Result<()> {
    let inherited = c.superclass.as_deref() != Some("java/lang/Object");
    if inherited {
        if !allow_interfaces {
            return Err(unsupported("ordinary app object requires a final concrete accessible direct Object class without interfaces or finalizer"));
        }
        let parent = object_parent(c, meta).ok_or_else(|| {
            unsupported("ordinary inherited leaf requires exact APK-owned parent")
        })?;
        if !in_same_package(&c.name, &parent.name) || !c.interfaces.is_empty() {
            return Err(unsupported("ordinary inherited leaf requires managed-only exact same-package abstract base without interfaces"));
        }
        validate_object_base(root, parent, meta, allow_family)?;
        for base_method in parent.methods.iter().filter(|m| ordinary_public_static(m)) {
            if c.methods
                .iter()
                .filter(|m| same_method_parameters(base_method, m))
                .any(|own| {
                    own.descriptor != base_method.descriptor
                        || base_method.access & 0x10 != 0
                        || !ordinary_public_static(own)
                })
            {
                return Err(unsupported(
                    "ordinary inherited static has illegal final or inexact hiding declaration",
                ));
            }
        }
        for base_method in parent
            .methods
            .iter()
            .filter(|m| ordinary_public_virtual(meta, m))
        {
            if let Some(own) = c
                .methods
                .iter()
                .find(|m| m.name == base_method.name && m.descriptor == base_method.descriptor)
            {
                if base_method.access & 0x10 != 0 || !ordinary_public_virtual(meta, own) {
                    return Err(unsupported(
                        "ordinary inherited virtual has illegal final or inexact override",
                    ));
                }
            }
        }
    }
    if c.name == root
        || (!allow_family && !in_same_package(root, &c.name))
        || ["java/", "javax/", "android/", "dalvik/"]
            .iter()
            .any(|p| c.name.starts_with(p))
        || (!allow_interfaces && !c.interfaces.is_empty())
        || c.access & 0x10 == 0
        || c.access & !(0x1 | 0x10 | 0x1000) != 0
        || c.methods
            .iter()
            .any(|m| m.name == "finalize" && m.descriptor == "()V")
    {
        return Err(unsupported("ordinary app object requires a final concrete accessible direct Object class without interfaces or finalizer"));
    }
    if !c.interfaces.is_empty() {
        interfaces::validate_object(meta,c).map_err(|e| ArmrError::new(ErrorKind::Unsupported,format!("ordinary app object requires a final concrete same-package class with exact supported APK-owned interfaces: {}",e.message)))?;
    }
    let mut count = 0usize;
    for f in &c.fields {
        let primitive = inherited_instance_kind(&f.descriptor).is_some();
        if f.access & STATIC != 0 {
            if (!primitive
                && !candidate_static_ref(if allow_family { &c.name } else { root }, &f.descriptor))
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
                        && (in_same_package(if allow_family { &c.name } else { root }, owner)
                            || (allow_family
                                && meta.class(owner).is_some_and(|cl| cl.access & 1 != 0)))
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
    allow_family: bool,
) -> Result<ManagedObjectClass> {
    let abstract_base = c.access & 0x400 != 0;
    let parent = if abstract_base {
        if !allow_interfaces {
            return Err(unsupported(
                "ordinary inherited base requires managed-only route",
            ));
        }
        validate_object_base(root, c, meta, allow_family)?;
        None
    } else {
        validate_object_class(root, c, meta, allow_interfaces, allow_family)?;
        object_parent(c, meta)
            .map(|p| {
                owners
                    .iter()
                    .position(|&o| o == p.name)
                    .ok_or_else(|| bad("ordinary inherited leaf missing exact selected parent"))
            })
            .transpose()?
    };
    let mut fields = Vec::new();
    for f in c.fields.iter().filter(|f| f.access & STATIC == 0) {
        let kind = if let Some(kind) = inherited_instance_kind(&f.descriptor) {
            kind
        } else {
            let array = f.descriptor.strip_prefix('[');
            let owner = class_name(array.unwrap_or(&f.descriptor))
                .ok_or_else(|| bad("ordinary object field descriptor"))?;
            let index = owners.iter().position(|&c| c == owner
                && meta.class(c).is_some_and(|c| c.access & 0x10 != 0
                    || (allow_interfaces && array.is_none() && c.access & 0x400 != 0)))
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
        access: c.access,
        parent,
        interfaces: interfaces::receiver_interfaces(meta, c)?,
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
    let Some(symbolic) = classes.iter().position(|c| c.owner == owner) else {
        return Ok(None);
    };
    let resolve = |class: usize| -> Result<Option<(usize, &DexField)>> {
        let declaration = meta
            .class(&classes[class].owner)
            .ok_or_else(|| bad("ordinary object declaration missing"))?;
        Ok(declaration
            .fields
            .iter()
            .filter(|f| f.access & STATIC == 0)
            .enumerate()
            .find(|(_, f)| f.name == name && f.descriptor == ty))
    };
    let mut class = symbolic;
    let mut found = resolve(class)?;
    if found.is_none() {
        if let Some(parent) = classes[class].parent {
            class = parent;
            found = resolve(class)?;
            // Private parent fields cannot be named through a child.
            if found.is_some_and(|(_, f)| f.access & PRIVATE != 0) {
                return Err(unsupported(
                    "private ordinary base field cannot be resolved through leaf",
                ));
            }
        }
    }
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedCallSignature {
    pub params: Vec<ManagedObjectType>,
    pub result: ManagedObjectType,
}
impl ManagedCallSignature {
    pub fn is_primitive(&self) -> bool {
        self.params.iter().all(|t| *t == ManagedObjectType::Int)
            && matches!(
                self.result,
                ManagedObjectType::Int | ManagedObjectType::Void
            )
    }
}

// Parse a descriptor word without conflating a UTF-8 byte count with the
// number of DEX registers. Class identities come from the checked type table.
fn take_descriptor<'a>(s: &mut &'a str, allow_void: bool, arrays: bool) -> Option<&'a str> {
    let original = *s;
    let (word, array) = if arrays && original.starts_with("[L") {
        (&original[1..], 1)
    } else {
        (original, 0)
    };
    let n = match word.as_bytes().first()? {
        b'I' => 1,
        b'V' if allow_void => 1,
        b'L' => {
            let end = word.find(';')?;
            let owner = &word[1..end];
            if owner.is_empty()
                || owner.split('/').any(|p| {
                    p.is_empty()
                        || p.bytes()
                            .any(|b| matches!(b, b';' | b'[' | b'.' | b'(' | b')' | 0))
                })
            {
                return None;
            }
            end + 1
        }
        _ => return None,
    };
    let (taken, rest) = original.split_at(n + array);
    *s = rest;
    Some(taken)
}
fn method_descriptor(desc: &str, limit: usize, arrays: bool) -> Option<(Vec<&str>, &str)> {
    let (mut params, mut result) = desc.strip_prefix('(')?.split_once(')')?;
    let mut args = Vec::new();
    while !params.is_empty() {
        if args.len() >= limit {
            return None;
        }
        args.push(take_descriptor(&mut params, false, arrays)?);
    }
    let ret = take_descriptor(&mut result, true, arrays)?;
    result.is_empty().then_some((args, ret))
}
/// Shape information only, never evidence of a resolvable or live receiver.
pub(super) fn method_word_shape(desc: &str, limit: usize, refs: bool) -> bool {
    method_descriptor(desc, limit, false).is_some_and(|(args, ret)| {
        refs || (args.iter().all(|t| *t == "I") && matches!(ret, "I" | "V"))
    })
}
/// Shared exact managed call ABI. The caller separately gates the managed-only
/// String and one-layer scalar base reference extensions; ordinary-object
/// JNI declarations keep their old exact concrete ABI.
pub fn managed_call_signature(
    desc: &str,
    classes: &[ManagedObjectClass],
    limit: usize,
    allow_string: bool,
) -> Option<ManagedCallSignature> {
    resolve_call_signature(desc, classes, limit, allow_string, false)
}

/// Ordinary managed-only call ABI. Keep the legacy helper, interface, native
/// and constructor pathways on their original signature rules.
pub fn ordinary_call_signature(
    desc: &str,
    classes: &[ManagedObjectClass],
    limit: usize,
    managed_only: bool,
) -> Option<ManagedCallSignature> {
    resolve_call_signature(desc, classes, limit, managed_only, managed_only)
}

fn resolve_call_signature(
    desc: &str,
    classes: &[ManagedObjectClass],
    limit: usize,
    allow_string: bool,
    arrays: bool,
) -> Option<ManagedCallSignature> {
    let (args, ret) = method_descriptor(desc, limit, arrays)?;
    let resolve = |d: &str| match d {
        "I" => Some(ManagedObjectType::Int),
        "V" => Some(ManagedObjectType::Void),
        "Ljava/lang/String;" => allow_string.then_some(ManagedObjectType::String),
        _ if arrays && d.starts_with("[L") => classes
            .iter()
            .position(|c| c.access & 0x10 != 0 && class_name(&d[1..]) == Some(c.owner.as_str()))
            .map(ManagedObjectType::ArrayRef),
        _ => classes
            .iter()
            .position(|c| {
                (c.access & 0x10 != 0 || (allow_string && c.access & 0x400 != 0))
                    && d.strip_prefix('L').and_then(|t| t.strip_suffix(';'))
                        == Some(c.owner.as_str())
            })
            .map(ManagedObjectType::Ref),
    };
    Some(ManagedCallSignature {
        params: args.into_iter().map(resolve).collect::<Option<_>>()?,
        result: resolve(ret)?,
    })
}
pub(super) fn object_signature(
    m: &DexMethod,
    classes: &[ManagedObjectClass],
    allow_string: bool,
) -> Result<ManagedCallSignature> {
    if m.name == "clone" && m.descriptor.starts_with("()[") {
        return Err(unsupported(
            "ordinary exact array method cannot model a platform clone override",
        ));
    }
    (if m.name == "<init>" {
        managed_call_signature(&m.descriptor, classes, 4, allow_string)
    } else {
        ordinary_call_signature(&m.descriptor, classes, 4, allow_string)
    }).ok_or_else(||unsupported("ordinary object method requires a bounded exact int, admitted app reference, exact ordinary array or managed String signature"))
}

/// Exact initialization edge selected in the verified constructor body.
/// `delegated` is only permitted for the same APK-owned final concrete class.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedConstructorPlan {
    pub site: usize,
    pub target: usize,
    pub delegated: bool,
    /// Same receiver, but to its one exact admitted abstract parent.
    pub super_call: bool,
    /// Exact, paired post-parent child allocation and constructor sites.
    /// Each child has its own identity and must finish before the outer
    /// constructor can continue (managed-only).
    pub children: Vec<ManagedConstructorChild>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ManagedConstructorChild {
    pub allocation_site: usize,
    pub allocation_type: usize,
    pub register: usize,
    pub call_site: usize,
    pub target: usize,
}

fn integer_constructor_count(target: &ManagedRef) -> Option<usize> {
    if target.name != "<init>" {
        return None;
    }
    let args = target.signature.strip_prefix('(')?.strip_suffix(")V")?;
    (args.len() <= 4 && args.bytes().all(|b| b == b'I')).then_some(args.len() + 1)
}

/// Exact direct-invoke register list, including the expected first receiver.
fn exact_constructor_registers(
    call: &[u16],
    count: usize,
    receiver: usize,
    registers: usize,
) -> bool {
    match call[0] as u8 {
        0x70 if usize::from(call[0] >> 12) == count => {
            let slots = [
                call[2] & 15,
                (call[2] >> 4) & 15,
                (call[2] >> 8) & 15,
                call[2] >> 12,
                (call[0] >> 8) & 15,
            ];
            usize::from(slots[0]) == receiver
                && slots[..count].iter().all(|&r| usize::from(r) < registers)
                && slots[count..].iter().all(|&r| r == 0)
        }
        0x76 if usize::from(call[0] >> 8) == count => {
            usize::from(call[2]) == receiver && receiver + count <= registers
        }
        _ => false,
    }
}

fn integer_preparation_destination(words: &[u16], at: usize) -> Option<usize> {
    let w = *words.get(at)?;
    match w as u8 {
        0x01 | 0x12 => Some(usize::from((w >> 8) & 15)),
        0x02 | 0x13..=0x15 => Some(usize::from(w >> 8)),
        0x03 => words.get(at + 1).map(|&w| usize::from(w)),
        _ => None,
    }
}

pub fn verify_managed_object_constructor(body: &ManagedBody, refs: &[ManagedRef]) -> Result<()> {
    managed_object_constructor_plan(body, refs, &[], None, false).map(|_| ())
}

/// Pure shape and symbolic target verification. Runtime preflight separately
/// resolves the exact selected constructor body, validates the acyclic graph,
/// and shares one allocation across the whole initialization chain.
pub fn managed_object_constructor_plan(
    body: &ManagedBody,
    refs: &[ManagedRef],
    types: &[String],
    immediate_parent: Option<&str>,
    managed_only: bool,
) -> Result<ManagedConstructorPlan> {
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
    let words = &body.insns;
    let mut site = 0usize;
    // D8 emits integer constants/moves to prepare this(int...) arguments.
    // Before the single direct call, forbid all observable side effects and
    // writes to the exact input receiver register. No branch or payload.
    while site < words.len() && managed_only {
        let (width, data) = crate::managed_item_span(words, site)?;
        let Some(dst) = integer_preparation_destination(words, site) else {
            break;
        };
        if data || dst == this || dst >= body.registers {
            return Err(unsupported("ordinary constructor argument preparation overwrites exact this or invalid register"));
        }
        site += width;
    }
    let call = words.get(site..site + 3).ok_or_else(|| {
        unsupported("ordinary object constructor must first invoke exact Object.<init>()V on this")
    })?;
    let id = usize::from(call[1]);
    let target = refs.get(id).ok_or_else(|| {
        unsupported("ordinary object constructor must first invoke exact Object.<init>()V on this")
    })?;
    let parent = immediate_parent.is_none()
        && target.class == "java/lang/Object"
        && target.name == "<init>"
        && target.signature == "()V";
    let super_call = managed_only
        && immediate_parent == Some(target.class.as_str())
        && integer_constructor_count(target).is_some();
    let delegate = managed_only
        && integer_constructor_count(target).is_some()
        && (target.class == body.owner || super_call);
    let count = if parent {
        1
    } else if delegate {
        integer_constructor_count(target).expect("verified integer constructor count")
    } else {
        0
    };
    let receiver_ok = if parent {
        site == 0 && direct_constructor_receiver(call[0], call[2]) == Some(this as u16)
    } else if delegate {
        exact_constructor_registers(call, count, this, body.registers)
    } else {
        false
    };
    if !receiver_ok || body.outputs < count || words.last() != Some(&0x000e) {
        return Err(unsupported("ordinary object constructor must first invoke exact Object.<init>()V on this or an admitted same-class constructor"));
    }
    let mut at = site + 3;
    let mut children = Vec::new();
    while at < words.len() {
        let word = words[at];
        let (width, data) = crate::managed_item_span(words, at)?;
        // A new child is paired with its exact following integer constructor,
        // optionally separated by harmless integer argument preparation. No
        // aliases, stores, branches or other calls may observe it unready.
        if managed_only && !data && word as u8 == 0x22 {
            let register = usize::from(word >> 8);
            let allocation_type = usize::from(words[at + 1]);
            let owner = types
                .get(allocation_type)
                .and_then(|d| class_name(d))
                .ok_or_else(|| {
                    unsupported(
                        "ordinary constructor child allocation requires exact app object type",
                    )
                })?;
            if register == this
                || register >= body.registers
                || ["java/", "javax/", "android/", "dalvik/"]
                    .iter()
                    .any(|p| owner.starts_with(p))
            {
                return Err(unsupported(
                    "ordinary constructor child allocation has invalid receiver or platform type",
                ));
            }
            let allocation_site = at;
            at += width;
            while at < words.len() {
                let (width, data) = crate::managed_item_span(words, at)?;
                let Some(dst) = integer_preparation_destination(words, at) else {
                    break;
                };
                let source = match words[at] as u8 {
                    0x01 => Some(usize::from(words[at] >> 12)),
                    0x02 => Some(usize::from(words[at + 1])),
                    0x03 => Some(usize::from(words[at + 2])),
                    _ => None,
                };
                if data
                    || dst == register
                    || dst == this
                    || dst >= body.registers
                    || source.is_some_and(|r| r == register || r >= body.registers)
                {
                    return Err(unsupported(
                        "ordinary constructor child preparation accesses exact unready child or invalid register",
                    ));
                }
                at += width;
            }
            let next = words.get(at..at + 3)
                .ok_or_else(|| unsupported("ordinary constructor child allocation must immediately pair with exact constructor"))?;
            let id = usize::from(next[1]);
            let target = refs.get(id).filter(|r| r.class == owner).ok_or_else(|| {
                unsupported(
                    "ordinary constructor child allocation must pair with exact class constructor",
                )
            })?;
            let count = integer_constructor_count(target)
                .ok_or_else(|| unsupported("ordinary constructor child allocation must pair with exact integer constructor"))?;
            let reused_child = if next[0] as u8 == 0x70 {
                let slots = [
                    next[2] & 15,
                    (next[2] >> 4) & 15,
                    (next[2] >> 8) & 15,
                    next[2] >> 12,
                    (next[0] >> 8) & 15,
                ];
                slots[1..count].iter().any(|&r| usize::from(r) == register)
            } else {
                false // range arguments are distinct contiguous registers
            };
            if body.outputs < count
                || reused_child
                || !exact_constructor_registers(next, count, register, body.registers)
            {
                return Err(unsupported("ordinary constructor child allocation must pair with exact constructor receiver"));
            }
            children.push(ManagedConstructorChild {
                allocation_site,
                allocation_type,
                register,
                call_site: at,
                target: id,
            });
            at += 3;
            continue;
        }
        if data
            || !(matches!(word as u8, 0x01..=0x09 | 0x12..=0x19 | 0x52..=0x5f | 0x7b..=0x7e | 0x81 | 0x84 | 0x8d..=0x8f | 0x90..=0xa5 | 0xb0..=0xc5 | 0xd0..=0xe2)
                || (managed_only
                    && matches!(word as u8, 0x21 | 0x23 | 0x44 | 0x46..=0x4b | 0x4d..=0x51))
                || (word == 0x000e && at + 1 == words.len()))
        {
            return Err(unsupported(
                "ordinary object constructor has unsupported non-primitive side effect",
            ));
        }
        at += width;
    }
    Ok(ManagedConstructorPlan {
        site,
        target: id,
        delegated: delegate,
        super_call,
        children,
    })
}

pub(super) fn object_method(
    m: &DexMethod,
    class: usize,
    body: ManagedBody,
    classes: &[ManagedObjectClass],
    refs: &[ManagedRef],
    types: &[String],
    allow_string: bool,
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
    let ManagedCallSignature { params, result } = object_signature(m, classes, allow_string)?;
    if params.iter().chain(std::iter::once(&result)).any(|t| {
        matches!(t, ManagedObjectType::ArrayRef(i) if classes[*i].access & 1 == 0
            && !in_same_package(&classes[class].owner, &classes[*i].owner))
    }) {
        return Err(unsupported(
            "ordinary method exact array component is inaccessible to declaring class",
        ));
    }
    if body.inputs != 1 + params.len() || body.owner != classes[class].owner {
        return Err(unsupported(
            "ordinary object method frame does not match exact declaration",
        ));
    }
    let constructor_plan = if constructor {
        if result != ManagedObjectType::Void || params.iter().any(|p| *p != ManagedObjectType::Int)
        {
            return Err(unsupported(
                "ordinary object constructor requires integer arguments and void result",
            ));
        }
        let immediate_parent = classes[class].parent.map(|i| classes[i].owner.as_str());
        Some(managed_object_constructor_plan(
            &body,
            refs,
            types,
            immediate_parent,
            allow_string,
        )?)
    } else {
        None
    };
    Ok(ManagedObjectMethod {
        class,
        body,
        access: m.access,
        constructor,
        constructor_plan,
        params,
        result,
    })
}

#[cfg(test)]
mod call_signature_tests {
    use super::*;
    #[test]
    fn exact_reference_word_signature_and_legacy_gate() {
        let classes = [ManagedObjectClass {
            parent: None,
            owner: "test/Node".into(),
            access: 0x11,
            interfaces: vec![],
            instance_fields: vec![],
        }];
        let sig = managed_call_signature(
            "(ILjava/lang/String;Ltest/Node;)Ljava/lang/String;",
            &classes,
            3,
            true,
        )
        .unwrap();
        assert_eq!(
            sig.params,
            vec![
                ManagedObjectType::Int,
                ManagedObjectType::String,
                ManagedObjectType::Ref(0)
            ]
        );
        assert_eq!(sig.result, ManagedObjectType::String);
        assert!(!sig.is_primitive());
        assert!(managed_call_signature(
            "(ILjava/lang/String;Ltest/Node;)Ljava/lang/String;",
            &classes,
            2,
            true
        )
        .is_none());
        assert!(managed_call_signature("(Ljava/lang/String;)V", &classes, 4, false).is_none());
        assert_eq!(
            managed_call_signature("(Ltest/Node;I)Ltest/Node;", &classes, 4, false)
                .unwrap()
                .result,
            ManagedObjectType::Ref(0)
        );
        for malformed in [
            "(V)V",
            "(Ltest/Missing;)V",
            "(Ltest/Node;)Lboot/No;",
            "([Ltest/Node;)V",
            "(J)V",
            "(Ltest/;)V",
            "(Ltest/Node)V",
            "()VI",
            "(Ltest/(bad;)V",
        ] {
            assert!(
                managed_call_signature(malformed, &classes, 4, true).is_none(),
                "{malformed}"
            );
        }
        assert!(managed_call_signature("(II)I", &classes, 2, false)
            .unwrap()
            .is_primitive());
    }
    #[test]
    fn exact_ordinary_array_call_abi_is_separate() {
        let classes = [
            ManagedObjectClass {
                owner: "test/Node".into(),
                parent: Some(1),
                access: 0x11,
                interfaces: vec![],
                instance_fields: vec![],
            },
            ManagedObjectClass {
                owner: "test/Base".into(),
                parent: None,
                access: 0x401,
                interfaces: vec![],
                instance_fields: vec![],
            },
        ];
        let desc = "([Ltest/Node;I)[Ltest/Node;";
        let sig = ordinary_call_signature(desc, &classes, 2, true).unwrap();
        assert_eq!(
            sig.params,
            vec![ManagedObjectType::ArrayRef(0), ManagedObjectType::Int]
        );
        assert_eq!(sig.result, ManagedObjectType::ArrayRef(0));
        assert!(!sig.is_primitive());
        assert!(ordinary_call_signature(desc, &classes, 1, true).is_none());
        assert!(ordinary_call_signature(desc, &classes, 2, false).is_none());
        assert!(managed_call_signature(desc, &classes, 2, true).is_none());
        for malformed in [
            "([Ltest/Base;)V",
            "([Ltest/Missing;)V",
            "([Ljava/lang/String;)V",
            "([I)V",
            "([[Ltest/Node;)V",
            "([V)V",
            "([Ltest/Node)V",
            "()[Ltest/Node;;",
            "([Ltest/Node;V)V",
            "([Ltest//Node;)V",
        ] {
            assert!(
                ordinary_call_signature(malformed, &classes, 4, true).is_none(),
                "{malformed}"
            );
        }
    }
}
