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

#[test]
fn module_mapping_transactions_rollback_without_aba_or_partial_publish() {
    let mut host = AddressSpace::new(128, 4);
    host.map(80, 8, Permissions::RW, &[7]).unwrap();
    let batch = || {
        let mut m = AddressSpace::new(128, 2);
        m.map(16, 8, Permissions::RX, &[9]).unwrap();
        m.map(32, 8, Permissions::RW, &[4]).unwrap();
        m
    };
    let mut conflicting = batch();
    conflicting.map(80, 8, Permissions::R, &[]).unwrap_err(); // it has reached its limit
    let mut overlap = AddressSpace::new(128, 3);
    overlap.map(16, 8, Permissions::RX, &[]).unwrap();
    overlap.map(78, 8, Permissions::RX, &[]).unwrap();
    let gen = host.generation();
    assert!(matches!(host.install_batch(overlap), Err(Fault::Overlap)));
    assert_eq!((host.generation(), host.mapped_bytes()), (gen, 8));
    let keep = host.install_batch(batch()).unwrap();
    assert_eq!(keep.len(), 2);
    let mut different = AddressSpace::new(128, 4);
    different.map(80, 8, Permissions::RW, &[7]).unwrap();
    different.install_batch(batch()).unwrap();
    assert_eq!(different.remove_batch(&keep), Err(Fault::Unmapped));
    host.remove_batch(&keep).unwrap();
    assert_eq!(host.mapped_bytes(), 8);
    let second = host.install_batch(batch()).unwrap();
    host.unmap(32).unwrap();
    host.map(32, 8, Permissions::RW, &[1]).unwrap();
    assert_eq!(host.remove_batch(&second), Err(Fault::Unmapped));
    assert!(host.instruction(16).is_ok());
}

#[test]
fn anonymous_partial_protection_and_no_cross_page_partial_copy() {
    use super::pages::AnonymousMappings;
    let mut m = AddressSpace::new(1 << 20, 64);
    let mut a = AnonymousMappings::new(&m, 0x10000, 0x20000).unwrap();
    let start = a.map(&mut m, 0, 4097, 3).unwrap();
    assert_eq!(start, 0x10000);
    m.write(start + 4094, b"abcd").unwrap();
    let mut b = [0; 4];
    m.read(start + 4094, &mut b).unwrap();
    assert_eq!(&b, b"abcd");
    a.protect(&mut m, start + 4096, 1, 1).unwrap();
    assert_eq!(m.write(start + 4094, b"oops"), Err(Fault::Denied));
    m.read(start + 4094, &mut b).unwrap();
    assert_eq!(&b, b"abcd");
    assert_eq!(a.protect(&mut m, start + 4096, 1, 7), Err(Fault::Denied));
    a.protect(&mut m, start + 4096, 1, 4).unwrap();
    assert_eq!(m.instruction(start + 4096).unwrap(), 0x6463);
    a.advise(&mut m, start + 4096, 4096, true).unwrap();
    assert_eq!(m.instruction(start + 4096).unwrap(), 0);
    assert!(m.write(start + 4096, &[1]).is_err());
    a.unmap(&mut m, start + 4096, 1).unwrap();
    let mut previous = [0xa5; 4];
    assert_eq!(m.read(start + 4094, &mut previous), Err(Fault::Unmapped));
    assert_eq!(previous, [0xa5; 4]);
    let before = m.generation();
    assert_eq!(a.protect(&mut m, start, 8192, 0), Err(Fault::Unmapped));
    assert_eq!(m.generation(), before);
    assert!(m.write(start, &[1]).is_ok());
    let smaller = a.map(&mut m, start + 4096, 1, 1).unwrap();
    assert_eq!(smaller, start + 4096);
    let mut r = [1; 3];
    m.read(smaller, &mut r).unwrap();
    assert_eq!(r, [0; 3]);
    a.unmap(&mut m, start, 16384).unwrap();
    assert_eq!(m.mapped_bytes(), 0);
}
#[test]
fn anonymous_hint_conflicts_and_stale_allocations_are_safe() {
    use super::pages::AnonymousMappings;
    let mut m = AddressSpace::new(16384, 4);
    m.map(0x11000, 4096, Permissions::RW, &[0x67]).unwrap();
    let mut a = AnonymousMappings::new(&m, 0x10000, 65536).unwrap();
    let p = a.map(&mut m, 0x11000, 8192, 3).unwrap();
    assert_eq!(p, 0x12000);
    assert!(a.map(&mut m, 0, 0, 3).is_err());
    assert!(a.map(&mut m, 0, u64::MAX, 3).is_err());
    assert!(a.map(&mut m, 0, 8192, 3).is_err());
    m.unmap(p + 4096).unwrap();
    m.map(p + 4096, 4096, Permissions::RW, &[99]).unwrap();
    assert_eq!(a.unmap(&mut m, p, 8192), Err(Fault::Unmapped));
    assert!(m.write(p, &[7]).is_ok());
    let mut o = [0];
    m.read(p + 4096, &mut o).unwrap();
    assert_eq!(o, [99]);
    // Independent neighboring region is not part of the same page arena.
    assert_eq!(m.write(0x11fff, &[2; 4]), Err(Fault::Unmapped));
}

