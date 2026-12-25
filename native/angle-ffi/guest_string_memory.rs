// Shared by both the optional activity and standalone fixture. All nine slots
// are outside the driver's ELF, JNI, stack, input, heap, and save regions.
// map() refuses overlaps instead of displacing live guest data.
impl armr_gfx::strings::StringIo for Io<'_> {
    fn insert(&mut self, slot: usize, bytes: &[u8]) -> Option<armr_gfx::strings::Pin> {
        if slot >= 9 || bytes.is_empty() || bytes.len() > 1024 {
            return None;
        }
        let address = 0x3980_0000 + (slot * 0x1000) as u64;
        self.0
            .map(
                address,
                bytes.len().max(4),
                armr_memory::Permissions::R,
                bytes,
            )
            .ok()?;
        Some(armr_gfx::strings::Pin {
            address,
            mapping: self.0.allocation_id(address, bytes.len()).ok()?,
        })
    }
    fn unchanged(&self, p: armr_gfx::strings::Pin, bytes: &[u8]) -> bool {
        if bytes.len() > 1024
            || self.0.allocation_id(p.address, bytes.len()) != Ok(p.mapping)
            || self.0.check_write(p.address, 1).is_ok()
            || self.0.instruction(p.address).is_ok()
        {
            return false;
        }
        let mut check = [0u8; 1024];
        self.0.read(p.address, &mut check[..bytes.len()]).is_ok() && bytes == &check[..bytes.len()]
    }
}
