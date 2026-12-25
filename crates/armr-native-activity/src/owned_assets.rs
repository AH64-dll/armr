//! Author-owned package canary, not a generic APK runtime.
use crate::{owned_stage, Driver, Fault, Media};
use armr_android::{native::Delivery, Event, Phase};
use armr_cpu::owned::Registers;
use armr_memory::AddressSpace;
use std::path::Path;
pub(crate) struct NoMedia;
impl Media for NoMedia {
    fn imports(&self) -> &'static [&'static str] {
        &[]
    }
    fn call(&mut self, _: &str, _: &mut Registers, _: &mut AddressSpace) -> Result<(), Fault> {
        Err(Fault::Service("no canary media imports"))
    }
}
#[derive(Debug, Eq, PartialEq)]
pub struct Receipt {
    pub assets: usize,
    pub bytes: usize,
    pub guest_save: [u8; 3],
}
pub fn run_staged(root: &Path) -> Result<Receipt, String> {
    let f = owned_stage::read_assets(root).map_err(|e| format!("owned stage validation: {e}"))?;
    let mut guest = Driver::load(&f.elf, f.entry.as_bytes(), NoMedia)
        .map_err(|e| format!("owned asset ELF: {e:?}"))?;
    let mut total = 0;
    let count = f.grants.len();
    for (name, bytes) in f.grants {
        total += bytes.len();
        guest
            .bind_asset(name.as_bytes(), bytes)
            .map_err(|e| format!("owned grant: {e:?}"))?;
    }
    let mut a = guest
        .create(None)
        .map_err(|e| format!("owned asset onCreate: {e:?}"))?;
    let saved = guest
        .event(&mut a, Event::SaveInstanceState)
        .map_err(|e| format!("owned asset save: {e:?}"))?;
    guest
        .event(&mut a, Event::Destroy)
        .map_err(|e| format!("owned asset teardown: {e:?}"))?;
    let expected = [0xff, 0xb1, 77]; // Last non-newline bytes from binary and Arabic UTF-8 data, plus combined length.
    if saved != Delivery::Saved(expected.to_vec())
        || a.phase() != Phase::Destroyed
        || guest.allocations() != 0
        || guest.jni_references() != 0
    {
        return Err("guest did not confirm complete expected data and teardown".into());
    }
    guest
        .finish_process()
        .map_err(|e| format!("owned asset process close: {e:?}"))?;
    Ok(Receipt {
        assets: count,
        bytes: total,
        guest_save: expected,
    })
}