#[test]
fn explicitly_granted_private_file_pages_revert_without_writeback_or_exec_escalation() {
    use crate::pages::{AnonymousMappings, FileGrant};
    let mut mem = AddressSpace::new(32768, 16);
    let mut arena = AnonymousMappings::new(&mem, 0x2000, 32768).unwrap();
    let mut file = vec![0x42; 4096 + 4100];
    file[4096] = 0x51;
    file[8192] = 0x61;
    let p = arena
        .map_private_file(
            &mut mem,
            0,
            4100,
            3,
            FileGrant {
                bytes: &file,
                offset: 4096,
                allow_execute: false,
            },
        )
        .unwrap();
    file[4096] = 0; // caller's buffer is neither borrowed nor writable through guest changes
    let mut b = [0; 8];
    mem.read(p + 4096, &mut b).unwrap();
    assert_eq!(b, [0x61, 0x42, 0x42, 0x42, 0, 0, 0, 0]);
    mem.write(p, &[0xff]).unwrap();
    assert_eq!(file[4096], 0);
    assert_eq!(arena.protect(&mut mem, p, 8192, 5), Err(Fault::Denied));
    arena.protect(&mut mem, p, 8192, 1).unwrap();
    arena.advise(&mut mem, p, 8192, true).unwrap();
    mem.read(p, &mut b).unwrap();
    assert_eq!(b[0], 0x51);
    assert_eq!(mem.write(p, &[1]), Err(Fault::Denied));
    arena.unmap(&mut mem, p, 8192).unwrap();
    assert_eq!(mem.mapped_bytes(), 0);
    for (len, off) in [(12288, 4096), (8, 4097), (8, 12288)] {
        assert!(arena
            .map_private_file(
                &mut mem,
                0,
                len,
                1,
                FileGrant {
                    bytes: &file,
                    offset: off,
                    allow_execute: false
                }
            )
            .is_err());
        assert_eq!(mem.mapped_bytes(), 0);
    }
}

