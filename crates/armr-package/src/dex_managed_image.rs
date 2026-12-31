//! A deliberately small, bounded bytecode view for the opt-in owned Activity run.
use super::*;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ManagedRef {
    pub class: String,
    pub name: String,
    pub signature: String,
}
pub struct ManagedTry {
    pub start: usize,
    pub end: usize,
    pub handlers: Vec<(Option<String>, usize)>,
}
pub struct ManagedBody {
    pub tries: Vec<ManagedTry>,
    pub owner: String,
    pub private: bool,
    pub is_static: bool,
    pub registers: usize,
    pub inputs: usize,
    pub outputs: usize,
    pub insns: Vec<u16>,
}
/// Field IDs are local DEX references. Only the declared Activity owns slots;
/// platform fields have separately modeled access and cannot alias them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagedFieldKind {
    Int,
    Boolean,
    Byte,
    Char,
    Short,
    Long,
    View,
}
#[derive(Clone, Copy, Debug)]
pub enum ManagedField {
    Unsupported,
    PackageVersion,
    Own {
        slot: usize,
        kind: ManagedFieldKind,
        private: bool,
        final_field: bool,
    },
}
fn instance_kind(descriptor: &str) -> Option<ManagedFieldKind> {
    use ManagedFieldKind::*;
    Some(match descriptor {
        "I" => Int,
        "Z" => Boolean,
        "B" => Byte,
        "C" => Char,
        "S" => Short,
        "J" => Long,
        "Landroid/view/View;" => View,
        _ => return None,
    })
}
pub struct ManagedProgram {
    /// References actually invoked by the selected bounded classes. Library method tables alone do not load resources.
    pub used_calls: BTreeSet<usize>,
    /// Present only on package-bound APK admission, never inferred from a Java class name.
    pub manifest_package: Option<String>,
    pub layouts: BTreeMap<String, Vec<u8>>,
    pub version: u64,
    pub explicit_window_theme: Option<u32>,
    pub fields: Vec<ManagedField>,
    pub instance_slots: usize,
    pub class: String,
    pub strings: Vec<String>,
    pub types: Vec<String>,
    /// Optional bounded resource table read from the same base APK as the DEX.
    pub resources: Option<crate::PackageResources>,
    pub refs: Vec<ManagedRef>,
    pub constructor: ManagedBody,
    pub on_create: ManagedBody,
    pub on_destroy: Option<ManagedBody>,
    pub on_click: Option<ManagedBody>,
    // In exact lifecycle order: start, resume, pause, stop. The Activity
    // launch only executes callbacks on the phases it actually enters.
    pub foreground: [Option<ManagedBody>; 4],
    /// DEX method-id -> declared static or private Activity helper. Only one-word integer
    /// parameters, with a one-word int result or void, are admitted.
    pub helpers: BTreeMap<usize, (ManagedBody, bool)>,
    /// Linked DEX method-reference IDs proven in opt-in mode to be exact
    /// app-owned `static native int m(int)` declarations. This is declaration
    /// metadata only: no body, call target or library load is implied.
    pub native_jint: BTreeSet<usize>,
}
// DEX code_item try_items refer to offsets inside the encoded handler list,
// not to instructions or to offsets within an individual handler.
fn handlers(
    bytes: &[u8],
    count: usize,
    n: usize,
    types: &[String],
) -> Result<(Vec<ManagedTry>, usize)> {
    let mut at = 16 + count * 2;
    if n == 0 {
        return Ok((Vec::new(), at));
    }
    if n > 64 {
        return Err(limit());
    }
    if count % 2 == 1 {
        if half(bytes, at)? != 0 {
            return Err(bad("invalid DEX try padding"));
        }
        at += 2;
    }
    let entries = sub(bytes, at, n * 8)?;
    at += n * 8;
    let base = at;
    let num = uleb(bytes, &mut at)? as usize;
    if num == 0 || num > n {
        return Err(bad("invalid DEX handler list count"));
    }
    let mut decoded = BTreeMap::new();
    for _ in 0..num {
        let offset = at - base;
        // This bounded route allows 0..16 catches, with an optional catch-all.
        let byte = sub(bytes, at, 1)?[0];
        at += 1;
        if byte >= 128 {
            return Err(unsupported("large or noncanonical DEX handler count"));
        }
        let size = ((byte << 1) as i8 >> 1) as i16;
        if size.unsigned_abs() > 16 {
            return Err(limit());
        }
        let mut arms: Vec<(Option<String>, usize)> = Vec::new();
        for _ in 0..size.unsigned_abs() {
            let ty = object_type(types, uleb(bytes, &mut at)?)?.to_owned();
            let pc = uleb(bytes, &mut at)? as usize;
            if pc >= count || arms.iter().any(|(x, _)| x.as_ref() == Some(&ty)) {
                return Err(bad("invalid typed DEX handler"));
            }
            arms.push((Some(ty), pc));
        }
        if size <= 0 {
            let pc = uleb(bytes, &mut at)? as usize;
            if pc >= count {
                return Err(bad("invalid DEX catch-all address"));
            }
            arms.push((None, pc));
        }
        decoded.insert(offset, arms);
    }
    let mut ranges: Vec<ManagedTry> = Vec::new();
    for i in 0..n {
        let j = i * 8;
        let start = word(entries, j)? as usize;
        let len = half(entries, j + 4)? as usize;
        let end = start
            .checked_add(len)
            .ok_or_else(|| bad("DEX try extent overflow"))?;
        if len == 0 || end > count || ranges.last().is_some_and(|r| r.end > start) {
            return Err(bad("invalid or overlapping DEX try range"));
        }
        let handlers = decoded
            .get(&(half(entries, j + 6)? as usize))
            .ok_or_else(|| bad("DEX handler offset is not a record"))?
            .clone();
        ranges.push(ManagedTry {
            start,
            end,
            handlers,
        });
    }
    Ok((ranges, at))
}
fn unsupported(message: &'static str) -> ArmrError {
    ArmrError::new(ErrorKind::Unsupported, message)
}
fn native_jint_id(
    owner: &str,
    method: &DexMethod,
    refs: &[ManagedRef],
    enabled: bool,
) -> Option<usize> {
    if !enabled
        || method.code_offset != 0
        || !method.is_native()
        || !method.is_static()
        || method.descriptor != "(I)I"
        || method.name.starts_with('<')
        || method.access & (ABSTRACT | CONSTRUCTOR | 0x20 | 0x20000) != 0
        || ["java/", "javax/", "android/", "dalvik/"]
            .iter()
            .any(|prefix| owner.starts_with(prefix))
    {
        return None;
    }
    refs.iter()
        .position(|r| r.class == owner && r.name == method.name && r.signature == method.descriptor)
}
#[path = "dex_link.rs"]
mod link;
/// Link only canonical, package-local DEX members. Never uses an external class loader.
pub fn managed_program_parts(parts: &[&[u8]], name: &str) -> Result<ManagedProgram> {
    managed_program_parts_inner(parts, name, false)
}
/// Explicit opt-in to declaration-only app-owned `static native (I)I` targets.
/// Targets are recorded as linked method IDs in `ManagedProgram::native_jint`;
/// no body is fabricated and no call or library load is authorized here.
pub fn managed_program_parts_with_native_jint(
    parts: &[&[u8]],
    name: &str,
) -> Result<ManagedProgram> {
    managed_program_parts_inner(parts, name, true)
}
fn managed_program_parts_inner(
    parts: &[&[u8]],
    name: &str,
    allow_native_jint: bool,
) -> Result<ManagedProgram> {
    let link::Linked {
        meta,
        units,
        owners,
        refs,
        strings,
        types,
        field_refs,
    } = link::collect(parts)?;
    let class = meta
        .class(name)
        .ok_or_else(|| bad("manifest Activity not declared by DEX"))?;
    if class.superclass.as_deref() != Some("android/app/Activity")
        || class.access & (ABSTRACT | INTERFACE) != 0
        || !(class.interfaces.is_empty()
            || class.interfaces.as_slice() == ["android/view/View$OnClickListener"])
        || !(2..=16).contains(&class.methods.len())
    {
        return Err(unsupported(
            "managed pilot requires one direct Activity with at most 16 supported methods",
        ));
    }
    if class.fields.len() > 32 {
        return Err(unsupported("managed Activity exceeds 32 instance fields"));
    }
    for field in &class.fields {
        if field.access & (STATIC | 0x40) != 0 {
            return Err(unsupported(
                "static or volatile Activity fields are not modeled",
            ));
        }
        if instance_kind(&field.descriptor).is_none() {
            return Err(unsupported("unsupported Activity field descriptor; supported: I, Z, B, C, S, J, android.view.View"));
        }
        if field.access & !(0x7 | 0x10 | 0x80 | 0x1000) != 0 || (field.access & 7).count_ones() > 1
        {
            return Err(unsupported("unsupported Activity field modifiers"));
        }
    }
    let definition = |method, signature| {
        class
            .methods
            .iter()
            .find(|m| {
                m.name == method
                    && m.descriptor == signature
                    && m.code_offset != 0
                    && m.access & (NATIVE | ABSTRACT | STATIC | 0x20 | 0x20000) == 0
            })
            .ok_or_else(|| unsupported("missing supported instance method body"))
    };
    let ctor = definition("<init>", "()V")?;
    let create = definition("onCreate", "(Landroid/os/Bundle;)V")?;
    let callback = |method: &str| -> Result<Option<&DexMethod>> {
        let found = class
            .methods
            .iter()
            .find(|m| m.name == method && m.descriptor == "()V");
        if let Some(m) = found {
            if m.access & (STATIC | NATIVE | ABSTRACT | PRIVATE | CONSTRUCTOR | 0x20 | 0x20000) != 0
                || m.access & (0x1 | 0x4) == 0
                || m.code_offset == 0
            {
                return Err(unsupported(
                    "unsupported Activity callback override or visibility",
                ));
            }
        }
        Ok(found)
    };
    let click = if !class.interfaces.is_empty() {
        let m = definition("onClick", "(Landroid/view/View;)V")?;
        if m.access & 1 == 0 || m.access & (PRIVATE | CONSTRUCTOR) != 0 {
            return Err(unsupported("onClick must be a public instance method"));
        }
        Some(m)
    } else {
        None
    };
    let destroy = callback("onDestroy")?;
    let lifecycle = [
        callback("onStart")?,
        callback("onResume")?,
        callback("onPause")?,
        callback("onStop")?,
    ];
    let body = |owner: &str, method: &DexMethod, args| -> Result<ManagedBody> {
        let unit = units
            .get(*owners.get(owner).ok_or_else(|| bad("DEX owner missing"))?)
            .ok_or_else(|| bad("DEX unit missing"))?;
        let bytes = unit.code(method.code_offset)?;
        let registers = half(bytes, 0)? as usize;
        let inputs = half(bytes, 2)? as usize;
        let outputs = half(bytes, 4)? as usize;
        if registers > 64 || inputs != args || inputs > registers || outputs > 5 {
            return Err(unsupported("unsupported register frame or argument layout"));
        }
        let count = word(bytes, 12)? as usize;
        if !(1..=2048).contains(&count) {
            return Err(unsupported("managed method exceeds instruction budget"));
        }
        let codes = sub(bytes, 16, count * 2)?;
        let (tries, consumed) = handlers(bytes, count, half(bytes, 6)? as usize, &unit.types)?;
        let padding = &bytes[consumed..];
        if padding.len() > 3 || padding.iter().any(|&v| v != 0) {
            return Err(bad("noncanonical code item extent"));
        }
        Ok(ManagedBody {
            tries,
            owner: owner.to_owned(),
            is_static: method.is_static(),
            private: method.access & PRIVATE != 0,
            registers,
            inputs,
            outputs,
            insns: unit.relocate(codes)?,
        })
    };
    // Follow actual instruction boundaries from the manifest Activity. Code in
    // unused classes is never initialized, decoded or sent to the interpreter.
    // For an activated class we deliberately verify ALL its methods, including
    // its class initializer (still unsupported), not just the first path taken.
    let (mut active, mut calls) = (BTreeSet::new(), BTreeSet::new());
    let mut native_jint = BTreeSet::new();
    let mut pending = VecDeque::from([name]);
    let mut decoded = 0usize;
    while let Some(owner) = pending.pop_front() {
        if !active.insert(owner) {
            continue;
        }
        if active.len() > 8 {
            return Err(unsupported("more than eight executable app classes"));
        }
        let c = meta
            .class(owner)
            .ok_or_else(|| bad("active DEX definition missing"))?;
        for m in &c.methods {
            decoded += 1;
            if decoded > 64 {
                return Err(unsupported("more than 64 executable method declarations"));
            }
            if m.code_offset == 0 {
                if let Some(id) =
                    native_jint_id(owner, m, &refs, allow_native_jint && owner == name)
                {
                    if !native_jint.insert(id) {
                        return Err(bad("duplicate linked native-jint declaration"));
                    }
                    continue;
                }
                return Err(unsupported("active class has an abstract or native method"));
            }
            let unit = &units[owners[owner]];
            let inputs = usize::from(half(unit.code(m.code_offset)?, 2)?);
            let code = body(owner, m, inputs)?;
            let mut at = 0usize;
            while at < code.insns.len() {
                let w = code.insns[at];
                let (width, data) = crate::managed_item_span(&code.insns, at)?;
                if data {
                    at += width;
                    continue;
                }
                let chunk = code
                    .insns
                    .get(at..at + width)
                    .ok_or_else(|| bad("truncated selected DEX instruction"))?;
                if matches!(w as u8, 0x6e..=0x71 | 0x74..=0x77) {
                    let id = usize::from(chunk[1]);
                    let r = refs
                        .get(id)
                        .ok_or_else(|| bad("invalid selected method reference"))?;
                    calls.insert(id);
                    if let Some(target) = meta.class(&r.class) {
                        if !active.contains(target.name.as_str())
                            && !pending.contains(&target.name.as_str())
                        {
                            pending.push_back(&target.name);
                        }
                    }
                }
                at += width;
            }
        }
    }
    let package = name.rsplit_once('/').map(|p| p.0);
    for owner in meta
        .classes()
        .filter(|owner| owner.name != name && active.contains(owner.name.as_str()))
    {
        if package.is_none()
            || owner.name.rsplit_once('/').map(|p| p.0) != package
            || ["java/", "javax/", "android/", "dalvik/"]
                .iter()
                .any(|p| owner.name.starts_with(p))
            || owner.superclass.as_deref() != Some("java/lang/Object")
            || owner.access & (ABSTRACT | INTERFACE) != 0
            || !owner.fields.is_empty()
            || !owner.interfaces.is_empty()
            || !(1..=16).contains(&owner.methods.len())
        {
            return Err(unsupported(
                "utility must be a small, stateless Object class in the Activity package",
            ));
        }
    }
    let mut helpers = BTreeMap::new();
    for (owner, m) in meta
        .classes()
        .filter(|c| active.contains(c.name.as_str()))
        .flat_map(|c| c.methods.iter().map(move |m| (c.name.as_str(), m)))
    {
        if m.code_offset == 0
            && native_jint_id(owner, m, &refs, allow_native_jint && owner == name)
                .is_some_and(|id| native_jint.contains(&id))
        {
            continue;
        }
        if owner != name && m.name == "<init>" {
            if m.descriptor != "()V"
                || m.is_static()
                || m.access & (NATIVE | ABSTRACT | 0x20 | 0x20000) != 0
            {
                return Err(unsupported(
                    "only a trivial utility constructor is admitted",
                ));
            }
            let b = body(owner, m, 1)?;
            let conventional = match b.insns.as_slice() {
                [0x1070, id, receiver, 0x000e]
                    if b.outputs == 1
                        && usize::from(*receiver) == b.registers - 1
                        && *receiver < 16 =>
                {
                    refs.get(usize::from(*id)).is_some_and(|r| {
                        r.class == "java/lang/Object" && r.name == "<init>" && r.signature == "()V"
                    })
                }
                _ => false,
            };
            if !conventional {
                return Err(unsupported(
                    "utility constructor must only delegate to Object",
                ));
            }
            continue;
        }
        if owner == name
            && [Some(ctor), Some(create), click, destroy]
                .into_iter()
                .flatten()
                .chain(lifecycle.iter().flatten().copied())
                .any(|root| std::ptr::eq(m, root))
        {
            continue;
        }
        let instance = !m.is_static();
        if (instance && (owner != name || m.access & PRIVATE == 0))
            || m.name.starts_with('<')
            || m.access & (NATIVE | ABSTRACT | CONSTRUCTOR | 0x20 | 0x20000) != 0
        {
            return Err(unsupported(
                "only concrete static or private Activity helpers supported",
            ));
        }
        let (params, ret) = m
            .descriptor
            .strip_prefix('(')
            .and_then(|s| s.split_once(')'))
            .ok_or_else(|| bad("malformed static method signature"))?;
        if params.len() + usize::from(instance) > 5
            || !params.bytes().all(|c| c == b'I')
            || !matches!(ret, "I" | "V")
        {
            return Err(unsupported(
                "helper must accept at most five input words, integer arguments and int or void result",
            ));
        }
        let id = refs
            .iter()
            .position(|r| r.class == owner && r.name == m.name && r.signature == m.descriptor)
            .ok_or_else(|| bad("defined method missing from DEX method table"))?;
        if helpers
            .insert(
                id,
                (
                    body(owner, m, params.len() + usize::from(instance))?,
                    ret == "I",
                ),
            )
            .is_some()
        {
            return Err(bad("duplicate static helper definition"));
        }
    }
    Ok(ManagedProgram {
        used_calls: calls,
        manifest_package: None,
        layouts: BTreeMap::new(),
        version: 0,
        explicit_window_theme: None,
        instance_slots: class.fields.len(),
        fields: field_refs
            .into_iter()
            .map(|(owner, field_name, ty)| {
                if owner == "android/content/pm/PackageInfo"
                    && ty == "I"
                    && field_name == "versionCode"
                {
                    return Ok(ManagedField::PackageVersion);
                }
                if owner == name {
                    let (slot, field) = class
                        .fields
                        .iter()
                        .enumerate()
                        .find(|(_, entry)| entry.name == field_name && entry.descriptor == ty)
                        .ok_or_else(|| {
                            bad("referenced Activity field has no exact declared member")
                        })?;
                    return Ok(ManagedField::Own {
                        slot,
                        kind: instance_kind(&ty)
                            .ok_or_else(|| unsupported("unsupported Activity field type"))?,
                        private: field.access & PRIVATE != 0,
                        final_field: field.access & 0x10 != 0,
                    });
                }
                Ok(ManagedField::Unsupported)
            })
            .collect::<Result<_>>()?,
        class: name.to_owned(),
        helpers,
        native_jint,
        types,
        resources: None,
        strings,
        refs,
        constructor: body(name, ctor, 1)?,
        on_create: body(name, create, 2)?,
        on_destroy: destroy.map(|m| body(name, m, 1)).transpose()?,
        on_click: click.map(|m| body(name, m, 2)).transpose()?,
        foreground: {
            let mut out = [None, None, None, None];
            for (i, method) in lifecycle.into_iter().enumerate() {
                out[i] = method.map(|m| body(name, m, 1)).transpose()?;
            }
            out
        },
    })
}

