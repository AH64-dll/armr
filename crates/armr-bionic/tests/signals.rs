use armr_bionic::{Errno, Services};
use armr_memory::{AddressSpace, Permissions};
use armr_platform::SystemClocks;
use std::sync::Mutex;
#[test]
fn guest_signal_metadata_is_thread_scoped_transactional_and_never_delivers_native_signal() {
    let s = Services::new(SystemClocks);
    let mut m = AddressSpace::new(8192, 12);
    m.map(0x1000, 128, Permissions::RW, &[]).unwrap();
    m.map(0x2000, 512, Permissions::RW, &[]).unwrap();
    m.map(0x3000, 8, Permissions::RW, &[]).unwrap(); // short invalid old outputs
    m.map(0x4000, 4096, Permissions::RW, &[]).unwrap();
    let t = s.attach_serial(0x1000, &mut m).unwrap();
    let other = s.attach_serial(0x1040, &mut m).unwrap();
    let call = |name, a, m: &mut AddressSpace| s.invoke_serial(t, name, a, m).unwrap();
    let get = |m: &AddressSpace, at| {
        let mut b = [0; 8];
        m.read(at, &mut b).unwrap();
        u64::from_le_bytes(b)
    };
    assert_eq!(call("sigemptyset", [0x2000, 0, 0, 0, 0, 0], &mut m), 0);
    assert_eq!(call("sigaddset", [0x2000, 64, 0, 0, 0, 0], &mut m), 0);
    assert_eq!(get(&m, 0x2000), 1u64 << 63);
    assert_eq!(call("sigismember", [0x2000, 64, 0, 0, 0, 0], &mut m), 1);
    assert_eq!(call("sigdelset", [0x2000, 64, 0, 0, 0, 0], &mut m), 0);
    assert_eq!(get(&m, 0x2000), 0);
    assert_eq!(call("sigfillset", [0x2000, 0, 0, 0, 0, 0], &mut m), 0);
    assert_eq!(get(&m, 0x2000), u64::MAX);
    assert_eq!(call("sigprocmask", [2, 0x2000, 0x2008, 0, 0, 0], &mut m), 0);
    assert_eq!(get(&m, 0x2008), 0);
    assert_eq!(call("sigprocmask", [99, 0, 0x2008, 0, 0, 0], &mut m), 0);
    assert_eq!(get(&m, 0x2008), u64::MAX & !(1 << 8) & !(1 << 18));
    assert_eq!(
        s.invoke_serial(other, "pthread_sigmask", [2, 0, 0x2008, 0, 0, 0], &mut m)
            .unwrap(),
        0
    );
    assert_eq!(get(&m, 0x2008), 0);
    assert_eq!(call("sigaddset", [0x2000, 0, 0, 0, 0, 0], &mut m), u64::MAX);
    let errno = get(&m, 0x1000) & 0xffffffff;
    assert_eq!(errno, Errno::INVAL.0 as u64);
    assert_eq!(
        call("pthread_sigmask", [9, 0x2000, 0, 0, 0, 0], &mut m),
        Errno::INVAL.0 as u64
    );
    assert_eq!(get(&m, 0x1000) & 0xffffffff, errno);
    assert_eq!(
        call("sigprocmask", [1, 0x2000, 0x3004, 0, 0, 0], &mut m),
        u64::MAX
    );
    assert_eq!(call("sigprocmask", [2, 0, 0x2008, 0, 0, 0], &mut m), 0);
    assert_eq!(get(&m, 0x2008), u64::MAX & !(1 << 8) & !(1 << 18));
    // Process-wide action metadata round trips opaque guest values and never
    // invokes even a deliberately non-executable handler value.
    let action = [0x11; 32];
    m.write(0x2040, &action).unwrap();
    assert_eq!(call("sigaction", [10, 0x2040, 0x2060, 0, 0, 0], &mut m), 0);
    let mut by = [0; 32];
    m.read(0x2060, &mut by).unwrap();
    assert_eq!(by, [0; 32]);
    m.write(0x2040, &[0x22; 32]).unwrap();
    assert_eq!(
        call("sigaction", [10, 0x2040, 0x3000, 0, 0, 0], &mut m),
        u64::MAX
    );
    assert_eq!(
        s.invoke_serial(other, "sigaction", [10, 0, 0x2060, 0, 0, 0], &mut m)
            .unwrap(),
        0
    );
    m.read(0x2060, &mut by).unwrap();
    assert_eq!(by, action);
    assert_eq!(call("sigaction", [9, 0x2040, 0, 0, 0, 0], &mut m), u64::MAX);
    assert_eq!(
        call("sigaction", [19, 0x2040, 0, 0, 0, 0], &mut m),
        u64::MAX
    );
    let mut stack = [0; 24];
    stack[..8].copy_from_slice(&0x4000u64.to_le_bytes());
    stack[16..].copy_from_slice(&4096u64.to_le_bytes());
    m.write(0x2080, &stack).unwrap();
    assert_eq!(call("sigaltstack", [0x2080, 0x20a0, 0, 0, 0, 0], &mut m), 0);
    let mut old = [0; 24];
    m.read(0x20a0, &mut old).unwrap();
    assert_eq!(i32::from_le_bytes(old[8..12].try_into().unwrap()), 2);
    assert_eq!(
        s.invoke_serial(other, "sigaltstack", [0, 0x20a0, 0, 0, 0, 0], &mut m)
            .unwrap(),
        0
    );
    m.read(0x20a0, &mut old).unwrap();
    assert_eq!(i32::from_le_bytes(old[8..12].try_into().unwrap()), 2);
    stack[16..].copy_from_slice(&4097u64.to_le_bytes());
    m.write(0x2080, &stack).unwrap();
    assert_eq!(
        call("sigaltstack", [0x2080, 0, 0, 0, 0, 0], &mut m),
        u64::MAX
    );
    assert_eq!(call("sigaltstack", [0, 0x20a0, 0, 0, 0, 0], &mut m), 0);
    assert_eq!(get(&m, 0x20b0), 4096);
    stack[8..12].copy_from_slice(&2i32.to_le_bytes());
    m.write(0x2080, &stack).unwrap();
    assert_eq!(call("sigaltstack", [0x2080, 0, 0, 0, 0, 0], &mut m), 0);
    assert_eq!(call("sigaltstack", [0, 0x20a0, 0, 0, 0, 0], &mut m), 0);
    m.read(0x20a0, &mut old).unwrap();
    assert_eq!(i32::from_le_bytes(old[8..12].try_into().unwrap()), 2);
    // The only supported kill is a presence query. Nonzero guest signal is
    // explicit ENOTSUP, never a host kill or fake-delivered success.
    let map = Mutex::new(m);
    assert_eq!(
        s.invoke(t, "pthread_kill", [0x1040, 0, 0, 0, 0, 0], &map),
        Ok(0)
    );
    assert_eq!(
        s.invoke(t, "pthread_kill", [0x1040, 10, 0, 0, 0, 0], &map),
        Ok(Errno::NOTSUP.0 as u64)
    );
    assert_eq!(
        s.invoke(t, "pthread_kill", [0x1040, 65, 0, 0, 0, 0], &map),
        Ok(Errno::INVAL.0 as u64)
    );
    s.detach_thread(other, true, &map).unwrap();
    assert_eq!(
        s.invoke(t, "pthread_kill", [0x1040, 0, 0, 0, 0, 0], &map),
        Ok(3)
    );
    assert_eq!(
        s.invoke(t, "sigprocmask", [2, 0, 0x2008, 0, 0, 0], &map),
        Ok(0)
    );
    assert_eq!(
        get(&map.lock().unwrap(), 0x2008),
        u64::MAX & !(1 << 8) & !(1 << 18)
    );
}

