//! Guest-owned copies for Get/ReleaseString{UTF,}Chars.
//! Allocation identity is supplied by the host allocator; it must distinguish
//! unmap/reuse at the same numeric address. No host pointer is returned.
use crate::vm::{Env, Error, Identity, Ref, ThreadKey, Vm};
use std::collections::HashMap;
const MAX_LOANS: usize = 4096;
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Encoding {
    Utf16,
    ModifiedUtf8,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Allocation {
    pub address: u64,
    pub generation: u64,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoanError {
    Vm(Error),
    BadCopyFlag,
    Allocation,
    InvalidLoan,
    Capacity,
}
impl From<Error> for LoanError {
    fn from(e: Error) -> Self {
        Self::Vm(e)
    }
}

/// Host allocator exclusively controls these allocations. Allocation must
/// initialize bytes and return a unique live, suitably aligned guest mapping.
/// Failed writes have no effects. Release only the *exact* allocation token.
pub trait GuestAllocator {
    fn writable(&self, addr: u64, length: usize) -> bool;
    fn allocate_copy(&mut self, bytes: &[u8], align: usize) -> Option<Allocation>;
    fn set_copy_flag(&mut self, addr: u64) -> bool;
    fn release_exact(&mut self, allocation: Allocation) -> bool;
}
struct Loan {
    allocation: Allocation,
    object: Identity,
    encoding: Encoding,
}
#[derive(Default)]
pub struct Loans {
    active: HashMap<u64, Loan>,
}
impl Loans {
    pub fn acquire(
        &mut self,
        vm: &Vm,
        caller: (ThreadKey, Env),
        r: Ref,
        encoding: Encoding,
        copy_flag: u64,
        mem: &mut impl GuestAllocator,
    ) -> Result<u64, LoanError> {
        if self.active.len() >= MAX_LOANS {
            return Err(LoanError::Capacity);
        }
        let string = vm.string(caller.0, caller.1, r)?;
        let object = vm.string_identity(caller.0, caller.1, r)?;
        if copy_flag != 0 && !mem.writable(copy_flag, 1) {
            return Err(LoanError::BadCopyFlag);
        }
        let (bytes, alignment) = match encoding {
            Encoding::ModifiedUtf8 => {
                let mut bytes = string.modified_utf8();
                bytes.push(0);
                (bytes, 1)
            }
            Encoding::Utf16 => {
                let bytes = string
                    .units()
                    .iter()
                    .copied()
                    .chain(std::iter::once(0))
                    .flat_map(u16::to_le_bytes)
                    .collect();
                (bytes, 2)
            }
        };
        let allocation = mem
            .allocate_copy(&bytes, alignment)
            .ok_or(LoanError::Allocation)?;
        if allocation.address == 0
            || allocation.generation == 0
            || allocation.address % alignment as u64 != 0
            || self.active.contains_key(&allocation.address)
        {
            // A conforming allocator cannot return an overlapping live mapping.
            // Never free an existing valid loan when the allocator is defective.
            if !self.active.contains_key(&allocation.address) {
                mem.release_exact(allocation);
            }
            return Err(LoanError::Allocation);
        }
        if copy_flag != 0 && !mem.set_copy_flag(copy_flag) {
            mem.release_exact(allocation);
            return Err(LoanError::BadCopyFlag);
        }
        self.active.insert(
            allocation.address,
            Loan {
                allocation,
                object,
                encoding,
            },
        );
        Ok(allocation.address)
    }
    pub fn release(
        &mut self,
        vm: &Vm,
        caller: (ThreadKey, Env),
        r: Ref,
        ptr: u64,
        encoding: Encoding,
        mem: &mut impl GuestAllocator,
    ) -> Result<(), LoanError> {
        // Releasing an acquired buffer is permitted even with a pending exception.
        let object = vm.string_identity(caller.0, caller.1, r)?;
        let loan = self.active.get(&ptr).ok_or(LoanError::InvalidLoan)?;
        if loan.encoding != encoding || !loan.object.same(&object) {
            return Err(LoanError::InvalidLoan);
        }
        if !mem.release_exact(loan.allocation) {
            return Err(LoanError::InvalidLoan);
        }
        self.active.remove(&ptr);
        Ok(())
    }
    /// Session shutdown must release all leases before tearing down mappings.
    /// Report mismatched generations; never free their replacements.
    pub fn drain(&mut self, mem: &mut impl GuestAllocator) -> usize {
        let mut stale = 0;
        for (_, loan) in self.active.drain() {
            if !mem.release_exact(loan.allocation) {
                stale += 1;
            }
        }
        stale
    }
    pub fn outstanding(&self) -> usize {
        self.active.len()
    }
}
