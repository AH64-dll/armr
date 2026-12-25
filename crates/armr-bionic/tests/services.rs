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
