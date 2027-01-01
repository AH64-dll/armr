//! Checked symbolic invoke-interface to actual admitted receiver binding.
//! The linker proves source declarations and exact implementation closure;
//! this layer rechecks local method metadata rather than treating an
//! interface reference as an ordinary invoke-virtual or a host/JNI fallback.
use crate::{invalid, objects};
use armr_package::{
    managed_interface_signature, ManagedInterfaceTargets, ManagedObjectType, ManagedProgram,
};
use armr_types::Result;

fn app_name(name: &str) -> bool {
    !name.is_empty()
        && !["java/", "javax/", "android/", "dalvik/"]
            .iter()
            .any(|p| name.starts_with(p))
        && name
            .split('/')
            .all(|p| !p.is_empty() && !p.bytes().any(|b| matches!(b, b';' | b'[' | b'.' | 0)))
}
pub(super) fn admit(
    p: &ManagedProgram,
    id: usize,
    count: usize,
) -> Result<&ManagedInterfaceTargets> {
    let r = p
        .refs
        .get(id)
        .ok_or_else(|| invalid("interface method reference missing"))?;
    let (input, _) = managed_interface_signature(&r.signature)
        .ok_or_else(|| invalid("interface method signature is outside bounded integer/void ABI"))?;
    if count != input
        || !app_name(&r.class)
        || r.name.starts_with('<')
        || p.native_jint.contains(&id)
        || p.native_objects.contains_key(&id)
        || p.helpers.contains_key(&id)
        || p.object_methods.contains_key(&id)
    {
        return Err(invalid(
            "interface invoke requires exact declaration and argument count",
        ));
    }
    let targets = p
        .interface_dispatch
        .get(&id)
        .ok_or_else(|| invalid("missing admitted exact interface receiver map"))?;
    if targets.activity.is_none() && targets.objects.is_empty() {
        return Err(invalid("empty exact interface receiver map"));
    }
    Ok(targets)
}
pub(super) fn validate(p: &ManagedProgram, allow_native: bool) -> Result<()> {
    if allow_native
        && (!p.interface_dispatch.is_empty()
            || !p.activity_interfaces.is_empty()
            || p.app_objects.iter().any(|c| !c.interfaces.is_empty()))
    {
        return Err(invalid(
            "interface dispatch is managed-only; no native provider",
        ));
    }
    if p.activity_interfaces.len() > 8 * 8 || p.activity_interfaces.iter().any(|s| !app_name(s)) {
        return Err(invalid("invalid exact Activity interface declarations"));
    }
    for class in &p.app_objects {
        let distinct = class
            .interfaces
            .iter()
            .collect::<std::collections::BTreeSet<_>>();
        if distinct.len() != class.interfaces.len()
            || distinct.len() > 8
            || distinct.iter().any(|s| !app_name(s))
        {
            return Err(invalid(
                "invalid exact ordinary object interface declarations",
            ));
        }
    }
    for (&id, targets) in &p.interface_dispatch {
        let r = p
            .refs
            .get(id)
            .ok_or_else(|| invalid("missing linked interface identity"))?;
        let (count, int_result) = managed_interface_signature(&r.signature)
            .ok_or_else(|| invalid("invalid interface descriptor"))?;
        admit(p, id, count)?;
        if !p.used_calls.contains(&id)
            || p.activity_interfaces.contains(&r.class) != targets.activity.is_some()
            || p.app_objects.iter().enumerate().any(|(class, c)| {
                c.interfaces.contains(&r.class) != targets.objects.contains_key(&class)
            })
        {
            return Err(invalid("incomplete exact interface receiver map"));
        }
        if let Some(method_id) = targets.activity {
            let (body, result) = p
                .helpers
                .get(&method_id)
                .ok_or_else(|| invalid("missing Activity interface implementation"))?;
            let target = p
                .refs
                .get(method_id)
                .ok_or_else(|| invalid("missing Activity interface target identity"))?;
            if !p.activity_interfaces.contains(&r.class)
                || p.family_index(&body.owner).is_none()
                || body.owner != target.class
                || body.private
                || body.is_static
                || p.helper_access
                    .get(&method_id)
                    .is_none_or(|flags| flags & 1 == 0)
                || target.name != r.name
                || target.signature != r.signature
                || body.inputs != count
                || *result != int_result
            {
                return Err(invalid(
                    "mismatched exact Activity interface implementation",
                ));
            }
        }
        for (&class, &method_id) in &targets.objects {
            let c = p
                .app_objects
                .get(class)
                .ok_or_else(|| invalid("missing ordinary interface receiver class"))?;
            let method = objects::admit_call(p, &c.owner, 0x6e, method_id, count)?;
            let target = p
                .refs
                .get(method_id)
                .ok_or_else(|| invalid("missing ordinary interface target identity"))?;
            if !c.interfaces.contains(&r.class)
                || method.class != class
                || method.constructor
                || method.access & 1 == 0
                || target.name != r.name
                || target.signature != r.signature
                || method
                    .params
                    .iter()
                    .any(|param| *param != ManagedObjectType::Int)
                || method.result
                    != if int_result {
                        ManagedObjectType::Int
                    } else {
                        ManagedObjectType::Void
                    }
            {
                return Err(invalid(
                    "mismatched exact ordinary interface implementation",
                ));
            }
        }
    }
    Ok(())
}
