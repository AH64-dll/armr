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
    std::fs::File::open(std::env::args_os().nth(1).unwrap())
        .unwrap()
        .take(1024 * 1024 + 1)
        .read_to_end(&mut b)
        .unwrap();
    assert!(b.len() <= 1024 * 1024);
    let mut host = Driver::load(&b, b"ANativeActivity_onCreate", Empty).unwrap();
    let mut a = host.create(None).unwrap();
    assert_eq!(
        host.call_registered_activity_i32(&mut a, "composite", &[21, -5]),
        Ok(79)
    );
    assert!(host
        .call_registered_activity_i32(&mut a, "composite", &[21])
        .is_err());
    assert!(host
        .call_registered_activity_i32(&mut a, "unknown", &[])
        .is_err());
    host.event(&mut a, Event::Start).unwrap();
    host.event(&mut a, Event::Resume).unwrap();
    assert_eq!(host.event(&mut a, Event::Pause), Ok(Delivery::Called));
    assert!(host
        .call_registered_activity_i32(&mut a, "composite", &[21, -5])
        .is_err());
    host.event(&mut a, Event::Stop).unwrap();
    host.event(&mut a, Event::Destroy).unwrap();
    assert_eq!(host.jni_references(), 0);
    println!("ARMR_JNI_REGISTERED_ACTIVITY PASS actual_guest_register=1 guest_invocation=79 receiver_identity=verified wrong_signature_and_unregistered=refused");
}
