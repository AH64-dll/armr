//! Exactly two original ABI-only ELFs supplied by the owner; no APK install.
use armr_android::{native::Delivery, Event};
use armr_cpu::owned::Registers;
use armr_memory::AddressSpace;
use armr_native_activity::{shared_activity::SharedActivity, Driver, Fault, Media};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
};
struct NoMedia;
impl Media for NoMedia {
    fn imports(&self) -> &'static [&'static str] {
        &[]
    }
    fn call(&mut self, _: &str, _: &mut Registers, _: &mut AddressSpace) -> Result<(), Fault> {
        Err(Fault::Service("no media"))
    }
}
fn exact(p: &Path, pin: &str) -> Result<Vec<u8>, String> {
    let meta = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > 1 << 20 {
        return Err("not an exact original private ELF".into());
    }
    let mut b = vec![];
    std::fs::File::open(p)
        .map_err(|e| e.to_string())?
        .take((1 << 20) + 1)
        .read_to_end(&mut b)
        .map_err(|e| e.to_string())?;
    if format!("{:x}", Sha256::digest(&b)) != pin {
        return Err("original ELF hash mismatch".into());
    }
    Ok(b)
}
fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let p = PathBuf::from(args.next().ok_or("original two-ELF directory")?);
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    let serial = exact(
        &p.join("serial.so"),
        "c76d6fe6d0900c870a9f692c8f455cc31af1450f61bb36b81af29754458674b1",
    )?;
    let worker = exact(
        &p.join("worker.so"),
        "9649a3119837fa389a3d65f6a66d479ad3ef1d626b275c8ab8e4d78bf297af6f",
    )?;
    let why = |e| format!("reference array guest {e:?}");
    let mut d = Driver::load(&serial, b"ANativeActivity_onCreate", NoMedia).map_err(why)?;
    let mut a = d.create(None).map_err(why)?;
    if d.event(&mut a, Event::SaveInstanceState).map_err(why)?
        != Delivery::Saved(vec![b'O', b'A', 5])
    {
        return Err("serial result".into());
    }
    d.event(&mut a, Event::Destroy).map_err(why)?;
    if d.jni_references() != 0 || d.allocations() != 0 {
        return Err("serial leak".into());
    }
    d.finish_process().map_err(why)?;
    let mut fail = Driver::load(&serial, b"ANativeActivity_onCreate", NoMedia).map_err(why)?;
    if fail.create(Some(&[0xfa])).is_ok() || fail.jni_references() != 0 {
        return Err("nested graph accepted".into());
    }
    let cat = BTreeMap::from([("libarmrfixture.so", worker.as_slice())]);
    let mut d = SharedActivity::load("libarmrfixture.so", &cat)?;
    let mut a = d.create(None)?;
    d.event(&mut a, Event::Start)?;
    d.event(&mut a, Event::Resume)?;
    if d.event(&mut a, Event::SaveInstanceState)? != Delivery::Saved(vec![b'O', b'A', 7]) {
        return Err("worker result".into());
    }
    d.event(&mut a, Event::Pause)?;
    d.event(&mut a, Event::Stop)?;
    d.event(&mut a, Event::Destroy)?;
    let s = d.finish()?;
    if (s.worker_attaches, s.guest_detaches, s.active, s.references) != (1, 1, 0, 0) {
        return Err(format!("worker ownership leak {s:?}"));
    }
    println!("ARMR_REFERENCE_ARRAYS PASS serial=OA5 worker=OA7 null_alias_typed_errors=4 cycle=refused owners=0 refs=0");
    Ok(())
}
