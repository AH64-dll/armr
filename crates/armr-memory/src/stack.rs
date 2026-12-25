//! Page-aligned guest stack with explicit inaccessible guards on both sides.
use super::{batch::Batch, AddressSpace, Fault, Permissions};
const PAGE: usize = 4096;
pub struct GuestStack {
    base: u64,
    size: usize,
    receipt: Batch,
}
impl GuestStack {
    /// base is the first RW byte, not the lower guard. Reserves [base-PAGE, top+PAGE).
    pub fn map(mem: &mut AddressSpace, base: u64, size: usize) -> Result<Self, Fault> {
        if base < PAGE as u64 || base % PAGE as u64 != 0 || size < PAGE || size % PAGE != 0 {
            return Err(Fault::Invalid);
        }
        let lo = base - PAGE as u64;
        let hi = base.checked_add(size as u64).ok_or(Fault::Overflow)?;
        hi.checked_add(PAGE as u64).ok_or(Fault::Overflow)?;
        let full = size.checked_add(PAGE * 2).ok_or(Fault::Overflow)?;
        if full > mem.remaining_bytes() || mem.remaining_regions() < 3 {
            return Err(Fault::Limit);
        }
        let mut incoming = AddressSpace::new(full, 3);
        incoming.map(lo, PAGE, Permissions::NONE, &[])?;
        incoming.map(base, size, Permissions::RW, &[])?;
        incoming.map(hi, PAGE, Permissions::NONE, &[])?;
        let receipt = mem.install_batch(incoming)?;
        Ok(Self {
            base,
            size,
            receipt,
        })
    }
    fn validate(&self, m: &AddressSpace) -> Result<(), Fault> {
        m.validate_batch(&self.receipt)?;
        if m.permissions(self.base, self.size)? != Permissions::RW
            || m.permissions(self.base - PAGE as u64, PAGE)? != Permissions::NONE
            || m.permissions(self.top(), PAGE)? != Permissions::NONE
        {
            return Err(Fault::Denied);
        }
        Ok(())
    }
    /// Validate a paused guest's SP without clearing caller stack state.
    /// A nested owner-thread callback may grow down from this exact address.
    pub fn validate_sp(&self, m: &AddressSpace, sp: u64) -> Result<(), Fault> {
        self.validate(m)?;
        if sp & 15 != 0 || sp < self.base || sp > self.top() {
            return Err(Fault::Invalid);
        }
        Ok(())
    }
    pub fn size(&self) -> usize {
        self.size
    }
    pub fn base(&self) -> u64 {
        self.base
    }
    pub fn top(&self) -> u64 {
        self.base + self.size as u64
    }
    /// Preserve baseline zeroed guest call prologue, clamped to this allocation.
    pub fn stage(&self, m: &mut AddressSpace, stack_image: &[u8]) -> Result<u64, Fault> {
        self.validate(m)?;
        if stack_image.len() > self.size || stack_image.len() % 16 != 0 {
            return Err(Fault::Invalid);
        }
        let sp = self.top() - stack_image.len() as u64;
        let start = self.base.max(sp.saturating_sub(65536));
        let zeros = [0u8; 4096];
        let mut at = start;
        while at < sp {
            let n = (sp - at).min(4096) as usize;
            m.write(at, &zeros[..n])?;
            at += n as u64;
        }
        m.write(sp, stack_image)?;
        Ok(sp)
    }
    pub fn release(&self, m: &mut AddressSpace) -> Result<(), Fault> {
        self.validate(m)?;
        m.remove_batch(&self.receipt)
    }
}