#[test]
fn heap_and_stack_receipts_refuse_cross_session_aliases_and_failed_partial_maps() {
    use crate::{heap::GuestHeap, stack::GuestStack};
    let mut a = AddressSpace::new(32768, 8);
    let mut b = AddressSpace::new(32768, 8);
    let mut heap = GuestHeap::new(0x10000, 4096).unwrap();
    let ptr = heap.malloc(&mut a, 16).unwrap();
    b.map(ptr, 16, Permissions::RW, &[7; 16]).unwrap();
    assert_eq!(a.allocation_id(ptr, 16), b.allocation_id(ptr, 16));
    assert_eq!(heap.free(&mut b, ptr), Err(Fault::Unmapped));
    assert_eq!(heap.realloc(&mut b, ptr, 16), Err(Fault::Unmapped));
    assert_eq!(heap.malloc(&mut b, 16), Err(Fault::Unmapped));
    let mut preserved = [0; 16];
    b.read(ptr, &mut preserved).unwrap();
    assert_eq!(preserved, [7; 16]);
    heap.free(&mut a, ptr).unwrap();
    assert_eq!(heap.pin(&mut b, 16), Err(Fault::Unmapped));
    assert_eq!(heap.malloc(&mut a, 16), Ok(ptr));
    let mut m = AddressSpace::new(32768, 8);
    m.map(0x3000, 4096, Permissions::RW, &[]).unwrap();
    let g = m.generation();
    assert!(matches!(
        GuestStack::map(&mut m, 0x2000, 4096),
        Err(Fault::Overlap)
    ));
    assert_eq!(m.generation(), g);
    assert_eq!(m.mapped_bytes(), 4096);
    assert_eq!(m.check_read(0x1000, 1), Err(Fault::Unmapped));
    m.unmap(0x3000).unwrap();
    let s = GuestStack::map(&mut m, 0x2000, 4096).unwrap();
    assert!(s.validate_sp(&m, s.top() - 16).is_ok());
    assert!(s.validate_sp(&m, s.top() - 1).is_err());
    m.unmap(s.top()).unwrap();
    m.map(s.top(), 4096, Permissions::NONE, &[]).unwrap();
    assert!(s.release(&mut m).is_err());
    assert!(m.check_write(s.base(), 16).is_ok());
}

#[test]
fn host_take_guest_bytes_is_exact_owned_and_failure_preserves_allocation() {
    use crate::heap::GuestHeap;
    let mut m = AddressSpace::new(4096, 16);
    let mut h = GuestHeap::new(0x8000, 4096).unwrap();
    let p = h.malloc(&mut m, 8).unwrap();
    m.write(p, b"saved!").unwrap();
    let q = h.pin(&mut m, 8).unwrap();
    let mut other = AddressSpace::new(4096, 16);
    other.map(p, 16, Permissions::RW, &[3; 16]).unwrap();
    assert_eq!(h.take_bytes(&mut other, p, 6), Err(Fault::Unmapped));
    assert_eq!(h.take_bytes(&mut m, p + 1, 4), Err(Fault::Unmapped));
    assert_eq!(h.take_bytes(&mut m, 0, 0), Err(Fault::Invalid));
    assert_eq!(h.take_bytes(&mut m, q, 4), Err(Fault::Denied));
    assert_eq!(h.take_bytes(&mut m, p, 17), Err(Fault::Limit));
    assert_eq!(h.block_count(), 2);
    m.protect(p, Permissions::W).unwrap();
    assert_eq!(h.take_bytes(&mut m, p, 6), Err(Fault::Denied));
    assert_eq!(h.block_count(), 2);
    m.protect(p, Permissions::RW).unwrap();
    assert_eq!(h.take_bytes(&mut m, p, 6).unwrap(), b"saved!");
    assert_eq!(m.check_read(p, 1), Err(Fault::Unmapped));
    assert_eq!(h.block_count(), 1);
    let reused = h.malloc(&mut m, 8).unwrap();
    assert_eq!(reused, p);
    assert_eq!(h.take_bytes(&mut m, reused, 0).unwrap(), Vec::<u8>::new());
    assert_eq!(h.block_count(), 1);
}

