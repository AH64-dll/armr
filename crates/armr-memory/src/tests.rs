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
#[test]
fn allocation_identity_survives_unrelated_changes_but_not_remap() {
    let mut m = AddressSpace::new(64, 4);
    m.map(0x1000, 16, Permissions::RW, &[]).unwrap();
    let first = m.allocation_id(0x1004, 4).unwrap();
    m.map(0x3000, 8, Permissions::NONE, &[]).unwrap();
    m.protect(0x1000, Permissions::R).unwrap();
    assert_eq!(m.allocation_id(0x1004, 4), Ok(first));
    m.unmap(0x1000).unwrap();
    m.map(0x1000, 16, Permissions::RW, &[]).unwrap();
    assert_ne!(m.allocation_id(0x1004, 4).unwrap(), first);
    assert_eq!(m.allocation_id(0x100e, 4), Err(Fault::Unmapped));
}

#[test]
fn allocator_alignment_calloc_reuse_and_access() {
    use crate::heap::GuestHeap;
    let mut m = AddressSpace::new(16384, 16);
    let mut h = GuestHeap::new(0x1010, 8192).unwrap();
    let x = h.malloc(&mut m, 0).unwrap();
    let a = h.aligned(&mut m, 8, 256).unwrap();
    assert_eq!(x, 0x1010);
    assert_eq!(a % 256, 0);
    assert_eq!(h.calloc(&mut m, u64::MAX, 2), Err(Fault::Overflow));
    assert_eq!(h.free(&mut m, x + 1), Err(Fault::Unmapped));
    h.free(&mut m, x).unwrap();
    assert_eq!(h.free(&mut m, x), Err(Fault::Unmapped));
    let b = h.calloc(&mut m, 16, 2).unwrap();
    assert_eq!(b, x);
    let mut buf = [1; 32];
    m.read(b, &mut buf).unwrap();
    assert_eq!(buf, [0; 32]);
    let p = h.pin(&mut m, 8).unwrap();
    assert_eq!(h.free(&mut m, p), Err(Fault::Denied));
    h.unpin(&mut m, p).unwrap();
    h.free(&mut m, b).unwrap();
    h.free(&mut m, a).unwrap();
    assert_eq!(h.block_count(), 0);
    assert_eq!(h.malloc(&mut m, 8192).unwrap(), x);
}
#[test]
fn realloc_move_shrink_enlarge_and_failure_keeps_old() {
    use crate::heap::GuestHeap;
    let mut m = AddressSpace::new(1024, 16);
    let mut h = GuestHeap::new(0x1000, 1024).unwrap();
    let a = h.malloc(&mut m, 16).unwrap();
    m.write(a, b"keep-this").unwrap();
    let _block = h.malloc(&mut m, 16).unwrap();
    let b = h.realloc(&mut m, a, 32).unwrap();
    assert_ne!(a, b);
    let mut buf = [0; 9];
    m.read(b, &mut buf).unwrap();
    assert_eq!(&buf, b"keep-this");
    assert_eq!(m.check_read(a, 1), Err(Fault::Unmapped));
    let old_id = m.allocation_id(b, 1).unwrap();
    assert_eq!(h.realloc(&mut m, b, 16), Ok(b));
    assert_ne!(m.allocation_id(b, 1).unwrap(), old_id);
    assert_eq!(h.realloc(&mut m, b, 64), Ok(b));
    assert_eq!(h.realloc(&mut m, b, 2048), Err(Fault::Limit));
    m.read(b, &mut buf).unwrap();
    assert_eq!(&buf, b"keep-this");
    assert_eq!(h.realloc(&mut m, b, 0), Ok(0));
}
#[test]
fn guarded_stack_reuses_checked_frame_only() {
    use crate::stack::GuestStack;
    let mut m = AddressSpace::new(32768, 8);
    let s = GuestStack::map(&mut m, 0x2000, 4096).unwrap();
    m.write(s.base(), b"old").unwrap();
    let sp = s.stage(&mut m, &[9; 16]).unwrap();
    assert_eq!(sp, 0x2ff0);
    let mut b = [8; 3];
    m.read(s.base(), &mut b).unwrap();
    assert_eq!(b, [0; 3]);
    m.read(sp, &mut b).unwrap();
    assert_eq!(b, [9; 3]);
    assert_eq!(m.check_write(sp + 16, 1), Err(Fault::Denied));
    assert_eq!(m.check_read(s.base() - 1, 1), Err(Fault::Denied));
    m.protect(s.top(), Permissions::R).unwrap();
    assert_eq!(s.stage(&mut m, &[]), Err(Fault::Denied));
    m.protect(s.top(), Permissions::NONE).unwrap();
    s.release(&mut m).unwrap();
    assert_eq!(m.mapped_bytes(), 0);
    let tiny = AddressSpace::new(8192, 8);
    let mut tiny = tiny;
    assert!(GuestStack::map(&mut tiny, 0x2000, 4096).is_err());
    assert_eq!(tiny.mapped_bytes(), 0);
}
