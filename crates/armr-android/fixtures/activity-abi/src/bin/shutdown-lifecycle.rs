use armr_android::Event;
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
    for cancel in [true, false] {
        let mut h = Driver::load(&b, b"ANativeActivity_onCreate", Empty).unwrap();
        let mut a = h.create(None).unwrap();
        assert_eq!(
            (
                h.jni_string_loans(),
                h.jni_array_loans(),
                h.jni_references()
            ),
            (1, 1, 2)
        );
        if cancel {
            h.shutdown(&mut a);
        } else {
            h.event(&mut a, Event::Destroy).unwrap();
            assert_eq!(
                (
                    h.jni_string_loans(),
                    h.jni_array_loans(),
                    h.jni_references()
                ),
                (1, 1, 1)
            );
            h.finish_process().unwrap();
        }
        assert_eq!(
            (
                h.jni_string_loans(),
                h.jni_array_loans(),
                h.jni_references()
            ),
            (0, 0, 0)
        );
        assert_eq!(h.finish_process(), Err(Fault::Stopped));
        assert_eq!(h.event(&mut a, Event::Resume), Err(Fault::Stopped));
    }
    println!("ARMR_JNI_TEARDOWN PASS string_loans=1->0 array_loans=1->0 global_refs=0 normal_and_cancel=ok late_calls=refused");
}
