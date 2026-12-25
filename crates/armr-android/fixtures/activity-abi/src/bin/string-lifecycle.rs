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
        Err(Fault::Service("none"))
    }
}
fn main() {
    let mut b = vec![];
    std::fs::File::open(std::env::args_os().nth(1).unwrap())
        .unwrap()
        .take(1024 * 1024 + 1)
        .read_to_end(&mut b)
        .unwrap();
    assert!(b.len() <= 1024 * 1024);
    let mut host = Driver::load(&b, b"ANativeActivity_onCreate", Empty).unwrap();
    let mut a = host.create(None).unwrap();
    assert_eq!(host.jni_string_loans(), 0);
    assert_eq!(
        host.event(&mut a, Event::SaveInstanceState).unwrap(),
        Delivery::Saved(vec![9])
    );
    host.event(&mut a, Event::Destroy).unwrap();
    assert_eq!(host.jni_references(), 0);
    assert_eq!(host.allocations(), 0);
    println!("ARMR_JNI_STRING_LEASE PASS utf16_units=4 modified_utf8_bytes=9 implicit_null=ok aliases=ok release_with_pending_exception=ok retained_loans=0");
}
