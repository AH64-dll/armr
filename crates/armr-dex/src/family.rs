//! Execute only exact source-resolved selective Activity-family dispatch.
//! The linker selects a body independently of its symbolic declaration.
use crate::{host_method, invalid, modeled_argument_words, Frame, BASE};
use armr_package::{
    activity_lifecycle_phase, ManagedBody, ManagedFamilyCall, ManagedFamilyTarget, ManagedProgram,
};
use armr_types::Result;

fn same_package(a: &str, b: &str) -> bool {
    a.rsplit_once('/')
        .zip(b.rsplit_once('/'))
        .is_some_and(|((x, _), (y, _))| x == y)
}
fn accessible(p: &ManagedProgram, caller: &str, owner: &str, flags: u32) -> bool {
    match flags & 7 {
        1 => true,
        2 => caller == owner,
        4 => caller == owner || p.is_ancestor(caller, owner) || same_package(caller, owner),
        0 => same_package(caller, owner),
        _ => false,
    }
}
pub(super) fn phase_of(p: &ManagedProgram, body: &ManagedBody) -> Option<u8> {
    if std::ptr::eq(body, &p.on_create) {
        return Some(0);
    }
    if p.on_destroy.as_ref().is_some_and(|b| std::ptr::eq(b, body)) {
        return Some(5);
    }
    if p.on_new_intent
        .as_ref()
        .is_some_and(|b| std::ptr::eq(b, body))
    {
        return Some(6);
    }
    if let Some(i) = p
        .foreground
        .iter()
        .position(|b| b.as_ref().is_some_and(|b| std::ptr::eq(b, body)))
    {
        return Some(i as u8 + 1);
    }
    p.family_lifecycles
        .values()
        .find(|(_, b)| std::ptr::eq(b, body))
        .map(|(phase, _)| *phase)
}
pub(super) fn frame_phase(frame: Frame) -> Option<u8> {
    match frame {
        Frame::Create => Some(0),
        Frame::Foreground(i) if i < 4 => Some(i as u8 + 1),
        Frame::Destroy => Some(5),
        Frame::NewIntent(_) => Some(6),
        _ => None,
    }
}

fn validate_call(
    p: &ManagedProgram,
    caller: &str,
    op: u8,
    id: usize,
    call: &ManagedFamilyCall,
) -> Result<()> {
    let r = p
        .refs
        .get(id)
        .ok_or_else(|| invalid("family dispatch missing symbolic method identity"))?;
    let from = p
        .family_index(caller)
        .ok_or_else(|| invalid("family dispatch caller outside declared family"))?;
    let symbolic = if r.class == BASE {
        p.activity_bases.len() + 1
    } else {
        p.family_index(&r.class)
            .ok_or_else(|| invalid("family dispatch symbolic owner outside declared family"))?
    };
    if symbolic < from
        || !p.used_calls.contains(&id)
        || r.name.starts_with('<')
        || p.native_jint.contains(&id)
        || p.native_objects.contains_key(&id)
        || p.object_methods.contains_key(&id)
        || p.interface_dispatch.contains_key(&id)
    {
        return Err(invalid("invalid exact selective family symbolic receipt"));
    }
    let decl = if let Some(owner) = &call.declaring {
        let layer = p
            .family_index(owner)
            .ok_or_else(|| invalid("family dispatch declaration owner outside family"))?;
        if layer < symbolic || !accessible(p, caller, owner, call.access) {
            return Err(invalid("inaccessible exact family symbolic declaration"));
        }
        Some(layer)
    } else {
        if call.access != 0 {
            return Err(invalid("invalid non-owned family declaration flags"));
        }
        None
    };
    match call.target {
        ManagedFamilyTarget::Host => {
            if decl.is_some() || host_method(op, r, p).is_none() {
                return Err(invalid(
                    "unresolved family call cannot substitute a host method",
                ));
            }
        }
        ManagedFamilyTarget::Helper(target) => {
            let (body, _sig) = p
                .helpers
                .get(&target)
                .ok_or_else(|| invalid("family resolved helper body missing"))?;
            let tr = p
                .refs
                .get(target)
                .ok_or_else(|| invalid("family resolved helper identity missing"))?;
            let layer = p
                .family_index(&body.owner)
                .ok_or_else(|| invalid("family resolved helper owner outside family"))?;
            let d = decl.ok_or_else(|| invalid("family helper lacks exact source declaration"))?;
            let flags = *p
                .helper_access
                .get(&target)
                .ok_or_else(|| invalid("family helper lacks exact access metadata"))?;
            if body.owner != tr.class
                || tr.name != r.name
                || tr.signature != r.signature
                || body.private != (flags & 2 != 0)
                || body.is_static != (flags & 8 != 0)
                || call.access & 0x10 != 0 && d != layer
                || match op {
                    0x71 => {
                        !body.is_static
                            || call.access & 8 == 0
                            || layer != d
                            || !accessible(p, caller, &body.owner, flags)
                    }
                    0x70 => {
                        body.is_static
                            || !body.private
                            || d != from
                            || layer != from
                            || symbolic != from
                            || call.access & 2 == 0
                    }
                    0x6e => {
                        body.is_static || body.private || call.access & (2 | 8) != 0 || layer > d
                    }
                    0x6f => {
                        body.is_static
                            || body.private
                            || call.access & (2 | 8) != 0
                            || symbolic <= from
                            || layer <= from
                            || layer > d
                            || !accessible(p, caller, &body.owner, flags)
                    }
                    _ => true,
                }
            {
                return Err(invalid(
                    "inconsistent exact source-resolved Activity family helper",
                ));
            }
        }
        ManagedFamilyTarget::Lifecycle { method, phase } => {
            let (actual, body) = p
                .family_lifecycles
                .get(&method)
                .ok_or_else(|| invalid("missing selected superclass lifecycle"))?;
            let tr = p
                .refs
                .get(method)
                .ok_or_else(|| invalid("missing selected lifecycle identity"))?;
            let layer = p
                .family_index(&body.owner)
                .ok_or_else(|| invalid("lifecycle body outside verified family"))?;
            if op != 0x6f
                || symbolic <= from
                || layer <= from
                || decl.is_some_and(|d| layer > d)
                || (decl.is_none() && host_method(op, r, p).is_none())
                || *actual != phase
                || activity_lifecycle_phase(&r.name, &r.signature) != Some(phase)
                || tr.name != r.name
                || tr.signature != r.signature
                || tr.class != body.owner
                || body.is_static
                || body.private
            {
                return Err(invalid(
                    "inconsistent exact selected family lifecycle super call",
                ));
            }
        }
    }
    Ok(())
}

