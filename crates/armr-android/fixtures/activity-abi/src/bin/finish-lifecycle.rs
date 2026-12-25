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
    let mut d = Driver::load(&b, b"ANativeActivity_onCreate", Empty).unwrap();
    let mut a = d.create(None).unwrap();
    use Event::*;
    assert_eq!(d.drain_finish_request(&mut a), Ok(false));
    assert_eq!(d.allocations(), 1);
    for e in [
        Start,
        WindowCreated(41),
        InputQueueCreated(d.queue()),
        Focus(true),
    ] {
        d.event(&mut a, e).unwrap();
    }
    assert_eq!(d.event(&mut a, Resume), Ok(Delivery::Called));
    assert_eq!(d.allocations(), 1);
    assert_eq!(d.event(&mut a, WindowRedraw(41)), Err(Fault::FinishPending));
    assert_eq!(d.drain_finish_request(&mut a), Ok(true));
    assert_eq!(a.phase(), armr_android::Phase::Destroyed);
    assert_eq!(d.allocations(), 0);
    assert_eq!(d.drain_finish_request(&mut a), Err(Fault::Ownership));
    assert!(matches!(d.create(None), Err(Fault::Ownership)));
    assert_eq!(d.finish_process(), Err(Fault::Stopped));
    println!("ARMR_GUEST_FINISH PASS async=1 duplicate=coalesced pause_queue_window_stop_destroy=ordered stale_previous_generation=refused");
}