#[test]
fn guest_signal_presence_query_refuses_recycled_target_tls() {
    let s = Services::new(SystemClocks);
    let mut m = AddressSpace::new(256, 4);
    m.map(0x1000, 64, Permissions::RW, &[]).unwrap();
    m.map(0x2000, 64, Permissions::RW, &[]).unwrap();
    let caller = s.attach_serial(0x1000, &mut m).unwrap();
    let _target = s.attach_serial(0x2000, &mut m).unwrap();
    assert_eq!(
        s.invoke_serial(caller, "pthread_kill", [0x2000, 0, 0, 0, 0, 0], &mut m),
        Ok(0)
    );
    m.unmap(0x2000).unwrap();
    m.map(0x2000, 64, Permissions::RW, &[0xaa; 64]).unwrap();
    assert_eq!(
        s.invoke_serial(caller, "pthread_kill", [0x2000, 0, 0, 0, 0, 0], &mut m),
        Ok(3)
    );
    let map = Mutex::new(m);
    assert_eq!(
        s.invoke(caller, "pthread_kill", [0x2000, 0, 0, 0, 0, 0], &map),
        Ok(3)
    );
    assert_eq!(
        s.invoke(caller, "pthread_kill", [0x2000, 10, 0, 0, 0, 0], &map),
        Ok(3)
    );
    assert_eq!(
        s.invoke(caller, "pthread_kill", [0x2000, 65, 0, 0, 0, 0], &map),
        Ok(Errno::INVAL.0 as u64)
    );
    let mut bytes = [0; 64];
    map.lock().unwrap().read(0x2000, &mut bytes).unwrap();
    assert_eq!(bytes, [0xaa; 64]);
}
