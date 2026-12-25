use armr_bionic::{
    fd::Access,
    tls::{Destructor, Threads},
    DispatchError, Errno, GuestMemory, GuestSlice, Return, Services,
};
use armr_platform::{Clock, ClockSource, Stamp};
use std::{
    fs::{self, OpenOptions},
    io,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixed;
impl ClockSource for Fixed {
    fn now(&self, _: Clock) -> io::Result<Stamp> {
        Stamp::new(0x123456789, 123456789)
    }
    fn resolution(&self, _: Clock) -> io::Result<Stamp> {
        Stamp::new(0, 10)
    }
}
fn args(a: u64, b: u64, c: u64, d: u64) -> [u64; 6] {
    [a, b, c, d, 0, 0]
}
fn ok(x: u64) -> Return {
    Return {
        x0: x,
        set_errno: None,
    }
}
fn err(e: Errno) -> Return {
    Return {
        x0: u64::MAX,
        set_errno: Some(e),
    }
}
fn num(m: &GuestSlice, at: u64) -> i64 {
    let mut b = [0; 8];
    m.read(at, &mut b).unwrap();
    i64::from_le_bytes(b)
}
const BASE: u64 = 0x20_0000_0000;
static SERIAL: AtomicUsize = AtomicUsize::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> (Self, std::fs::File) {
        let p = std::env::temp_dir().join(format!(
            "armr-bionic-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        let f = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&p)
            .unwrap();
        (Self(p), f)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn lp64_clock_imports_and_faults() {
    let s = Services::new(Fixed);
    let tid = s.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        base: BASE,
        data: &mut [0xaa; 40],
        writable: true,
    };
    assert_eq!(
        s.call(tid, "clock_gettime", args(0, BASE, 0, 0), &mut m),
        Ok(ok(0))
    );
    assert_eq!((num(&m, BASE), num(&m, BASE + 8)), (0x123456789, 123456789));
    assert_eq!(
        s.call(tid, "gettimeofday", args(BASE, BASE + 16, 0, 0), &mut m),
        Ok(ok(0))
    );
    assert_eq!(
        (num(&m, BASE), num(&m, BASE + 8), num(&m, BASE + 16)),
        (0x123456789, 123456, 0)
    );
    assert_eq!(
        s.call(tid, "clock_getres", args(1, 0, 0, 0), &mut m),
        Ok(ok(0))
    );
    assert_eq!(
        s.call(tid, "clock_gettime", args(22, BASE, 0, 0), &mut m),
        Ok(err(Errno::INVAL))
    );
    assert_eq!(
        s.call(tid, "clock_gettime", args(1, 0, 0, 0), &mut m),
        Ok(err(Errno::FAULT))
    );
    assert_eq!(
        s.call(tid, "time", args(0, 0, 0, 0), &mut m),
        Ok(ok(0x123456789))
    );
    assert_eq!(
        s.call(tid, "clock", args(0, 0, 0, 0), &mut m),
        Ok(ok(0x123456789 * 1_000_000 + 123456))
    );
    assert_eq!(
        s.call(tid, "unknown_api", args(0, 0, 0, 0), &mut m),
        Err(DispatchError::UnknownImport)
    );
    assert_eq!(
        s.call(8, "gettid", args(0, 0, 0, 0), &mut m),
        Err(DispatchError::UnattachedThread)
    );
}

#[test]
fn guest_memory_never_accepts_wrapping_ranges_or_partial_writes() {
    let mut bytes = [9; 4];
    let mut m = GuestSlice {
        base: u64::MAX - 1,
        data: &mut bytes,
        writable: true,
    };
    assert_eq!(m.write(u64::MAX, &[1, 2]), Err(Errno::FAULT));
    assert_eq!(m.data, &[9, 9, 9, 9]);
    m.writable = false;
    assert_eq!(m.write(u64::MAX, &[1]), Err(Errno::FAULT));
    assert!(m.read(0, &mut []).is_ok());
}

#[test]
fn nanosleep_validates_before_wait_and_reports_stop() {
    let s = Services::new(Fixed);
    let tid = s.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        base: BASE,
        data: &mut [0; 32],
        writable: true,
    };
    let a = args(BASE, BASE + 16, 0, 0);
    m.write(BASE + 8, &1_000_000_000i64.to_le_bytes()).unwrap();
    assert_eq!(s.call(tid, "nanosleep", a, &mut m), Ok(err(Errno::INVAL)));
    m.write(BASE + 8, &0i64.to_le_bytes()).unwrap();
    assert_eq!(
        s.call(tid, "nanosleep", args(BASE, BASE + 30, 0, 0), &mut m),
        Ok(err(Errno::FAULT))
    );
    m.write(BASE, &i64::MAX.to_le_bytes()).unwrap();
    assert_eq!(
        s.call(tid, "nanosleep", a, &mut m),
        Ok(err(Errno::OVERFLOW))
    );
    m.write(BASE, &0i64.to_le_bytes()).unwrap();
    assert_eq!(s.call(tid, "nanosleep", a, &mut m), Ok(ok(0)));
    m.write(BASE, &2i64.to_le_bytes()).unwrap();
    s.stop.stop();
    assert_eq!(s.call(tid, "nanosleep", a, &mut m), Ok(err(Errno::INTR)));
    assert!(num(&m, BASE + 16) >= 0 && num(&m, BASE + 16) <= 2);
}

#[test]
fn pthread_errno_contracts_and_key_reuse() {
    let s = Services::new(Fixed);
    let tid = s.threads.lock().unwrap().attach().unwrap();
    let other = s.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        base: BASE,
        data: &mut [0xff; 8],
        writable: true,
    };
    assert_eq!(
        s.call(tid, "pthread_key_create", args(0, 77, 0, 0), &mut m),
        Ok(ok(14))
    );
    assert_eq!(
        s.call(tid, "pthread_key_create", args(BASE, 77, 0, 0), &mut m),
        Ok(ok(0))
    );
    assert_eq!(m.data, &[0, 0, 0, 0, 255, 255, 255, 255]);
    assert_eq!(
        s.call(
            tid,
            "pthread_setspecific",
            args(0, u64::MAX - 1, 0, 0),
            &mut m
        ),
        Ok(ok(0))
    );
    assert_eq!(
        s.call(other, "pthread_getspecific", args(0, 0, 0, 0), &mut m),
        Ok(ok(0))
    );
    assert_eq!(
        s.call(tid, "pthread_getspecific", args(0, 0, 0, 0), &mut m),
        Ok(ok(u64::MAX - 1))
    );
    assert_eq!(
        s.call(tid, "pthread_key_delete", args(0, 0, 0, 0), &mut m),
        Ok(ok(0))
    );
    assert_eq!(
        s.call(tid, "pthread_setspecific", args(0, 2, 0, 0), &mut m),
        Ok(ok(22))
    );
    assert_eq!(
        s.call(other, "pthread_key_create", args(BASE, 77, 0, 0), &mut m),
        Ok(ok(0))
    );
    assert_eq!(
        s.call(tid, "pthread_getspecific", args(0, 0, 0, 0), &mut m),
        Ok(ok(0))
    );
}
#[test]
fn tls_destructor_retry_reassignment_and_process_exit() {
    let mut t = Threads::new(1);
    let id = t.attach().unwrap();
    let other = t.attach().unwrap();
    let k = t.create(9).unwrap();
    assert_eq!(t.create(9), Err(Errno::AGAIN));
    t.set(id, k, 77).unwrap();
    t.set(other, k, 44).unwrap();
    assert_eq!(t.detach(id, false), Err(Errno::BUSY));
    let c = Destructor {
        function: 9,
        value: 77,
    };
    assert_eq!(t.drain(id).unwrap(), vec![c]);
    assert_eq!(t.get(id, k), 0);
    t.set(id, k, 66).unwrap();
    assert_eq!(t.drain(id).unwrap(), vec![c]);
    assert_eq!(
        t.complete(
            id,
            Destructor {
                function: 9,
                value: 88
            }
        ),
        Err(Errno::INVAL)
    );
    t.complete(id, c).unwrap();
    assert_eq!(
        t.drain(id).unwrap(),
        vec![Destructor {
            function: 9,
            value: 66
        }]
    );
    t.detach(id, true).unwrap();
    assert_eq!(t.get(other, k), 44);
}
#[test]
fn preopened_storage_has_independent_open_shared_dup_and_positioned_io() {
    let (_tmp, file) = Scratch::new();
    let s = Services::new(Fixed);
    s.grants
        .lock()
        .unwrap()
        .bind(b"/data/save", file, Access::ReadWrite)
        .unwrap();
    let tid = s.threads.lock().unwrap().attach().unwrap();
    let mut data = vec![0; 100_256];
    let mut m = GuestSlice {
        base: BASE,
        data: &mut data,
        writable: true,
    };
    m.write(BASE, b"/data/save\0").unwrap();
    m.data[32..100032].fill(b'a');
    m.data[100031] = b'x';
    let call = |name: &str, a: [u64; 6], m: &mut GuestSlice| s.call(tid, name, a, m).unwrap();
    let first = call("open", args(BASE, 2, 0, 0), &mut m);
    assert_eq!(first, ok(3));
    assert_eq!(
        call("write", args(3, BASE + 32, 100000, 0), &mut m),
        ok(100000)
    );
    let fd = call("dup", args(3, 0, 0, 0), &mut m);
    assert_eq!(fd, ok(4));
    assert_eq!(
        call("lseek", args(4, (-1i64) as u64, 2, 0), &mut m),
        ok(99999)
    );
    assert_eq!(call("read", args(3, BASE + 128, 1, 0), &mut m), ok(1));
    assert_eq!(m.data[128], b'x');
    assert_eq!(call("pread64", args(4, BASE + 129, 1, 0), &mut m), ok(1));
    assert_eq!(m.data[129], b'a');
    assert_eq!(call("read", args(3, BASE + 128, 1, 0), &mut m), ok(0));
    assert_eq!(call("open", args(BASE, 0x80000, 0, 0), &mut m), ok(5));
    assert!(s.fds.lock().unwrap().close_on_exec(5).unwrap());
    assert_eq!(
        call("read", args(5, u64::MAX, 2, 0), &mut m),
        err(Errno::FAULT)
    );
    assert_eq!(call("read", args(5, BASE + 100, 2, 0), &mut m), ok(2));
    assert_eq!(&m.data[100..102], b"aa");
    assert_eq!(
        call("write", args(5, BASE + 100, 1, 0), &mut m),
        err(Errno::BADF)
    );
    assert_eq!(call("dup3", args(4, 4, 0, 0), &mut m), err(Errno::INVAL));
    assert_eq!(call("dup2", args(4, 4, 0, 0), &mut m), ok(4));
    assert_eq!(call("close", args(3, 0, 0, 0), &mut m), ok(0));
    assert_eq!(call("close", args(3, 0, 0, 0), &mut m), err(Errno::BADF));
    assert_eq!(call("lseek", args(4, 0, 1, 0), &mut m), ok(100000));
}
#[test]
fn filenames_are_exact_grants_not_host_paths() {
    let (_tmp, file) = Scratch::new();
    let s = Services::new(Fixed);
    s.grants
        .lock()
        .unwrap()
        .bind(b"/ok", file, Access::Read)
        .unwrap();
    let tid = s.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        base: BASE,
        data: &mut [0; 128],
        writable: true,
    };
    for (path, want) in [
        (b"/missing".as_slice(), Errno::NOENT),
        (b"/x/../ok", Errno::ACCES),
        (b"C:\\ok", Errno::ACCES),
        (b"relative", Errno::ACCES),
        (b"//ok", Errno::ACCES),
    ] {
        m.data.fill(0);
        m.write(BASE, path).unwrap();
        assert_eq!(
            s.call(tid, "open", args(BASE, 0, 0, 0), &mut m),
            Ok(err(want))
        );
    }
    m.data.fill(0);
    m.write(BASE, b"/ok").unwrap();
    assert_eq!(
        s.call(tid, "open", args(BASE, 1, 0, 0), &mut m),
        Ok(err(Errno::ACCES))
    );
    assert_eq!(
        s.call(tid, "open", args(BASE, 0x200, 0, 0), &mut m),
        Ok(err(Errno::NOTSUP))
    );
    assert_eq!(s.call(tid, "open", args(BASE, 0, 0, 0), &mut m), Ok(ok(3)));
}

