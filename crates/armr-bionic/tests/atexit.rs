//! Mirrors the original zero-payload ELF smoke scenario at bionic-atexit-register/order/retry-suffix.
use armr_bionic::{atexit::Finalizer, GuestSlice, Return, Services};
use armr_platform::SystemClocks;
#[test]
fn abi_register_retry_reverse_order_and_process_exit_discard() {
    let s = Services::new(SystemClocks);
    let tid = s.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        data: &mut [],
        base: 0,
        writable: false,
    };
    let mut register = |f, arg, dso| {
        s.call(tid, "__cxa_atexit", [f, arg, dso, 0, 0, 0], &mut m)
            .unwrap()
    };
    let ok = Return {
        x0: 0,
        set_errno: None,
    };
    let fail = Return {
        x0: u64::MAX,
        set_errno: None,
    };
    assert_eq!(register(0x1110, 11, 1), ok);
    assert_eq!(register(0x2220, 22, 2), ok);
    assert_eq!(register(0, 0, 0), fail);
    let mut fs = s.finalizers.lock().unwrap();
    let first = Finalizer {
        function: 0x2220,
        argument: 22,
        dso: 2,
    };
    let second = Finalizer {
        function: 0x1110,
        argument: 11,
        dso: 1,
    };
    assert_eq!(fs.next_pending(), Some(first));
    assert_eq!(fs.next_pending(), Some(first));
    assert!(!fs.complete(second));
    assert!(fs.complete(first));
    assert_eq!(fs.next_pending(), Some(second));
    assert!(fs.complete(second));
    assert_eq!(fs.next_pending(), None);
    drop(fs);
    assert_eq!(register(0x3330, 33, 3), ok);
    assert_eq!(register(0x4440, 44, 4), ok);
    let mut fs = s.finalizers.lock().unwrap();
    let top = fs.next_pending().unwrap();
    assert_eq!(top.function, 0x4440);
    assert!(fs.complete(top));
    drop(fs);
    assert_eq!(register(0x5550, 55, 5), ok);
    let mut fs = s.finalizers.lock().unwrap();
    assert_eq!(fs.discard_for_process_exit(), 2);
    assert_eq!(fs.next_pending(), None);
    assert_eq!(fs.discard_for_process_exit(), 0);
}
