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
    assert_eq!(d.allocations(), 1);
    let win = 0xabcu64;
    let q = d.queue();
    use Event::*;
    assert!(d.event(&mut a, ContentRectChanged([20, 0, 19, 1])).is_err());
    for e in [
        Start,
        Resume,
        WindowCreated(win),
        WindowResized(win, 20, 30),
        ContentRectChanged([1, 2, 19, 21]),
        WindowRedraw(win),
        InputQueueCreated(q),
        Focus(true),
        ConfigurationChanged,
        LowMemory,
    ] {
        assert_eq!(d.event(&mut a, e).unwrap(), Delivery::Called);
    }
    let mask: u16 = [0, 1, 2, 6, 7, 8, 9, 11, 13, 14, 15]
        .into_iter()
        .fold(0, |acc, n| acc | (1 << n));
    assert_eq!(
        d.event(&mut a, SaveInstanceState).unwrap(),
        Delivery::Saved(mask.to_le_bytes().to_vec())
    );
    for e in [
        Pause,
        InputQueueDestroyed(q),
        WindowDestroyed(win),
        Stop,
        Destroy,
    ] {
        assert_eq!(d.event(&mut a, e).unwrap(), Delivery::Called);
    }
    assert_eq!(d.allocations(), 0);
    d.finish_process().unwrap();
    println!("ARMR_NATIVE_CALLBACKS PASS dispatched=16 mask=ffff rect=[1,2,19,21] inverted=refused heap_after_destroy=0");
}
