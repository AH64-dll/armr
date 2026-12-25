//! Page-aligned guest stack with explicit inaccessible guards on both sides.
use super::{AddressSpace, Fault, Permissions};
const PAGE: usize = 4096;
pub struct GuestStack {
    base: u64,
    size: usize,
    body_id: u64,
    guards: [u64; 2],
    owner: std::sync::Arc<()>,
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
        mem.map(lo, PAGE, Permissions::NONE, &[])?;
        if let Err(e) = mem.map(base, size, Permissions::RW, &[]) {
            mem.unmap(lo)?;
            return Err(e);
        }
        if let Err(e) = mem.map(hi, PAGE, Permissions::NONE, &[]) {
            mem.unmap(base)?;
            mem.unmap(lo)?;
            return Err(e);
        }
        Ok(Self {
            base,
            size,
            owner: mem.identity.clone(),
            body_id: mem.allocation_id(base, size)?,
            guards: [mem.allocation_id(lo, PAGE)?, mem.allocation_id(hi, PAGE)?],
        })
    }
    fn validate(&self, m: &AddressSpace) -> Result<(), Fault> {
        if !std::sync::Arc::ptr_eq(&self.owner, &m.identity)
            || m.allocation_id(self.base, self.size)? != self.body_id
            || m.allocation_id(self.base - PAGE as u64, PAGE)? != self.guards[0]
            || m.allocation_id(self.top(), PAGE)? != self.guards[1]
        {
            return Err(Fault::Unmapped);
        }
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
        m.unmap(self.base - PAGE as u64)?;
        m.unmap(self.base)?;
        m.unmap(self.top())?;
        Ok(())
    }
}
