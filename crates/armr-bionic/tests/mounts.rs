use armr_bionic::{Errno, GuestMemory, GuestSlice, Return, Services};
use armr_platform::SystemClocks;
use std::{fs, path::PathBuf};
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("armr-contained-{}", std::process::id()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn directory(p: &std::path::Path) -> fs::File {
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.custom_flags(0x0200_0000 | 0x0020_0000);
    }
    o.open(p).unwrap()
}
fn ok(v: u64) -> Return {
    Return {
        x0: v,
        set_errno: None,
    }
}
const BASE: u64 = 0x4000;
#[test]
fn contained_mounts_are_relative_to_directory_handles_and_check_write_authority() {
    let tmp = Scratch::new();
    let data = tmp.0.join("data");
    let assets = tmp.0.join("assets");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&assets).unwrap();
    fs::create_dir(data.join("nested")).unwrap();
    fs::write(assets.join("sprite"), b"asset").unwrap();
    let outside = tmp.0.join("outside");
    fs::write(&outside, b"keep").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, data.join("filelink")).unwrap();
        std::os::unix::fs::symlink(&assets, data.join("dirlink")).unwrap();
        fs::hard_link(&outside, data.join("hardlink")).unwrap();
    }
    let s = Services::new(SystemClocks);
    s.grants
        .lock()
        .unwrap()
        .mount(b"/app", directory(&assets), false)
        .unwrap();
    s.grants
        .lock()
        .unwrap()
        .mount(b"/data", directory(&data), true)
        .unwrap();
    let t = s.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        base: BASE,
        data: &mut [0; 240],
        writable: true,
    };
    let call = |n, a, m: &mut GuestSlice| s.call(t, n, a, m).unwrap();
    let open = |p: &[u8], flags, m: &mut GuestSlice| {
        m.data[..80].fill(0);
        m.write(BASE, p).unwrap();
        call("open", [BASE, flags, 0o600, 0, 0, 0], m)
    };
    assert_eq!(open(b"/app/sprite", 0, &mut m), ok(3));
    assert_eq!(
        open(b"/app/sprite", 1 | 0x200, &mut m).set_errno,
        Some(Errno(30))
    );
    assert_eq!(
        open(b"/data/nested/newfile", 2 | 0x40 | 0x80, &mut m),
        ok(4)
    );
    assert_eq!(
        open(b"/data/nested/newfile", 2 | 0x40 | 0x80, &mut m).set_errno,
        Some(Errno(17))
    );
    m.write(BASE + 100, b"owned").unwrap();
    assert_eq!(call("write", [4, BASE + 100, 5, 0, 0, 0], &mut m), ok(5));
    assert_eq!(fs::read(data.join("nested/newfile")).unwrap(), b"owned");
    assert_eq!(open(b"/data/nested/newfile", 2 | 0x200, &mut m), ok(5));
    assert_eq!(fs::read(data.join("nested/newfile")).unwrap(), b"");
    for path in [
        b"/data/../outside".as_slice(),
        b"/data/nested/../../outside",
        b"/data/../../tmp",
        b"/data/other:stream",
        b"/data//nested/newfile",
    ] {
        assert!(open(path, 2 | 0x200, &mut m).set_errno.is_some());
    }
    #[cfg(unix)]
    for path in [
        b"/data/filelink".as_slice(),
        b"/data/dirlink/sprite",
        b"/data/hardlink",
    ] {
        assert!(open(path, 2 | 0x200, &mut m).set_errno.is_some());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = data.join("readonly");
        fs::write(&file, b"x").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
        let fd = open(b"/data/readonly", 0, &mut m).x0;
        assert_eq!(call("stat", [BASE, BASE + 100, 0, 0, 0, 0], &mut m), ok(0));
        let mode = u32::from_le_bytes(m.data[116..120].try_into().unwrap());
        assert_eq!(mode, 0o100444);
        assert_eq!(call("fstat", [fd, BASE + 100, 0, 0, 0, 0], &mut m), ok(0));
        assert_eq!(
            u32::from_le_bytes(m.data[116..120].try_into().unwrap()),
            mode
        );
    }
    assert_eq!(fs::read(&outside).unwrap(), b"keep");
    assert_eq!(fs::read(assets.join("sprite")).unwrap(), b"asset");
}

#[cfg(target_os = "linux")]
#[test]
fn real_host_range_locks_contend_split_convert_and_release() {
    // Different test directory name from the containment fixture.
    let path = std::env::temp_dir().join(format!("armr-lock-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let tmp = Scratch(path);
    fs::write(tmp.0.join("locked"), [0; 64]).unwrap();
    let s = Services::new(SystemClocks);
    s.grants
        .lock()
        .unwrap()
        .mount(b"/data", directory(&tmp.0), true)
        .unwrap();
    let tid = s.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        base: BASE,
        data: &mut [0; 128],
        writable: true,
    };
    m.write(BASE, b"/data/locked\0").unwrap();
    let call = |n, a, m: &mut GuestSlice| s.call(tid, n, a, m).unwrap();
    for fd in [3, 4] {
        assert_eq!(call("open", [BASE, 2, 0, 0, 0, 0], &mut m), ok(fd));
    }
    let flock = |m: &mut GuestSlice, kind: i16, start: i64, len: i64| {
        let mut b = [0; 32];
        b[..2].copy_from_slice(&kind.to_le_bytes());
        b[8..16].copy_from_slice(&start.to_le_bytes());
        b[16..24].copy_from_slice(&len.to_le_bytes());
        m.write(BASE + 64, &b).unwrap();
    };
    let control = |fd, cmd, m: &mut GuestSlice| call("fcntl64", [fd, cmd, BASE + 64, 0, 0, 0], m);
    flock(&mut m, 1, 0, 24);
    assert_eq!(control(3, 6, &mut m), ok(0));
    flock(&mut m, 1, 8, 8);
    assert_eq!(control(4, 6, &mut m).set_errno, Some(Errno::AGAIN));
    assert_eq!(control(4, 5, &mut m), ok(0));
    assert_eq!(i16::from_le_bytes(m.data[64..66].try_into().unwrap()), 1);
    assert_eq!(i32::from_le_bytes(m.data[88..92].try_into().unwrap()), -1);
    flock(&mut m, 2, 8, 8);
    assert_eq!(control(3, 6, &mut m), ok(0));
    flock(&mut m, 1, 8, 8);
    assert_eq!(control(4, 6, &mut m), ok(0));
    flock(&mut m, 1, 16, 8);
    assert_eq!(control(4, 6, &mut m).set_errno, Some(Errno::AGAIN));
    flock(&mut m, 0, 16, 8);
    assert_eq!(control(3, 6, &mut m), ok(0));
    assert_eq!(control(4, 6, &mut m), ok(0));
    assert_eq!(call("close", [3, 0, 0, 0, 0, 0], &mut m), ok(0));
    flock(&mut m, 1, 0, 8);
    assert_eq!(control(4, 6, &mut m), ok(0));
}
