//! Per-Activity storage, scoped to a single launch. Fixed fields are declared
//! by the admitted DEX, rather than allocated or guessed from opcode operands.
use crate::{control, invalid, unsupported, Host, Value};
use armr_package::{ManagedBody, ManagedField, ManagedFieldKind as K, ManagedProgram};
use armr_types::Result;

pub(super) fn admit(
    p: &ManagedProgram,
    body: &ManagedBody,
    op: u8,
    id: usize,
) -> Result<ManagedField> {
    let f = *p
        .fields
        .get(id)
        .ok_or_else(|| invalid("invalid field reference index"))?;
    let put = (0x59..=0x5f).contains(&op) || (0x67..=0x6d).contains(&op);
    let in_initializer = p
        .class_initializers
        .get(&body.owner)
        .is_some_and(|init| std::ptr::eq(init, body));
    if in_initializer && !matches!(f, ManagedField::Static { .. }) {
        return Err(invalid(
            "class initializer may only access its own static fields",
        ));
    }
    if p.family_index(&body.owner).is_some_and(|i| i > 0) {
        // A base body cannot name descendants or foreign app members through
        // their symbolic aliases. Own or verified ancestor fields only.
        if matches!(
            f,
            ManagedField::Own { .. } | ManagedField::Inherited { .. } | ManagedField::Static { .. }
        ) {
            let owner = p
                .field_symbolic_owners
                .get(id)
                .ok_or_else(|| invalid("missing symbolic field owner"))?;
            if owner != &body.owner && !p.is_ancestor(&body.owner, owner) {
                return Err(invalid(
                    "base body must reference its exact symbolic field owner or ancestor",
                ));
            }
        }
        if let ManagedField::Static { slot } = f {
            let declared = p
                .static_slots
                .get(slot)
                .ok_or_else(|| invalid("invalid static field slot"))?;
            if declared.owner != body.owner && !p.is_ancestor(&body.owner, &declared.owner) {
                return Err(invalid(
                    "base body must access its own or ancestor declared static field",
                ));
            }
            let caller = p
                .family_index(&body.owner)
                .ok_or_else(|| invalid("invalid base Activity class"))?;
            let symbolic = p
                .field_symbolic_owners
                .get(id)
                .and_then(|owner| p.family_index(owner))
                .ok_or_else(|| invalid("invalid static symbolic field owner"))?;
            let declaring = p
                .family_index(&declared.owner)
                .ok_or_else(|| invalid("invalid static declaring class"))?;
            if caller > symbolic || symbolic > declaring {
                return Err(invalid(
                    "base body must resolve static field through its own or ancestor declaration",
                ));
            }
        }
    }
    match f {
        ManagedField::PackageVersion if op == 0x52 => {}
        ManagedField::PackageName if op == 0x54 => {}
        ManagedField::PackageName => {
            return Err(invalid("PackageInfo.packageName only supports iget-object"));
        }
        ManagedField::PackageVersionName if op == 0x54 => {}
        ManagedField::PackageVersionName => {
            return Err(invalid("PackageInfo.versionName only supports iget-object"));
        }
        ManagedField::PackageApplicationInfo if op == 0x54 => {}
        ManagedField::PackageApplicationInfo => {
            return Err(invalid(
                "PackageInfo.applicationInfo only supports iget-object",
            ));
        }
        ManagedField::ApplicationPackageName if op == 0x54 => {}
        ManagedField::ApplicationPackageName => {
            return Err(invalid(
                "ApplicationInfo.packageName only supports iget-object",
            ));
        }
        ManagedField::ApplicationMinSdkVersion | ManagedField::ApplicationTargetSdkVersion
            if op == 0x52 => {}
        ManagedField::ApplicationMinSdkVersion | ManagedField::ApplicationTargetSdkVersion => {
            return Err(invalid("ApplicationInfo SDK fields only support iget"));
        }
        ManagedField::Static { slot } => {
            let s = p
                .static_slots
                .get(slot)
                .ok_or_else(|| invalid("invalid static field slot"))?;
            if s.access & 0x40 != 0 {
                return Err(unsupported("volatile static field is not modeled"));
            }
            if p.family_dispatch.is_some()
                && p.app_objects
                    .iter()
                    .find(|c| c.owner == s.owner)
                    .is_some_and(|class| !crate::objects::class_accessible(&body.owner, class))
            {
                return Err(invalid(
                    "inaccessible ordinary static field declaring class",
                ));
            }
            if let Some(declaring) = p
                .app_objects
                .iter()
                .find(|c| c.owner == s.owner && c.access & 0x400 != 0)
            {
                let symbolic = p
                    .field_symbolic_owners
                    .get(id)
                    .ok_or_else(|| invalid("missing ordinary static symbolic owner"))?;
                let symbolic = p
                    .app_objects
                    .iter()
                    .find(|c| c.owner == *symbolic)
                    .ok_or_else(|| invalid("ordinary static symbolic owner is not admitted"))?;
                if !crate::objects::class_accessible(&body.owner, declaring)
                    || !crate::objects::class_accessible(&body.owner, symbolic)
                    || (symbolic.owner != declaring.owner
                        && (!p.is_ordinary_static_ancestor(&symbolic.owner, &declaring.owner)
                            || !matches!(
                                s.kind,
                                K::Int | K::Long | K::Boolean | K::Byte | K::Char | K::Short
                            )))
                {
                    return Err(invalid("ordinary static field must use exact accessible declaring or direct-parent symbol"));
                }
                if in_initializer
                    && symbolic.owner != body.owner
                    && !p.is_static_ancestor(&body.owner, &symbolic.owner)
                {
                    return Err(invalid("class initializer may access only its own static fields or an ancestor symbol"));
                }
            }
            let get = match s.kind {
                K::Int => 0x60,
                K::Long => 0x61,
                K::Boolean => 0x63,
                K::Byte => 0x64,
                K::Char => 0x65,
                K::Short => 0x66,
                K::ObjectRef(_) => 0x62,
                K::View | K::ArrayRef(_) | K::ActivityReference(_) => {
                    return Err(unsupported(
                        "static host View or array field is not modeled",
                    ))
                }
            };
            if op != get + if put { 7 } else { 0 } {
                return Err(invalid("field opcode does not match declared descriptor"));
            }
            if body.owner != s.owner {
                let a = body.owner.rsplit_once('/').map(|p| p.0);
                let b = s.owner.rsplit_once('/').map(|p| p.0);
                let same_package = a.is_some() && a == b;
                let root_reads_base = p.is_static_ancestor(&body.owner, &s.owner);
                let protected_base_access = root_reads_base && s.access & 0x4 != 0;
                if s.access & 0x2 != 0
                    || (s.access & 0x1 == 0 && !same_package && !protected_base_access)
                {
                    return Err(invalid(
                        "inaccessible static field used outside its declaring class",
                    ));
                }
                if in_initializer && (!root_reads_base || put) {
                    return Err(invalid("class initializer may only read verified base static fields or access its own"));
                }
            }
            if put
                && s.access & 0x10 != 0
                && !p
                    .class_initializers
                    .get(&s.owner)
                    .is_some_and(|init| std::ptr::eq(init, body))
            {
                return Err(invalid(
                    "final static field write outside its declaring class initializer",
                ));
            }
        }
        ManagedField::Own {
            kind, final_field, ..
        } => {
            let get = match kind {
                K::Int => 0x52,
                K::Long => 0x53,
                K::View | K::ActivityReference(_) => 0x54,
                K::ObjectRef(_) | K::ArrayRef(_) => {
                    return Err(invalid(
                        "ordinary app reference cannot alias Activity field",
                    ))
                }
                K::Boolean => 0x55,
                K::Byte => 0x56,
                K::Char => 0x57,
                K::Short => 0x58,
            };
            if op != get + if put { 7 } else { 0 } {
                return Err(invalid("field opcode does not match declared descriptor"));
            }
            if body.owner != p.class {
                return Err(invalid(
                    "root Activity field used outside root Activity body",
                ));
            }
            if put && final_field && !std::ptr::eq(body, &p.constructor) {
                return Err(invalid("final Activity field write outside constructor"));
            }
        }
        ManagedField::Inherited {
            kind,
            declaring,
            access,
            ..
        } => {
            let caller = p
                .family_index(&body.owner)
                .ok_or_else(|| invalid("inaccessible inherited Activity field"))?;
            let symbolic = p
                .field_symbolic_owners
                .get(id)
                .and_then(|owner| p.family_index(owner))
                .ok_or_else(|| invalid("invalid inherited symbolic field owner"))?;
            let declared = p
                .family_name(declaring)
                .ok_or_else(|| invalid("invalid inherited declaring class"))?;
            let same_package = body
                .owner
                .rsplit_once('/')
                .map(|v| v.0)
                .is_some_and(|pkg| declared.rsplit_once('/').map(|v| v.0) == Some(pkg));
            let access_ok = caller == declaring
                || match access & 7 {
                    1 => true,
                    4 => caller < declaring || same_package,
                    0 => same_package,
                    _ => false,
                };
            if access & !(0x7 | 0x10 | 0x1000) != 0 || (access & 7).count_ones() > 1 {
                return Err(invalid("invalid inherited Activity field modifiers"));
            }
            if caller > symbolic || symbolic > declaring || !access_ok {
                return Err(invalid("inaccessible inherited Activity field"));
            }
            if put
                && access & 0x10 != 0
                && (caller != declaring || crate::constructor_layer(p, body) != Some(declaring))
            {
                return Err(invalid(
                    "final inherited Activity field write outside exact declaring constructor",
                ));
            }
            let get = match kind {
                K::Int => 0x52,
                K::Long => 0x53,
                K::ActivityReference(_) => 0x54,
                K::View | K::ObjectRef(_) | K::ArrayRef(_) => {
                    return Err(unsupported("inherited reference field is not modeled"))
                }
                K::Boolean => 0x55,
                K::Byte => 0x56,
                K::Char => 0x57,
                K::Short => 0x58,
            };
            if op != get + if put { 7 } else { 0 } {
                return Err(invalid("field opcode does not match declared descriptor"));
            }
        }
        ManagedField::Object {
            class,
            slot,
            kind,
            access,
        } => {
            let declared = p
                .app_objects
                .get(class)
                .ok_or_else(|| invalid("invalid ordinary object declaring class"))?;
            let field = declared
                .instance_fields
                .get(slot)
                .ok_or_else(|| invalid("missing exact ordinary object field slot"))?;
            let symbolic = p
                .field_symbolic_owners
                .get(id)
                .and_then(|owner| p.app_objects.iter().position(|c| &c.owner == owner))
                .ok_or_else(|| invalid("missing exact symbolic ordinary object field class"))?;
            let symbolic_layout = &p.app_objects[symbolic];
            let exact_symbol = symbolic == class
                || (symbolic_layout.parent == Some(class)
                    && access & 2 == 0
                    && !symbolic_layout
                        .instance_fields
                        .iter()
                        .any(|f| f.name == field.name && f.descriptor == field.descriptor));
            if field.kind != kind
                || field.access != access
                || !exact_symbol
                || !crate::objects::class_accessible(&body.owner, symbolic_layout)
                || !crate::objects::class_accessible(&body.owner, declared)
                || !crate::objects::accessible(&body.owner, &declared.owner, access)
            {
                return Err(invalid(
                    "inaccessible or inexact ordinary object field declaration",
                ));
            }
            if put
                && access & 0x10 != 0
                && !crate::objects::body_method(p, body)
                    .is_some_and(|m| m.class == class && m.constructor)
            {
                return Err(invalid(
                    "final ordinary object field write outside constructor",
                ));
            }
            let get = match kind {
                K::Int => 0x52,
                K::Long => 0x53,
                K::Boolean => 0x55,
                K::Byte => 0x56,
                K::Char => 0x57,
                K::Short => 0x58,
                K::ObjectRef(_) | K::ArrayRef(_) => 0x54,
                K::View | K::ActivityReference(_) => {
                    return Err(unsupported(
                        "ordinary object Activity reference field not modeled",
                    ))
                }
            };
            if op != get + if put { 7 } else { 0 } {
                return Err(invalid(
                    "ordinary object field opcode does not match exact descriptor",
                ));
            }
        }
        _ => return Err(unsupported("unmodeled or read-only instance field")),
    }
    if let ManagedField::Own {
        kind: K::ActivityReference(id),
        ..
    }
    | ManagedField::Inherited {
        kind: K::ActivityReference(id),
        ..
    } = f
    {
        if p.activity_ref_types.get(id).is_none() {
            return Err(invalid("missing exact Activity reference field descriptor"));
        }
    }
    Ok(f)
}
fn activity_reference_value(
    host: &Host,
    p: &ManagedProgram,
    id: usize,
    value: Value,
) -> Result<Value> {
    let descriptor = p
        .activity_ref_types
        .get(id)
        .ok_or_else(|| invalid("invalid Activity reference field descriptor"))?;
    let name = descriptor
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .ok_or_else(|| invalid("invalid Activity reference class descriptor"))?;
    if crate::objects::is_null(value) {
        return Ok(Value::ObjectNull);
    }
    let exact = match value {
        Value::Object(index) => {
            // Preserve the exact dynamic identity and reject stale/unready
            // references even if the field has another modeled descriptor.
            host.objects.class(index)?;
            if let Some(target) = p.app_objects.iter().position(|class| class.owner == name) {
                host.objects.reference_is(index, target)?
            } else {
                false
            }
        }
        Value::Class(canonical) => {
            name == "java/lang/Class" && p.class_literals.get(&canonical) == Some(&canonical)
        }
        Value::Str(index) => name == "java/lang/String" && index < p.strings.len(),
        Value::OwnPackage | Value::OwnVersionName => name == "java/lang/String",
        Value::View(index) => crate::view_types::known(name) && host.views.class_is(index, name)?,
        Value::Activity => {
            host.constructed
                && (p.family_index(name).is_some()
                    || matches!(name, "android/app/Activity" | "android/content/Context"))
        }
        Value::Application => matches!(name, "android/app/Application" | "android/content/Context"),
        Value::Resources => name == "android/content/res/Resources",
        Value::Intent(id) => name == "android/content/Intent" && id < host.intents.len(),
        // Known-but-unmodeled boot types have legitimate null storage;
        // never fabricate non-null service objects or assign an unrelated token.
        _ => false,
    };
    if exact {
        Ok(value)
    } else {
        Err(invalid("incompatible exact Activity reference field value"))
    }
}
pub(super) fn step(
    host: &mut Host,
    p: &ManagedProgram,
    code: &ManagedBody,
    op: u8,
    w: u16,
    id_depth: (usize, usize, bool),
    regs: &mut [Value],
) -> Result<()> {
    let (id, depth, initializer_helper) = id_depth;
    let f = admit(p, code, op, id)?;
    if initializer_helper {
        p.verify_ordinary_initializer_field(code, op, id, true)?;
    }
    if let ManagedField::Static { slot } = f {
        let s = p
            .static_slots
            .get(slot)
            .ok_or_else(|| invalid("invalid static field slot"))?;
        let in_initializer = initializer_helper
            || p.class_initializers
                .get(&code.owner)
                .is_some_and(|init| std::ptr::eq(init, code));
        if in_initializer && code.owner != s.owner {
            if op >= 0x67 || !p.is_static_ancestor(&code.owner, &s.owner) {
                return Err(invalid(
                    "class initializer may only read verified base static fields",
                ));
            }
            // Never initialize a foreign class on demand while the root
            // initializer is running: its already-initialized base is the
            // only admitted cross-owner static read.
            host.require_static_ready(&s.owner)?;
        } else {
            let own_initializer_access = in_initializer && code.owner == s.owner;
            host.ensure_static_init(p, &s.owner, own_initializer_access, depth + 1)?;
        }
        let reg = usize::from(w >> 8);
        let storage = host
            .static_values
            .get_mut(slot)
            .ok_or_else(|| invalid("invalid static field storage"))?;
        if op >= 0x67 {
            let raw = regs
                .get(reg)
                .copied()
                .ok_or_else(|| invalid("invalid static field source register"))?;
            *storage = match (s.kind, raw) {
                (K::Long, _) => Value::Long(control::get_long(regs, reg as u16)?),
                (K::Int, Value::Int(n)) => Value::Int(n),
                (K::Boolean, Value::Int(n @ (0 | 1))) => Value::Int(n),
                (K::Byte, Value::Int(n)) => Value::Int(i32::from(n as i8)),
                (K::Char, Value::Int(n)) => Value::Int(i32::from(n as u16)),
                (K::Short, Value::Int(n)) => Value::Int(i32::from(n as i16)),
                (K::ObjectRef(_), raw) => host.objects.normalize_cell(s.kind, raw)?,
                _ => return Err(invalid("incompatible value for static field")),
            };
            return Ok(());
        }
        let value = *storage;
        return match (s.kind, value) {
            (K::Long, Value::Long(n)) => {
                control::put_long(regs, reg as u16, n)?;
                Ok(())
            }
            (K::Int | K::Boolean | K::Byte | K::Char | K::Short, Value::Int(n)) => {
                *regs
                    .get_mut(reg)
                    .ok_or_else(|| invalid("invalid static field destination register"))? =
                    Value::Int(n);
                Ok(())
            }
            (K::ObjectRef(_), value) => {
                let v = host.objects.normalize_cell(s.kind, value)?;
                *regs
                    .get_mut(reg)
                    .ok_or_else(|| invalid("invalid reference static field destination"))? = v;
                Ok(())
            }
            _ => Err(invalid("static field storage type mismatch")),
        };
    }
    let src = usize::from((w >> 8) & 15);
    let obj = regs
        .get(usize::from(w >> 12))
        .copied()
        .ok_or_else(|| invalid("invalid field receiver register"))?;
    if matches!(f, ManagedField::Inherited { .. }) && !host.constructed {
        return Err(invalid(
            "base instance fields require initialized Activity receiver",
        ));
    }
    if let ManagedField::Own { slot, kind, .. } | ManagedField::Inherited { slot, kind, .. } = f {
        if obj != Value::Activity {
            return Err(unsupported("instance field receiver is not this Activity"));
        }
        let current = *host
            .fields
            .get(slot)
            .ok_or_else(|| invalid("invalid instance field storage"))?;
        if op >= 0x59 {
            let raw = regs
                .get(src)
                .copied()
                .ok_or_else(|| invalid("invalid field source register"))?;
            let value = match (kind, raw) {
                (K::ActivityReference(id), value) => activity_reference_value(host, p, id, value)?,
                (K::Long, _) => Value::Long(control::get_long(regs, src as u16)?),
                (K::View, Value::Int(0) | Value::NullBundle) => Value::Int(0),
                (K::View, Value::View(i)) if host.views.is_initialized_view(i) => raw,
                (K::Int, Value::Int(n)) => Value::Int(n),
                (K::Boolean, Value::Int(n @ (0 | 1))) => Value::Int(n),
                (K::Byte, Value::Int(n)) => Value::Int(i32::from(n as i8)),
                (K::Char, Value::Int(n)) => Value::Int(i32::from(n as u16)),
                (K::Short, Value::Int(n)) => Value::Int(i32::from(n as i16)),
                _ => return Err(invalid("incompatible value for Activity field")),
            };
            host.fields[slot] = value;
            return Ok(());
        }
        let value = if current == Value::Unset {
            match kind {
                K::Long => Value::Long(0),
                K::ActivityReference(_) => Value::ObjectNull,
                _ => Value::Int(0),
            }
        } else if let K::ActivityReference(id) = kind {
            activity_reference_value(host, p, id, current)?
        } else {
            current
        };
        if let Value::Long(n) = value {
            return control::put_long(regs, src as u16, n);
        }
        *regs
            .get_mut(src)
            .ok_or_else(|| invalid("invalid field result register"))? = value;
        return Ok(());
    }
    if matches!(f, ManagedField::PackageVersionName) {
        if obj != Value::PackageInfo {
            return Err(invalid("wrong PackageInfo.versionName receiver"));
        }
        if p.manifest_package.is_none() {
            return Err(invalid("missing application package"));
        }
        if p.version_name_unresolved {
            return Err(unsupported("unresolved PackageInfo.versionName"));
        }
        *regs
            .get_mut(src)
            .ok_or_else(|| invalid("invalid versionName destination"))? =
            if p.version_name.is_some() {
                Value::OwnVersionName
            } else {
                Value::Int(0)
            };
        return Ok(());
    }
    if matches!(f, ManagedField::PackageName) {
        if obj != Value::PackageInfo {
            return Err(invalid("wrong PackageInfo.packageName receiver"));
        }
        if p.manifest_package.is_none() {
            return Err(invalid("missing application package"));
        }
        *regs
            .get_mut(src)
            .ok_or_else(|| invalid("invalid packageName destination"))? = Value::OwnPackage;
        return Ok(());
    }
    if matches!(f, ManagedField::PackageApplicationInfo) {
        if obj != Value::PackageInfo {
            return Err(invalid("wrong PackageInfo.applicationInfo receiver"));
        }
        if p.manifest_package.is_none() {
            return Err(invalid("missing application package"));
        }
        *regs
            .get_mut(src)
            .ok_or_else(|| invalid("invalid applicationInfo destination"))? =
            Value::ApplicationInfo;
        return Ok(());
    }
    if matches!(f, ManagedField::ApplicationPackageName) {
        if obj != Value::ApplicationInfo {
            return Err(invalid("wrong ApplicationInfo.packageName receiver"));
        }
        if p.manifest_package.is_none() {
            return Err(invalid("missing application package"));
        }
        *regs
            .get_mut(src)
            .ok_or_else(|| invalid("invalid application packageName destination"))? =
            Value::OwnPackage;
        return Ok(());
    }
    if matches!(
        f,
        ManagedField::ApplicationMinSdkVersion | ManagedField::ApplicationTargetSdkVersion
    ) {
        if obj != Value::ApplicationInfo {
            return Err(invalid("wrong ApplicationInfo SDK field receiver"));
        }
        if p.manifest_package.is_none() {
            return Err(invalid("missing application package"));
        }
        let sdk = if matches!(f, ManagedField::ApplicationMinSdkVersion) {
            p.manifest_min_sdk
                .ok_or_else(|| unsupported("unresolved ApplicationInfo.minSdkVersion"))?
        } else {
            p.manifest_target_sdk
                .ok_or_else(|| unsupported("unresolved ApplicationInfo.targetSdkVersion"))?
        };
        *regs
            .get_mut(src)
            .ok_or_else(|| invalid("invalid SDK field destination"))? = Value::Int(sdk);
        return Ok(());
    }
    if obj != Value::PackageInfo {
        return Err(invalid("wrong PackageInfo.versionCode receiver"));
    }
    *regs
        .get_mut(src)
        .ok_or_else(|| invalid("invalid versionCode destination"))? = Value::Int(p.version as i32);
    Ok(())
}
