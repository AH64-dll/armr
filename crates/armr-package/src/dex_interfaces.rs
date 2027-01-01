//! Exact APK-owned abstract interface graphs; declarations consume source
//! metadata, not executable body budgets. No default/boot/native stand-ins.
use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedInterfaceTargets {
    /// Exact checked symbolic descriptor (one-word arguments, no JNI).
    pub signature: ManagedCallSignature,
    /// Real most-derived verified Activity helper (if the family implements it).
    pub activity: Option<usize>,
    /// Exact initialized ordinary-object class index -> concrete method ID.
    pub objects: BTreeMap<usize, usize>,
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
        || !c.fields.is_empty()
    {
        return Err(unsupported("interface requires a public APK-owned direct abstract declaration without fields or defaults"));
    }
    // The validated DEX source table already bounds declaration count and
    // descriptor sizes. An abstract declaration never consumes a selected
    // executable body slot. Type-check every actually selected call below.
    for m in &c.methods {
        if m.code_offset != 0
            || m.name.starts_with('<')
            || m.access & (0x1 | ABSTRACT) != (0x1 | ABSTRACT)
            || m.access & !(0x1 | ABSTRACT | 0x1000) != 0
        {
            return Err(unsupported(
                "interface requires exact public abstract method declarations without defaults",
            ));
        }
    }
    Ok(c)
}

fn visit<'a>(
    meta: &'a DexMetadata,
    owner: &str,
    active: &mut BTreeSet<&'a str>,
    done: &mut BTreeMap<&'a str, &'a DexClass>,
) -> Result<()> {
    if done.contains_key(owner) {
        return Ok(());
    }
    let c = pure_interface(meta, owner)?;
    if active.contains(owner) {
        return Err(unsupported("cycle in exact APK-owned interface hierarchy"));
    }
    // Preserve the existing eight-interface bound across the full distinct
    // graph per declaring concrete layer; diamonds count once.
    if active.len() + done.len() >= 8 {
        return Err(unsupported(
            "more than eight declared or inherited interfaces in bounded managed receiver",
        ));
    }
    if c.interfaces.len() > 8
        || c.interfaces.iter().collect::<BTreeSet<_>>().len() != c.interfaces.len()
    {
        return Err(unsupported(
            "invalid duplicate or excessive direct parent interfaces",
        ));
    }
    active.insert(&c.name);
    for parent in &c.interfaces {
        visit(meta, parent, active, done)?;
    }
    active.remove(c.name.as_str());
    done.insert(&c.name, c);
    Ok(())
}
fn graph<'a>(meta: &'a DexMetadata, roots: &[String]) -> Result<BTreeMap<&'a str, &'a DexClass>> {
    let mut done = BTreeMap::new();
    let mut active = BTreeSet::new();
    if roots.len() > 8 || roots.iter().collect::<BTreeSet<_>>().len() != roots.len() {
        return Err(unsupported(
            "invalid duplicate or excessive direct interfaces",
        ));
    }
    for root in roots {
        visit(meta, root, &mut active, &mut done)?;
    }
    Ok(done)
}
pub(super) fn validate_list(meta: &DexMetadata, c: &DexClass) -> Result<()> {
    graph(meta, &c.interfaces).map(|_| ())
}
pub(super) fn receiver_interfaces(meta: &DexMetadata, c: &DexClass) -> Result<Vec<String>> {
    Ok(graph(meta, &c.interfaces)?
        .keys()
        .map(|owner| (*owner).to_owned())
        .collect())
}

/// Solve symbolic resolution in the declared interface graph. Prefer its
/// exact own declaration, otherwise a deterministic exact abstract ancestor.
/// In this pure-abstract subset multiple declarations of the same full
/// name/descriptor are equivalent; no defaults or return covariance.
pub(super) fn exact_method<'a>(
    meta: &'a DexMetadata,
    r: &ManagedRef,
) -> Result<(&'a DexClass, &'a DexMethod)> {
    let g = graph(meta, std::slice::from_ref(&r.class))?;
    [g[r.class.as_str()]]
        .into_iter()
        .chain(g.values().copied())
        .find_map(|c| {
            c.methods
                .iter()
                .find(|m| m.name == r.name && m.descriptor == r.signature)
                .map(|m| (c, m))
        })
        .ok_or_else(|| {
            unsupported("interface call has no exact declared or inherited method signature")
        })
}
fn public_implementation(m: &DexMethod) -> bool {
    m.access & 1 != 0 && family_instance_method_shape(m)
}
pub(super) fn object_implementation<'a>(
    meta: &DexMetadata,
    c: &'a DexClass,
    interface: &str,
    decl: &DexMethod,
) -> Result<Option<&'a DexMethod>> {
    // Crucially check the symbolic owner, not just its declaring parent:
    // an object implementing only a parent is NOT an instance of its child.
    if !graph(meta, &c.interfaces)?.contains_key(interface) {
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
    let methods = c
        .methods
        .iter()
        .filter(|m| public_implementation(m))
        .map(|m| ((m.name.as_str(), m.descriptor.as_str()), m))
        .collect::<BTreeMap<_, _>>();
    for interface in graph(meta, &c.interfaces)?.values() {
        for decl in &interface.methods {
            if !methods.contains_key(&(decl.name.as_str(), decl.descriptor.as_str())) {
                return Err(unsupported(
                    "interface implementation missing exact public concrete receiver method",
                ));
            }
        }
    }
    Ok(())
}

/// A family member may declare an interface implemented by the most-derived
/// verified Activity. Index method identity once per family, in leaf-first
/// order even if a leaf collision is invalid (never silently fall back).
type ActivityMethodBindings<'a> =
    BTreeMap<reachability::MethodKey<'a>, (&'a DexClass, &'a DexMethod)>;
pub(super) fn activity_bindings<'a>(
    meta: &'a DexMetadata,
    family: &[&'a DexClass],
) -> Result<(BTreeSet<String>, ActivityMethodBindings<'a>)> {
    let mut names = BTreeSet::new();
    let mut bindings = BTreeMap::new();
    let mut methods = BTreeMap::new();
    for &c in family {
        for m in &c.methods {
            methods
                .entry((m.name.as_str(), m.descriptor.as_str()))
                .or_insert((c, m));
        }
    }
    for c in family {
        if c.interfaces.as_slice() == ["android/view/View$OnClickListener"] {
            continue;
        }
        for &interface in graph(meta, &c.interfaces)?.values() {
            if !names.insert(interface.name.clone()) {
                continue;
            }
            for decl in &interface.methods {
                let &(class,method)=methods.get(&(decl.name.as_str(),decl.descriptor.as_str())).filter(|(_,m)|public_implementation(m))
                    .ok_or_else(||unsupported("Activity interface lacks an exact public concrete most-derived implementation"))?;
                bindings.insert(reachability::key(&interface.name, decl), (class, method));
            }
        }
    }
    Ok((names, bindings))
}
