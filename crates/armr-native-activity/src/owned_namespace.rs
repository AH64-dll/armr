//! Verification of an original, pinned four-library diagnostic, not a general app loader.
use super::{owned_assets::NoMedia, Driver, Fault};
use armr_android::{native::Delivery, Event};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Read, path::Path};

const PINS: [(&str, &str); 4] = [
    (
        "libarmrfixture.so",
        "798c40df11fee53f5bc9319d3818b3447f65fc9103748cee094fa05644f5ba39",
    ),
    (
        "libarmrload-provider.so",
        "c7ef4d4bdbc6e4cf6c160cbca3c55ff5e4cd7cda7480f3126d44b121d607bade",
    ),
    (
        "libarmrload-late.so",
        "7fbd0028943cb27585ece49a24534bfad822254ccde2de6bed0ae12812861656",
    ),
    (
        "libarmrload-newtls.so",
        "e5ee06d2a253edeffd0291f4f9f655b8fa125a205e62bf718b98de04aab6bb18",
    ),
];
const ROOT: &str = PINS[0].0;
const ENTRY: &[u8] = b"ANativeActivity_onCreate";
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
pub fn run_original(dir: &Path) -> Result<(), String> {
    let mut frozen = BTreeMap::new();
    for (name, hash) in PINS {
        let mut b = vec![];
        std::fs::File::open(dir.join(name))
            .map_err(err)?
            .take((1 << 20) + 1)
            .read_to_end(&mut b)
            .map_err(err)?;
        if b.len() > 1 << 20 || format!("{:x}", Sha256::digest(&b)) != hash {
            return Err(format!("source-owned fixture digest mismatch: {name}"));
        }
        frozen.insert(name, b);
    }
    let mut cat: BTreeMap<_, _> = frozen.iter().map(|(&n, v)| (n, v.as_slice())).collect();
    let provider = cat.remove(PINS[1].0).ok_or("missing provider")?;
    if !matches!(
        Driver::load_owned_namespace(ROOT, &cat, ENTRY, NoMedia),
        Err(Fault::Dependency)
    ) {
        return Err("missing startup dependency not refused".into());
    }
    cat.insert(PINS[1].0, provider);
    let mut saved: Option<Vec<u8>> = None;
    for run in 0..3 {
        let mut h = Driver::load_owned_namespace(ROOT, &cat, ENTRY, NoMedia).map_err(err)?;
        if h.namespace_observations() != Some((2, 0)) || h.allocations() != 2 {
            return Err("startup ctor evidence".into());
        }
        let mut a = h
            .create(if run == 1 { saved.as_deref() } else { None })
            .map_err(err)?;
        let s = vec![b'L', b'D', b'R', 47, 8, if run == 1 { 2 } else { 1 }];
        if h.namespace_observations() != Some((3, 3)) || h.allocations() != 3 {
            return Err("late constructor / PHDR evidence".into());
        }
        if h.event(&mut a, Event::SaveInstanceState).map_err(err)? != Delivery::Saved(s.clone()) {
            return Err("JIT save from late module".into());
        }
        saved = Some(s);
        if run == 2 {
            h.shutdown(&mut a);
            if h.finish_process() != Err(Fault::Stopped) || h.allocations() != 3 {
                return Err("cancellation called guest finalizer".into());
            }
        } else {
            if h.event(&mut a, Event::Destroy).map_err(err)? != Delivery::Called {
                return Err("destroy skipped".into());
            }
            let r = h.finish_process().map_err(err)?;
            if (r.initializers, r.jni_on_unload, r.finalizers) != (3, true, 3)
                || h.allocations() != 0
                || h.jni_references() != 0
            {
                return Err("teardown order/evidence".into());
            }
        }
    }
    // Remove the late file only. The guest records no save handler if its
    // own dlopen actually fails; never synthesize user-visible save data.
    cat.remove(PINS[2].0);
    let mut h = Driver::load_owned_namespace(ROOT, &cat, ENTRY, NoMedia).map_err(err)?;
    let mut a = h.create(None).map_err(err)?;
    let outcome = h.event(&mut a, Event::SaveInstanceState).map_err(err)?;
    if matches!(outcome,Delivery::Saved(ref b) if !b.is_empty())
        || h.namespace_observations() != Some((2, 0))
    {
        return Err("unadmitted module returned fabricated state".into());
    }
    h.shutdown(&mut a);
    Ok(())
}
