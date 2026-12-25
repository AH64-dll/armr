use armr_bionic::{fd::Access, DispatchError, Errno, Services};
use armr_memory::{heap::GuestHeap, AddressSpace, Fault, Permissions};
use armr_platform::SystemClocks;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn directory(p: &Path) -> fs::File {
    let mut opt = fs::OpenOptions::new();
    opt.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opt.custom_flags(0x02000000 | 0x00200000);
    }
    opt.open(p).unwrap()
}
const BASE: u64 = 0x2000;
fn path(m: &mut AddressSpace, at: u64, p: &[u8]) {
    m.write(at, p).unwrap();
    m.write(at + p.len() as u64, &[0]).unwrap();
}
fn errno(m: &AddressSpace) -> i32 {
    let mut b = [0; 4];
    m.read(0x1000, &mut b).unwrap();
    i32::from_le_bytes(b)
}
fn entry(m: &AddressSpace, ptr: u64) -> (u8, Vec<u8>) {
    let mut b = [0; 280];
    m.read(ptr, &mut b).unwrap();
    assert_eq!(u16::from_le_bytes(b[16..18].try_into().unwrap()), 280);
    let end = b[19..275].iter().position(|&x| x == 0).unwrap();
    (b[18], b[19..19 + end].to_vec())
}
#[test]
fn actual_guest_directory_mutations_overlaid_mounts_and_checked_opaque_streams() {
    let p = Scratch(std::env::temp_dir().join(format!("armr-dir-abi-{}", std::process::id())));
    fs::create_dir(&p.0).unwrap();
    let data = p.0.join("data");
    let readonly = p.0.join("ro");
    let other = p.0.join("other");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&readonly).unwrap();
    fs::create_dir(&other).unwrap();
    fs::create_dir(data.join("nested")).unwrap();
    fs::write(data.join("nested/hidden"), b"parent hidden").unwrap();
    fs::write(readonly.join("only"), b"read only").unwrap();
    fs::write(data.join("pinned"), b"hidden original").unwrap();
    let external = p.0.join("grant");
    fs::write(&external, b"granted").unwrap();
    let s = Services::new(SystemClocks);
    {
        let mut g = s.grants.lock().unwrap();
        g.mount(b"/data", directory(&data), true).unwrap();
        g.mount(b"/data/nested", directory(&readonly), false)
            .unwrap();
        g.mount(b"/other", directory(&other), true).unwrap();
        g.bind(
            b"/data/pinned",
            fs::File::open(&external).unwrap(),
            Access::Read,
        )
        .unwrap();
    }
    let mut m = AddressSpace::new(65536, 64);
    m.map(0x1000, 64, Permissions::RW, &[]).unwrap();
    m.map(BASE, 1024, Permissions::RW, &[]).unwrap();
    s.install_heap(GuestHeap::new(0x8000, 16384).unwrap())
        .unwrap();
    let t = s.attach_serial(0x1000, &mut m).unwrap();
    let call = |name, a, m: &mut AddressSpace| s.invoke_serial(t, name, a, m).unwrap();
    let args = |a, b, c| [a, b, c, 0, 0, 0];
    path(&mut m, BASE, b"/data/cache");
    assert_eq!(call("mkdir", args(BASE, 0o755, 0), &mut m), 0);
    assert_eq!(call("mkdir", args(BASE, 0o755, 0), &mut m), u64::MAX);
    assert_eq!(errno(&m), 17);
    assert_eq!(call("stat", args(BASE, BASE + 256, 0), &mut m), 0);
    let mut stat = [0; 128];
    m.read(BASE + 256, &mut stat).unwrap();
    assert_eq!(
        u32::from_le_bytes(stat[16..20].try_into().unwrap()) & 0o170000,
        0o040000
    );
    assert_eq!(call("access", args(BASE, 1, 0), &mut m), 0);
    path(&mut m, BASE, b"/data/cache/old");
    let fd = call("open", args(BASE, 2 | 0x40 | 0x80, 0o600), &mut m);
    assert_ne!(fd, u64::MAX);
    m.write(BASE + 512, b"save-data").unwrap();
    assert_eq!(call("write", args(fd, BASE + 512, 9), &mut m), 9);
    assert_eq!(call("close", args(fd, 0, 0), &mut m), 0);
    path(&mut m, BASE + 128, b"/data/cache/new");
    let map = Mutex::new(m);
    assert_eq!(
        s.invoke(t, "rename", args(BASE, BASE + 128, 0), &map),
        Ok(0)
    );
    assert_eq!(fs::read(data.join("cache/new")).unwrap(), b"save-data");
    assert!(!data.join("cache/old").exists());
    let mut m = map.into_inner().unwrap();
    path(&mut m, BASE, b"/data/cache/new");
    path(&mut m, BASE + 128, b"/other/moved");
    assert_eq!(call("rename", args(BASE, BASE + 128, 0), &mut m), u64::MAX);
    assert_eq!(errno(&m), 18);
    path(&mut m, BASE, b"/data/nested");
    assert_eq!(call("rmdir", args(BASE, 0, 0), &mut m), u64::MAX);
    assert_eq!(errno(&m), 13);
    assert_eq!(call("access", args(BASE, 2, 0), &mut m), u64::MAX);
    assert_eq!(errno(&m), 30);
    path(&mut m, BASE, b"/data/nested/new");
    assert_eq!(call("mkdir", args(BASE, 0o755, 0), &mut m), u64::MAX);
    assert_eq!(errno(&m), 30);
    path(&mut m, BASE, b"/data/pinned");
    assert_eq!(call("unlink", args(BASE, 0, 0), &mut m), u64::MAX);
    assert_eq!(errno(&m), 13);
    #[cfg(windows)]
    {
        path(&mut m, BASE, b"/data/PINNED");
        assert_eq!(call("open", args(BASE, 2 | 0x200, 0), &mut m), u64::MAX);
        assert_eq!(errno(&m), 13);
    }
    assert_eq!(fs::read(&external).unwrap(), b"granted");
    assert_eq!(fs::read(data.join("pinned")).unwrap(), b"hidden original");
    path(&mut m, BASE, b"/data");
    let root = call("opendir", args(BASE, 0, 0), &mut m);
    assert_ne!(root, 0);
    let mut names = vec![];
    loop {
        let ptr = call("readdir", args(root, 0, 0), &mut m);
        if ptr == 0 {
            break;
        }
        names.push(entry(&m, ptr));
    }
    assert_eq!(
        names,
        vec![
            (4, b".".to_vec()),
            (4, b"..".to_vec()),
            (4, b"cache".to_vec()),
            (4, b"nested".to_vec()),
            (8, b"pinned".to_vec())
        ]
    );
    assert_eq!(call("closedir", args(root, 0, 0), &mut m), 0);
    path(&mut m, BASE, b"/data/nested");
    let nested = call("opendir", args(BASE, 0, 0), &mut m);
    assert_ne!(nested, 0);
    let _ = call("readdir", args(nested, 0, 0), &mut m);
    let _ = call("readdir", args(nested, 0, 0), &mut m);
    let ptr = call("readdir", args(nested, 0, 0), &mut m);
    assert_eq!(entry(&m, ptr), (8, b"only".to_vec()));
    assert_eq!(call("readdir", args(nested, 0, 0), &mut m), 0);
    assert_eq!(call("closedir", args(nested, 0, 0), &mut m), 0);
    path(&mut m, BASE, b"/data/cache");
    let map = Mutex::new(m);
    let stream = s.invoke(t, "opendir", args(BASE, 0, 0), &map).unwrap();
    assert_ne!(stream, 0);
    let ptr = s.invoke(t, "readdir", args(stream, 0, 0), &map).unwrap();
    assert_eq!(entry(&map.lock().unwrap(), ptr), (4, b".".to_vec()));
    assert_eq!(s.invoke(t, "readdir64", args(stream, 0, 0), &map), Ok(ptr));
    assert_eq!(entry(&map.lock().unwrap(), ptr), (4, b"..".to_vec()));
    assert_eq!(s.invoke(t, "readdir", args(stream, 0, 0), &map), Ok(ptr));
    assert_eq!(entry(&map.lock().unwrap(), ptr), (8, b"new".to_vec()));
    assert_eq!(
        s.invoke(t, "free", args(ptr, 0, 0), &map),
        Err(DispatchError::HeapFault(Fault::Denied))
    );
    assert_eq!(s.invoke(t, "close", args(9999, 0, 0), &map), Ok(u64::MAX));
    assert_eq!(s.invoke(t, "readdir", args(stream, 0, 0), &map), Ok(0));
    assert_eq!(errno(&map.lock().unwrap()), Errno::BADF.0);
    assert_eq!(s.invoke(t, "rewinddir", args(stream, 0, 0), &map), Ok(0));
    assert_eq!(s.invoke(t, "readdir", args(stream, 0, 0), &map), Ok(ptr));
    assert_eq!(entry(&map.lock().unwrap(), ptr), (4, b".".to_vec()));
    assert_eq!(s.invoke(t, "closedir", args(stream, 0, 0), &map), Ok(0));
    assert!(map.lock().unwrap().read(ptr, &mut [0; 1]).is_err());
    let next = s.invoke(t, "opendir", args(BASE, 0, 0), &map).unwrap();
    assert_ne!(next, stream);
    assert_eq!(s.invoke(t, "readdir", args(stream, 0, 0), &map), Ok(0));
    assert_eq!(errno(&map.lock().unwrap()), Errno::BADF.0);
    assert_eq!(
        s.invoke(t, "closedir", args(stream, 0, 0), &map),
        Ok(u64::MAX)
    );
    assert_ne!(s.invoke(t, "readdir", args(next, 0, 0), &map).unwrap(), 0);
    assert_eq!(s.invoke(t, "closedir", args(next, 0, 0), &map), Ok(0));
    let mut m = map.into_inner().unwrap();
    path(&mut m, BASE, b"/data/cache");
    assert_eq!(call("rmdir", args(BASE, 0, 0), &mut m), u64::MAX);
    path(&mut m, BASE, b"/data/cache/new");
    assert_eq!(call("unlink", args(BASE, 0, 0), &mut m), 0);
    path(&mut m, BASE, b"/data/cache");
    assert_eq!(call("remove", args(BASE, 0, 0), &mut m), 0);
    assert!(!data.join("cache").exists());
    assert_eq!(
        fs::read(data.join("nested/hidden")).unwrap(),
        b"parent hidden"
    );
    assert!(!readonly.join("new").exists());
    assert!(!other.join("moved").exists());
}
