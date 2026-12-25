use armr_bionic::{DispatchError, Services};
use armr_memory::{heap::GuestHeap, AddressSpace, Permissions};
use armr_platform::SystemClocks;
#[test]
fn environment_is_guest_heap_owned_and_never_inherits_host_values() {
    let s = Services::new(SystemClocks);
    let mut m = AddressSpace::new(65536, 64);
    m.map(0x1000, 256, Permissions::RW, &[]).unwrap();
    let t = s.attach_serial(0x1000, &mut m).unwrap();
    s.install_heap(GuestHeap::new(0x8000, 4096).unwrap())
        .unwrap();
    s.seed_environment(b"ARMR_FIXTURE", b"owned", &mut m)
        .unwrap();
    m.write(0x1040, b"ARMR_FIXTURE\0").unwrap();
    m.write(0x1060, b"new\0").unwrap();
    let call = |n, a, m: &mut AddressSpace| s.invoke_serial(t, n, a, m);
    let p = call("getenv", [0x1040, 0, 0, 0, 0, 0], &mut m).unwrap();
    let mut b = [0; 6];
    m.read(p, &mut b).unwrap();
    assert_eq!(&b, b"owned\0");
    assert!(matches!(
        call("free", [p, 0, 0, 0, 0, 0], &mut m),
        Err(DispatchError::HeapFault(_))
    ));
    assert_eq!(call("setenv", [0x1040, 0x1060, 0, 0, 0, 0], &mut m), Ok(0));
    assert_eq!(call("getenv", [0x1040, 0, 0, 0, 0, 0], &mut m), Ok(p));
    assert_eq!(call("setenv", [0x1040, 0x1060, 1, 0, 0, 0], &mut m), Ok(0));
    assert!(m.read(p, &mut [0; 1]).is_err());
    let new = call("getenv", [0x1040, 0, 0, 0, 0, 0], &mut m).unwrap();
    let mut b = [0; 4];
    m.read(new, &mut b).unwrap();
    assert_eq!(&b, b"new\0");
    m.write(0x1040, b"PATH\0").unwrap();
    assert_eq!(call("getenv", [0x1040, 0, 0, 0, 0, 0], &mut m), Ok(0));
    assert_eq!(call("clearenv", [0; 6], &mut m), Ok(0));
    assert!(m.read(new, &mut [0; 1]).is_err());
    assert_eq!(call("getpagesize", [0; 6], &mut m), Ok(4096));
    assert_eq!(call("getauxval", [6, 0, 0, 0, 0, 0], &mut m), Ok(4096));
    assert_eq!(call("getauxval", [999, 0, 0, 0, 0, 0], &mut m), Ok(0));
    let mut e = [0; 4];
    m.read(0x1000, &mut e).unwrap();
    assert_eq!(i32::from_le_bytes(e), 2);
}
