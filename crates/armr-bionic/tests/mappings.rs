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

#[test]
fn granted_private_file_offsets_snapshot_and_refuse_shared_or_executable_mapping() {
    use armr_bionic::{fd::Access, Errno};
    use std::{fs, io::Write, sync::Mutex};
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let p = Scratch(std::env::temp_dir().join(format!("armr-mmap-{}", std::process::id())));
    let mut bytes = vec![0x44; 4096];
    bytes.extend(vec![0x58; 4096]);
    bytes.extend(b"tail");
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&p.0)
        .unwrap();
    f.write_all(&bytes).unwrap();
    let s = Services::new(SystemClocks);
    let fd = s
        .fds
        .lock()
        .unwrap()
        .grant_regular(fs::File::open(&p.0).unwrap(), Access::Read, false)
        .unwrap() as u64;
    let mut m = AddressSpace::new(65536, 32);
    m.map(0x1000, 64, Permissions::RW, &[]).unwrap();
    let t = s.attach_serial(0x1000, &mut m).unwrap();
    s.install_mappings(AnonymousMappings::new(&m, 0x8000, 0x8000).unwrap())
        .unwrap();
    let map = Mutex::new(m);
    let call = |name, args| s.invoke(t, name, args, &map).unwrap();
    let mmap = |len, prot, flags, fd, off| call("mmap64", [0, len, prot, flags, fd, off]);
    let error = |expected: Errno| {
        let mut out = [0; 4];
        map.lock().unwrap().read(0x1000, &mut out).unwrap();
        assert_eq!(i32::from_le_bytes(out), expected.0);
    };
    assert_eq!(call("lseek", [fd, 16, 0, 0, 0, 0]), 16);
    let addr = mmap(4100, 3, 2, fd, 4096);
    assert_eq!(addr, 0x8000);
    assert_eq!(call("lseek", [fd, 0, 1, 0, 0, 0]), 16);
    {
        let mut mem = map.lock().unwrap();
        let mut out = [0; 12];
        mem.read(addr + 4092, &mut out).unwrap();
        assert_eq!(&out, b"XXXXtail\0\0\0\0");
        mem.write(addr, b"ours").unwrap();
        mem.write(addr + 4096, b"edit").unwrap();
    }
    assert_eq!(fs::read(&p.0).unwrap(), bytes);
    assert_eq!(mmap(4096, 1, 1, fd, 0), u64::MAX);
    error(Errno::NOTSUP);
    assert_eq!(mmap(4096, 5, 2, fd, 0), u64::MAX);
    error(Errno::ACCES);
    assert_eq!(mmap(4096, 1, 2, fd, 1), u64::MAX);
    error(Errno::INVAL);
    assert_eq!(mmap(12288, 1, 2, fd, 4096), u64::MAX);
    error(Errno::INVAL);
    assert_eq!(mmap(4096, 1, 2, 3000, 0), u64::MAX);
    error(Errno::BADF);
    assert_eq!(mmap(128 * 1024 * 1024, 1, 2, fd, 0), u64::MAX);
    error(Errno(12));
    assert_eq!(call("mprotect", [addr, 8192, 5, 0, 0, 0]), u64::MAX);
    error(Errno::ACCES);
    // Original snapshot remains usable after close. Descriptor reuse cannot
    // redirect its content, discard source, or cause a writeback.
    assert_eq!(call("close", [fd, 0, 0, 0, 0, 0]), 0);
    let replacement = s
        .fds
        .lock()
        .unwrap()
        .grant_regular(f, Access::Write, false)
        .unwrap() as u64;
    assert_eq!(replacement, fd);
    assert_eq!(mmap(4096, 1, 2, fd, 0), u64::MAX);
    error(Errno::ACCES);
    assert_eq!(call("madvise", [addr, 8192, 4, 0, 0, 0]), 0);
    let mut out = [0; 4];
    map.lock().unwrap().read(addr + 4096, &mut out).unwrap();
    assert_eq!(&out, b"tail");
    assert_eq!(call("munmap", [addr, 8192, 0, 0, 0, 0]), 0);
    assert!(map.lock().unwrap().read(addr, &mut out).is_err());
    assert_eq!(fs::read(&p.0).unwrap(), bytes);
    let fd = s
        .fds
        .lock()
        .unwrap()
        .grant_regular(fs::File::open(&p.0).unwrap(), Access::Read, false)
        .unwrap() as u64;
    // Same private import works on the stopped serial CPU path.
    let addr = s
        .invoke_serial(t, "mmap", [0, 4096, 1, 2, fd, 0], &mut map.lock().unwrap())
        .unwrap();
    assert_eq!(addr, 0x8000);
    map.lock().unwrap().read(addr, &mut out).unwrap();
    assert_eq!(out, [0x44; 4]);
    s.request_stop();
    assert_eq!(mmap(4096, 1, 2, fd, 0), u64::MAX);
    error(Errno::INTR);
}
