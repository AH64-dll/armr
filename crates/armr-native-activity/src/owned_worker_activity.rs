//! Host diagnostic for an explicit, private, original ARM64 fixture only.
use crate::{owned_stage, shared_activity::SharedActivity};
use armr_android::{native::Delivery, Event};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};
pub(crate) const PIN: &str = "3bcdecce151885ac1b4295a0062fc7d1cc439233c7f9baa9b4a74010dff4c851";
#[derive(Debug, Default, Eq, PartialEq)]
pub struct Receipt {
    pub sessions: usize,
    pub worker_attaches: usize,
    pub explicit_detaches: usize,
    pub implicit_detaches: usize,
    pub owners_after: usize,
    pub references_after: usize,
    pub guest_calls_on_cancel: usize,
    pub guest_saves: [[u8; 3]; 2],
}
/// Path and ancestors are caller-owned and unchanged during this read.
pub fn run_original(path: &Path) -> Result<Receipt, String> {
    let bytes =
        owned_stage::read_file(path, 1 << 20).map_err(|e| format!("original fixture: {e}"))?;
    if format!("{:x}", Sha256::digest(&bytes)) != PIN {
        return Err("not the source-owned worker Activity ELF".into());
    }
    run_exact(&bytes)
}
/// Validates the private stage's COMPLETE/no INCOMPLETE state, exact original
/// manifest and worker ELF digest before constructing any CPU or starting
/// threads. No signature/unused asset/other application claim.
pub fn run_staged(path: &Path) -> Result<Receipt, String> {
    let bytes = owned_stage::read_worker(path)
        .map_err(|e| format!("original worker fixture stage: {e}"))?;
    run_exact(&bytes)
}
fn run_exact(elf: &[u8]) -> Result<Receipt, String> {
    let cat = BTreeMap::from([("libarmrfixture.so", elf)]);
    let mut saved = None;
    let mut receipt = Receipt::default();
    for run in 0..3 {
        let mut h = SharedActivity::load("libarmrfixture.so", &cat)?;
        receipt.sessions += 1;
        let mut a = h.create(if run == 2 {
            Some(&[0xfd][..])
        } else {
            saved.as_deref()
        })?;
        if h.event(&mut a, Event::Start)? != Delivery::Called {
            return Err("guest start not reached".into());
        }
        if run == 2 {
            let opened = h.observed()?;
            if (opened.active, opened.worker_attaches) != (2, 1) {
                return Err(format!("not a live cancellation: {opened:?}"));
            }
            h.event(&mut a, Event::Stop)?;
            let before = h.guest_calls();
            if h.event(&mut a, Event::Destroy).is_ok() || h.guest_calls() != before {
                return Err("destroy ran before a live worker quiesced".into());
            }
            let s = h.cancel(&mut a)?;
            if before != h.guest_calls()
                || h.finish().is_ok()
                || h.event(&mut a, Event::Resume).is_ok()
                || (s.active, s.references, s.implicit_detaches) != (0, 0, 1)
            {
                return Err("unclean Stop".into());
            }
            receipt.worker_attaches += s.worker_attaches;
            receipt.explicit_detaches += s.guest_detaches;
            receipt.implicit_detaches += s.implicit_detaches;
            receipt.owners_after += s.active;
            receipt.references_after += s.references;
            receipt.guest_calls_on_cancel =
                usize::try_from(h.guest_calls() - before).map_err(|_| "call count")?;
            continue;
        }
        if h.event(&mut a, Event::Resume)? != Delivery::Called {
            return Err("guest resume not reached".into());
        }
        let Delivery::Saved(target) = h.event(&mut a, Event::SaveInstanceState)? else {
            return Err("guest returned no saved state".into());
        };
        if target.as_slice() != [b'W', b'A', run + 1] {
            return Err("guest worker failed to produce expected save".into());
        }
        receipt.guest_saves[usize::from(run)] = target
            .as_slice()
            .try_into()
            .map_err(|_| "invalid save extent")?;
        saved = Some(target);
        h.event(&mut a, Event::Pause)?;
        h.event(&mut a, Event::Stop)?;
        if h.event(&mut a, Event::Destroy)? != Delivery::Called {
            return Err("guest destroy not reached".into());
        }
        let before = h.guest_calls();
        let s = h.finish()?;
        if h.guest_calls() != before + 1
            || (s.workers_admitted, s.guest_detaches, s.references, s.active) != (1, 1, 0, 0)
            || h.finish().is_ok()
        {
            return Err("normal close missing JNI_OnUnload or resources".into());
        }
        receipt.worker_attaches += s.worker_attaches;
        receipt.explicit_detaches += s.guest_detaches;
        receipt.implicit_detaches += s.implicit_detaches;
        receipt.owners_after += s.active;
        receipt.references_after += s.references;
    }
    Ok(receipt)
}
