//! Atomically publish a freshly linked sibling image without duplicating its
//! backing storage, or remove only those exact allocations during rollback.
use super::{AddressSpace, Fault, Permissions};
#[derive(Debug)]
pub struct Batch {
    regions: Vec<(u64, usize, u64)>,
    owner: std::sync::Arc<()>,
}
impl Batch {
    pub fn len(&self) -> usize {
        self.regions.len()
    }
    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }
}
/// Trusted mapper's contiguous portions of one guest allocation. They may
/// have different final page protections but no foreign neighboring memory
/// joins them. This is used before publishing an ELF load segment.
pub struct JoinedPart<'a> {
    pub base: u64,
    pub len: usize,
    pub permissions: Permissions,
    pub seed: &'a [u8],
}
impl AddressSpace {
    pub fn remaining_bytes(&self) -> usize {
        self.limit - self.mapped
    }
    pub fn remaining_regions(&self) -> usize {
        self.max_regions - self.regions.len()
    }
    /// Map a contiguous set as one logical read/write extent with distinct
    /// per-part permission checks and allocation identities. No partial map
    /// survives malformed input, overlap, or a budget error.
    pub fn map_joined(&mut self, parts: &[JoinedPart<'_>]) -> Result<Batch, Fault> {
        if parts.is_empty() || parts.len() > 128 || parts.len() > self.remaining_regions() {
            return Err(Fault::Limit);
        }
        let mut total = 0usize;
        let mut next = parts[0].base;
        for p in parts {
            if p.base != next || p.len == 0 || p.seed.len() > p.len {
                return Err(Fault::Invalid);
            }
            next = next.checked_add(p.len as u64).ok_or(Fault::Overflow)?;
            total = total.checked_add(p.len).ok_or(Fault::Overflow)?;
        }
        if total > self.remaining_bytes() {
            return Err(Fault::Limit);
        }
        let mut incoming = AddressSpace::new(total, parts.len());
        let join = std::sync::Arc::new(());
        for p in parts {
            incoming.map(p.base, p.len, p.permissions, p.seed)?;
            incoming.regions.get_mut(&p.base).expect("new mapping").join = Some(join.clone());
        }
        self.install_batch(incoming)
    }
    pub fn install_batch(&mut self, incoming: AddressSpace) -> Result<Batch, Fault> {
        if incoming.mapped > self.remaining_bytes()
            || incoming.regions.len() > self.remaining_regions()
        {
            return Err(Fault::Limit);
        }
        self.generation
            .checked_add(incoming.regions.len() as u64)
            .ok_or(Fault::Overflow)?;
        for (&base, r) in &incoming.regions {
            let end = base
                .checked_add(r.bytes.len() as u64)
                .ok_or(Fault::Overflow)?;
            if self
                .regions
                .range(..=base)
                .next_back()
                .is_some_and(|(&first, prev)| base - first < prev.bytes.len() as u64)
                || self.regions.range(base..end).next().is_some()
            {
                return Err(Fault::Overlap);
            }
        }
        let mut regions = Vec::new();
        regions
            .try_reserve_exact(incoming.regions.len())
            .map_err(|_| Fault::Exhausted)?;
        // All arithmetic, capacity and overlaps preflighted above.
        for (base, mut r) in incoming.regions {
            self.generation += 1;
            // New publication gives fresh identity, but must not erase a
            // permission mutation in its incoming allocation.
            let pristine = r.protection_generation == r.allocation_id;
            r.allocation_id = self.generation;
            r.protection_generation = if pristine { self.generation } else { 0 };
            regions.push((base, r.bytes.len(), r.allocation_id));
            self.regions.insert(base, r);
        }
        self.mapped += incoming.mapped;
        Ok(Batch {
            regions,
            owner: self.identity.clone(),
        })
    }
    /// No partial unmap if a guest allocation has been replaced. A token is
    /// tied to this address-space instance, not just address/length/generation.
    pub fn validate_batch(&self, batch: &Batch) -> Result<(), Fault> {
        if !std::sync::Arc::ptr_eq(&self.identity, &batch.owner) {
            return Err(Fault::Unmapped);
        }
        for &(base, n, id) in &batch.regions {
            if self
                .regions
                .get(&base)
                .is_none_or(|r| r.bytes.len() != n || r.allocation_id != id)
            {
                return Err(Fault::Unmapped);
            }
        }
        Ok(())
    }
    pub fn remove_batch(&mut self, batch: &Batch) -> Result<(), Fault> {
        self.remove_batches(&[batch])
    }
    /// All original receipts remain live until the entire release preflight
    /// succeeds. Two batches cannot claim the same allocation.
    pub fn remove_batches(&mut self, batches: &[&Batch]) -> Result<(), Fault> {
        let mut ranges = std::collections::BTreeMap::new();
        for b in batches {
            self.validate_batch(b)?;
            for &(base, len, _) in &b.regions {
                if ranges.insert(base, len).is_some() {
                    return Err(Fault::Invalid);
                }
            }
        }
        self.generation
            .checked_add(ranges.len() as u64)
            .ok_or(Fault::Overflow)?;
        for (base, n) in ranges {
            self.regions.remove(&base);
            self.mapped -= n;
            self.generation += 1;
        }
        Ok(())
    }
}
