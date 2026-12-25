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
    let mut args = std::env::args_os().skip(1);
    let read = |p| {
        let mut b = vec![];
        std::fs::File::open(p)
            .unwrap()
            .take(1024 * 1024 + 1)
            .read_to_end(&mut b)
            .unwrap();
        assert!(b.len() <= 1024 * 1024);
        b
    };
    let b = read(args.next().unwrap());
    let helper = args.next().map(read);
    assert!(args.next().is_none());
    let add = usize::from(helper.is_some());
    for normal_close in [false, true] {
        let mut host = if let Some(lib) = &helper {
            assert!(matches!(
                Driver::load(&b, b"ANativeActivity_onCreate", Empty),
                Err(Fault::Dependency)
            ));
            let files = std::collections::BTreeMap::from([
                ("root.so", b.as_slice()),
                ("libarmrprocess.so", lib.as_slice()),
            ]);
            Driver::load_catalog("root.so", &files, b"ANativeActivity_onCreate", Empty).unwrap()
        } else {
            Driver::load(&b, b"ANativeActivity_onCreate", Empty).unwrap()
        };
        assert_eq!(host.allocations(), 1 + add);
        let mut a = host.create(None).unwrap();
        assert_eq!(host.finish_process(), Err(Fault::Ownership));
        assert_eq!(
            host.event(&mut a, Event::SaveInstanceState).unwrap(),
            Delivery::Saved(vec![4])
        );
        if normal_close {
            assert_eq!(
                host.event(&mut a, Event::Destroy).unwrap(),
                Delivery::Called
            );
            let r = host.finish_process().unwrap();
            assert_eq!(
                (r.initializers, r.jni_on_unload, r.finalizers),
                (2 + add, true, 2 + add)
            );
            assert_eq!(host.allocations(), 0);
        } else {
            host.shutdown(&mut a);
            assert_eq!(host.allocations(), 1 + add); // No guest destructor ran after explicit cancellation.
        }
        assert_eq!(host.finish_process(), Err(Fault::Stopped));
    }
    println!("ARMR_NATIVE_PROCESS PASS modules={} constructors={} argc_argv_envp=owned onload=before_activity onunload=after_destroy finalizers={} reversed=ok normal_allocations=0 cancel_calls_guest_cleanup=0 repeated_close=refused",1+add,2+add,2+add);
}