#[test]
fn actual_guest_map_blocks_clock_writes_to_read_only_or_unmapped_regions() {
    use armr_memory::{AddressSpace, Permissions};
    let s = Services::new(Fixed);
    let tid = s.threads.lock().unwrap().attach().unwrap();
    let mut m = AddressSpace::new(64, 2);
    m.map(BASE, 32, Permissions::R, &[0xaa; 32]).unwrap();
    assert_eq!(
        s.call(tid, "clock_gettime", args(0, BASE, 0, 0), &mut m),
        Ok(err(Errno::FAULT))
    );
    let mut b = [0; 16];
    m.read(BASE, &mut b).unwrap();
    assert_eq!(b, [0xaa; 16]);
    m.protect(BASE, Permissions::RW).unwrap();
    assert_eq!(
        s.call(tid, "clock_gettime", args(0, BASE + 31, 0, 0), &mut m),
        Ok(err(Errno::FAULT))
    );
    assert_eq!(
        s.call(tid, "clock_gettime", args(0, BASE, 0, 0), &mut m),
        Ok(ok(0))
    );
    m.read(BASE, &mut b).unwrap();
    assert_eq!(&b[..8], &0x123456789i64.to_le_bytes());
    m.unmap(BASE).unwrap();
    assert_eq!(
        s.call(tid, "time", args(BASE, 0, 0, 0), &mut m),
        Ok(err(Errno::FAULT))
    );
}
#[test]
fn real_guest_thread_blocks_keep_errno_separate_and_guard_session_scoped() {
    use armr_memory::{AddressSpace, Permissions};
    use std::sync::Mutex;
    let s = Services::new(Fixed);
    let mut space = AddressSpace::new(128, 1);
    space.map(BASE, 128, Permissions::RW, &[0xbb; 128]).unwrap();
    let m = Mutex::new(space);
    let a = s.attach_thread_at(BASE, &m).unwrap();
    assert_eq!(s.attach_thread_at(BASE + 8, &m), Err(Errno::BUSY));
    let b = s.attach_thread_at(BASE + 64, &m).unwrap();
    assert_eq!(s.invoke(a, "__errno", args(0, 0, 0, 0), &m), Ok(BASE));
    assert_eq!(
        s.invoke(b, "pthread_self", args(0, 0, 0, 0), &m),
        Ok(BASE + 64)
    );
    assert_eq!(s.invoke(a, "close", args(99, 0, 0, 0), &m), Ok(u64::MAX));
    assert_eq!(
        s.invoke(a, "pthread_key_delete", args(99, 0, 0, 0), &m),
        Ok(22)
    );
    let mut bytes = [0; 128];
    m.lock().unwrap().read(BASE, &mut bytes).unwrap();
    assert_eq!(&bytes[..4], &9i32.to_le_bytes());
    assert_eq!(&bytes[64..68], &[0; 4]);
    assert_eq!(&bytes[40..48], &bytes[104..112]);
    assert_ne!(&bytes[40..48], &[0; 8]);
    assert_eq!(bytes[40], 0);
    assert_eq!(bytes[39], 0xbb);
    assert_eq!(bytes[48], 0xbb);
}
#[test]
fn errno_slot_identity_survives_unrelated_maps_but_not_reuse() {
    use armr_memory::{AddressSpace, Permissions};
    use std::sync::Mutex;
    let s = Services::new(Fixed);
    let m = Mutex::new(AddressSpace::new(128, 2));
    m.lock()
        .unwrap()
        .map(BASE, 64, Permissions::RW, &[])
        .unwrap();
    let tid = s.attach_thread_at(BASE, &m).unwrap();
    m.lock()
        .unwrap()
        .map(BASE + 128, 64, Permissions::RW, &[])
        .unwrap();
    assert_eq!(s.invoke(tid, "close", args(100, 0, 0, 0), &m), Ok(u64::MAX));
    {
        let mut m = m.lock().unwrap();
        m.unmap(BASE).unwrap();
        m.map(BASE, 64, Permissions::RW, &[0xaa; 64]).unwrap();
    }
    assert_eq!(
        s.invoke(tid, "close", args(100, 0, 0, 0), &m),
        Err(DispatchError::InvalidThreadStorage)
    );
    let mut preserved = [0; 4];
    m.lock().unwrap().read(BASE, &mut preserved).unwrap();
    assert_eq!(preserved, [0xaa; 4]);
}
#[test]
fn active_guest_call_blocks_detach_and_revalidates_before_return() {
    use armr_memory::{AddressSpace, Permissions};
    use std::{
        sync::{Arc, Barrier, Mutex},
        thread,
    };
    struct Paused {
        started: Arc<Barrier>,
        resume: Arc<Barrier>,
    }
    impl ClockSource for Paused {
        fn now(&self, _: Clock) -> io::Result<Stamp> {
            self.started.wait();
            self.resume.wait();
            Stamp::new(1, 1)
        }
        fn resolution(&self, k: Clock) -> io::Result<Stamp> {
            self.now(k)
        }
    }
    let started = Arc::new(Barrier::new(2));
    let resume = Arc::new(Barrier::new(2));
    let s = Arc::new(Services::new(Paused {
        started: started.clone(),
        resume: resume.clone(),
    }));
    let m = Arc::new(Mutex::new(AddressSpace::new(128, 2)));
    m.lock()
        .unwrap()
        .map(BASE, 64, Permissions::RW, &[])
        .unwrap();
    let tid = s.attach_thread_at(BASE, &m).unwrap();
    let worker = {
        let s = s.clone();
        let m = m.clone();
        thread::spawn(move || s.invoke(tid, "time", args(0, 0, 0, 0), &m))
    };
    started.wait();
    assert_eq!(s.detach_thread(tid, true, &m), Err(Errno::BUSY));
    assert_eq!(
        s.invoke(tid, "gettid", args(0, 0, 0, 0), &m),
        Err(DispatchError::ThreadBusy)
    );
    {
        let mut m = m.lock().unwrap();
        m.unmap(BASE).unwrap();
        m.map(BASE, 64, Permissions::RW, &[0xdd; 64]).unwrap();
    }
    resume.wait();
    assert_eq!(
        worker.join().unwrap(),
        Err(DispatchError::InvalidThreadStorage)
    );
    // Broken TLS receipt is a fatal session teardown condition, not success.
    assert_eq!(s.detach_thread(tid, true, &m), Err(Errno::FAULT));
}
#[test]
fn memory_imports_use_guest_pointers_and_copy_overlap_without_partial_preflight() {
    let s = Services::new(Fixed);
    let tid = s.threads.lock().unwrap().attach().unwrap();
    let mut data = (0..12000).map(|n| (n % 251) as u8).collect::<Vec<_>>();
    let mut expected = data.clone();
    let mut m = GuestSlice {
        base: BASE,
        data: &mut data,
        writable: true,
    };
    expected.copy_within(0..9000, 7);
    assert_eq!(
        s.call(tid, "memmove", args(BASE + 7, BASE, 9000, 0), &mut m),
        Ok(ok(BASE + 7))
    );
    assert_eq!(&*m.data, &expected);
    expected.copy_within(8..9008, 1);
    assert_eq!(
        s.call(tid, "memmove", args(BASE + 1, BASE + 8, 9000, 0), &mut m),
        Ok(ok(BASE + 1))
    );
    assert_eq!(&*m.data, &expected);
    assert_eq!(
        s.call(
            tid,
            "__memcpy_chk",
            args(BASE, BASE + 4, 6000, 5999),
            &mut m
        ),
        Err(DispatchError::Fortify)
    );
    assert_eq!(
        s.call(
            tid,
            "memcpy",
            args(BASE + 2000, BASE + 7000, 6000, 0),
            &mut m
        ),
        Err(DispatchError::GuestMemory(Errno::FAULT))
    );
    assert_eq!(&*m.data, &expected);
    assert_eq!(
        s.call(tid, "memset", args(BASE + 8000, 0xff, 409, 0), &mut m),
        Ok(ok(BASE + 8000))
    );
    assert_eq!(
        s.call(tid, "memchr", args(BASE + 7998, 0xff, 10, 0), &mut m),
        Ok(ok(BASE + 8000))
    );
    assert_eq!(
        s.call(
            tid,
            "memcmp",
            args(BASE + 8000, BASE + 8001, 408, 0),
            &mut m
        ),
        Ok(ok(0))
    );
    assert_eq!(s.call(tid, "memcmp", args(0, 0, 0, 0), &mut m), Ok(ok(0)));
}

