use armr_bionic::{DispatchError, Errno, Services};
use armr_memory::{heap::GuestHeap, AddressSpace, Fault, Permissions};
use armr_platform::SystemClocks;
use std::sync::Mutex;
#[test]
fn actual_calendar_wire_local_offset_static_thread_isolation_and_cleanup() {
    let s = Services::new(SystemClocks);
    let mut m = AddressSpace::new(65536, 32);
    m.map(0x1000, 128, Permissions::RW, &[]).unwrap();
    m.map(0x2000, 128, Permissions::RW, &[]).unwrap();
    m.map(0x3000, 32, Permissions::RW, &[0x77; 32]).unwrap();
    s.install_heap(GuestHeap::new(0x4000, 4096).unwrap())
        .unwrap();
    let t = s.attach_serial(0x1000, &mut m).unwrap();
    let other = s.attach_serial(0x1040, &mut m).unwrap();
    m.write(0x2000, &951782400i64.to_le_bytes()).unwrap();
    m.write(0x2008, &1704067200i64.to_le_bytes()).unwrap();
    // Actual static result is per logical thread, never a host pointer.
    let call = |name, a, m: &mut AddressSpace| s.invoke_serial(t, name, a, m);
    let first = call("gmtime", [0x2000, 0, 0, 0, 0, 0], &mut m).unwrap();
    let second = s
        .invoke_serial(other, "gmtime", [0x2008, 0, 0, 0, 0, 0], &mut m)
        .unwrap();
    assert_ne!(first, second);
    let mut buf = [0; 56];
    m.read(first, &mut buf).unwrap();
    let field = |b: &[u8], i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    assert_eq!(
        [
            field(&buf, 3),
            field(&buf, 4),
            field(&buf, 5),
            field(&buf, 7)
        ],
        [29, 1, 100, 59]
    );
    assert_eq!(buf[36..], [0; 20]);
    // A caller may write its result but cannot free a runtime-owned pin.
    assert_eq!(
        call("free", [first, 0, 0, 0, 0, 0], &mut m),
        Err(DispatchError::HeapFault(Fault::Denied))
    );
    // Reentrant caller-owned result and normalization rather than fake fixed time.
    assert_eq!(
        call("gmtime_r", [0x2008, 0x2040, 0, 0, 0, 0], &mut m),
        Ok(0x2040)
    );
    assert_eq!(
        call("timegm", [0x2040, 0, 0, 0, 0, 0], &mut m),
        Ok(1704067200)
    );
    assert_eq!(
        call("gmtime_r", [0x2008, 0x3000, 0, 0, 0, 0], &mut m),
        Ok(0)
    );
    let mut untouched = [0; 32];
    m.read(0x3000, &mut untouched).unwrap();
    assert_eq!(untouched, [0x77; 32]);
    let mut errno = [0; 4];
    m.read(0x1000, &mut errno).unwrap();
    assert_eq!(i32::from_le_bytes(errno), Errno::FAULT.0);
    m.write(0x2010, &i64::MAX.to_le_bytes()).unwrap();
    assert_eq!(call("gmtime", [0x2010, 0, 0, 0, 0, 0], &mut m), Ok(0));
    m.read(0x1000, &mut errno).unwrap();
    assert_eq!(i32::from_le_bytes(errno), Errno::OVERFLOW.0);
    m.write(0x2018, &(-1i64).to_le_bytes()).unwrap();
    assert_eq!(
        call("gmtime_r", [0x2018, 0x2040, 0, 0, 0, 0], &mut m),
        Ok(0x2040)
    );
    // A legitimate time_t -1 is not necessarily an error; successful calls
    // preserve the previous errno rather than fabricating an errno update.
    assert_eq!(
        call("timegm", [0x2040, 0, 0, 0, 0, 0], &mut m),
        Ok(u64::MAX)
    );
    m.read(0x1000, &mut errno).unwrap();
    assert_eq!(i32::from_le_bytes(errno), Errno::OVERFLOW.0);

    // Host actual local-time result shares the same per-thread static storage.
    assert_eq!(
        call("localtime", [0x2008, 0, 0, 0, 0, 0], &mut m),
        Ok(first)
    );
    let mut local = [0; 56];
    m.read(first, &mut local).unwrap();
    let expected = armr_platform::calendar::local(1704067200).unwrap();
    assert_eq!(
        [
            field(&local, 0),
            field(&local, 1),
            field(&local, 2),
            field(&local, 3),
            field(&local, 4),
            field(&local, 5),
            field(&local, 8)
        ],
        [
            expected.sec,
            expected.min,
            expected.hour,
            expected.mday,
            expected.mon,
            expected.year,
            expected.isdst
        ]
    );
    assert_eq!(
        i64::from_le_bytes(local[40..48].try_into().unwrap()),
        expected.utc_offset
    );
    assert_eq!(local[48..], [0; 8]);
    m.write(0x2040, &local).unwrap();
    assert_eq!(
        call("mktime", [0x2040, 0, 0, 0, 0, 0], &mut m),
        Ok(1704067200)
    );
    m.read(second, &mut buf).unwrap();
    assert_eq!(field(&buf, 5), 124);
    s.detach_serial(t, true, &mut m).unwrap();
    assert!(m.read(first, &mut [0; 1]).is_err());
    assert!(m.read(second, &mut [0; 1]).is_ok());
    let map = Mutex::new(m);
    assert_eq!(
        s.invoke(other, "localtime_r", [0x2008, 0x2040, 0, 0, 0, 0], &map),
        Ok(0x2040)
    );
    s.detach_thread(other, true, &map).unwrap();
    assert!(map.lock().unwrap().read(second, &mut [0; 1]).is_err());
}