pub(super) fn validate(p: &ManagedProgram, allow_native: bool) -> Result<()> {
    let Some(dispatch) = &p.family_dispatch else {
        return if p.family_lifecycles.is_empty() {
            Ok(())
        } else {
            Err(invalid("family lifecycle without source-resolved dispatch"))
        };
    };
    if allow_native
        || !p.native_jint.is_empty()
        || !p.native_objects.is_empty()
        || p.activity_bases.is_empty()
    {
        return Err(invalid(
            "selective Activity family requires explicit managed-only route",
        ));
    }
    for (&id, (phase, body)) in &p.family_lifecycles {
        let r = p
            .refs
            .get(id)
            .ok_or_else(|| invalid("missing base lifecycle linked declaration"))?;
        if activity_lifecycle_phase(&r.name, &r.signature) != Some(*phase)
            || r.class != body.owner
            || p.family_index(&body.owner).is_none_or(|i| i == 0)
            || body.inputs != if matches!(*phase, 0 | 6) { 2 } else { 1 }
            || body.is_static
            || body.private
            || p.helpers.contains_key(&id)
        {
            return Err(invalid("invalid exact base lifecycle metadata"));
        }
    }
    for (caller, calls) in dispatch {
        for (&(op, id), call) in calls {
            validate_call(p, caller, op, id, call)?;
        }
    }
    Ok(())
}

/// Every actual relevant call site needs its immutable source witness:
/// dropping the witness must not turn an owned declaration into a platform call.
pub(super) fn admit<'a>(
    p: &'a ManagedProgram,
    body: &ManagedBody,
    op: u8,
    id: usize,
    count: usize,
) -> Result<Option<&'a ManagedFamilyCall>> {
    let Some(dispatch) = &p.family_dispatch else {
        return Ok(None);
    };
    let r = p
        .refs
        .get(id)
        .ok_or_else(|| invalid("missing exact source call reference"))?;
    if r.name.starts_with('<') || !(r.class == BASE || p.family_index(&r.class).is_some()) {
        return Ok(None);
    }
    let call = dispatch
        .get(&body.owner)
        .and_then(|calls| calls.get(&(op, id)))
        .ok_or_else(|| invalid("missing exact source-resolved Activity family call site"))?;
    if let Some(phase) = activity_lifecycle_phase(&r.name, &r.signature) {
        if op != 0x6f || phase_of(p, body) != Some(phase) {
            return Err(invalid(
                "family lifecycle super call outside exact executing callback",
            ));
        }
    }
    let expected = match call.target {
        ManagedFamilyTarget::Host => modeled_argument_words(op, &r.signature),
        ManagedFamilyTarget::Helper(i) => p.helpers.get(&i).map(|(b, _)| b.inputs),
        ManagedFamilyTarget::Lifecycle { method, .. } => {
            p.family_lifecycles.get(&method).map(|(_, b)| b.inputs)
        }
    };
    if expected != Some(count) {
        return Err(invalid(
            "family call argument count does not match exact descriptor",
        ));
    }
    Ok(Some(call))
}

#[cfg(test)]
mod tests {
    #[test]
    fn removed_source_witness_cannot_fall_through_to_legacy_host_alias() {
        let mut p = crate::transparent_base_tests::program(Some("test/Middle"), false);
        // Existing actual legacy fixture has a symbolic platform callback
        // through Middle. Once selective mode is explicit, dropping its
        // source witness must be a structural admission failure.
        p.family_dispatch = Some(Default::default());
        let e = crate::validate_program_without_jint_provider(&p).unwrap_err();
        assert!(
            e.message
                .contains("missing exact source-resolved Activity family call site"),
            "{}",
            e.message
        );
    }
}
