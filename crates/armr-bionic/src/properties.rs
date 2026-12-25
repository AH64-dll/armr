//! Read-only, truthful guest runtime identity. ARMR is not a certified
//! Android device, so Android release/SDK, security, attestation, fingerprint
//! and Play services properties are deliberately unavailable until supported.
use crate::{DispatchError, Errno, GuestMemory};
const NAME_MAX: usize = 128;
const VALUE_MAX: usize = 92;

fn property(name: &[u8]) -> &[u8] {
    match name {
        // Guest ARM64 ABI, not a claim about the underlying host CPU.
        b"ro.product.cpu.abi" | b"ro.product.cpu.abilist" | b"ro.product.cpu.abilist64" => {
            b"arm64-v8a"
        }
        // Explicit ARMR identity rather than a borrowed physical device identity.
        b"ro.product.brand"
        | b"ro.product.device"
        | b"ro.product.manufacturer"
        | b"ro.product.model" => b"ARMR",
        _ => b"",
    }
}

pub(crate) fn get(name: u64, out: u64, mem: &mut impl GuestMemory) -> Result<u64, DispatchError> {
    if name == 0 || out == 0 {
        return Err(DispatchError::GuestMemory(Errno::FAULT));
    }
    let mut input = [0u8; NAME_MAX];
    for i in 0..NAME_MAX {
        let addr = name
            .checked_add(i as u64)
            .ok_or(DispatchError::GuestMemory(Errno::FAULT))?;
        mem.read(addr, &mut input[i..i + 1])
            .map_err(DispatchError::GuestMemory)?;
        if input[i] == 0 {
            if i == 0 {
                return Err(DispatchError::GuestMemory(Errno::INVAL));
            }
            let value = property(&input[..i]);
            let mut output = [0u8; VALUE_MAX];
            output[..value.len()].copy_from_slice(value);
            // Terminated full-value write, never expose a partially copied property.
            mem.check_write(out, value.len() + 1)
                .map_err(DispatchError::GuestMemory)?;
            mem.write(out, &output[..value.len() + 1])
                .map_err(DispatchError::GuestMemory)?;
            return Ok(value.len() as u64);
        }
    }
    Err(DispatchError::StringScanLimit)
}
