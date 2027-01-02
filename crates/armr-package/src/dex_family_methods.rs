//! Source-local method declarations and selected executable targets for a
//! verified Activity superclass family. No eager body reads or boot aliases
//! when a symbolic reference names an actual app declaration.
use super::*;
pub const PLATFORM_ACTIVITY: &str = "android/app/Activity";

/// A selected super callback carries the exact phase and body identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ManagedFamilyTarget {
    Host,
    Helper(usize),
    Lifecycle { method: usize, phase: u8 },
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedFamilyCall {
    /// Source-local symbolic declaration, which need not have a selected
    /// executable body (e.g. a virtual method overridden by the leaf).
    pub declaring: Option<String>,
    pub access: u32,
    pub target: ManagedFamilyTarget,
}
pub type ManagedFamilyDispatch = BTreeMap<String, BTreeMap<(u8, usize), ManagedFamilyCall>>;

pub fn activity_lifecycle_phase(name: &str, desc: &str) -> Option<u8> {
    match (name, desc) {
        ("onCreate", "(Landroid/os/Bundle;)V") => Some(0),
        ("onStart", "()V") => Some(1),
        ("onResume", "()V") => Some(2),
        ("onPause", "()V") => Some(3),
        ("onStop", "()V") => Some(4),
        ("onDestroy", "()V") => Some(5),
        ("onNewIntent", "(Landroid/content/Intent;)V") => Some(6),
        _ => None,
    }
}
pub(super) fn phase_name(phase: u8) -> (&'static str, &'static str) {
    match phase {
        0 => ("onCreate", "(Landroid/os/Bundle;)V"),
        1 => ("onStart", "()V"),
        2 => ("onResume", "()V"),
        3 => ("onPause", "()V"),
        4 => ("onStop", "()V"),
        5 => ("onDestroy", "()V"),
        6 => ("onNewIntent", "(Landroid/content/Intent;)V"),
        _ => unreachable!("bounded lifecycle phase"),
    }
}
pub(super) fn lifecycle_declaration(m: &DexMethod) -> bool {
    activity_lifecycle_phase(&m.name, &m.descriptor).is_some()
        && m.code_offset != 0
        && m.access & (0x1 | 0x4) != 0
        && (m.access & 7).count_ones() == 1
        && m.access & !(0x1 | 0x4 | 0x10 | 0x1000) == 0
}
pub(super) fn unmodeled_lifecycle(m: &DexMethod) -> bool {
    // A host task/component callback is not a dead helper. Its unsupported
    // dispatch semantics cannot be silently skipped by selective admission.
    (m.name == "onNewIntent" && activity_lifecycle_phase(&m.name, &m.descriptor) != Some(6))
        || matches!(
            m.name.as_str(),
            "onActivityResult"
                | "onRequestPermissionsResult"
                | "onConfigurationChanged"
                | "onWindowFocusChanged"
                | "onRestart"
                | "onSaveInstanceState"
                | "onRestoreInstanceState"
                | "onBackPressed"
                | "onUserLeaveHint"
                | "onLowMemory"
                | "onTrimMemory"
                | "onPostCreate"
                | "onPostResume"
                | "onAttachedToWindow"
                | "onDetachedFromWindow"
                | "onMultiWindowModeChanged"
                | "onPictureInPictureModeChanged"
        )
}
pub(super) fn family_static_helper(m: &DexMethod) -> bool {
    m.is_static()
        && m.code_offset != 0
        && !m.name.starts_with('<')
        && m.access & !(STATIC | 0x7 | 0x10 | 0x1000) == 0
        && (m.access & 7).count_ones() <= 1
        && objects::method_word_shape(&m.descriptor, 5, true)
}
type Decl<'a> = (&'a DexClass, &'a DexMethod);
#[derive(Clone, Copy)]
pub(super) enum SourceTarget<'a> {
    Host,
    Body(Decl<'a>),
    Lifecycle(Decl<'a>, u8),
}
#[derive(Clone, Copy)]
pub(super) struct SourceCall<'a> {
    pub declaring: Option<Decl<'a>>,
    pub target: SourceTarget<'a>,
}
pub(super) struct FamilyIndex<'a> {
    family: Vec<&'a DexClass>,
    methods: Vec<BTreeMap<(&'a str, &'a str), &'a DexMethod>>,
}
impl<'a> FamilyIndex<'a> {
    pub fn new(family: &[&'a DexClass]) -> Result<Self> {
        let mut methods = Vec::with_capacity(family.len());
        for c in family {
            let mut idx = BTreeMap::new();
            for m in &c.methods {
                if idx
                    .insert((m.name.as_str(), m.descriptor.as_str()), m)
                    .is_some()
                {
                    return Err(bad("duplicate exact Activity family method declaration"));
                }
            }
            methods.push(idx);
        }
        let this = Self {
            family: family.to_vec(),
            methods,
        };
        // Inspect declarations, even dormant ones, to prevent an invalid
        // hiding/override collision from changing symbolic dispatch.
        for (child, c) in this.family.iter().enumerate() {
            for parent in child + 1..this.family.len() {
                for (&(name, sig), &m) in &this.methods[parent] {
                    if name.starts_with('<')
                        || m.access & PRIVATE != 0
                        || (m.access & 7 == 0
                            && !in_same_package(&c.name, &this.family[parent].name))
                    {
                        continue;
                    }
                    if let Some(&over) = this.methods[child].get(&(name, sig)) {
                        if over.is_static() != m.is_static()
                            || m.access & 0x10 != 0
                            || over.access & PRIVATE != 0
                            || (m.access & 1 != 0 && over.access & 1 == 0)
                            || (m.access & 4 != 0 && over.access & (1 | 4) == 0)
                        {
                            return Err(unsupported(
                                "invalid Activity helper override or visibility",
                            ));
                        }
                    }
                }
            }
        }
        Ok(this)
    }
    fn layer(&self, owner: &str) -> Option<usize> {
        self.family.iter().position(|c| c.name == owner)
    }
    fn exact(&self, layer: usize, n: &str, d: &str) -> Option<Decl<'a>> {
        self.methods
            .get(layer)?
            .get(&(n, d))
            .map(|&m| (self.family[layer], m))
    }
    fn lookup(&self, start: usize, n: &str, d: &str) -> Option<Decl<'a>> {
        (start..self.family.len()).find_map(|i| self.exact(i, n, d))
    }
    fn accessible(&self, caller: usize, (c, m): Decl<'a>) -> bool {
        let owner = self.layer(&c.name).expect("indexed family");
        match m.access & 7 {
            1 => true,
            2 => caller == owner,
            4 => caller <= owner || in_same_package(&self.family[caller].name, &c.name),
            0 => in_same_package(&self.family[caller].name, &c.name),
            _ => false,
        }
    }
    pub fn entry(&self, phase: u8) -> Result<Option<Decl<'a>>> {
        let (name, desc) = phase_name(phase);
        let entry = self.lookup(0, name, desc);
        if entry.is_some_and(|(_, m)| !lifecycle_declaration(m)) {
            return Err(unsupported(
                "unsupported exact Activity lifecycle declaration",
            ));
        }
        Ok(entry)
    }
    pub fn resolve(
        &self,
        caller: &str,
        method: &DexMethod,
        op: u8,
        r: &ManagedRef,
    ) -> Result<Option<SourceCall<'a>>> {
        let symbolic = self.layer(&r.class);
        let boot = r.class == PLATFORM_ACTIVITY;
        if r.name.starts_with('<') || (symbolic.is_none() && !boot) {
            return Ok(None);
        }
        let from = self.layer(caller).ok_or_else(|| {
            unsupported("family method call from outside verified Activity family")
        })?;
        let start = symbolic.unwrap_or(self.family.len());
        if start < from {
            return Err(unsupported(
                "base helper cannot target a root or foreign app method symbolically",
            ));
        }
        let declared = self.lookup(start, &r.name, &r.signature);
        if let Some(phase) = activity_lifecycle_phase(&r.name, &r.signature) {
            if op != 0x6f
                || start <= from
                || activity_lifecycle_phase(&method.name, &method.descriptor) != Some(phase)
            {
                return Err(unsupported("Activity lifecycle super invoke must match the exact executing callback and ancestor"));
            }
            if declared.is_some_and(|d| !lifecycle_declaration(d.1) || !self.accessible(from, d)) {
                return Err(unsupported(
                    "invalid exact symbolic Activity lifecycle declaration",
                ));
            }
            if let Some(selected) = self.lookup(from + 1, &r.name, &r.signature) {
                if !lifecycle_declaration(selected.1) || !self.accessible(from, selected) {
                    return Err(unsupported(
                        "invalid selected Activity lifecycle super declaration",
                    ));
                }
                return Ok(Some(SourceCall {
                    declaring: declared,
                    target: SourceTarget::Lifecycle(selected, phase),
                }));
            }
            return Ok(Some(SourceCall {
                declaring: None,
                target: SourceTarget::Host,
            }));
        }
        let Some(decl) = declared else {
            // Platform calls may use a verified family alias only if no
            // actual owned declaration was found. The interpreter checks the
            // exact modeled platform method and argument words.
            return Ok(Some(SourceCall {
                declaring: None,
                target: SourceTarget::Host,
            }));
        };
        if !self.accessible(from, decl) {
            return Err(unsupported(
                "inaccessible exact Activity family declaration",
            ));
        }
        let selected = match op {
            0x71 if decl.1.is_static() => decl,
            0x70 if start == from
                && self
                    .exact(from, &r.name, &r.signature)
                    .is_some_and(|d| std::ptr::eq(d.1, decl.1))
                && decl.1.access & PRIVATE != 0
                && !decl.1.is_static() =>
            {
                decl
            }
            0x6e if !decl.1.is_static() && decl.1.access & PRIVATE == 0 => {
                let end = self.layer(&decl.0.name).unwrap();
                (0..=end)
                    .find_map(|i| self.exact(i, &r.name, &r.signature))
                    .ok_or_else(|| bad("missing virtual family target"))?
            }
            0x6f if start > from && !decl.1.is_static() && decl.1.access & PRIVATE == 0 => self
                .lookup(from + 1, &r.name, &r.signature)
                .ok_or_else(|| bad("missing superclass helper"))?,
            0x6e => {
                return Err(unsupported(
                    "unresolved or private virtual helper reference",
                ))
            }
            _ => return Err(unsupported("invalid exact Activity family invoke opcode")),
        };
        if (op == 0x71 && !family_static_helper(selected.1))
            || (op != 0x71
                && (!family_instance_helper(selected.1, true)
                    || (op != 0x70 && selected.1.access & PRIVATE != 0)))
            || (op == 0x6f && !self.accessible(from, selected))
        {
            return Err(ArmrError::new(
                ErrorKind::Unsupported,
                format!(
                    "selected Activity family body is outside bounded exact ABI: {}.{}{}",
                    selected.0.name, selected.1.name, selected.1.descriptor
                ),
            ));
        }
        Ok(Some(SourceCall {
            declaring: Some(decl),
            target: SourceTarget::Body(selected),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn method(name: &str, desc: &str, access: u32) -> DexMethod {
        DexMethod {
            name: name.into(),
            descriptor: desc.into(),
            access,
            code_offset: 1,
        }
    }
    fn class(name: &str, parent: &str, methods: Vec<DexMethod>) -> DexClass {
        DexClass {
            name: name.into(),
            superclass: Some(parent.into()),
            interfaces: vec![],
            access: 1,
            fields: vec![],
            methods,
            static_values_offset: 0,
        }
    }
    fn target(owner: &str, n: &str, s: &str) -> ManagedRef {
        ManagedRef {
            class: owner.into(),
            name: n.into(),
            signature: s.into(),
        }
    }
    #[test]
    fn selective_family_resolves_declaration_separately_from_executable_override() {
        let top = class(
            "test/Top",
            PLATFORM_ACTIVITY,
            vec![
                method("virtualCall", "(I)I", 1),
                method("staticCall", "(I)I", STATIC | 1),
                method("onCreate", "(Landroid/os/Bundle;)V", 4),
            ],
        );
        let mid = class(
            "test/Mid",
            "test/Top",
            vec![method("onCreate", "(Landroid/os/Bundle;)V", 4)],
        );
        let root = class(
            "test/Root",
            "test/Mid",
            vec![
                method("virtualCall", "(I)I", 1),
                method("onCreate", "(Landroid/os/Bundle;)V", 4),
            ],
        );
        let idx = FamilyIndex::new(&[&root, &mid, &top]).unwrap();
        let create = &root.methods[1];
        let c = idx
            .resolve(
                &root.name,
                create,
                0x6e,
                &target(&top.name, "virtualCall", "(I)I"),
            )
            .unwrap()
            .unwrap();
        assert_eq!(c.declaring.unwrap().0.name, top.name);
        assert!(matches!(c.target,SourceTarget::Body((r,_)) if r.name==root.name));
        let c = idx
            .resolve(
                &root.name,
                create,
                0x71,
                &target(&root.name, "staticCall", "(I)I"),
            )
            .unwrap()
            .unwrap();
        assert!(matches!(c.target,SourceTarget::Body((r,_)) if r.name==top.name));
        assert!(idx
            .resolve(
                &root.name,
                create,
                0x6e,
                &target(&root.name, "staticCall", "(I)I")
            )
            .is_err());
        let c = idx
            .resolve(
                &root.name,
                create,
                0x6f,
                &target(PLATFORM_ACTIVITY, "onCreate", "(Landroid/os/Bundle;)V"),
            )
            .unwrap()
            .unwrap();
        assert!(matches!(c.target,SourceTarget::Lifecycle((r,_),0) if r.name==mid.name));
        let c = idx
            .resolve(
                &mid.name,
                &mid.methods[0],
                0x6f,
                &target(&top.name, "onCreate", "(Landroid/os/Bundle;)V"),
            )
            .unwrap()
            .unwrap();
        assert!(matches!(c.target,SourceTarget::Lifecycle((r,_),0) if r.name==top.name));
        assert!(idx
            .resolve(
                &root.name,
                &root.methods[0],
                0x6f,
                &target(PLATFORM_ACTIVITY, "onCreate", "(Landroid/os/Bundle;)V")
            )
            .is_err());
    }
}
