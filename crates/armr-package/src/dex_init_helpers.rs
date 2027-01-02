//! Read-only primitive composition within an admitted ordinary class initializer.
//! No class activation and no arbitrary Java/native or host call resolver.
use super::*;

pub(super) fn contains_static_call(body: &ManagedBody) -> Result<bool> {
    let mut at = 0;
    while at < body.insns.len() {
        let (width, data) = crate::managed_item_span(&body.insns, at)?;
        if !data && matches!(body.insns[at] as u8, 0x71 | 0x77) {
            return Ok(true);
        }
        at += width;
    }
    Ok(false)
}

/// Primitive static initializer composition uses existing arithmetic, moves,
/// bounds and branches. Helpers cannot write fields or allocate objects.
pub fn ordinary_initializer_composition_opcode(word: u16, helper: bool) -> bool {
    let op = word as u8;
    matches!(
        op,
        0x00 | 0x01..=0x06 | 0x0a | 0x12..=0x19 | 0x28..=0x2a | 0x31..=0x3d
            | 0x60 | 0x61 | 0x63..=0x66 | 0x71 | 0x77 | 0x7b..=0x7e
            | 0x81 | 0x84 | 0x8d..=0x8f | 0x90..=0xa5 | 0xb0..=0xc5 | 0xd0..=0xe2
    ) || (helper && op == 0x0f)
        || (!helper && matches!(op, 0x0e | 0x67 | 0x68 | 0x6a..=0x6d))
}

impl ManagedProgram {
    /// The already admitted one-layer ordinary layout only.
    pub fn ordinary_initializer_composition_owner(&self, owner: &str) -> bool {
        self.app_objects.iter().enumerate().any(|(id, c)| {
            c.owner == owner
                && (c.parent.is_some()
                    || (c.access & 0x400 != 0
                        && self.app_objects.iter().any(|leaf| leaf.parent == Some(id))))
        })
    }

    /// Both source-linked admission and independent VM preflight use the
    /// exact static slot and symbol; a helper is read-only.
    pub fn verify_ordinary_initializer_field(
        &self,
        body: &ManagedBody,
        op: u8,
        id: usize,
        helper: bool,
    ) -> Result<()> {
        let Some(ManagedField::Static { slot }) = self.fields.get(id) else {
            return Err(unsupported(
                "ordinary initializer composition may access only primitive static fields",
            ));
        };
        let s = self
            .static_slots
            .get(*slot)
            .ok_or_else(|| bad("missing initializer static slot"))?;
        let symbol = self
            .field_symbolic_owners
            .get(id)
            .ok_or_else(|| bad("missing initializer static symbol"))?;
        let get = match s.kind {
            ManagedFieldKind::Int => 0x60,
            ManagedFieldKind::Long => 0x61,
            ManagedFieldKind::Boolean => 0x63,
            ManagedFieldKind::Byte => 0x64,
            ManagedFieldKind::Char => 0x65,
            ManagedFieldKind::Short => 0x66,
            _ => {
                return Err(unsupported(
                    "ordinary initializer composition requires primitive static fields",
                ))
            }
        };
        let put = op == get + 7;
        let own = s.owner == body.owner;
        let parent = self.is_ordinary_static_ancestor(&body.owner, &s.owner);
        if (op != get && !put)
            || (!own && !parent)
            || (symbol != &s.owner && !(symbol == &body.owner && parent))
            || (parent && s.access & 2 != 0)
            || (put && (helper || !own))
            || s.access & STATIC == 0
        {
            return Err(unsupported("ordinary initializer helper may only read own or exact Ready direct-base primitive static fields; initializer writes own only"));
        }
        Ok(())
    }

