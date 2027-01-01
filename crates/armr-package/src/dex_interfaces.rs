//! Exact source-owned, public and abstract interface declarations and the
//! bounded implementation selection. No boot-interface stand-in, default
//! method, inherited interface chain or unverified receiver.
use super::*;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ManagedInterfaceTargets {
    /// Real most-derived verified Activity helper (if the family implements it).
    pub activity: Option<usize>,
    /// Exact initialized ordinary-object class index -> concrete method ID.
    pub objects: BTreeMap<usize, usize>,
}
/// The existing bounded integer/void helper ABI (receiver plus up to four
/// one-word integer arguments). Not JNI, Java reflection, or general interface ABI.
pub fn managed_interface_signature(desc: &str) -> Option<(usize, bool)> {
    let (args, ret) = desc.strip_prefix('(')?.split_once(')')?;
    (args.len() <= 4 && args.bytes().all(|b| b == b'I') && matches!(ret, "I" | "V"))
        .then_some((args.len() + 1, ret == "I"))
}
fn pure_interface<'a>(meta: &'a DexMetadata, owner: &str) -> Result<&'a DexClass> {
    let c = meta
        .class(owner)
        .ok_or_else(|| unsupported("interface has no exact APK-owned declaration"))?;
    if ["java/", "javax/", "android/", "dalvik/"]
        .iter()
        .any(|p| owner.starts_with(p))
        || c.access & (0x1 | INTERFACE | ABSTRACT) != (0x1 | INTERFACE | ABSTRACT)
        || c.access & !(0x1 | INTERFACE | ABSTRACT | 0x1000) != 0
        || c.superclass.as_deref() != Some("java/lang/Object")
        || !c.interfaces.is_empty()
        || !c.fields.is_empty()
        || c.methods.len() > 16
    {
        return Err(unsupported("interface requires a public APK-owned direct abstract declaration without parents, fields or defaults"));
    }
    for m in &c.methods {
        if m.code_offset != 0
            || m.name.starts_with('<')
            || m.access & (0x1 | ABSTRACT) != (0x1 | ABSTRACT)
            || m.access & !(0x1 | ABSTRACT | 0x1000) != 0
            || managed_interface_signature(&m.descriptor).is_none()
        {
            return Err(unsupported(
                "interface requires exact public abstract integer/void method declarations",
            ));
        }
    }
    Ok(c)
}
pub(super) fn validate_list(meta: &DexMetadata, c: &DexClass) -> Result<()> {
    // The existing executable class budget bounds admitted direct interfaces.
    if c.interfaces.len() > 8 {
        return Err(unsupported(
            "more than eight declared interfaces in bounded managed receiver",
        ));
    }
    for interface in &c.interfaces {
        pure_interface(meta, interface)?;
    }
    Ok(())
}
pub(super) fn exact_method<'a>(meta: &'a DexMetadata, r: &ManagedRef) -> Result<&'a DexMethod> {
    let c = pure_interface(meta, &r.class)?;
    c.methods
        .iter()
        .find(|m| m.name == r.name && m.descriptor == r.signature)
        .ok_or_else(|| unsupported("interface call has no exact declared method signature"))
}
fn public_implementation(m: &DexMethod) -> bool {
    m.access & 1 != 0 && family_instance_helper(m)
}
pub(super) fn object_implementation<'a>(
    c: &'a DexClass,
    interface: &str,
    decl: &DexMethod,
) -> Result<Option<&'a DexMethod>> {
    if !c.interfaces.iter().any(|name| name == interface) {
        return Ok(None);
    }
    let m = c
        .methods
        .iter()
        .find(|m| {
            m.name == decl.name && m.descriptor == decl.descriptor && public_implementation(m)
        })
        .ok_or_else(|| {
            unsupported("interface implementation missing exact public concrete receiver method")
        })?;
    Ok(Some(m))
}
pub(super) fn validate_object(meta: &DexMetadata, c: &DexClass) -> Result<()> {
    validate_list(meta, c)?;
    for name in &c.interfaces {
        for decl in &pure_interface(meta, name)?.methods {
            object_implementation(c, name, decl)?;
        }
    }
    Ok(())
}
/// A family member may declare an interface that the most-derived Activity
/// implements. Match exact signatures after base/override validation. The old
/// platform click callback is separate; it does not authorize invoke-interface.
type ActivityMethodBindings<'a> =
    BTreeMap<reachability::MethodKey<'a>, (&'a DexClass, &'a DexMethod)>;
pub(super) fn activity_bindings<'a>(
    meta: &'a DexMetadata,
    family: &[&'a DexClass],
) -> Result<(BTreeSet<String>, ActivityMethodBindings<'a>)> {
    let mut names = BTreeSet::new();
    let mut bindings = BTreeMap::new();
    for c in family {
        if c.interfaces.as_slice() == ["android/view/View$OnClickListener"] {
            continue;
        }
        for owner in &c.interfaces {
            if !names.insert(owner.clone()) {
                continue;
            }
            let interface = pure_interface(meta, owner)?;
            for decl in &interface.methods {
                let (class,method) = family.iter().find_map(|&class| {
                    class.methods.iter().find(|m| m.name == decl.name && m.descriptor == decl.descriptor).map(|m| (class,m))
                }).filter(|(_,m)| public_implementation(m))
                    .ok_or_else(|| unsupported("Activity interface lacks an exact public concrete most-derived implementation"))?;
                bindings.insert(reachability::key(&interface.name, decl), (class, method));
            }
        }
    }
    Ok((names, bindings))
}
