//! Fixed source-owned five-entry fixture: one native package contains the
//! actual NativeActivity + TLS dependency and the assets it consumes.
use crate::{owned_assets::NoMedia, owned_stage, Driver, Fault, ProcessReceipt};
use armr_android::{native::Delivery, Event};
use std::{collections::BTreeMap, path::Path};
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Receipt {
    pub libraries: usize,
    pub files_read_by_guest: usize,
    pub asset_bytes: usize,
    pub saved: [u8; 4],
    pub normal_exit: ProcessReceipt,
    pub cancellation_verified: bool,
}
const SAVE: [u8; 4] = [4, 0xff, 0xb1, 77];
fn run(f: &owned_stage::GraphFixture, cancel: bool) -> Result<Option<ProcessReceipt>, Fault> {
    let files = BTreeMap::from([
        ("libarmrfixture.so", f.root.as_slice()),
        ("libarmrprocess.so", f.helper.as_slice()),
    ]);
    let mut h = Driver::load_catalog("libarmrfixture.so", &files, f.entry.as_bytes(), NoMedia)?;
    if h.allocations() != 2 {
        return Err(Fault::Service("guest constructor state"));
    }
    for (name, bytes) in &f.grants {
        h.bind_asset(name.as_bytes(), bytes.clone())?;
    }
    let mut a = h.create(None)?;
    if h.event(&mut a, Event::SaveInstanceState)? != Delivery::Saved(SAVE.to_vec()) {
        return Err(Fault::Service("guest asset/TLS/save mismatch"));
    }
    if cancel {
        h.shutdown(&mut a);
        if h.finish_process() != Err(Fault::Stopped) || h.allocations() != 2 {
            return Err(Fault::Service("guest was invoked after cancellation"));
        }
        return Ok(None);
    }
    if h.event(&mut a, Event::Destroy)? != Delivery::Called {
        return Err(Fault::Service("no guest destroy"));
    }
    let r = h.finish_process()?;
    if (r.initializers, r.jni_on_unload, r.finalizers) != (3, true, 3)
        || h.allocations() != 0
        || h.jni_references() != 0
        || h.finish_process() != Err(Fault::Stopped)
    {
        return Err(Fault::Service("process teardown"));
    }
    Ok(Some(r))
}
pub fn run_staged(root: &Path) -> Result<Receipt, String> {
    let f = owned_stage::read_graph(root).map_err(|e| format!("owned graph stage: {e}"))?;
    run(&f, true).map_err(|e| format!("owned cancellation: {e:?}"))?;
    let normal_exit = run(&f, false)
        .map_err(|e| format!("owned graph: {e:?}"))?
        .ok_or("no normal exit")?;
    Ok(Receipt {
        libraries: 2,
        files_read_by_guest: f.grants.len(),
        asset_bytes: f.grants.iter().map(|(_, b)| b.len()).sum(),
        saved: SAVE,
        normal_exit,
        cancellation_verified: true,
    })
}
