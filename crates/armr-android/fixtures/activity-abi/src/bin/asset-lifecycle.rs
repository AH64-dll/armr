//! Original owned-asset ABI probe; zero external apps or assets.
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
fn main() {
    let mut b = vec![];
    std::fs::File::open(std::env::args_os().nth(1).unwrap())
        .unwrap()
        .take(1024 * 1024 + 1)
        .read_to_end(&mut b)
        .unwrap();
    assert!(b.len() <= 1024 * 1024);
    for granted in [false, true] {
        let mut d = Driver::load(&b, b"ANativeActivity_onCreate", Empty).unwrap();
        if granted {
            assert!(d.bind_asset(b"../no", vec![7]).is_err());
            d.bind_asset(b"original/palette", vec![0, 255, 0xad, 42])
                .unwrap()
        }
        let mut a = d.create(None).unwrap();
        assert!(d.bind_asset(b"late", vec![1]).is_err());
        let expected = if granted {
            Delivery::Saved(vec![0xad])
        } else {
            Delivery::NotRegistered
        };
        assert_eq!(d.event(&mut a, Event::SaveInstanceState).unwrap(), expected);
        d.event(&mut a, Event::Destroy).unwrap();
        assert_eq!(d.jni_references(), 0);
        assert_eq!(d.allocations(), 0);
    }
    println!("ARMR_NATIVE_ACTIVITY_ASSET PASS explicit_immutable_grant=4 guest_open_read_seek_buffer_close=ok missing=unavailable traversal_and_late_grants=denied");
}
