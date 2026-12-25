//! Exact-asset first-party Java/NDK handoff diagnostic, not an APK sandbox.
use crate::{owned_assets::NoMedia, owned_stage, Driver, Fault};
use armr_android::{native::Delivery, Event};
use std::path::Path;
#[derive(Debug, Eq, PartialEq)]
pub struct Receipt {
    pub assets: usize,
    pub bytes: usize,
    pub guest_save: [u8; 3],
    pub refused_provenance: usize,
    pub references_after: usize,
}
fn host(f: &owned_stage::AssetFixture) -> Result<Driver<NoMedia>, Fault> {
    let mut h = Driver::load(&f.elf, f.entry.as_bytes(), NoMedia)?;
    for (n, b) in &f.grants {
        h.bind_asset(n.as_bytes(), b.clone())?;
    }
    Ok(h)
}
pub fn run_staged(root: &Path) -> Result<Receipt, String> {
    let f = owned_stage::read_java_assets(root)
        .map_err(|e| format!("original Java asset stage: {e}"))?;
    let why = |e| format!("Java asset guest: {e:?}");
    let mut h = host(&f).map_err(why)?;
    let mut a = h.create(None).map_err(why)?;
    let Delivery::Saved(s) = h.event(&mut a, Event::SaveInstanceState).map_err(why)? else {
        return Err("no guest save".into());
    };
    if s != [0xff, 0xb1, 77] || h.jni_references() != 2 {
        return Err("Java-derived manager did not read original staged assets".into());
    }
    h.event(&mut a, Event::Destroy).map_err(why)?;
    if h.jni_references() != 0 || h.allocations() != 0 {
        return Err("resources remain after destroy".into());
    }
    h.finish_process().map_err(why)?;
    let mut rejected = 0;
    for mode in 1..=5 {
        let mut h = host(&f).map_err(why)?;
        let res = h.create(Some(&[mode]));
        if !matches!(res, Err(Fault::Ownership)) || h.jni_references() != 0 {
            return Err(format!(
                "wrong-class/env/stale/receiver/native provenance control {mode} not refused"
            ));
        }
        rejected += 1;
    }
    let mut stale = host(&f).map_err(why)?;
    let mut old = stale.create(Some(&[6])).map_err(why)?;
    stale.event(&mut old, Event::Destroy).map_err(why)?;
    if stale.jni_references() != 1 {
        return Err("missing deliberately retained guest global".into());
    }
    if !matches!(stale.create(Some(&[7])), Err(Fault::Ownership)) || stale.jni_references() != 0 {
        return Err("previous Activity manager accepted or leaked".into());
    }
    rejected += 1;
    Ok(Receipt {
        assets: f.grants.len(),
        bytes: f.grants.iter().map(|(_, b)| b.len()).sum(),
        guest_save: s.try_into().map_err(|_| "bad save extent")?,
        refused_provenance: rejected,
        references_after: h.jni_references(),
    })
}
