//! Fixed source-owned Java stream diagnostic. No APK admission or host FS.
use crate::{owned_assets::NoMedia, owned_stage, Driver, Fault};
use armr_android::{native::Delivery, Event};
use std::path::Path;
#[derive(Debug, Eq, PartialEq)]
pub struct Receipt {
    pub assets: usize,
    pub bytes: usize,
    pub saved: [u8; 3],
    pub refused: usize,
    pub references_after: usize,
}
fn host(f: &owned_stage::AssetFixture) -> Result<Driver<NoMedia>, Fault> {
    let mut h = Driver::load(&f.elf, f.entry.as_bytes(), NoMedia)?;
    for (n, b) in &f.grants {
        h.bind_asset(n.as_bytes(), b.clone())?
    }
    Ok(h)
}
pub fn run_staged(root: &Path) -> Result<Receipt, String> {
    let f = owned_stage::read_java_streams(root)
        .map_err(|e| format!("original Java streams stage: {e}"))?;
    let why = |e| format!("Java streams guest: {e:?}");
    let mut h = host(&f).map_err(why)?;
    let mut a = h.create(None).map_err(why)?;
    let Delivery::Saved(v) = h.event(&mut a, Event::SaveInstanceState).map_err(why)? else {
        return Err("no stream save".into());
    };
    if v != [14, 63, 0xa5] || h.jni_references() != 2 {
        return Err(format!(
            "stream response/cursor/ownership not verified: {v:?} refs={}",
            h.jni_references()
        ));
    }
    h.event(&mut a, Event::Destroy).map_err(why)?;
    if h.jni_references() != 0 || h.allocations() != 0 {
        return Err("stream session resources remain".into());
    }
    h.finish_process().map_err(why)?;
    let mut refused = 0;
    for (mode, want) in [
        (3, Fault::Ownership),
        (4, Fault::Service("wrong typed asset Java method call")),
        (5, Fault::Service("invalid typed asset Java arguments")),
    ] {
        let mut h = host(&f).map_err(why)?;
        let r = h.create(Some(&[mode]));
        if !matches!(r,Err(e) if e==want) || h.jni_references() != 0 {
            return Err(format!(
                "wrong receiver/typed call control {mode} not refused"
            ));
        }
        refused += 1;
    }
    let mut stale = host(&f).map_err(why)?;
    let mut prev = stale.create(Some(&[1])).map_err(why)?;
    stale.event(&mut prev, Event::Destroy).map_err(why)?;
    if stale.jni_references() != 1 {
        return Err("retained guest stream missing".into());
    }
    if !matches!(stale.create(Some(&[2])), Err(Fault::Ownership)) || stale.jni_references() != 0 {
        return Err("expired stream generation accepted or leaked".into());
    }
    refused += 1;
    Ok(Receipt {
        assets: f.grants.len(),
        bytes: f.grants.iter().map(|(_, b)| b.len()).sum(),
        saved: v.try_into().map_err(|_| "bad stream save")?,
        refused,
        references_after: h.jni_references(),
    })
}