#[test]
fn byte_string_imports_match_terminators_unsigned_compare_and_truncation() {
    let s = Services::new(Fixed);
    let tid = s.threads.lock().unwrap().attach().unwrap();
    let mut buf = [0; 32];
    buf[16..24].copy_from_slice(b"xYxZ\xff!!\0");
    let mut m = GuestSlice {
        base: BASE,
        data: &mut buf,
        writable: true,
    };
    let p = BASE + 16;
    let call = |name, a, m: &mut GuestSlice| s.call(tid, name, a, m);
    assert_eq!(call("strlen", args(p, 0, 0, 0), &mut m), Ok(ok(7)));
    assert_eq!(call("strnlen", args(0, 0, 0, 0), &mut m), Ok(ok(0)));
    assert_eq!(
        call("__strlen_chk", args(p, 7, 0, 0), &mut m),
        Err(DispatchError::Fortify)
    );
    assert_eq!(
        call("strchr", args(p, b'x' as u64, 0, 0), &mut m),
        Ok(ok(p))
    );
    assert_eq!(
        call("strrchr", args(p, b'x' as u64, 0, 0), &mut m),
        Ok(ok(p + 2))
    );
    assert_eq!(call("strrchr", args(p, 0, 0, 0), &mut m), Ok(ok(p + 7)));
    assert_eq!(call("strlcpy", args(BASE, p, 4, 0), &mut m), Ok(ok(7)));
    assert_eq!(&m.data[..4], b"xYx\0");
    assert_eq!(call("strncmp", args(BASE, p, 3, 0), &mut m), Ok(ok(0)));
    assert!((call("strcmp", args(p + 4, p + 5, 0, 0), &mut m).unwrap().x0 as i64) > 0);
    m.write(BASE, b"XyXz\xff!!\0").unwrap();
    assert_eq!(call("strcasecmp", args(BASE, p, 0, 0), &mut m), Ok(ok(0)));
    assert_eq!(
        call("__strcpy_chk", args(BASE, p, 7, 0), &mut m),
        Err(DispatchError::Fortify)
    );
    assert_eq!(
        call("__strcpy_chk", args(BASE, p, 8, 0), &mut m),
        Ok(ok(BASE))
    );
    assert_eq!(&m.data[..8], &m.data[16..24]);
    m.data[31] = b'x';
    assert_eq!(
        call("strlen", args(BASE + 31, 0, 0, 0), &mut m),
        Err(DispatchError::GuestMemory(Errno::FAULT))
    );
    m.data[31] = 0;
    assert_eq!(call("strlen", args(BASE + 31, 0, 0, 0), &mut m), Ok(ok(0)));
}
#[test]
fn stat_wire_and_truncate_observe_actual_regular_file() {
    let (_tmp, mut file) = Scratch::new();
    use std::io::Write;
    file.write_all(b"abcde").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o666))
            .unwrap();
    }
    let s = Services::new(Fixed);
    s.grants
        .lock()
        .unwrap()
        .bind(b"/data/file", file, Access::ReadWrite)
        .unwrap();
    let t = s.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        base: BASE,
        data: &mut [0x99; 256],
        writable: true,
    };
    m.write(BASE, b"/data/file\0").unwrap();
    let call = |n, a, m: &mut GuestSlice| s.call(t, n, a, m).unwrap();
    let out = BASE + 32;
    assert_eq!(call("stat", args(BASE, out, 0, 0), &mut m), ok(0));
    assert_eq!(num(&m, out + 48), 5);
    assert_eq!(
        u32::from_le_bytes(m.data[48..52].try_into().unwrap()),
        0o100666
    );
    assert_eq!(&m.data[56..64], &[0; 8]);
    assert_eq!(&m.data[152..160], &[0; 8]);
    assert_eq!(m.data[160], 0x99);
    assert!(num(&m, out + 80) >= 0 && num(&m, out + 80) < 1_000_000_000);
    assert_eq!(call("__open_2", args(BASE, 2, 0, 0), &mut m), ok(3));
    assert_eq!(call("lseek", args(3, 2, 0, 0), &mut m), ok(2));
    assert_eq!(call("ftruncate64", args(3, 3, 0, 0), &mut m), ok(0));
    assert_eq!(call("fstat64", args(3, out, 0, 0), &mut m), ok(0));
    assert_eq!(num(&m, out + 48), 3);
    assert_eq!(call("lseek", args(3, 0, 1, 0), &mut m), ok(2));
    assert_eq!(
        call("ftruncate", args(3, u64::MAX, 0, 0), &mut m),
        err(Errno::INVAL)
    );
    assert_eq!(
        call("fstat", args(3, BASE + 200, 0, 0), &mut m),
        err(Errno::FAULT)
    );
    assert_eq!(
        call("access", args(BASE, 7, 0, 0), &mut m),
        err(Errno::ACCES)
    );
    assert_eq!(call("access", args(BASE, 6, 0, 0), &mut m), ok(0));
    assert_eq!(call("getcwd", args(out, 1, 0, 0), &mut m), err(Errno(34)));
    assert_eq!(call("getcwd", args(out, 2, 0, 0), &mut m), ok(out));
    assert_eq!(&m.data[32..34], b"/\0");
}

