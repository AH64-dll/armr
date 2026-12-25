use armr_bionic::{DispatchError, Services};
use armr_memory::{pages::AnonymousMappings, AddressSpace, Permissions};
use armr_platform::SystemClocks;

#[test]
fn mapped_anon_pages_check_flags_protection_discards_and_errno() {
    let s = Services::new(SystemClocks);
    let mut m = AddressSpace::new(65536, 32);
    m.map(0x1000, 64, Permissions::RW, &[]).unwrap();
    let tid = s.attach_serial(0x1000, &mut m).unwrap();
    let call = |n, a, m: &mut AddressSpace| s.invoke_serial(tid, n, a, m);
    let args = [0, 5000, 3, 0x22, u64::MAX, 0];
    assert_eq!(
        call("mmap", args, &mut m),
        Err(DispatchError::MappingsUnavailable)
    );
    s.install_mappings(AnonymousMappings::new(&m, 0x8000, 0x8000).unwrap())
        .unwrap();
    let addr = call("mmap", args, &mut m).unwrap();
    assert_eq!(addr, 0x8000);
    m.write(addr + 4094, b"cross").unwrap();
    assert_eq!(
        call("mprotect", [addr + 4096, 4096, 1, 0, 0, 0], &mut m),
        Ok(0)
    );
    assert!(m.write(addr + 4094, b"fail").is_err());
    let mut out = [0; 5];
    m.read(addr + 4094, &mut out).unwrap();
    assert_eq!(&out, b"cross");
    assert_eq!(
        call("mprotect", [addr, 4096, 7, 0, 0, 0], &mut m),
        Ok(u64::MAX)
    );
    let mut errno = [0; 4];
    m.read(0x1000, &mut errno).unwrap();
    assert_eq!(i32::from_le_bytes(errno), 13);
    assert_eq!(call("madvise", [addr, 8192, 4, 0, 0, 0], &mut m), Ok(0));
    m.read(addr + 4094, &mut out).unwrap();
    assert_eq!(out, [0; 5]);
    assert_eq!(call("munmap", [addr + 4096, 1, 0, 0, 0, 0], &mut m), Ok(0));
    assert!(m.read(addr + 4096, &mut [0; 1]).is_err());
    assert_eq!(
        call("mmap64", [0, 4096, 3, 0x32, u64::MAX, 0], &mut m),
        Ok(u64::MAX)
    ); // fixed flag refused
    assert_eq!(call("mmap64", [0, 4096, 3, 1, 0, 0], &mut m), Ok(u64::MAX)); // shared fd refused
    assert_eq!(call("munmap", [addr, 8192, 0, 0, 0, 0], &mut m), Ok(0));
    assert!(m.read(addr, &mut [0; 1]).is_err());
}
