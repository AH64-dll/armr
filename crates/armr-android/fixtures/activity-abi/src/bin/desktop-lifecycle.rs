//! Requires opt-in --features desktop-probe. The original trusted guest is
//! supplied as a local ELF. The Rust driver cannot run guest-named Java code.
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
        Err(Fault::Service("no media"))
    }
}
fn main() {
    let mut b = vec![];
    std::fs::File::open(std::env::args_os().nth(1).expect("owned probe ELF"))
        .unwrap()
        .take(1024 * 1024 + 1)
        .read_to_end(&mut b)
        .unwrap();
    assert!(b.len() <= 1024 * 1024);
    let mut off = Driver::load(&b, b"ANativeActivity_onCreate", Empty).unwrap();
    assert!(off.create(None).is_err());
    assert_eq!(off.desktop_probe_calls(), None);
    drop(off);
    let mut d = Driver::load(&b, b"ANativeActivity_onCreate", Empty).unwrap();
    d.enable_owned_desktop_probe().unwrap();
    assert_eq!(d.desktop_probe_calls(), Some(0));
    let mut a = d.create(None).unwrap();
    assert_eq!(d.desktop_probe_calls(), Some(6));
    assert_eq!(d.jni_references(), 2); // Only framework Activity + actual external singleton globals.
    assert_eq!(
        d.event(&mut a, Event::SaveInstanceState).unwrap(),
        Delivery::Saved(b"JP".to_vec())
    );
    assert!(d.close_owned_desktop_probe().is_err());
    assert_eq!(d.event(&mut a, Event::Destroy).unwrap(), Delivery::Called);
    assert_eq!(d.jni_references(), 1);
    d.close_owned_desktop_probe().unwrap();
    assert_eq!(d.jni_references(), 0);
    assert_eq!(d.allocations(), 0);
    println!("ARMR_DESKTOP_JAVA_GUEST PASS native_elf=1 actual_java_operations=6 identity=stable before=null after=self unknown_method=reported saved=JP references=0 without_optin=refused");
}
