use armr_bionic::{
    imports::{Error, ImportBuilder},
    Services,
};
use armr_memory::{AddressSpace, Permissions};
use armr_platform::SystemClocks;
#[test]
fn import_cells_are_exact_rx_and_not_ambient_svc_numbers() {
    let mut b = ImportBuilder::new(0x8000).unwrap();
    assert_eq!(b.register("clock_gettime"), Ok(0x8000));
    assert_eq!(b.register("gettid"), Ok(0x8008));
    assert_eq!(b.register("gettid"), Err(Error::Duplicate));
    assert_eq!(b.register("unknown"), Err(Error::UnknownName));
    let i = b.seal().unwrap();
    let mut mem = AddressSpace::new(256, 4);
    i.map(&mut mem).unwrap();
    mem.map(0x1800, 64, Permissions::RW, &[]).unwrap();
    assert_eq!(i.resolve(b"gettid"), Some(0x8008));
    assert!(mem.write(0x8000, &[0; 4]).is_err());
    assert_eq!(mem.instruction(0x8000).unwrap(), 0xd4000021);
    assert_eq!(i.name(2, 0x800c, &mem), Ok("gettid"));
    assert_eq!(i.name(2, 0x9004, &mem), Err(Error::WrongSite));
    assert_eq!(i.name(2, 0x8004, &mem), Err(Error::WrongSite));
    let s = Services::new(SystemClocks);
    let t = s.attach_serial(0x1800, &mut mem).unwrap();
    assert_eq!(
        i.dispatch(2, 0x800c, [0; 6], t, &s, &mut mem),
        Ok(u64::from(t))
    );
}

#[test]
fn import_installation_rejects_cross_session_and_reused_allocations() {
    let mut b = ImportBuilder::new(0x8000).unwrap();
    b.register("gettid").unwrap();
    let imports = b.seal().unwrap();
    let cell = [0x21, 0x00, 0x00, 0xd4, 0xc0, 0x03, 0x5f, 0xd6];
    let mut other = AddressSpace::new(256, 4);
    other.map(0x8000, 8, Permissions::RX, &cell).unwrap();
    assert_eq!(imports.name(1, 0x8004, &other), Err(Error::WrongSite));
    // Failure to map leaves no installation receipt.
    assert!(matches!(imports.map(&mut other), Err(Error::Memory(_))));
    let mut main = AddressSpace::new(256, 4);
    imports.map(&mut main).unwrap();
    assert_eq!(imports.name(1, 0x8004, &main), Ok("gettid"));
    assert_eq!(imports.name(1, 0x8004, &other), Err(Error::WrongSite));
    assert_eq!(imports.map(&mut other), Err(Error::AlreadyMapped));
    main.protect(0x8000, Permissions::X).unwrap();
    assert_eq!(imports.name(1, 0x8004, &main), Err(Error::WrongSite));
    main.protect(0x8000, Permissions::RX).unwrap();
    assert_eq!(imports.name(1, 0x8004, &main), Ok("gettid"));
    main.unmap(0x8000).unwrap();
    main.map(0x8000, 8, Permissions::RX, &cell).unwrap();
    assert_eq!(imports.name(1, 0x8004, &main), Err(Error::WrongSite));
    assert_eq!(imports.map(&mut main), Err(Error::AlreadyMapped));
}