#[test]
fn session_thread_storage_cannot_cross_process_or_rebind_after_detach() {
    use armr_memory::{AddressSpace, Permissions};
    use std::sync::Mutex;
    let s = Services::new(Fixed);
    // Numeric allocation IDs and addresses are identical but not authority.
    let mut first = AddressSpace::new(128, 2);
    first.map(BASE, 64, Permissions::RW, &[]).unwrap();
    let mut second = AddressSpace::new(128, 2);
    second.map(BASE, 64, Permissions::RW, &[0xa5; 64]).unwrap();
    second
        .map(BASE + 128, 64, Permissions::RW, &[0xa6; 64])
        .unwrap();
    assert_eq!(
        first.allocation_id(BASE, 64),
        second.allocation_id(BASE, 64)
    );
    let t = s.attach_serial(BASE, &mut first).unwrap();
    assert_eq!(
        s.invoke_serial(t, "close", args(99, 0, 0, 0), &mut second),
        Err(DispatchError::InvalidThreadStorage)
    );
    let foreign = Mutex::new(second);
    assert_eq!(
        s.invoke(t, "close", args(99, 0, 0, 0), &foreign),
        Err(DispatchError::InvalidThreadStorage)
    );
    assert_eq!(s.attach_thread_at(BASE + 128, &foreign), Err(Errno::FAULT));
    let mut preserved = [0; 64];
    foreign
        .lock()
        .unwrap()
        .read(BASE + 128, &mut preserved)
        .unwrap();
    assert_eq!(preserved, [0xa6; 64]);
    foreign.lock().unwrap().read(BASE, &mut preserved).unwrap();
    assert_eq!(preserved, [0xa5; 64]);
    // Even after original receipt's allocation is gone the Services belongs
    // to that process and its FD/heap/thread state must not be reused remotely.
    assert_eq!(s.threads.lock().unwrap().detach(t, true), Err(Errno::BUSY));
    s.detach_serial(t, true, &mut first).unwrap();
    first.unmap(BASE).unwrap();
    assert_eq!(s.attach_thread_at(BASE + 128, &foreign), Err(Errno::FAULT));
    first.map(BASE + 128, 64, Permissions::RW, &[]).unwrap();
    let next = s.attach_serial(BASE + 128, &mut first).unwrap();
    assert!(next > t);
    assert_eq!(
        s.invoke_serial(next, "gettid", [0; 6], &mut first),
        Ok(u64::from(next))
    );
}
