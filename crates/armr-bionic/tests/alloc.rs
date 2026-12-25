use armr_bionic::{DispatchError, Services};
use armr_memory::{heap::GuestHeap, AddressSpace, Permissions};
use armr_platform::SystemClocks;
#[test]
fn actual_guest_heap_imports_preserve_data_and_errno_contract() {
    let s = Services::new(SystemClocks);
    let mut m = AddressSpace::new(65536, 64);
    m.map(0x1000, 256, Permissions::RW, &[]).unwrap();
    let t = s.attach_serial(0x1000, &mut m).unwrap();
    let run = |n, a, m: &mut AddressSpace| s.invoke_serial(t, n, a, m);
    assert_eq!(
        run("malloc", [16, 0, 0, 0, 0, 0], &mut m),
        Err(DispatchError::HeapUnavailable)
    );
    s.install_heap(GuestHeap::new(0x8000, 4096).unwrap())
        .unwrap();
    let p = run("calloc", [8, 8, 0, 0, 0, 0], &mut m).unwrap();
    assert_ne!(p, 0);
    let mut buf = [0xff; 64];
    m.read(p, &mut buf).unwrap();
    assert_eq!(buf, [0; 64]);
    m.write(p, b"fixture").unwrap();
    let q = run("realloc", [p, 128, 0, 0, 0, 0], &mut m).unwrap();
    assert_ne!(q, 0);
    let mut data = [0; 7];
    m.read(q, &mut data).unwrap();
    assert_eq!(&data, b"fixture");
    assert_eq!(run("malloc", [u64::MAX, 0, 0, 0, 0, 0], &mut m), Ok(0));
    let mut e = [0; 4];
    m.read(0x1000, &mut e).unwrap();
    assert_eq!(i32::from_le_bytes(e), 12);
    assert_eq!(
        run("posix_memalign", [0x1040, 3, 32, 0, 0, 0], &mut m),
        Ok(22)
    );
    m.read(0x1000, &mut e).unwrap();
    assert_eq!(i32::from_le_bytes(e), 12);
    assert_eq!(
        run("posix_memalign", [0x1040, 64, 32, 0, 0, 0], &mut m),
        Ok(0)
    );
    let mut ptr = [0; 8];
    m.read(0x1040, &mut ptr).unwrap();
    let ptr = u64::from_le_bytes(ptr);
    assert_ne!(ptr, 0);
    assert_eq!(ptr % 64, 0);
    assert_eq!(run("aligned_alloc", [64, 63, 0, 0, 0, 0], &mut m), Ok(0));
    assert_eq!(run("free", [ptr, 0, 0, 0, 0, 0], &mut m), Ok(0));
    assert!(m.read(ptr, &mut [0; 1]).is_err());
    assert!(matches!(
        run("free", [ptr, 0, 0, 0, 0, 0], &mut m),
        Err(DispatchError::HeapFault(_))
    ));
    assert_eq!(run("free", [0, 0, 0, 0, 0, 0], &mut m), Ok(0));
    assert_eq!(run("realloc", [q, 0, 0, 0, 0, 0], &mut m), Ok(0));
    assert!(m.read(q, &mut [0; 1]).is_err());
}

#[test]
fn host_take_uses_same_actual_guest_malloc_allocation_and_releases_only_exact_base() {
    use armr_bionic::DispatchError;
    use armr_memory::Fault;
    let s = Services::new(SystemClocks);
    let mut m = AddressSpace::new(65536, 32);
    m.map(0x1000, 64, Permissions::RW, &[]).unwrap();
    s.install_heap(GuestHeap::new(0x8000, 4096).unwrap())
        .unwrap();
    let t = s.attach_serial(0x1000, &mut m).unwrap();
    let addr = s
        .invoke_serial(t, "malloc", [64, 0, 0, 0, 0, 0], &mut m)
        .unwrap();
    m.write(addr, b"saved-state").unwrap();
    assert!(matches!(
        s.take_guest_allocation(addr + 1, 4, &mut m),
        Err(DispatchError::HeapFault(_))
    ));
    assert!(matches!(
        s.take_guest_allocation(addr, 65, &mut m),
        Err(DispatchError::HeapFault(_))
    ));
    assert_eq!(
        s.take_guest_allocation(addr, 11, &mut m),
        Ok(b"saved-state".to_vec())
    );
    assert_eq!(m.read(addr, &mut [0; 1]), Err(Fault::Unmapped));
    assert!(matches!(
        s.take_guest_allocation(addr, 1, &mut m),
        Err(DispatchError::HeapFault(_))
    ));
}