    /// Recompute the actual transitive call closure without runtime lookup.
    /// Only a same-class, public static int helper's exact ID may be called.
    /// Cycles are refused, and the existing global body and depth bounds apply.
    pub fn verify_ordinary_initializer_helpers(&self) -> Result<BTreeMap<String, BTreeSet<usize>>> {
        fn scan(
            p: &ManagedProgram,
            owner: &str,
            body: &ManagedBody,
            helper: bool,
            active: &mut BTreeSet<usize>,
            done: &mut BTreeSet<usize>,
        ) -> Result<()> {
            if body.owner != owner || !body.is_static || !body.tries.is_empty() {
                return Err(unsupported("ordinary initializer composition requires exact same-owner static code without handlers"));
            }
            let mut previous_call = false;
            let mut at = 0;
            while at < body.insns.len() {
                let (width, data) = crate::managed_item_span(&body.insns, at)?;
                let chunk = body
                    .insns
                    .get(at..at + width)
                    .ok_or_else(|| bad("truncated ordinary initializer composition"))?;
                let w = chunk[0];
                let op = w as u8;
                if data || !ordinary_initializer_composition_opcode(w, helper) {
                    return Err(ArmrError::new(
                        ErrorKind::Unsupported,
                        format!("ordinary initializer composition unsupported opcode {op:#04x}"),
                    ));
                }
                if op == 0x0a && !previous_call {
                    return Err(unsupported("ordinary initializer move-result must immediately follow its exact static helper"));
                }
                previous_call = matches!(op, 0x71 | 0x77);
                if matches!(op, 0x60..=0x6d) {
                    p.verify_ordinary_initializer_field(body, op, usize::from(chunk[1]), helper)?;
                }
                if previous_call {
                    let id = usize::from(chunk[1]);
                    let r = p
                        .refs
                        .get(id)
                        .ok_or_else(|| bad("missing ordinary initializer helper reference"))?;
                    let (callee, sig) = p.helpers.get(&id)
                        .ok_or_else(|| unsupported("ordinary initializer requires exact same-class primitive static helper"))?;
                    let access = p.helper_access.get(&id).copied().unwrap_or(0);
                    if r.class != owner
                        || callee.owner != owner
                        || r.name.starts_with('<')
                        || !callee.is_static
                        || callee.private
                        || callee.inputs != sig.params.len()
                        || sig.result != ManagedObjectType::Int
                        || !sig.is_primitive()
                        || sig.params.len() > 5
                        || managed_call_signature(&r.signature, &p.app_objects, 5, false).as_ref()
                            != Some(sig)
                        || access & (STATIC | 1) != STATIC | 1
                        || access & !(STATIC | 1 | 0x10 | 0x1000) != 0
                        || p.ordinary_static_dispatch
                            .get(&id)
                            .is_some_and(|&target| target != id)
                        || (p.is_ordinary_abstract(owner)
                            && p.ordinary_static_dispatch.get(&id) != Some(&id))
                        || p.native_jint.contains(&id)
                        || p.native_objects.contains_key(&id)
                        || p.object_methods.contains_key(&id)
                        || p.interface_dispatch.contains_key(&id)
                        || p.ordinary_virtual_dispatch.contains_key(&id)
                        || p.ordinary_super_dispatch.contains_key(&id)
                    {
                        return Err(unsupported("ordinary initializer requires exact same-class primitive int static helper"));
                    }
                    // Existing 35c/range call-word bound and body output limit.
                    let count = if op == 0x71 {
                        usize::from(w >> 12)
                    } else {
                        usize::from(w >> 8)
                    };
                    if count != sig.params.len() || count > body.outputs || count > 5 {
                        return Err(unsupported("ordinary initializer helper argument count does not match exact declaration"));
                    }
                    if active.contains(&id) {
                        return Err(unsupported(
                            "ordinary initializer helper graph has a recursive cycle",
                        ));
                    }
                    if !done.contains(&id) {
                        if active.len() >= 23 {
                            return Err(unsupported("ordinary initializer helper graph exceeds managed call-depth bound"));
                        }
                        active.insert(id);
                        scan(p, owner, callee, true, active, done)?;
                        active.remove(&id);
                        done.insert(id);
                    }
                }
                at += width;
            }
            Ok(())
        }
        let mut graph = BTreeMap::new();
        for (owner, body) in &self.class_initializers {
            if !contains_static_call(body)? {
                continue;
            }
            if !self.ordinary_initializer_composition_owner(owner)
                || !self.native_jint.is_empty()
                || !self.native_objects.is_empty()
                || body.inputs != 0
            {
                return Err(unsupported("ordinary initializer composition requires admitted managed-only ordinary hierarchy"));
            }
            let mut active = BTreeSet::new();
            let mut done = BTreeSet::new();
            scan(self, owner, body, false, &mut active, &mut done)?;
            if done.is_empty() {
                return Err(bad("ordinary initializer static helper closure is empty"));
            }
            graph.insert(owner.clone(), done);
        }
        Ok(graph)
    }
}