#[test]
fn joined_segment_parts_share_span_not_permissions_or_identity() {
    use crate::batch::JoinedPart;
    let mut m = AddressSpace::new(128, 8);
    let parts = [
        JoinedPart {
            base: 0x1000,
            len: 16,
            permissions: Permissions::RW,
            seed: &[1; 16],
        },
        JoinedPart {
            base: 0x1010,
            len: 16,
            permissions: Permissions::R,
            seed: &[2; 16],
        },
    ];
    let receipt = m.map_joined(&parts).unwrap();
    assert_eq!(receipt.len(), 2);
    let mut bytes = [0; 4];
    m.read(0x100e, &mut bytes).unwrap();
    assert_eq!(bytes, [1, 1, 2, 2]);
    assert_eq!(m.write(0x100e, &[9; 4]), Err(Fault::Denied));
    m.read(0x100e, &mut bytes).unwrap();
    assert_eq!(bytes, [1, 1, 2, 2]);
    assert!(m.mapping_key(0x100e, 4).is_err());
    assert_ne!(m.allocation_id(0x1000, 16), m.allocation_id(0x1010, 16));
    m.map(0x1020, 16, Permissions::R, &[3; 16]).unwrap();
    assert_eq!(m.check_read(0x101f, 2), Err(Fault::Unmapped));
    let generation = m.generation();
    assert!(matches!(m.map_joined(&parts), Err(Fault::Overlap)));
    assert_eq!(m.generation(), generation);
    let gap = [
        JoinedPart {
            base: 0x1100,
            len: 8,
            permissions: Permissions::R,
            seed: &[],
        },
        JoinedPart {
            base: 0x1109,
            len: 8,
            permissions: Permissions::R,
            seed: &[],
        },
    ];
    assert!(matches!(m.map_joined(&gap), Err(Fault::Invalid)));
    assert_eq!(m.generation(), generation);
    m.remove_batch(&receipt).unwrap();
    assert_eq!(m.mapped_bytes(), 16);
    assert_eq!(m.read(0x1000, &mut bytes), Err(Fault::Unmapped));
}

#[test]
fn executable_origin_is_permanently_revoked_by_permission_changes() {
    let mut mem = AddressSpace::new(128, 8);
    mem.map(0x1000, 16, Permissions::RX, &[1; 16]).unwrap();
    let key = mem.executable_key(0x1000, 16).unwrap();
    let allocation = mem.mapping_key(0x1000, 16).unwrap();
    mem.map(0x2000, 16, Permissions::RW, &[]).unwrap();
    mem.write(0x2000, &[9]).unwrap();
    mem.protect(0x1000, Permissions::RX).unwrap();
    assert!(key.matches(&mem, 0x1000, 16));
    mem.protect(0x1000, Permissions::RW).unwrap();
    mem.write(0x1000, &[2]).unwrap();
    mem.protect(0x1000, Permissions::RX).unwrap();
    assert!(allocation.matches(&mem, 0x1000, 16));
    assert!(!key.matches(&mem, 0x1000, 16));
    assert!(matches!(mem.executable_key(0x1000, 16), Err(Fault::Denied)));
    mem.unmap(0x1000).unwrap();
    mem.map(0x1000, 16, Permissions::RX, &[3; 16]).unwrap();
    assert!(!key.matches(&mem, 0x1000, 16));
    assert!(mem
        .executable_key(0x1000, 16)
        .unwrap()
        .matches(&mem, 0x1000, 16));
    let mut incoming = AddressSpace::new(128, 2);
    incoming.map(0x3000, 16, Permissions::RX, &[]).unwrap();
    incoming.protect(0x3000, Permissions::RW).unwrap();
    incoming.protect(0x3000, Permissions::RX).unwrap();
    incoming.map(0x4000, 16, Permissions::RX, &[]).unwrap();
    let batch = mem.install_batch(incoming).unwrap();
    assert!(matches!(mem.executable_key(0x3000, 16), Err(Fault::Denied)));
    assert!(mem
        .executable_key(0x4000, 16)
        .unwrap()
        .matches(&mem, 0x4000, 16));
    mem.remove_batch(&batch).unwrap();
}
