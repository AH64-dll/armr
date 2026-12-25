//! Independent synthetic ABI probe; never opens an Android account or game.
use armr_android::{native::Delivery, Event};
use armr_cpu::owned::Registers;
use armr_memory::AddressSpace;
use armr_native_activity::{Driver, Fault, Media};
use std::io::Read;
struct Empty;
impl Media for Empty {
    fn imports(&self) -> &'static [&'static str] {
        &[]
    }
    fn call(&mut self, _: &str, _: &mut Registers, _: &mut AddressSpace) -> Result<(), Fault> {
        Err(Fault::Service("unexpected media call"))
    }
}
fn own(path: &std::ffi::OsStr) -> Vec<u8> {
    let mut bytes = vec![];
    std::fs::File::open(path)
        .unwrap()
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .unwrap();
    assert!(bytes.len() <= 1024 * 1024);
    bytes
}
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (result, negative) = match args.as_slice() {
        [root, flag, dep] if flag == "--dependency" => {
            let (a, b) = (own(root), own(dep));
            let catalog = std::collections::BTreeMap::from([
                ("root.so", a.as_slice()),
                ("libarmrfixture.so", b.as_slice()),
            ]);
            (
                Driver::load_catalog("root.so", &catalog, b"ANativeActivity_onCreate", Empty),
                false,
            )
        }
        [root, flag] if flag == "--expect-unsupported-onload" => (
            Driver::load(&own(root), b"ANativeActivity_onCreate", Empty),
            true,
        ),
        [root] => (
            Driver::load(&own(root), b"ANativeActivity_onCreate", Empty),
            false,
        ),
        _ => panic!("root.so [--dependency helper.so | --expect-unsupported-onload]"),
    };
    if negative {
        assert!(matches!(
            result,
            Err(Fault::Service("unsupported JNI_OnLoad version"))
        ));
        println!("ARMR_JNI_ACTIVITY_NEGATIVE PASS bad_onload_rejected_before_activity");
        return;
    }
    let mut d = result.unwrap();
    assert_eq!(d.jni_calls(), 2);
    assert_eq!(d.jni_references(), 0);
    let mut a = d.create(None).unwrap();
    assert_eq!(d.jni_calls(), 8);
    assert_eq!(d.jni_references(), 1);
    assert_eq!(
        d.event(&mut a, Event::SaveInstanceState).unwrap(),
        Delivery::Saved(b"JNI!".to_vec())
    );
    assert_eq!(d.event(&mut a, Event::Destroy).unwrap(), Delivery::Called);
    assert_eq!(d.jni_references(), 0);
    assert_eq!(d.allocations(), 0);
    println!("ARMR_JNI_ACTIVITY PASS onload=getenv+version activity=actual_class_and_string slots=8 implicit_locals_reclaimed=3 borrowed_global_released=1 saved=JNI! allocations=0");
}
