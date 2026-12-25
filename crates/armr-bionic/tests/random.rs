use armr_bionic::{Errno, GuestMemory, GuestSlice, Return, Services};
use armr_platform::SystemClocks;
fn ok(x: u64) -> Return {
    Return {
        x0: x,
        set_errno: None,
    }
}
#[test]
fn deterministic_integer_random_streams_are_session_local() {
    let s = Services::new(SystemClocks);
    let t = s.threads.lock().unwrap().attach().unwrap();
    let other = Services::new(SystemClocks);
    let u = other.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        base: 0,
        data: &mut [],
        writable: true,
    };
    let mut call = |name, seed| s.call(t, name, [seed, 0, 0, 0, 0, 0], &mut m).unwrap();
    assert_eq!(call("srand", 1), ok(0));
    assert_eq!(call("rand", 0), ok(551763795));
    assert_eq!(call("rand", 0), ok(1262442611));
    assert_eq!(call("srand48", 1), ok(0));
    assert_eq!(call("lrand48", 0), ok(89400484));
    assert_eq!(call("mrand48", 0), ok(1952030186));
    assert_eq!(other.call(u, "rand", [0; 6], &mut m), Ok(ok(551763795)));
}
#[test]
fn urandom_uses_real_os_entropy_and_refuses_random_device_writes_seeks() {
    let s = Services::new(SystemClocks);
    let t = s.threads.lock().unwrap().attach().unwrap();
    let mut m = GuestSlice {
        base: 0x1000,
        data: &mut [0; 256],
        writable: true,
    };
    m.write(0x1000, b"/dev/urandom\0").unwrap();
    let call = |name, args, m: &mut GuestSlice| s.call(t, name, args, m).unwrap();
    assert_eq!(
        call("open", [0x1000, 1, 0, 0, 0, 0], &mut m).set_errno,
        Some(Errno::ACCES)
    );
    assert_eq!(call("open", [0x1000, 0, 0, 0, 0, 0], &mut m), ok(3));
    assert_eq!(call("read", [3, 0x1020, 32, 0, 0, 0], &mut m), ok(32));
    let prior = m.data[32..64].to_vec();
    assert_eq!(call("read", [3, 0x1020, 32, 0, 0, 0], &mut m), ok(32));
    assert_ne!(m.data[32..64], prior);
    assert_eq!(
        call("read", [3, 0, 32, 0, 0, 0], &mut m).set_errno,
        Some(Errno::FAULT)
    );
    assert_eq!(
        call("lseek", [3, 0, 0, 0, 0, 0], &mut m).set_errno,
        Some(Errno(29))
    );
    assert_eq!(
        call("pread64", [3, 0x1020, 32, 0, 0, 0], &mut m).set_errno,
        Some(Errno(29))
    );
    assert_eq!(
        call("write", [3, 0x1020, 1, 0, 0, 0], &mut m).set_errno,
        Some(Errno::BADF)
    );
    assert_eq!(call("fstat", [3, 0x1040, 0, 0, 0, 0], &mut m), ok(0));
    assert_eq!(
        u32::from_le_bytes(m.data[80..84].try_into().unwrap()),
        0o020444
    );
}
