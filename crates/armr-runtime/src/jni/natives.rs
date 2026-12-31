//! Live guest registry. Preserve registration order for host diagnostics.
//! Handles survive local class reference deletion, never a replacement.
use super::reference;
use armr_jni::native::{BindError, LIMIT};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub struct Registry {
    entries: BTreeMap<u64, Entry>,
    last_id: u64,
}
/// Declaration proof is independent of native callback execution authority.
/// Legacy native-profile registrations are explicitly unverified declarations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeProof {
    Legacy,
    Dex { package: Arc<str>, is_static: bool },
}
fn same_class(a: &[u8], b: &[u8]) -> bool {
    a == b
        || std::str::from_utf8(a)
            .ok()
            .zip(std::str::from_utf8(b).ok())
            .is_some_and(|(a, b)| reference::matches(a, b))
}
pub struct Entry {
    pub class: Box<[u8]>,
    pub name: String,
    pub signature: String,
    pub proof: NativeProof,
    generation: u64,
    pc: u64,
}
impl Registry {
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn iter(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }
    pub fn find(&self, class: &[u8], name: &[u8], signature: &[u8]) -> Option<(u64, u64)> {
        self.entries
            .iter()
            .find(|(_, e)| {
                same_class(&e.class, class)
                    && e.name.as_bytes() == name
                    && e.signature.as_bytes() == signature
            })
            .map(|(&id, e)| (id, e.generation))
    }
    pub fn resolve(&self, id: u64, generation: u64) -> Option<u64> {
        self.entries
            .get(&id)
            .filter(|e| e.generation == generation)
            .map(|e| e.pc)
    }
    pub fn proof(&self, id: u64, generation: u64) -> Option<&NativeProof> {
        self.entries
            .get(&id)
            .filter(|e| e.generation == generation)
            .map(|e| &e.proof)
    }
    /// Resolve a live registration only when its exact method descriptor,
    /// explicit guest package and generation still identify the same
    /// DEX-proven declaration. Only numeric values are returned so callers
    /// never retain borrowed registry spans.
    pub fn resolve_proven(
        &self,
        id: u64,
        generation: u64,
        class: &[u8],
        name: &[u8],
        signature: &[u8],
        package: &[u8],
    ) -> Option<(u64, bool)> {
        if package.is_empty() || package.len() > 1024 {
            return None;
        }
        let entry = self
            .entries
            .get(&id)
            .filter(|entry| entry.generation == generation)?;
        if !same_class(&entry.class, class)
            || entry.name.as_bytes() != name
            || entry.signature.as_bytes() != signature
        {
            return None;
        }
        let NativeProof::Dex {
            package: entry_package,
            is_static,
        } = &entry.proof
        else {
            return None;
        };
        (entry_package.as_bytes() == package && entry.pc != 0 && entry.pc % 4 == 0)
            .then_some((entry.pc, *is_static))
    }
    pub fn remove(&mut self, class: Option<&[u8]>) {
        // Keep the ID counter across VM resets to invalidate cached handles.
        self.entries
            .retain(|_, e| class.is_some_and(|c| !same_class(c, &e.class)));
    }
    // The common decoder has already rejected duplicate keys and bad PCs.
    pub fn commit(
        &mut self,
        class: &[u8],
        batch: Vec<(String, String, u64)>,
    ) -> Result<(), BindError> {
        let proofs = vec![NativeProof::Legacy; batch.len()];
        self.commit_with_proof(class, batch, proofs)
    }
    pub fn commit_with_proof(
        &mut self,
        class: &[u8],
        batch: Vec<(String, String, u64)>,
        proofs: Vec<NativeProof>,
    ) -> Result<(), BindError> {
        if batch.len() != proofs.len() {
            return Err(BindError::InvalidMethod);
        }
        let mut last = self.last_id;
        let mut staged = BTreeMap::new();
        let mut count = self.len();
        let existing: BTreeMap<_, _> = self
            .entries
            .iter()
            .filter(|(_, e)| same_class(&e.class, class))
            .map(|(&id, e)| {
                (
                    (e.name.as_str(), e.signature.as_str()),
                    (id, e.generation, &e.proof),
                )
            })
            .collect();
        for ((name, signature, pc), proof) in batch.into_iter().zip(proofs) {
            let (id, generation) = match existing.get(&(name.as_str(), signature.as_str())) {
                Some(&(id, g, prior)) => {
                    // A DEX-proven entry can be rebound only with the same
                    // declaration authority/staticness; never downgrade to
                    // an unverified native-profile name or another package.
                    if matches!(prior, NativeProof::Dex { .. }) && prior != &proof {
                        return Err(BindError::InvalidMethod);
                    }
                    (id, g.checked_add(1).ok_or(BindError::Capacity)?)
                }
                None => {
                    count += 1;
                    if count > LIMIT {
                        return Err(BindError::Capacity);
                    }
                    last = last.checked_add(1).ok_or(BindError::Capacity)?;
                    (last, 1)
                }
            };
            staged.insert(
                id,
                Entry {
                    class: class.into(),
                    name,
                    signature,
                    proof,
                    generation,
                    pc,
                },
            );
        }
        self.entries.extend(staged);
        self.last_id = last;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn method(name: &str, pc: u64) -> (String, String, u64) {
        (name.into(), "()V".into(), pc)
    }
    #[test]
    fn generations_and_class_unload() {
        let mut r = Registry::default();
        for c in [b"A", b"B"] {
            r.commit(c, vec![method("run", 4)]).unwrap();
        }
        r.commit(b"A", vec![method("run", 8)]).unwrap();
        assert_eq!(r.find(b"A", b"run", b"()V"), Some((1, 2)));
        assert_eq!(r.resolve(1, 1), None);
        assert_eq!(r.resolve(1, 2), Some(8));
        r.remove(Some(b"A"));
        assert_eq!(r.resolve(1, 2), None);
        assert_eq!(r.resolve(2, 1), Some(4));
        r.remove(None);
        r.commit(b"B", vec![method("run", 12)]).unwrap();
        assert_eq!(r.resolve(2, 1), None);
        assert_eq!(r.resolve(3, 1), Some(12));
    }
    #[test]
    fn capacity_failure_preserves_replacements() {
        let mut r = Registry::default();
        r.commit(
            b"A",
            (0..LIMIT).map(|i| method(&format!("m{i}"), 4)).collect(),
        )
        .unwrap();
        assert_eq!(
            r.commit(b"A", vec![method("m0", 8), method("extra", 12)]),
            Err(BindError::Capacity)
        );
        assert_eq!(r.resolve(1, 1), Some(4));
        r.commit(b"A", vec![method("m0", 8)]).unwrap();
        assert_eq!(r.resolve(1, 2), Some(8));
    }
    #[test]
    fn proven_resolution_is_generation_and_package_bound() {
        let mut r = Registry::default();
        let package = "dev.armr.testgame";
        let pkg = package.as_bytes();
        let class = b"Ldev/armr/testgame/OwnedActivity;";
        let descriptor = "dev/armr/testgame/OwnedActivity";
        r.commit_with_proof(
            class,
            vec![("nativeStaticPing".into(), "(J)J".into(), 0x1000)],
            vec![NativeProof::Dex {
                package: package.into(),
                is_static: true,
            }],
        )
        .unwrap();
        let (id, generation) = r
            .find(descriptor.as_bytes(), b"nativeStaticPing", b"(J)J")
            .unwrap();
        assert_eq!(
            r.resolve_proven(
                id,
                generation,
                descriptor.as_bytes(),
                b"nativeStaticPing",
                b"(J)J",
                pkg,
            ),
            Some((0x1000, true))
        );
        let rejected = |class: &[u8], name: &[u8], signature: &[u8], package: &[u8]| {
            assert_eq!(
                r.resolve_proven(id, generation, class, name, signature, package),
                None
            );
        };
        rejected(
            b"dev/armr/testgame/Other",
            b"nativeStaticPing",
            b"(J)J",
            pkg,
        );
        rejected(descriptor.as_bytes(), b"other", b"(J)J", pkg);
        rejected(descriptor.as_bytes(), b"nativeStaticPing", b"(I)I", pkg);
        rejected(
            descriptor.as_bytes(),
            b"nativeStaticPing",
            b"(J)J",
            b"other.pkg",
        );
        rejected(descriptor.as_bytes(), b"nativeStaticPing", b"(J)J", b"");
        r.commit_with_proof(
            class,
            vec![
                ("nativeStaticPing".into(), "(J)J".into(), 0x1004),
                ("instancePing".into(), "(I)I".into(), 0x1008),
            ],
            vec![
                NativeProof::Dex {
                    package: package.into(),
                    is_static: true,
                },
                NativeProof::Dex {
                    package: package.into(),
                    is_static: false,
                },
            ],
        )
        .unwrap();
        assert_eq!(
            r.resolve_proven(
                id,
                generation,
                descriptor.as_bytes(),
                b"nativeStaticPing",
                b"(J)J",
                pkg,
            ),
            None
        );
        let (id, generation) = r
            .find(descriptor.as_bytes(), b"nativeStaticPing", b"(J)J")
            .unwrap();
        assert_eq!(
            r.resolve_proven(
                id,
                generation,
                descriptor.as_bytes(),
                b"nativeStaticPing",
                b"(J)J",
                pkg,
            ),
            Some((0x1004, true))
        );
        let (instance_id, instance_generation) = r
            .find(descriptor.as_bytes(), b"instancePing", b"(I)I")
            .unwrap();
        assert_eq!(
            r.resolve_proven(
                instance_id,
                instance_generation,
                descriptor.as_bytes(),
                b"instancePing",
                b"(I)I",
                pkg,
            ),
            Some((0x1008, false))
        );
        r.commit(b"Llegacy/Type;", vec![("run".into(), "()V".into(), 0x100c)])
            .unwrap();
        let (legacy_id, legacy_generation) = r.find(b"legacy/Type", b"run", b"()V").unwrap();
        assert_eq!(
            r.resolve_proven(
                legacy_id,
                legacy_generation,
                b"legacy/Type",
                b"run",
                b"()V",
                pkg,
            ),
            None
        );
        r.remove(Some(descriptor.as_bytes()));
        assert_eq!(
            r.resolve_proven(
                id,
                generation,
                descriptor.as_bytes(),
                b"nativeStaticPing",
                b"(J)J",
                pkg,
            ),
            None
        );
    }
}