#[cfg(test)]
mod native_jint_tests {
    use super::*;

    fn method(name: &str, descriptor: &str, access: u32) -> DexMethod {
        DexMethod {
            code_offset: 0,
            name: name.to_owned(),
            descriptor: descriptor.to_owned(),
            access,
        }
    }

    #[test]
    fn only_exact_opt_in_static_native_int_int_declarations_are_linked() {
        let refs = vec![
            ManagedRef {
                class: "demo/Main".to_owned(),
                name: "jit".to_owned(),
                signature: "(I)I".to_owned(),
            },
            ManagedRef {
                class: "java/lang/System".to_owned(),
                name: "jit".to_owned(),
                signature: "(I)I".to_owned(),
            },
        ];
        let valid = method("jit", "(I)I", NATIVE | STATIC);
        assert_eq!(native_jint_id("demo/Main", &valid, &refs, true), Some(0));
        assert_eq!(native_jint_id("demo/Main", &valid, &refs, false), None);
        assert_eq!(native_jint_id("demo/Other", &valid, &refs, true), None);
        assert_eq!(
            native_jint_id("java/lang/System", &valid, &refs, true),
            None
        );

        for access in [
            NATIVE,
            NATIVE | STATIC | ABSTRACT,
            NATIVE | STATIC | CONSTRUCTOR,
            NATIVE | STATIC | 0x20,
            NATIVE | STATIC | 0x20000,
            STATIC,
        ] {
            let candidate = method("jit", "(I)I", access);
            assert_eq!(native_jint_id("demo/Main", &candidate, &refs, true), None);
        }
        for descriptor in ["(I)V", "(J)I", "()I"] {
            let candidate = method("jit", descriptor, NATIVE | STATIC);
            assert_eq!(native_jint_id("demo/Main", &candidate, &refs, true), None);
        }
        let ctor = method("<init>", "(I)I", NATIVE | STATIC | CONSTRUCTOR);
        assert_eq!(native_jint_id("demo/Main", &ctor, &refs, true), None);
        let clinit = method("<clinit>", "(I)I", NATIVE | STATIC);
        assert_eq!(native_jint_id("demo/Main", &clinit, &refs, true), None);

        let mut with_code = method("jit", "(I)I", NATIVE | STATIC);
        with_code.code_offset = 8;
        assert_eq!(native_jint_id("demo/Main", &with_code, &refs, true), None);
    }
}
