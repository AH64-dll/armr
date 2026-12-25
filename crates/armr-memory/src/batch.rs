//! Atomically publish a freshly linked sibling image without duplicating its
//! backing storage, or remove only those exact allocations during rollback.
use super::{AddressSpace, Fault};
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
impl AddressSpace {
    pub fn remaining_bytes(&self) -> usize {
        self.limit - self.mapped
    }
    pub fn remaining_regions(&self) -> usize {
        self.max_regions - self.regions.len()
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
            r.allocation_id = self.generation;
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
