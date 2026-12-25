use super::*;
#[test]
fn perms_gaps_and_generation() {
    let mut m = AddressSpace::new(64, 3);
    let base = 0x1000;
    m.map(base, 16, Permissions::RX, &[1, 0, 0, 0]).unwrap();
    assert_eq!(m.instruction(base), Ok(1));
    assert_eq!(m.write(base, &[2]), Err(Fault::Denied));
    assert_eq!(m.read(base + 15, &mut [0; 2]), Err(Fault::Unmapped));
    assert_eq!(m.instruction(base + 1), Err(Fault::Invalid));
    assert_eq!(m.generation(), 1);
    m.protect(base, Permissions::RX).unwrap();
    assert_eq!(m.generation(), 1);
    m.protect(base, Permissions::RW).unwrap();
    assert_eq!(m.instruction(base), Err(Fault::Denied));
    m.unmap(base).unwrap();
    assert_eq!(m.mapped_bytes(), 0);
    assert_eq!(m.generation(), 3);
    m.map(base, 16, Permissions::RW, &[]).unwrap();
    let mut b = [1; 16];
    m.read(base, &mut b).unwrap();
    assert_eq!(b, [0; 16]);
}
#[test]
fn no_partial_mutation() {
    let mut m = AddressSpace::new(32, 2);
    m.map(8, 8, Permissions::RW, &[]).unwrap();
    for (addr, len, fault) in [
        (4, 5, Fault::Overlap),
        (15, 8, Fault::Overlap),
        (u64::MAX, 1, Fault::Overflow),
        (24, 30, Fault::Limit),
    ] {
        assert_eq!(m.map(addr, len, Permissions::RW, &[]), Err(fault));
    }
    assert_eq!(m.generation(), 1);
    assert_eq!(m.write(15, &[1, 2]), Err(Fault::Unmapped));
    let mut b = [9; 8];
    m.read(8, &mut b).unwrap();
    assert_eq!(b, [0; 8]);
    m.map(16, 8, Permissions::W, &[]).unwrap();
    assert_eq!(m.map(24, 1, Permissions::R, &[]), Err(Fault::Limit));
    assert_eq!(m.read(16, &mut [0]), Err(Fault::Denied));
}
#[test]
fn shared_compare_exchange() {
    use std::sync::{Arc, Mutex};
    use std::thread;
    let mut m = AddressSpace::new(16, 1);
    m.map(0x1000, 16, Permissions::RW, &[]).unwrap();
    let m = Arc::new(Mutex::new(m));
    let tasks: Vec<_> = (1..=8)
        .map(|i| {
            let m = m.clone();
            thread::spawn(move || {
                m.lock()
                    .unwrap()
                    .compare_exchange(0x1000, &[0; 16], &[i; 16])
                    .unwrap()
            })
        })
        .collect();
    assert_eq!(
        tasks
            .into_iter()
            .map(|h| u32::from(h.join().unwrap()))
            .sum::<u32>(),
        1
    );
    let mut m = m.lock().unwrap();
    assert_eq!(
        m.compare_exchange(0x1001, &[0; 8], &[1; 8]),
        Err(Fault::Invalid)
    );
    m.protect(0x1000, Permissions::R).unwrap();
    assert_eq!(m.compare_exchange(0x1000, &[0], &[1]), Err(Fault::Denied));
}
#[test]
fn syscall_preflight() {
    let mut m = AddressSpace::new(32, 1);
    m.map(8, 8, Permissions::W, &[]).unwrap();
    assert_eq!(m.check_read(8, 1), Err(Fault::Denied));
    assert_eq!(m.check_write(8, 8), Ok(()));
    assert_eq!(m.check_write(9, 8), Err(Fault::Unmapped));
    assert_eq!(m.check_read(0, 0), Ok(()));
    assert_eq!(m.write(0, &[]), Ok(()));
    assert_eq!(m.read(u64::MAX, &mut []), Ok(()));
}
