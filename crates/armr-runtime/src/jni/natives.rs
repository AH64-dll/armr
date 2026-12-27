//! Live guest registry. Preserve registration order for host diagnostics.
//! Handles survive local class reference deletion, never a replacement.
use armr_jni::native::{BindError, LIMIT};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Registry {
    entries: BTreeMap<u64, Entry>,
    last_id: u64,
}
pub struct Entry {
    pub class: Box<[u8]>,
    pub name: String,
    pub signature: String,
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
                &*e.class == class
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
    pub fn remove(&mut self, class: Option<&[u8]>) {
        // Keep the ID counter across VM resets to invalidate cached handles.
        self.entries
            .retain(|_, e| class.is_some_and(|c| c != &*e.class));
    }
    // The common decoder has already rejected duplicate keys and bad PCs.
    pub fn commit(
        &mut self,
        class: &[u8],
        batch: Vec<(String, String, u64)>,
    ) -> Result<(), BindError> {
        let mut last = self.last_id;
        let mut staged = BTreeMap::new();
        let mut count = self.len();
        let existing: BTreeMap<_, _> = self
            .entries
            .iter()
            .filter(|(_, e)| &*e.class == class)
            .map(|(&id, e)| ((e.name.as_str(), e.signature.as_str()), (id, e.generation)))
            .collect();
        for (name, signature, pc) in batch {
            let (id, generation) = match existing.get(&(name.as_str(), signature.as_str())) {
                Some(&(id, g)) => (id, g.checked_add(1).ok_or(BindError::Capacity)?),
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
}
